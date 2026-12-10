//! [`AgentHub`]: owns agent processes and turns their events into one ordered UI stream.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock},
};

use glassbox_core::store::{AgentThreadRow, Store};
use tokio::sync::{OnceCell, mpsc, oneshot};

use crate::{
    AgentError, Result,
    env::ShellEnvironment,
    policy::{self, Policy},
    prompt::{format_user_message, title_from_message},
    providers::{self, DeltaKind, Emitter, Envelope, ProviderEvent, Session, SessionConfig},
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
}

/// Drives coding agents for Glassbox. All methods are synchronous and safe to call from any
/// non-async thread; long work happens on the hub's own runtime.
pub struct AgentHub {
    runtime: tokio::runtime::Runtime,
    inner: Arc<Inner>,
}

impl AgentHub {
    pub fn new(store: Arc<Mutex<Store>>) -> Result<Self> {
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
        });
        runtime.spawn(process_events(Arc::clone(&inner), receiver));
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
                last_prompt: Some(format_user_message(text, selection.as_ref())),
                used_resume_cursor: row.resume_cursor.is_some(),
                ..TurnState::default()
            };
        }

        let user_item = TranscriptItem {
            id: format!("user-{}", uuid::Uuid::new_v4()),
            content: ItemContent::UserMessage {
                text: text.to_owned(),
                selection,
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

    /// Stop every agent process (app quit).
    pub fn shutdown(&self) {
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

    fn persist_and_emit(&self, thread_id: &str, item: &TranscriptItem) {
        if item.status != ItemStatus::InProgress {
            match serde_json::to_string(item) {
                Ok(payload) => {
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
            turns.get(thread_id).and_then(|t| t.last_prompt.clone())
        };
        let Some(prompt) = prompt else { return };
        let result = match self.ensure_session(thread_id).await {
            Ok(session) => {
                self.emit(AgentEvent::ActivityChanged {
                    thread_id: thread_id.to_owned(),
                    activity: ThreadActivity::Running,
                });
                session.prompt(prompt).await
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
        let restart = {
            let mut turns = self.turns.lock().unwrap();
            let turn = turns.entry(thread_id.to_owned()).or_default();
            let was_running = turn.running;
            let restart = turn.restart_when_idle;
            turn.running = false;
            turn.restart_when_idle = false;
            if !was_running {
                return;
            }
            restart
        };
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
                respond,
            } => {
                let level = inner
                    .thread_row(&thread_id)
                    .ok()
                    .and_then(|row| PermissionLevel::parse(&row.permission_level))
                    .unwrap_or(PermissionLevel::Explain);
                match policy::decide(level, tool) {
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
