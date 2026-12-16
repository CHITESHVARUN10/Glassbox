//! [`AgentHub`]: owns agent processes and turns their events into one ordered UI stream.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, RwLock, Weak},
};

use glassbox_core::{
    checkpoint::{ChangeKind, Checkpoints, MappedRange, map_range},
    store::{AgentThreadRow, Store},
};
use serde_json::Value;
use tokio::sync::{OnceCell, mpsc, oneshot};

use crate::{
    AgentError, Result,
    env::ShellEnvironment,
    mcp::{McpServer, ToolHandler, ToolResult},
    policy::{self, Policy},
    prompt::{self, format_user_message, title_from_message},
    providers::{self, DeltaKind, Emitter, Envelope, ProviderEvent, Session, SessionConfig},
    runner::{RunSpec, Runner},
    sessions::{self, ExternalSession},
    types::*,
};

/// Receives hub events. Called from a background thread, in order.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: AgentEvent);
}

const DEFAULT_TITLE: &str = "New chat";

struct LiveSession {
    generation: u64,
    session: Arc<Session>,
}

/// Per-thread turn bookkeeping.
#[derive(Default)]
struct TurnState {
    running: bool,
    /// The provider acknowledged the turn (used to detect failed resumes).
    started: bool,
    /// The last prompt sent, for a one-time retry after a failed resume.
    last_prompt: Option<String>,
    used_resume_cursor: bool,
    retried: bool,
    /// Restart the process (to apply a new permission level) once the turn ends.
    restart_when_idle: bool,
    /// Images sent with the last prompt (a reading clip).
    last_images: Vec<std::path::PathBuf>,
    /// Snapshot of the project taken before the turn (for its checkpoint).
    checkpoint_before: Option<String>,
    /// The turn drew a diagram. Turns without a "before" snapshot (Explain mode) still take
    /// an "after" one then, so the diagram's code references can follow later edits.
    drew_diagram: bool,
}

struct PendingPermission {
    thread_id: String,
    respond: oneshot::Sender<PermissionDecision>,
}

struct Inner {
    store: Arc<Mutex<Store>>,
    env: OnceCell<ShellEnvironment>,
    sink: RwLock<Option<Arc<dyn EventSink>>>,
    sessions: tokio::sync::Mutex<HashMap<String, LiveSession>>,
    /// Current session generation per thread (mirrors `sessions`, readable without awaiting
    /// a session that is still starting).
    generations: Mutex<HashMap<String, u64>>,
    next_generation: std::sync::atomic::AtomicU64,
    turns: Mutex<HashMap<String, TurnState>>,
    pending: Mutex<HashMap<String, PendingPermission>>,
    /// Model lists per provider (they rarely change; refreshed on demand).
    models: Mutex<HashMap<Provider, Vec<ModelInfo>>>,
    events: mpsc::UnboundedSender<Envelope>,
    checkpoints: Checkpoints,
    /// Glassbox's MCP server (absent if it couldn't start).
    mcp: OnceLock<Arc<McpServer>>,
    runner: Arc<Runner>,
    /// What the user is looking at, per project (for the MCP tools).
    editor: Mutex<HashMap<String, EditorContext>>,
}

/// Drives coding agents for Glassbox. All methods are synchronous and safe to call from any
/// non-async thread; long work happens on the hub's own runtime.
pub struct AgentHub {
    runtime: tokio::runtime::Runtime,
    inner: Arc<Inner>,
}

impl AgentHub {
    /// `data_dir` holds the edit checkpoints (shadow git repositories).
    pub fn new(store: Arc<Mutex<Store>>, data_dir: impl Into<PathBuf>) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("glassbox-agents")
            .enable_all()
            .build()?;
        let (events, receiver) = mpsc::unbounded_channel();
        let inner = Arc::new(Inner {
            store,
            env: OnceCell::new(),
            sink: RwLock::new(None),
            sessions: tokio::sync::Mutex::new(HashMap::new()),
            generations: Mutex::new(HashMap::new()),
            next_generation: std::sync::atomic::AtomicU64::new(1),
            turns: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            models: Mutex::new(HashMap::new()),
            events,
            checkpoints: Checkpoints::new(data_dir.into()),
            mcp: OnceLock::new(),
            runner: Arc::new(Runner::default()),
            editor: Mutex::new(HashMap::new()),
        });
        runtime.spawn(process_events(Arc::clone(&inner), receiver));

        let weak: Weak<Inner> = Arc::downgrade(&inner);
        let handler: ToolHandler = Arc::new(move |thread_id, tool, args| match weak.upgrade() {
            Some(inner) => inner.mcp_tool(thread_id, tool, args),
            None => ToolResult::error("Glassbox is shutting down."),
        });
        match runtime.block_on(McpServer::start(handler)) {
            Ok(server) => {
                let _ = inner.mcp.set(server);
            }
            Err(error) => tracing::warn!(%error, "couldn't start the Glassbox MCP server"),
        }
        Ok(Self { runtime, inner })
    }

    pub fn set_sink(&self, sink: Arc<dyn EventSink>) {
        *self.inner.sink.write().unwrap() = Some(sink);
    }

    /// Detect installed agent CLIs. Slow the first time (asks the login shell for `PATH`).
    pub fn providers(&self) -> Vec<ProviderStatus> {
        let inner = Arc::clone(&self.inner);
        self.runtime.block_on(async move {
            let env = inner.env().await;
            let mut statuses = Vec::new();
            for provider in Provider::ALL {
                statuses.push(env.provider_status(provider).await);
            }
            statuses
        })
    }

    /// Models the provider's CLI offers. Cached; `refresh` asks the CLI again.
    pub fn models(&self, provider: Provider, refresh: bool) -> Result<Vec<ModelInfo>> {
        if !refresh && let Some(models) = self.inner.models.lock().unwrap().get(&provider) {
            return Ok(models.clone());
        }
        let inner = Arc::clone(&self.inner);
        let models = self.runtime.block_on(async move {
            let env = inner.env().await;
            let program = env
                .find(provider.binary())
                .ok_or(AgentError::NotInstalled(provider.display_name()))?;
            let config = SessionConfig {
                program,
                env_path: env.path.clone(),
                cwd: std::env::temp_dir(),
                level: PermissionLevel::Explain,
                resume_cursor: None,
                model: None,
                effort: None,
                mcp_url: None,
                env: Vec::new(),
            };
            providers::list_models(provider, config).await
        })?;
        self.inner
            .models
            .lock()
            .unwrap()
            .insert(provider, models.clone());
        Ok(models)
    }

    // ---- Threads ----------------------------------------------------------------------

    pub fn threads(&self, project_id: &str) -> Result<Vec<AgentThread>> {
        let rows = self
            .inner
            .store
            .lock()
            .unwrap()
            .threads_for_project(project_id)?;
        Ok(rows.into_iter().filter_map(thread_from_row).collect())
    }

    pub fn create_thread(
        &self,
        project_id: &str,
        provider: Provider,
        level: PermissionLevel,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<AgentThread> {
        let now = now_secs();
        let row = AgentThreadRow {
            id: uuid::Uuid::new_v4().to_string(),
            project_id: project_id.to_owned(),
            provider: provider.as_str().to_owned(),
            title: DEFAULT_TITLE.to_owned(),
            permission_level: level.as_str().to_owned(),
            model,
            effort,
            resume_cursor: None,
            created_at: now,
            updated_at: now,
        };
        self.inner.store.lock().unwrap().insert_thread(&row)?;
        thread_from_row(row).ok_or_else(|| AgentError::Protocol("invalid thread".into()))
    }

    /// Sessions for this project's folder that were started outside Glassbox (in a terminal or
    /// another app), newest first. Sessions already linked to a thread are left out. Agents
    /// that aren't installed or fail to answer are skipped.
    pub fn external_sessions(&self, project_id: &str) -> Result<Vec<ExternalSession>> {
        let root = self.inner.project_root(project_id)?;
        let linked: std::collections::HashSet<String> = self
            .inner
            .store
            .lock()
            .unwrap()
            .threads_for_project(project_id)?
            .into_iter()
            .filter_map(|t| t.resume_cursor)
            .collect();
        let inner = Arc::clone(&self.inner);
        let mut found = self.runtime.block_on(async move {
            let env = inner.env().await;
            let lookups = Provider::ALL.into_iter().filter_map(|provider| {
                let config = SessionConfig {
                    program: env.find(provider.binary())?,
                    env_path: env.path.clone(),
                    cwd: root.clone(),
                    level: PermissionLevel::Explain,
                    resume_cursor: None,
                    model: None,
                    effort: None,
                    mcp_url: None,
                    env: Vec::new(),
                };
                Some(tokio::spawn(async move {
                    match sessions::list(provider, &config).await {
                        Ok(found) => found,
                        Err(error) => {
                            tracing::warn!(%error, ?provider, "listing sessions failed");
                            Vec::new()
                        }
                    }
                }))
            });
            let handles: Vec<_> = lookups.collect();
            let mut all = Vec::new();
            for handle in handles {
                all.extend(handle.await.unwrap_or_default());
            }
            all
        });
        found.retain(|s| !linked.contains(&s.session_id));
        found.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        Ok(found)
    }

    /// Import an outside session as a thread: its history is copied into the transcript and
    /// the session id becomes the resume cursor, so the next message continues it.
    pub fn import_session(
        &self,
        project_id: &str,
        session: ExternalSession,
        level: PermissionLevel,
    ) -> Result<AgentThread> {
        let root = self.inner.project_root(project_id)?;
        let inner = Arc::clone(&self.inner);
        let provider = session.provider;
        let session_id = session.session_id.clone();
        let items = self.runtime.block_on(async move {
            let env = inner.env().await;
            let config = SessionConfig {
                program: env
                    .find(provider.binary())
                    .ok_or(AgentError::NotInstalled(provider.display_name()))?,
                env_path: env.path.clone(),
                cwd: root,
                level,
                resume_cursor: None,
                model: None,
                effort: None,
                mcp_url: None,
                env: Vec::new(),
            };
            sessions::history(provider, &config, &session_id).await
        })?;

        let now = now_secs();
        let row = AgentThreadRow {
            id: uuid::Uuid::new_v4().to_string(),
            project_id: project_id.to_owned(),
            provider: provider.as_str().to_owned(),
            title: session.title.clone(),
            permission_level: level.as_str().to_owned(),
            model: None,
            effort: None,
            resume_cursor: Some(session.session_id.clone()),
            created_at: session.updated_at.min(now),
            updated_at: now,
        };
        {
            let store = self.inner.store.lock().unwrap();
            store.insert_thread(&row)?;
            for item in &items {
                let payload =
                    serde_json::to_string(item).map_err(|e| AgentError::Protocol(e.to_string()))?;
                store.upsert_item(&row.id, &item.id, &payload, item.created_at)?;
            }
            let notice = TranscriptItem {
                id: format!("notice-{}", uuid::Uuid::new_v4()),
                content: ItemContent::Notice {
                    text: format!(
                        "Imported from {}. New messages continue the same session.",
                        provider.display_name()
                    ),
                },
                status: ItemStatus::Completed,
                created_at: items.last().map_or_else(now_millis, |i| i.created_at + 1),
            };
            let payload =
                serde_json::to_string(&notice).map_err(|e| AgentError::Protocol(e.to_string()))?;
            store.upsert_item(&row.id, &notice.id, &payload, notice.created_at)?;
        }
        thread_from_row(row).ok_or_else(|| AgentError::Protocol("invalid thread".into()))
    }

    pub fn items(&self, thread_id: &str) -> Result<Vec<TranscriptItem>> {
        let payloads = self.inner.store.lock().unwrap().items(thread_id)?;
        Ok(payloads
            .iter()
            .filter_map(|p| serde_json::from_str(p).ok())
            .collect())
    }

    pub fn rename_thread(&self, thread_id: &str, title: &str) -> Result<()> {
        let mut row = self.inner.thread_row(thread_id)?;
        row.title = title.trim().to_owned();
        self.inner.save_thread(row)
    }

    pub fn set_permission_level(&self, thread_id: &str, level: PermissionLevel) -> Result<()> {
        let mut row = self.inner.thread_row(thread_id)?;
        row.permission_level = level.as_str().to_owned();
        self.inner.save_thread(row)?;
        self.restart_session_soon(thread_id);
        Ok(())
    }

    /// Change the model and/or reasoning effort (`None` = the CLI's default). The session
    /// restarts and resumes, so the conversation continues with the new model.
    pub fn set_model(
        &self,
        thread_id: &str,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<()> {
        let mut row = self.inner.thread_row(thread_id)?;
        if row.model == model && row.effort == effort {
            return Ok(());
        }
        row.model = model;
        row.effort = effort;
        self.inner.save_thread(row)?;
        self.restart_session_soon(thread_id);
        Ok(())
    }

    /// Settings map to process flags, so restart the session: now, or after the current turn.
    fn restart_session_soon(&self, thread_id: &str) {
        let running = {
            let mut turns = self.inner.turns.lock().unwrap();
            let turn = turns.entry(thread_id.to_owned()).or_default();
            turn.restart_when_idle = turn.running;
            turn.running
        };
        if !running {
            let inner = Arc::clone(&self.inner);
            let thread_id = thread_id.to_owned();
            self.runtime
                .spawn(async move { inner.stop_session(&thread_id).await });
        }
    }

    pub fn delete_thread(&self, thread_id: &str) -> Result<()> {
        let inner = Arc::clone(&self.inner);
        let id = thread_id.to_owned();
        self.runtime
            .block_on(async move { inner.stop_session(&id).await });
        self.inner.turns.lock().unwrap().remove(thread_id);
        self.inner.deny_pending(thread_id);
        if let Some(mcp) = self.inner.mcp.get() {
            mcp.forget(thread_id);
        }
        self.inner.store.lock().unwrap().delete_thread(thread_id)?;
        Ok(())
    }

    // ---- Turns ------------------------------------------------------------------------

    /// Send a user message. Returns immediately; progress arrives as events.
    pub fn send_message(
        &self,
        thread_id: &str,
        text: &str,
        selection: Option<SelectionContext>,
        clip: Option<ReadingClip>,
    ) -> Result<()> {
        self.send(thread_id, text, selection, clip, None)
    }

    /// Ask the thread's agent how the project changed between two commits (`to` = `None`: the
    /// working tree). The transcript shows a short request; the agent also gets the list of
    /// changed files and instructions for a before/after diagram.
    pub fn compare_commits(
        &self,
        thread_id: &str,
        from: &str,
        to: Option<&str>,
        focus: Option<&str>,
    ) -> Result<()> {
        let row = self.inner.thread_row(thread_id)?;
        let root = self.inner.project_root(&row.project_id)?;
        let core = |e: glassbox_core::CoreError| AgentError::Unsupported(e.to_string());
        let files = glassbox_core::vcs::changed_files(&root, from, to).map_err(core)?;
        let history = glassbox_core::vcs::commits(&root, 500).map_err(core)?;
        let subject = |sha: &str| {
            history
                .iter()
                .find(|c| c.sha.starts_with(sha) || sha.starts_with(&c.sha))
                .map(|c| c.subject.clone())
        };
        let (from_subject, to_subject) = (subject(from), to.and_then(subject));
        let before = prompt::Revision {
            sha: from,
            subject: from_subject.as_deref(),
        };
        let after = to.map(|sha| prompt::Revision {
            sha,
            subject: to_subject.as_deref(),
        });
        // When "after" is the checked-out commit, its code is what's in the editor.
        let after_is_head = to.is_some_and(|t| {
            history
                .first()
                .is_some_and(|head| head.sha.starts_with(t) || t.starts_with(&head.sha))
        });
        let instructions =
            prompt::compare_prompt(&before, after.as_ref(), after_is_head, &files, focus);
        let short = |sha: &str| sha.chars().take(7).collect::<String>();
        let mut text = format!(
            "Compare `{}` → {}",
            short(from),
            to.map_or("the working tree".to_owned(), |t| format!("`{}`", short(t)))
        );
        if let Some(focus) = focus.map(str::trim).filter(|f| !f.is_empty()) {
            text.push_str(": ");
            text.push_str(focus);
        }
        self.send(thread_id, &text, None, None, Some(instructions))
    }

    fn send(
        &self,
        thread_id: &str,
        text: &str,
        selection: Option<SelectionContext>,
        clip: Option<ReadingClip>,
        agent_text: Option<String>,
    ) -> Result<()> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AgentError::Unsupported("Message is empty.".into()));
        }
        let mut row = self.inner.thread_row(thread_id)?;
        {
            let mut turns = self.inner.turns.lock().unwrap();
            let turn = turns.entry(thread_id.to_owned()).or_default();
            if turn.running {
                return Err(AgentError::Unsupported(
                    "The agent is still working. Wait for it to finish or stop it first.".into(),
                ));
            }
            *turn = TurnState {
                running: true,
                last_prompt: Some(agent_text.unwrap_or_else(|| {
                    format_user_message(text, selection.as_ref(), clip.as_ref())
                })),
                last_images: clip
                    .as_ref()
                    .and_then(|c| c.image_path.as_ref())
                    .map(std::path::PathBuf::from)
                    .filter(|p| p.is_file())
                    .into_iter()
                    .collect(),
                used_resume_cursor: row.resume_cursor.is_some(),
                ..TurnState::default()
            };
        }

        let user_item = TranscriptItem {
            id: format!("user-{}", uuid::Uuid::new_v4()),
            content: ItemContent::UserMessage {
                text: text.to_owned(),
                selection,
                clip,
            },
            status: ItemStatus::Completed,
            created_at: now_millis(),
        };
        self.inner.persist_and_emit(thread_id, &user_item);

        if row.title == DEFAULT_TITLE {
            row.title = title_from_message(text);
        }
        self.inner.save_thread(row)?;
        self.inner.emit(AgentEvent::ActivityChanged {
            thread_id: thread_id.to_owned(),
            activity: ThreadActivity::Starting,
        });

        let inner = Arc::clone(&self.inner);
        let thread_id = thread_id.to_owned();
        self.runtime
            .spawn(async move { inner.run_prompt(&thread_id).await });
        Ok(())
    }

    pub fn interrupt(&self, thread_id: &str) {
        let inner = Arc::clone(&self.inner);
        let thread_id = thread_id.to_owned();
        self.runtime.spawn(async move {
            let session = inner.session(&thread_id).await;
            match session {
                Some(session) => {
                    if let Err(error) = session.interrupt().await {
                        tracing::warn!(%error, "interrupt failed");
                    }
                }
                // Still starting: nothing to interrupt yet; mark idle so the UI unblocks.
                None => inner.finish_turn(&thread_id, TurnOutcome::Interrupted),
            }
        });
    }

    /// Ask the agent to compact (summarize) its context.
    pub fn compact(&self, thread_id: &str) -> Result<()> {
        {
            let mut turns = self.inner.turns.lock().unwrap();
            let turn = turns.entry(thread_id.to_owned()).or_default();
            if turn.running {
                return Err(AgentError::Unsupported(
                    "Wait for the agent to finish first.".into(),
                ));
            }
            *turn = TurnState {
                running: true,
                started: true,
                ..TurnState::default()
            };
        }
        self.inner.notice(thread_id, "Compacting conversation…");
        self.inner.emit(AgentEvent::ActivityChanged {
            thread_id: thread_id.to_owned(),
            activity: ThreadActivity::Running,
        });
        let inner = Arc::clone(&self.inner);
        let thread_id = thread_id.to_owned();
        self.runtime.spawn(async move {
            let result = match inner.ensure_session(&thread_id).await {
                Ok(session) => session.compact().await,
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                inner.finish_turn(
                    &thread_id,
                    TurnOutcome::Failed {
                        message: error.to_string(),
                    },
                );
            }
        });
        Ok(())
    }

    pub fn respond_permission(&self, request_id: &str, decision: PermissionDecision) {
        let pending = self.inner.pending.lock().unwrap().remove(request_id);
        if let Some(pending) = pending {
            let _ = pending.respond.send(decision);
            self.inner.emit(AgentEvent::PermissionResolved {
                thread_id: pending.thread_id,
                request_id: request_id.to_owned(),
            });
        }
    }

    // ---- Editor context, command rules -----------------------------------------------

    /// What the user is looking at in a project, for the Glassbox MCP tools.
    pub fn set_editor_context(&self, project_id: &str, context: EditorContext) {
        self.inner
            .editor
            .lock()
            .unwrap()
            .insert(project_id.to_owned(), context);
    }

    /// "Always allow" command rules for a project.
    pub fn command_rules(&self, project_id: &str) -> Result<Vec<String>> {
        Ok(self.inner.store.lock().unwrap().command_rules(project_id)?)
    }

    pub fn add_command_rule(&self, project_id: &str, pattern: &str) -> Result<()> {
        let pattern = pattern.split_whitespace().collect::<Vec<_>>().join(" ");
        if pattern.is_empty() || pattern == "*" {
            return Err(AgentError::Unsupported(
                "A rule needs a command, e.g. `cargo test *`.".into(),
            ));
        }
        Ok(self
            .inner
            .store
            .lock()
            .unwrap()
            .add_command_rule(project_id, &pattern)?)
    }

    pub fn remove_command_rule(&self, project_id: &str, pattern: &str) -> Result<()> {
        Ok(self
            .inner
            .store
            .lock()
            .unwrap()
            .remove_command_rule(project_id, pattern)?)
    }

    // ---- Checkpoints ------------------------------------------------------------------

    /// Unified diff of a checkpoint item (one file, or all of them).
    pub fn checkpoint_diff(
        &self,
        thread_id: &str,
        item_id: &str,
        path: Option<&str>,
    ) -> Result<String> {
        let (project_id, root, before, after, _) = self.inner.checkpoint(thread_id, item_id)?;
        Ok(self
            .inner
            .checkpoints
            .diff(&project_id, &root, &before, &after, path)?)
    }

    /// Put files a turn changed back the way they were before it (all, or just `paths`).
    /// Returns the reverted paths; the checkpoint item is updated to show them as reverted.
    /// Where line ranges a diagram pointed at are now. `since_ms` is when the answer holding
    /// the diagram was written; its lines refer to the files as the agent left them at the end
    /// of that turn (its "after" snapshot). `None` when there's no such snapshot (yet).
    /// Blocking (runs git).
    pub fn trace_lines(
        &self,
        thread_id: &str,
        since_ms: i64,
        ranges: &[(String, u32, u32)],
    ) -> Result<Option<Vec<MappedRange>>> {
        let row = self.inner.thread_row(thread_id)?;
        let root = self.inner.project_root(&row.project_id)?;
        let checkpoints = &self.inner.checkpoints;
        let Some(snapshot) = checkpoints.snapshot_after(&row.project_id, &root, since_ms / 1000)?
        else {
            return Ok(None);
        };
        let mut hunks = std::collections::HashMap::new();
        Ok(Some(
            ranges
                .iter()
                .map(|(path, start, end)| {
                    let changes = hunks.entry(path.clone()).or_insert_with(|| {
                        checkpoints
                            .line_changes(&row.project_id, &root, &snapshot, path)
                            .unwrap_or_default()
                    });
                    map_range(changes, *start, *end)
                })
                .collect(),
        ))
    }

    pub fn revert_checkpoint(
        &self,
        thread_id: &str,
        item_id: &str,
        paths: Option<Vec<String>>,
    ) -> Result<Vec<String>> {
        let (project_id, root, before, after, mut item) =
            self.inner.checkpoint(thread_id, item_id)?;
        let restored = self.inner.checkpoints.restore(
            &project_id,
            &root,
            &before,
            &after,
            paths.as_deref(),
        )?;
        if let ItemContent::Checkpoint { reverted, .. } = &mut item.content {
            for path in &restored {
                if !reverted.contains(path) {
                    reverted.push(path.clone());
                }
            }
        }
        self.inner.persist_and_emit(thread_id, &item);
        Ok(restored)
    }

    // ---- Run panel --------------------------------------------------------------------

    /// Run a shell command in the project folder. Output arrives as `RunOutput` /
    /// `RunFinished` events; returns the run id.
    pub fn start_run(&self, project_id: &str, command: &str) -> Result<String> {
        let command = command.trim();
        if command.is_empty() {
            return Err(AgentError::Unsupported("Type a command to run.".into()));
        }
        let cwd = self.inner.project_root(project_id)?;
        let inner = Arc::clone(&self.inner);
        let run_id = uuid::Uuid::new_v4().to_string();
        let spec_id = run_id.clone();
        let command = command.to_owned();
        self.runtime.block_on(async move {
            let path = inner.env().await.path.clone();
            let emitter = Arc::clone(&inner);
            inner.runner.start(
                RunSpec {
                    run_id: spec_id,
                    command,
                    cwd,
                    path,
                },
                move |event| emitter.emit(event),
            )
        })?;
        Ok(run_id)
    }

    pub fn stop_run(&self, run_id: &str) {
        let runner = Arc::clone(&self.inner.runner);
        let run_id = run_id.to_owned();
        self.runtime.spawn(async move { runner.stop(&run_id) });
    }

    /// Stop every agent process (app quit).
    pub fn shutdown(&self) {
        self.inner.runner.stop_all();
        let inner = Arc::clone(&self.inner);
        self.runtime.block_on(async move {
            inner.generations.lock().unwrap().clear();
            let sessions: Vec<_> = inner.sessions.lock().await.drain().collect();
            for (_, live) in sessions {
                live.session.shutdown().await;
            }
        });
    }
}

impl Drop for AgentHub {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn thread_from_row(row: AgentThreadRow) -> Option<AgentThread> {
    Some(AgentThread {
        provider: Provider::parse(&row.provider)?,
        permission_level: PermissionLevel::parse(&row.permission_level)
            .unwrap_or(PermissionLevel::Explain),
        id: row.id,
        project_id: row.project_id,
        title: row.title,
        model: row.model,
        effort: row.effort,
        resume_cursor: row.resume_cursor,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

impl Inner {
    async fn env(&self) -> &ShellEnvironment {
        self.env.get_or_init(ShellEnvironment::detect).await
    }

    fn emit(&self, event: AgentEvent) {
        let sink = self.sink.read().unwrap().clone();
        if let Some(sink) = sink {
            sink.emit(event);
        }
    }

    fn project_root(&self, project_id: &str) -> Result<PathBuf> {
        self.store
            .lock()
            .unwrap()
            .project(project_id)?
            .map(|p| PathBuf::from(p.root_path))
            .ok_or_else(|| AgentError::Unsupported("This project no longer exists.".into()))
    }

    /// A checkpoint item with its project: (project id, root, before, after, item).
    fn checkpoint(
        &self,
        thread_id: &str,
        item_id: &str,
    ) -> Result<(String, PathBuf, String, String, TranscriptItem)> {
        let row = self.thread_row(thread_id)?;
        let root = self.project_root(&row.project_id)?;
        let payload = self
            .store
            .lock()
            .unwrap()
            .item(thread_id, item_id)?
            .ok_or_else(|| AgentError::Unsupported("That checkpoint no longer exists.".into()))?;
        let item: TranscriptItem = serde_json::from_str(&payload)
            .map_err(|e| AgentError::Protocol(format!("Unreadable checkpoint: {e}")))?;
        match &item.content {
            ItemContent::Checkpoint { before, after, .. } => {
                let (before, after) = (before.clone(), after.clone());
                Ok((row.project_id, root, before, after, item))
            }
            _ => Err(AgentError::Unsupported(
                "That item isn't a checkpoint.".into(),
            )),
        }
    }

    /// Snapshot the project before a turn that may edit files.
    async fn checkpoint_before_turn(self: &Arc<Self>, thread_id: &str) {
        let Ok(row) = self.thread_row(thread_id) else {
            return;
        };
        if PermissionLevel::parse(&row.permission_level) == Some(PermissionLevel::Explain) {
            return;
        }
        let already = self
            .turns
            .lock()
            .unwrap()
            .get(thread_id)
            .is_some_and(|t| t.checkpoint_before.is_some());
        if already {
            return;
        }
        let Ok(root) = self.project_root(&row.project_id) else {
            return;
        };
        let inner = Arc::clone(self);
        let project_id = row.project_id.clone();
        let snapshot = tokio::task::spawn_blocking(move || {
            inner
                .checkpoints
                .snapshot(&project_id, &root, "Before agent turn")
        })
        .await;
        match snapshot {
            Ok(Ok(id)) => {
                if let Some(turn) = self.turns.lock().unwrap().get_mut(thread_id) {
                    turn.checkpoint_before = Some(id);
                }
            }
            Ok(Err(error)) => tracing::warn!(%error, "checkpoint before turn failed"),
            Err(error) => tracing::warn!(%error, "checkpoint task failed"),
        }
    }

    /// After a turn: snapshot again and, if files changed, add a checkpoint to the transcript.
    async fn checkpoint_after_turn(self: Arc<Self>, thread_id: String, before: String) {
        let inner = Arc::clone(&self);
        let id = thread_id.clone();
        let result = tokio::task::spawn_blocking(move || -> Result<Option<TranscriptItem>> {
            let row = inner.thread_row(&id)?;
            let root = inner.project_root(&row.project_id)?;
            let after = inner
                .checkpoints
                .snapshot(&row.project_id, &root, "After agent turn")?;
            let files = inner
                .checkpoints
                .changes(&row.project_id, &root, &before, &after)?;
            if files.is_empty() {
                return Ok(None);
            }
            let files = files
                .into_iter()
                .map(|f| CheckpointFile {
                    path: f.path,
                    kind: match f.kind {
                        ChangeKind::Added => FileChangeKind::Add,
                        ChangeKind::Deleted => FileChangeKind::Delete,
                        ChangeKind::Modified => FileChangeKind::Update,
                    },
                    additions: f.additions,
                    deletions: f.deletions,
                    binary: f.binary,
                })
                .collect();
            Ok(Some(TranscriptItem {
                id: format!("checkpoint-{}", uuid::Uuid::new_v4()),
                content: ItemContent::Checkpoint {
                    before,
                    after,
                    files,
                    reverted: Vec::new(),
                },
                status: ItemStatus::Completed,
                created_at: now_millis(),
            }))
        })
        .await;
        match result {
            Ok(Ok(Some(item))) => self.persist_and_emit(&thread_id, &item),
            Ok(Ok(None)) => {}
            Ok(Err(error)) => tracing::warn!(%error, "checkpoint after turn failed"),
            Err(error) => tracing::warn!(%error, "checkpoint task failed"),
        }
    }

    /// Does an "always allow" rule of this thread's project cover the command?
    fn command_allowed(&self, thread_id: &str, command: &str) -> bool {
        let Ok(row) = self.thread_row(thread_id) else {
            return false;
        };
        let rules = self
            .store
            .lock()
            .unwrap()
            .command_rules(&row.project_id)
            .unwrap_or_default();
        rules.iter().any(|r| policy::command_matches(r, command))
    }

    // ---- MCP tools --------------------------------------------------------------------

    fn mcp_tool(&self, thread_id: &str, tool: &str, args: &Value) -> ToolResult {
        let Ok(row) = self.thread_row(thread_id) else {
            return ToolResult::error("This conversation no longer exists.");
        };
        let Ok(root) = self.project_root(&row.project_id) else {
            return ToolResult::error("This project no longer exists.");
        };
        let context = self
            .editor
            .lock()
            .unwrap()
            .get(&row.project_id)
            .cloned()
            .unwrap_or_default();
        match tool {
            "get_selection" => match context.selection {
                Some(selection) => ToolResult::ok(
                    serde_json::json!({
                        "path": selection.path,
                        "start_line": selection.start_line,
                        "end_line": selection.end_line,
                        "text": providers::clip(&selection.text, 20_000),
                    })
                    .to_string(),
                ),
                None => ToolResult::ok("The user has no code selected right now."),
            },
            "get_open_files" => ToolResult::ok(
                serde_json::json!({
                    "focused": context.active_path,
                    "open": context.open_paths,
                })
                .to_string(),
            ),
            "highlight_code" => {
                // Accept common aliases: models sometimes guess argument names.
                let field = |names: &[&str]| names.iter().find_map(|n| args.get(*n)).cloned();
                let Some(raw) = field(&["path", "file", "file_path", "filePath"])
                    .and_then(|v| v.as_str().map(str::to_owned))
                else {
                    return ToolResult::error("`path` is required.");
                };
                let root_text = root.to_string_lossy();
                let path = raw
                    .as_str()
                    .strip_prefix(root_text.as_ref())
                    .map(|p| p.trim_start_matches('/'))
                    .unwrap_or(&raw)
                    .trim_start_matches("./")
                    .to_owned();
                let absolute = match glassbox_core::fs::resolve(&root, &path) {
                    Ok(absolute) if absolute.is_file() => absolute,
                    _ => {
                        return ToolResult::error(format!(
                            "{raw} isn't a file in this project. Use a project-relative path."
                        ));
                    }
                };
                let line_count = std::fs::read(&absolute)
                    .map(|bytes| bytes.iter().filter(|b| **b == b'\n').count() as u32 + 1)
                    .unwrap_or(u32::MAX);
                let number = |names: &[&str]| {
                    field(names)
                        .and_then(|v| match v {
                            Value::Number(n) => n.as_u64(),
                            Value::String(s) => s.trim().parse().ok(),
                            _ => None,
                        })
                        .map(|n| n.min(u32::MAX as u64) as u32)
                };
                let Some(start) =
                    number(&["start_line", "line", "start", "startLine"]).filter(|n| *n >= 1)
                else {
                    return ToolResult::error("`start_line` (1-based) is required.");
                };
                let end = number(&["end_line", "end", "endLine"])
                    .unwrap_or(start)
                    .max(1);
                let (start, end) = (start.min(end), start.max(end));
                if start > line_count {
                    return ToolResult::error(format!("{path} has only {line_count} lines."));
                }
                let end = end.min(line_count);
                self.emit(AgentEvent::HighlightCode {
                    thread_id: thread_id.to_owned(),
                    path: path.clone(),
                    start_line: start,
                    end_line: end,
                    note: args["note"].as_str().map(|n| providers::clip(n, 200)),
                });
                ToolResult::ok(format!(
                    "Highlighted {path}:{start}-{end} in the user's editor."
                ))
            }
            "check_diagram" | "show_diagram" => {
                let source = match &args["diagram"] {
                    Value::String(text) => text.clone(),
                    Value::Null => return ToolResult::error("`diagram` is required."),
                    other => other.to_string(),
                };
                match glassbox_core::diagram::layout(&source) {
                    Ok(layout) => {
                        let kind = format!("{:?}", layout.kind).to_lowercase();
                        let steps = if !layout.scenarios.is_empty() {
                            let names: Vec<&str> =
                                layout.scenarios.iter().map(|s| s.name.as_str()).collect();
                            format!(
                                "{} scenarios ({})",
                                layout.scenarios.len(),
                                names.join(", ")
                            )
                        } else if layout.has_authored_steps {
                            format!("{} steps", layout.steps.len())
                        } else {
                            format!("{} steps (generated from the edges)", layout.steps.len())
                        };
                        let summary = format!(
                            "{kind} diagram{} with {} nodes, {} edges and {steps}",
                            layout
                                .title
                                .as_deref()
                                .map(|t| format!(" \"{t}\""))
                                .unwrap_or_default(),
                            layout.nodes.len(),
                            layout.edges.len(),
                        );
                        if tool == "show_diagram" {
                            self.mark_diagram(thread_id);
                            self.emit(AgentEvent::ShowDiagram {
                                thread_id: thread_id.to_owned(),
                                source,
                                autoplay: args["autoplay"].as_bool().unwrap_or(false),
                            });
                            ToolResult::ok(format!("Showing the {summary} on the canvas."))
                        } else {
                            ToolResult::ok(format!("Valid: {summary}."))
                        }
                    }
                    Err(glassbox_core::diagram::DiagramError::Incomplete) => ToolResult::error(
                        "The diagram JSON is incomplete: a brace, bracket or quote isn't closed.",
                    ),
                    Err(glassbox_core::diagram::DiagramError::Invalid(message)) => {
                        ToolResult::error(format!("Invalid diagram: {message}"))
                    }
                }
            }
            _ => ToolResult::error(format!("Unknown tool: {tool}")),
        }
    }

    fn thread_row(&self, thread_id: &str) -> Result<AgentThreadRow> {
        self.store
            .lock()
            .unwrap()
            .thread(thread_id)?
            .ok_or_else(|| AgentError::UnknownThread(thread_id.to_owned()))
    }

    fn save_thread(&self, mut row: AgentThreadRow) -> Result<()> {
        row.updated_at = now_secs();
        self.store.lock().unwrap().update_thread(&row)?;
        if let Some(thread) = thread_from_row(row) {
            self.emit(AgentEvent::ThreadChanged { thread });
        }
        Ok(())
    }

    fn mark_diagram(&self, thread_id: &str) {
        if let Some(turn) = self.turns.lock().unwrap().get_mut(thread_id)
            && turn.running
        {
            turn.drew_diagram = true;
        }
    }

    fn persist_and_emit(&self, thread_id: &str, item: &TranscriptItem) {
        if item.status != ItemStatus::InProgress {
            match serde_json::to_string(item) {
                Ok(payload) => {
                    if !matches!(item.content, ItemContent::UserMessage { .. })
                        && (payload.contains("```glassbox") || payload.contains("show_diagram"))
                    {
                        self.mark_diagram(thread_id);
                    }
                    if let Err(error) = self.store.lock().unwrap().upsert_item(
                        thread_id,
                        &item.id,
                        &payload,
                        item.created_at,
                    ) {
                        tracing::error!(%error, "failed to persist transcript item");
                    }
                }
                Err(error) => tracing::error!(%error, "failed to serialize transcript item"),
            }
        }
        self.emit(AgentEvent::ItemUpserted {
            thread_id: thread_id.to_owned(),
            item: item.clone(),
        });
    }

    fn notice(&self, thread_id: &str, text: &str) {
        self.persist_and_emit(
            thread_id,
            &TranscriptItem {
                id: format!("notice-{}", uuid::Uuid::new_v4()),
                content: ItemContent::Notice {
                    text: text.to_owned(),
                },
                status: ItemStatus::Completed,
                created_at: now_millis(),
            },
        );
    }

    async fn session(&self, thread_id: &str) -> Option<Arc<Session>> {
        self.sessions
            .lock()
            .await
            .get(thread_id)
            .map(|l| Arc::clone(&l.session))
    }

    /// The running session for a thread, starting (or resuming) one if needed.
    async fn ensure_session(self: &Arc<Self>, thread_id: &str) -> Result<Arc<Session>> {
        let mut sessions = self.sessions.lock().await;
        if let Some(live) = sessions.get(thread_id) {
            return Ok(Arc::clone(&live.session));
        }
        let row = self.thread_row(thread_id)?;
        let provider = Provider::parse(&row.provider)
            .ok_or_else(|| AgentError::Unsupported(format!("Unknown provider {}", row.provider)))?;
        let env = self.env().await;
        let program = env
            .find(provider.binary())
            .ok_or(AgentError::NotInstalled(provider.display_name()))?;
        let cwd = self
            .store
            .lock()
            .unwrap()
            .project(&row.project_id)?
            .map(|p| std::path::PathBuf::from(p.root_path))
            .ok_or_else(|| {
                AgentError::Unsupported("This thread's project no longer exists.".into())
            })?;
        let generation = self
            .next_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let config = SessionConfig {
            program,
            env_path: env.path.clone(),
            cwd,
            level: PermissionLevel::parse(&row.permission_level)
                .unwrap_or(PermissionLevel::Explain),
            resume_cursor: row.resume_cursor.clone(),
            model: row.model.clone(),
            effort: row.effort.clone(),
            mcp_url: self.mcp.get().map(|m| m.url_for(thread_id)),
            env: Vec::new(),
        };
        let emitter = Emitter::new(thread_id.to_owned(), generation, self.events.clone());
        let session = Arc::new(Session::start(provider, config, emitter).await?);
        sessions.insert(
            thread_id.to_owned(),
            LiveSession {
                generation,
                session: Arc::clone(&session),
            },
        );
        self.generations
            .lock()
            .unwrap()
            .insert(thread_id.to_owned(), generation);
        Ok(session)
    }

    async fn stop_session(&self, thread_id: &str) {
        self.generations.lock().unwrap().remove(thread_id);
        let live = self.sessions.lock().await.remove(thread_id);
        if let Some(live) = live {
            live.session.shutdown().await;
        }
    }

    async fn run_prompt(self: &Arc<Self>, thread_id: &str) {
        let prompt = {
            let turns = self.turns.lock().unwrap();
            turns
                .get(thread_id)
                .and_then(|t| Some((t.last_prompt.clone()?, t.last_images.clone())))
        };
        let Some((prompt, images)) = prompt else {
            return;
        };
        self.checkpoint_before_turn(thread_id).await;
        let result = match self.ensure_session(thread_id).await {
            Ok(session) => {
                self.emit(AgentEvent::ActivityChanged {
                    thread_id: thread_id.to_owned(),
                    activity: ThreadActivity::Running,
                });
                session.prompt(prompt, images).await
            }
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            self.finish_turn(
                thread_id,
                TurnOutcome::Failed {
                    message: error.to_string(),
                },
            );
        }
    }

    fn deny_pending(&self, thread_id: &str) {
        let mut pending = self.pending.lock().unwrap();
        let ids: Vec<String> = pending
            .iter()
            .filter(|(_, p)| p.thread_id == thread_id)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Some(p) = pending.remove(&id) {
                let _ = p.respond.send(PermissionDecision::Deny);
                self.emit(AgentEvent::PermissionResolved {
                    thread_id: thread_id.to_owned(),
                    request_id: id,
                });
            }
        }
    }

    /// End the current turn: report errors, mark idle, apply a deferred restart.
    fn finish_turn(self: &Arc<Self>, thread_id: &str, outcome: TurnOutcome) {
        let (restart, checkpoint_before, drew_diagram) = {
            let mut turns = self.turns.lock().unwrap();
            let turn = turns.entry(thread_id.to_owned()).or_default();
            let was_running = turn.running;
            let restart = turn.restart_when_idle;
            turn.running = false;
            turn.restart_when_idle = false;
            if !was_running {
                return;
            }
            let drew_diagram = std::mem::take(&mut turn.drew_diagram);
            (restart, turn.checkpoint_before.take(), drew_diagram)
        };
        if let Some(before) = checkpoint_before {
            let inner = Arc::clone(self);
            tokio::spawn(inner.checkpoint_after_turn(thread_id.to_owned(), before));
        } else if drew_diagram {
            let inner = Arc::clone(self);
            let id = thread_id.to_owned();
            tokio::task::spawn_blocking(move || {
                let result = inner.thread_row(&id).and_then(|row| {
                    let root = inner.project_root(&row.project_id)?;
                    inner
                        .checkpoints
                        .snapshot(&row.project_id, &root, "After agent turn")
                        .map_err(AgentError::from)
                });
                if let Err(error) = result {
                    tracing::warn!(%error, "failed to take a reference snapshot");
                }
            });
        }
        self.deny_pending(thread_id);
        if let TurnOutcome::Failed { message } = &outcome {
            self.persist_and_emit(
                thread_id,
                &TranscriptItem {
                    id: format!("error-{}", uuid::Uuid::new_v4()),
                    content: ItemContent::Error {
                        message: message.clone(),
                    },
                    status: ItemStatus::Completed,
                    created_at: now_millis(),
                },
            );
        }
        if let Ok(row) = self.thread_row(thread_id) {
            let _ = self.save_thread(row);
        }
        self.emit(AgentEvent::TurnCompleted {
            thread_id: thread_id.to_owned(),
            outcome,
        });
        self.emit(AgentEvent::ActivityChanged {
            thread_id: thread_id.to_owned(),
            activity: ThreadActivity::Idle,
        });
        if restart {
            let inner = Arc::clone(self);
            let thread_id = thread_id.to_owned();
            tokio::spawn(async move { inner.stop_session(&thread_id).await });
        }
    }
}

/// The hub's single event loop: keeps in-progress items, persists finished ones, applies the
/// permission policy, and forwards everything to the sink in order.
async fn process_events(inner: Arc<Inner>, mut receiver: mpsc::UnboundedReceiver<Envelope>) {
    // thread id → item id → in-progress item (streaming messages, running tools).
    let mut live: HashMap<String, HashMap<String, TranscriptItem>> = HashMap::new();

    while let Some(Envelope {
        thread_id,
        generation,
        event,
    }) = receiver.recv().await
    {
        let current_generation = inner.generations.lock().unwrap().get(&thread_id).copied();
        // Ignore stragglers from a process that has been replaced. (Events can also arrive
        // before the session is registered, while it is still starting; accept those.)
        if current_generation.is_some_and(|g| g != generation) {
            continue;
        }
        match event {
            ProviderEvent::ResumeCursor(cursor) => {
                if let Ok(mut row) = inner.thread_row(&thread_id)
                    && row.resume_cursor.as_deref() != Some(cursor.as_str())
                {
                    row.resume_cursor = Some(cursor);
                    let _ = inner.save_thread(row);
                }
            }
            ProviderEvent::Notice(text) => inner.notice(&thread_id, &text),
            ProviderEvent::TurnStarted => {
                if let Some(turn) = inner.turns.lock().unwrap().get_mut(&thread_id) {
                    turn.started = true;
                }
            }
            ProviderEvent::Item(item) => {
                let items = live.entry(thread_id.clone()).or_default();
                if item.status == ItemStatus::InProgress {
                    items.insert(item.id.clone(), item.clone());
                } else {
                    items.remove(&item.id);
                }
                inner.persist_and_emit(&thread_id, &item);
            }
            ProviderEvent::Delta {
                item_id,
                kind,
                text,
            } => {
                let items = live.entry(thread_id.clone()).or_default();
                match items.get_mut(&item_id) {
                    Some(item) => {
                        match &mut item.content {
                            ItemContent::AgentMessage { text: existing }
                            | ItemContent::Reasoning { text: existing } => existing.push_str(&text),
                            _ => continue,
                        }
                        inner.emit(AgentEvent::ItemDelta {
                            thread_id: thread_id.clone(),
                            item_id,
                            delta: text,
                        });
                    }
                    None => {
                        let content = match kind {
                            DeltaKind::Message => ItemContent::AgentMessage { text },
                            DeltaKind::Reasoning => ItemContent::Reasoning { text },
                        };
                        let item = TranscriptItem {
                            id: item_id.clone(),
                            content,
                            status: ItemStatus::InProgress,
                            created_at: now_millis(),
                        };
                        items.insert(item_id, item.clone());
                        inner.persist_and_emit(&thread_id, &item);
                    }
                }
            }
            ProviderEvent::Permission {
                tool,
                title,
                detail,
                command,
                respond,
            } => {
                let level = inner
                    .thread_row(&thread_id)
                    .ok()
                    .and_then(|row| PermissionLevel::parse(&row.permission_level))
                    .unwrap_or(PermissionLevel::Explain);
                let mut decision = policy::decide(level, tool);
                // Exploring with find/ls/grep/rg/git log is reading, at every level.
                if decision != Policy::Allow
                    && tool == ToolKind::Execute
                    && command.as_deref().is_some_and(policy::is_read_only_command)
                {
                    decision = Policy::Allow;
                }
                // "Always allow" rules skip the question (never the Explain mode refusal).
                if decision == Policy::Ask
                    && tool == ToolKind::Execute
                    && command
                        .as_deref()
                        .is_some_and(|c| inner.command_allowed(&thread_id, c))
                {
                    decision = Policy::Allow;
                }
                match decision {
                    Policy::Allow => {
                        let _ = respond.send(PermissionDecision::AllowOnce);
                    }
                    Policy::Deny => {
                        let _ = respond.send(PermissionDecision::Deny);
                        inner.notice(
                            &thread_id,
                            &format!("Blocked by Explain mode (read-only): {title}. Switch the permission level to allow changes."),
                        );
                    }
                    Policy::Ask => {
                        let id = uuid::Uuid::new_v4().to_string();
                        inner.pending.lock().unwrap().insert(
                            id.clone(),
                            PendingPermission {
                                thread_id: thread_id.clone(),
                                respond,
                            },
                        );
                        inner.emit(AgentEvent::PermissionRequested {
                            request: PermissionRequest {
                                id,
                                thread_id: thread_id.clone(),
                                tool,
                                title,
                                detail,
                                suggested_rule: command.as_deref().map(policy::suggest_rule),
                                command,
                            },
                        });
                    }
                }
            }
            ProviderEvent::TurnCompleted(outcome) => {
                // Finalize anything still streaming.
                if let Some(items) = live.remove(&thread_id) {
                    let mut items: Vec<_> = items.into_values().collect();
                    items.sort_by_key(|i| i.created_at);
                    for mut item in items {
                        item.status = match (&outcome, &item.content) {
                            (
                                _,
                                ItemContent::AgentMessage { .. } | ItemContent::Reasoning { .. },
                            ) => ItemStatus::Completed,
                            (TurnOutcome::Completed, _) => ItemStatus::Completed,
                            _ => ItemStatus::Failed,
                        };
                        inner.persist_and_emit(&thread_id, &item);
                    }
                }
                inner.finish_turn(&thread_id, outcome);
            }
            ProviderEvent::ContextUsage { used, window } => {
                inner.emit(AgentEvent::ContextUsage {
                    thread_id: thread_id.clone(),
                    used_tokens: used,
                    window_tokens: window,
                });
            }
            ProviderEvent::RateLimits(windows) => {
                if let Some(provider) = inner
                    .thread_row(&thread_id)
                    .ok()
                    .and_then(|r| Provider::parse(&r.provider))
                {
                    inner.emit(AgentEvent::RateLimits { provider, windows });
                }
            }
            ProviderEvent::ModelInUse { model, effort } => {
                inner.emit(AgentEvent::ModelInUse {
                    thread_id: thread_id.clone(),
                    model,
                    effort,
                });
            }
            ProviderEvent::Exited(reason) => {
                let is_current = {
                    let mut generations = inner.generations.lock().unwrap();
                    let current = generations.get(&thread_id) == Some(&generation);
                    if current {
                        generations.remove(&thread_id);
                    }
                    current
                };
                if is_current {
                    let mut sessions = inner.sessions.lock().await;
                    if sessions
                        .get(&thread_id)
                        .is_some_and(|l| l.generation == generation)
                    {
                        sessions.remove(&thread_id);
                    }
                }
                live.remove(&thread_id);

                // A process that dies before acknowledging the first turn of a resumed
                // session most likely couldn't resume it: retry once with a fresh session.
                let retry = {
                    let mut turns = inner.turns.lock().unwrap();
                    match turns.get_mut(&thread_id) {
                        Some(turn)
                            if turn.running
                                && !turn.started
                                && turn.used_resume_cursor
                                && !turn.retried =>
                        {
                            turn.retried = true;
                            turn.used_resume_cursor = false;
                            true
                        }
                        _ => false,
                    }
                };
                if retry {
                    if let Ok(mut row) = inner.thread_row(&thread_id) {
                        row.resume_cursor = None;
                        let _ = inner.save_thread(row);
                    }
                    inner.notice(
                        &thread_id,
                        "Couldn't resume the previous session, so a new one was started. Earlier context isn't available to the agent.",
                    );
                    let inner = Arc::clone(&inner);
                    let thread_id = thread_id.clone();
                    tokio::spawn(async move { inner.run_prompt(&thread_id).await });
                    continue;
                }

                let running = inner
                    .turns
                    .lock()
                    .unwrap()
                    .get(&thread_id)
                    .is_some_and(|t| t.running);
                if running {
                    let message = match reason {
                        Some(reason) => format!("The agent stopped unexpectedly:\n{reason}"),
                        None => "The agent stopped unexpectedly.".to_owned(),
                    };
                    inner.finish_turn(&thread_id, TurnOutcome::Failed { message });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassbox_core::store::NewProject;

    struct Collect(Mutex<Vec<AgentEvent>>);
    impl EventSink for Collect {
        fn emit(&self, event: AgentEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    fn setup(
        level: PermissionLevel,
    ) -> (
        tempfile::TempDir,
        tempfile::TempDir,
        AgentHub,
        Arc<Collect>,
        String,
        String,
    ) {
        let project_dir = tempfile::tempdir().unwrap();
        let data_dir = tempfile::tempdir().unwrap();
        let root = project_dir.path().canonicalize().unwrap();
        std::fs::write(root.join("main.rs"), "fn main() {\n    run();\n}\n").unwrap();
        let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let project = store
            .lock()
            .unwrap()
            .upsert_project(NewProject {
                name: "p",
                root_path: &root.to_string_lossy(),
                is_git_repo: false,
                origin_url: None,
            })
            .unwrap();
        let hub = AgentHub::new(store, data_dir.path()).unwrap();
        let sink = Arc::new(Collect(Mutex::new(Vec::new())));
        hub.set_sink(sink.clone());
        let thread = hub
            .create_thread(&project.id, Provider::ClaudeCode, level, None, None)
            .unwrap();
        (project_dir, data_dir, hub, sink, project.id, thread.id)
    }

    #[test]
    fn checkpoints_diff_and_revert() {
        let (project_dir, _data, hub, _sink, _project, thread) = setup(PermissionLevel::AutoEdit);
        let root = project_dir.path().canonicalize().unwrap();
        let inner = Arc::clone(&hub.inner);
        inner.turns.lock().unwrap().insert(
            thread.clone(),
            TurnState {
                running: true,
                ..TurnState::default()
            },
        );
        hub.runtime.block_on(inner.checkpoint_before_turn(&thread));
        let before = inner.turns.lock().unwrap()[&thread]
            .checkpoint_before
            .clone()
            .expect("snapshot taken");

        // The "agent" edits one file and creates another.
        std::fs::write(root.join("main.rs"), "fn main() {\n    run_fast();\n}\n").unwrap();
        std::fs::write(root.join("notes.md"), "# Notes\n").unwrap();
        hub.runtime
            .block_on(Arc::clone(&inner).checkpoint_after_turn(thread.clone(), before));

        let items = hub.items(&thread).unwrap();
        let item = items
            .iter()
            .find(|i| matches!(i.content, ItemContent::Checkpoint { .. }))
            .expect("checkpoint item");
        let ItemContent::Checkpoint { files, .. } = &item.content else {
            unreachable!()
        };
        let mut paths: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.kind)).collect();
        paths.sort_by_key(|(path, _)| *path);
        assert_eq!(
            paths,
            vec![
                ("main.rs", FileChangeKind::Update),
                ("notes.md", FileChangeKind::Add)
            ]
        );

        let diff = hub
            .checkpoint_diff(&thread, &item.id, Some("main.rs"))
            .unwrap();
        assert!(diff.contains("-    run();") && diff.contains("+    run_fast();"));

        let reverted = hub
            .revert_checkpoint(&thread, &item.id, Some(vec!["notes.md".into()]))
            .unwrap();
        assert_eq!(reverted, vec!["notes.md"]);
        assert!(!root.join("notes.md").exists());
        hub.revert_checkpoint(&thread, &item.id, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("main.rs")).unwrap(),
            "fn main() {\n    run();\n}\n"
        );
        let items = hub.items(&thread).unwrap();
        let ItemContent::Checkpoint { reverted, .. } =
            &items.iter().find(|i| i.id == item.id).unwrap().content
        else {
            unreachable!()
        };
        assert_eq!(reverted.len(), 2);
    }

    #[test]
    fn explain_mode_takes_no_checkpoints() {
        let (_project_dir, _data, hub, _sink, _project, thread) = setup(PermissionLevel::Explain);
        let inner = Arc::clone(&hub.inner);
        inner.turns.lock().unwrap().insert(
            thread.clone(),
            TurnState {
                running: true,
                ..TurnState::default()
            },
        );
        hub.runtime.block_on(inner.checkpoint_before_turn(&thread));
        assert!(
            inner.turns.lock().unwrap()[&thread]
                .checkpoint_before
                .is_none()
        );
    }

    #[test]
    fn mcp_tools_and_command_rules() {
        let (_project_dir, _data, hub, sink, project, thread) = setup(PermissionLevel::Ask);
        let inner = Arc::clone(&hub.inner);
        let call = |tool: &str, args: Value| inner.mcp_tool(&thread, tool, &args);

        assert!(
            call("get_selection", Value::Null)
                .text
                .contains("no code selected")
        );
        hub.set_editor_context(
            &project,
            EditorContext {
                active_path: Some("main.rs".into()),
                open_paths: vec!["main.rs".into()],
                selection: Some(SelectionContext {
                    path: "main.rs".into(),
                    start_line: 2,
                    end_line: 2,
                    text: "    run();".into(),
                }),
            },
        );
        assert!(call("get_selection", Value::Null).text.contains("run();"));
        assert!(
            call("get_open_files", Value::Null)
                .text
                .contains("\"focused\":\"main.rs\"")
        );

        let result = call(
            "highlight_code",
            serde_json::json!({ "path": "./main.rs", "start_line": 3, "end_line": 2 }),
        );
        assert!(!result.is_error, "{}", result.text);
        assert!(sink.0.lock().unwrap().iter().any(|e| matches!(
            e,
            AgentEvent::HighlightCode { path, start_line: 2, end_line: 3, .. } if path == "main.rs"
        )));
        assert!(
            call(
                "highlight_code",
                serde_json::json!({ "path": "../etc/passwd", "start_line": 1 })
            )
            .is_error
        );
        assert!(
            !call(
                "highlight_code",
                serde_json::json!({ "file": "main.rs", "line": "2" })
            )
            .is_error
        );
        assert!(
            call(
                "highlight_code",
                serde_json::json!({ "path": "main.rs", "start_line": 99 })
            )
            .is_error
        );

        let ok = call(
            "check_diagram",
            serde_json::json!({ "diagram": { "nodes": ["a", "b"], "edges": ["a -> b"] } }),
        );
        assert!(!ok.is_error && ok.text.contains("2 nodes"), "{}", ok.text);
        assert!(
            call(
                "check_diagram",
                serde_json::json!({ "diagram": "{\"nodes\": [" })
            )
            .is_error
        );
        assert!(
            !call(
                "show_diagram",
                serde_json::json!({ "diagram": "{\"nodes\":[\"x\"]}" })
            )
            .is_error
        );
        assert!(
            sink.0
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, AgentEvent::ShowDiagram { .. }))
        );

        assert!(!inner.command_allowed(&thread, "cargo test --lib"));
        hub.add_command_rule(&project, "cargo  test *").unwrap();
        assert!(inner.command_allowed(&thread, "cargo test --lib"));
        assert!(!inner.command_allowed(&thread, "cargo test; rm -rf /"));
        assert!(hub.add_command_rule(&project, " * ").is_err());
        assert_eq!(hub.command_rules(&project).unwrap(), vec!["cargo test *"]);
    }

    #[test]
    fn run_panel_streams_output() {
        let (_project_dir, _data, hub, sink, project, _thread) = setup(PermissionLevel::Ask);
        let run = hub
            .start_run(&project, "printf 'hi from run'; exit 2")
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let finished = sink.0.lock().unwrap().iter().find_map(|e| match e {
                AgentEvent::RunFinished {
                    run_id, exit_code, ..
                } if *run_id == run => Some(*exit_code),
                _ => None,
            });
            if let Some(code) = finished {
                assert_eq!(code, Some(2));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "run never finished");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let output: String = sink
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                AgentEvent::RunOutput { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(output, "hi from run");
    }
}
