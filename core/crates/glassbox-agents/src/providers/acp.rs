//! Agent Client Protocol (ACP) client, used for Antigravity (`agy acp`) and any other ACP agent.
//!
//! JSON-RPC 2.0 over stdio: `initialize` → `session/new` | `session/load` → `session/prompt`
//! (resolves when the turn ends), with `session/update` notifications for streamed content and
//! tool calls, and agent→client requests for `session/request_permission` and the
//! `fs/read_text_file` / `fs/write_text_file` capabilities (served through Glassbox's project
//! sandbox).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Value, json};
use tokio::{process::Child, sync::mpsc};

use super::{
    DeltaKind, Emitter, MCP_SERVER_NAME, ProviderEvent, SessionConfig, StderrTail, clip,
    spawn_child,
};
use crate::{
    AgentError, Result,
    mcp::is_glassbox_tool_title,
    prompt::GLASSBOX_INSTRUCTIONS,
    rpc::{Incoming, RpcClient},
    types::{
        ItemContent, ItemStatus, PermissionDecision, PermissionLevel, ToolKind, TranscriptItem,
        TurnOutcome, now_millis,
    },
};

#[derive(Clone)]
struct ToolState {
    tool: ToolKind,
    title: String,
    /// What the transcript shows instead of `title` (never used for permission prompts).
    label: Option<String>,
    detail: Option<String>,
    output: Option<String>,
    status: ItemStatus,
}

#[derive(Default)]
struct State {
    /// True while `session/load` replays history we already have.
    replaying: bool,
    turn: u64,
    tools: HashMap<String, ToolState>,
}

pub struct AcpSession {
    rpc: Arc<RpcClient>,
    child: tokio::sync::Mutex<Child>,
    session_id: String,
    state: Arc<Mutex<State>>,
    emitter: Emitter,
    /// New sessions get Glassbox's instructions prepended to the first prompt (ACP has no
    /// system-prompt parameter).
    needs_instructions: AtomicBool,
    /// The agent accepts image content in prompts.
    supports_images: bool,
}

impl AcpSession {
    pub(crate) async fn start(
        config: SessionConfig,
        args: Vec<String>,
        emitter: Emitter,
    ) -> Result<Self> {
        let spawned = spawn_child(&config, &args)?;
        let (rpc, incoming) = RpcClient::start(spawned.stdin, spawned.stdout, true);
        let stderr = spawned.stderr;
        let state = Arc::new(Mutex::new(State::default()));

        tokio::spawn(event_loop(
            Arc::clone(&rpc),
            incoming,
            emitter.clone(),
            Arc::clone(&state),
            config.cwd.clone(),
            stderr.clone(),
        ));

        let init = rpc
            .request(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientCapabilities": {
                        "fs": { "readTextFile": true, "writeTextFile": true },
                        "terminal": false,
                    },
                    "clientInfo": { "name": "glassbox", "title": "Glassbox", "version": env!("CARGO_PKG_VERSION") },
                }),
            )
            .await
            .map_err(|e| AgentError::Spawn(stderr.summary().unwrap_or_else(|| e.to_string())))?;
        let can_load = init["agentCapabilities"]["loadSession"].as_bool() == Some(true);
        let supports_images =
            init["agentCapabilities"]["promptCapabilities"]["image"].as_bool() == Some(true);
        let cwd = config.cwd.to_string_lossy().into_owned();
        let supports_http_mcp =
            init["agentCapabilities"]["mcpCapabilities"]["http"].as_bool() == Some(true);
        let mcp_servers = match &config.mcp_url {
            Some(url) if supports_http_mcp => json!([{
                "type": "http", "name": MCP_SERVER_NAME, "url": url, "headers": [],
            }]),
            _ => json!([]),
        };

        let mut resumed = None;
        let mut session_info = Value::Null;
        if let Some(cursor) = config.resume_cursor.as_ref().filter(|_| can_load) {
            state.lock().unwrap().replaying = true;
            let result = rpc
                .request(
                    "session/load",
                    json!({ "sessionId": cursor, "cwd": cwd, "mcpServers": mcp_servers }),
                )
                .await;
            state.lock().unwrap().replaying = false;
            match result {
                Ok(response) => {
                    resumed = Some(cursor.clone());
                    session_info = response;
                }
                Err(error) => {
                    tracing::warn!(%error, "ACP session/load failed; starting a new session");
                    emitter.emit(ProviderEvent::Notice(
                        "Couldn't resume the previous session, so a new one was started. Earlier context isn't available to the agent.".into(),
                    ));
                }
            }
        } else if config.resume_cursor.is_some() {
            emitter.emit(ProviderEvent::Notice(
                "This agent can't resume sessions, so a new one was started.".into(),
            ));
        }

        let (session_id, needs_instructions) = match resumed {
            Some(id) => (id, false),
            None => {
                let response = rpc
                    .request(
                        "session/new",
                        json!({ "cwd": cwd, "mcpServers": mcp_servers }),
                    )
                    .await
                    .map_err(|e| AgentError::Spawn(sign_in_hint(&init, e)))?;
                let id = response["sessionId"]
                    .as_str()
                    .ok_or_else(|| {
                        AgentError::Protocol("session/new returned no sessionId".into())
                    })?
                    .to_owned();
                session_info = response;
                (id, true)
            }
        };
        emitter.emit(ProviderEvent::ResumeCursor(session_id.clone()));
        apply_config(&rpc, &session_id, &session_info, &config, &emitter).await;

        Ok(Self {
            rpc,
            child: tokio::sync::Mutex::new(spawned.child),
            session_id,
            state,
            emitter,
            needs_instructions: AtomicBool::new(needs_instructions),
            supports_images,
        })
    }

    pub(crate) async fn prompt(&self, text: String, images: &[PathBuf]) -> Result<()> {
        let text = if self.needs_instructions.swap(false, Ordering::SeqCst) {
            format!(
                "<glassbox-instructions>\n{GLASSBOX_INSTRUCTIONS}\n</glassbox-instructions>\n\n{text}"
            )
        } else {
            text
        };
        self.state.lock().unwrap().turn += 1;
        self.emitter.emit(ProviderEvent::TurnStarted);

        let mut prompt = vec![json!({ "type": "text", "text": text })];
        if self.supports_images {
            prompt.extend(super::InlineImage::read_all(images).into_iter().map(|image| {
                json!({ "type": "image", "mimeType": image.mime_type, "data": image.base64 })
            }));
        }

        // `session/prompt` resolves only when the turn ends.
        let rpc = Arc::clone(&self.rpc);
        let emitter = self.emitter.clone();
        let session_id = self.session_id.clone();
        tokio::spawn(async move {
            let result = rpc
                .request(
                    "session/prompt",
                    json!({ "sessionId": session_id, "prompt": prompt }),
                )
                .await;
            let outcome = match result {
                Ok(response) => match response["stopReason"].as_str() {
                    Some("cancelled") => TurnOutcome::Interrupted,
                    Some("refusal") => TurnOutcome::Failed {
                        message: "The agent declined to continue.".into(),
                    },
                    _ => TurnOutcome::Completed,
                },
                Err(AgentError::Exited) => return, // reported via Exited
                Err(error) => TurnOutcome::Failed {
                    message: error.to_string(),
                },
            };
            emitter.emit(ProviderEvent::TurnCompleted(outcome));
        });
        Ok(())
    }

    pub(crate) async fn interrupt(&self) -> Result<()> {
        self.rpc
            .notify(
                "session/cancel",
                Some(json!({ "sessionId": self.session_id })),
            )
            .await
    }

    pub(crate) async fn shutdown(&self) {
        let _ = self.child.lock().await.kill().await;
    }
}

/// Choose the thread's model, effort and mode through ACP session config options (OpenCode
/// reports `model`, `thought_level` and `mode` options), and report what's in use.
async fn apply_config(
    rpc: &RpcClient,
    session_id: &str,
    info: &Value,
    config: &SessionConfig,
    emitter: &Emitter,
) {
    let mut options = info["configOptions"].clone();
    if !options.is_array() {
        return;
    }
    let wanted = [
        ("model", config.model.clone()),
        ("thought_level", config.effort.clone()),
        ("mode", None),
    ];
    for (category, value) in wanted {
        let Some(option) = config_option(&options, category).cloned() else {
            continue;
        };
        let values = option_values(&option);
        let value = match category {
            // OpenCode's read-only "plan" agent for Explain, its default "build" agent otherwise.
            "mode" if values.iter().any(|v| v == "plan") && values.iter().any(|v| v == "build") => {
                Some(
                    if config.level == PermissionLevel::Explain {
                        "plan"
                    } else {
                        "build"
                    }
                    .to_owned(),
                )
            }
            _ => value,
        };
        let Some(value) = value else { continue };
        if option["currentValue"].as_str() == Some(value.as_str()) || !values.contains(&value) {
            continue;
        }
        let result = rpc
            .request(
                "session/set_config_option",
                json!({ "sessionId": session_id, "configId": option["id"], "value": value }),
            )
            .await;
        match result {
            Ok(response) if response["configOptions"].is_array() => {
                options = response["configOptions"].clone();
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, category, "ACP set_config_option failed"),
        }
    }
    report_config(&options, emitter);
}

fn config_option<'a>(options: &'a Value, category: &str) -> Option<&'a Value> {
    options.as_array()?.iter().find(|o| {
        o["category"].as_str() == Some(category)
            || (o["category"].is_null() && o["id"].as_str() == Some(category))
    })
}

/// Values of a select option, flattening grouped options.
fn option_values(option: &Value) -> Vec<String> {
    let mut values = Vec::new();
    for entry in option["options"].as_array().into_iter().flatten() {
        if let Some(value) = entry["value"].as_str() {
            values.push(value.to_owned());
        }
        for nested in entry["options"].as_array().into_iter().flatten() {
            if let Some(value) = nested["value"].as_str() {
                values.push(value.to_owned());
            }
        }
    }
    values
}

fn report_config(options: &Value, emitter: &Emitter) {
    let current = |category: &str| {
        config_option(options, category)
            .and_then(|o| o["currentValue"].as_str())
            .filter(|v| !v.is_empty() && *v != "default")
            .map(str::to_owned)
    };
    let model = current("model");
    if model.is_some() {
        emitter.emit(ProviderEvent::ModelInUse {
            model,
            effort: current("thought_level"),
        });
    }
}

fn sign_in_hint(init: &Value, error: AgentError) -> String {
    let methods = init["authMethods"].as_array().map(Vec::len).unwrap_or(0);
    if methods > 0 {
        format!("{error}. You may need to sign in to this agent in a terminal first.")
    } else {
        error.to_string()
    }
}

async fn event_loop(
    rpc: Arc<RpcClient>,
    mut incoming: mpsc::UnboundedReceiver<Incoming>,
    emitter: Emitter,
    state: Arc<Mutex<State>>,
    root: PathBuf,
    stderr: StderrTail,
) {
    while let Some(message) = incoming.recv().await {
        match message {
            Incoming::Notification { method, params } if method == "session/update" => {
                handle_update(&params["update"], &emitter, &state, &root);
            }
            Incoming::Notification { .. } => {}
            Incoming::Request { id, method, params } => {
                let rpc = Arc::clone(&rpc);
                let emitter = emitter.clone();
                let state = Arc::clone(&state);
                let root = root.clone();
                tokio::spawn(async move {
                    handle_request(&rpc, id, &method, &params, &emitter, &state, &root).await;
                });
            }
        }
    }
    emitter.emit(ProviderEvent::Exited(stderr.summary()));
}

fn handle_update(update: &Value, emitter: &Emitter, state: &Mutex<State>, root: &Path) {
    let (replaying, turn) = {
        let state = state.lock().unwrap();
        (state.replaying, state.turn)
    };
    if replaying {
        return;
    }
    let text_of = |content: &Value| content["text"].as_str().map(str::to_owned);
    match update["sessionUpdate"].as_str().unwrap_or_default() {
        "agent_message_chunk" | "agent_thought_chunk" => {
            let kind = if update["sessionUpdate"] == "agent_message_chunk" {
                DeltaKind::Message
            } else {
                DeltaKind::Reasoning
            };
            let Some(text) = text_of(&update["content"]).filter(|t| !t.is_empty()) else {
                return;
            };
            let suffix = if kind == DeltaKind::Message {
                "message"
            } else {
                "thought"
            };
            let item_id = update["messageId"]
                .as_str()
                .map(|id| format!("{id}:{suffix}"))
                .unwrap_or_else(|| format!("turn-{turn}-{suffix}"));
            emitter.emit(ProviderEvent::Delta {
                item_id,
                kind,
                text,
            });
        }
        "tool_call" | "tool_call_update" => {
            let Some(id) = update["toolCallId"].as_str() else {
                return;
            };
            let snapshot = {
                let mut state = state.lock().unwrap();
                let entry = state
                    .tools
                    .entry(id.to_owned())
                    .or_insert_with(|| ToolState {
                        tool: ToolKind::Other,
                        title: "Tool call".into(),
                        label: None,
                        detail: None,
                        output: None,
                        status: ItemStatus::InProgress,
                    });
                if let Some(kind) = update["kind"].as_str() {
                    entry.tool = tool_kind(kind);
                }
                // Later updates may carry only the tool's kind ("execute"); keep a specific title.
                if let Some(title) = update["title"].as_str().filter(|t| !t.is_empty())
                    && (entry.title == "Tool call" || !is_kind_word(title))
                {
                    entry.title = title.to_owned();
                }
                if is_glassbox_tool_title(&entry.title) {
                    entry.tool = ToolKind::Read;
                }
                if let Some(label) = code_tool_label(&update["rawInput"]) {
                    entry.label = Some(label);
                }
                if let Some(path) = update["locations"][0]["path"].as_str() {
                    entry.detail = Some(relative(path, root));
                }
                if let Some(status) = update["status"].as_str() {
                    entry.status = match status {
                        "completed" => ItemStatus::Completed,
                        "failed" => ItemStatus::Failed,
                        _ => ItemStatus::InProgress,
                    };
                }
                if let Some(output) = tool_output(&update["content"], root) {
                    entry.output = Some(output);
                }
                entry.clone()
            };
            let (tool, title) = match snapshot.label {
                Some(label) if is_glassbox_tool_title(&label) => (ToolKind::Read, label),
                Some(label) => (snapshot.tool, label),
                None => (snapshot.tool, snapshot.title),
            };
            emitter.item(TranscriptItem {
                id: id.to_owned(),
                content: ItemContent::ToolCall {
                    tool,
                    title,
                    detail: snapshot.detail,
                    output: snapshot.output,
                },
                status: snapshot.status,
                created_at: now_millis(),
            });
        }
        "config_option_update" => report_config(&update["configOptions"], emitter),
        "usage_update" => {
            if let Some(used) = update["used"].as_u64() {
                emitter.emit(ProviderEvent::ContextUsage {
                    used,
                    window: update["size"].as_u64(),
                });
            }
        }
        _ => {}
    }
}

/// Text of a file inside the agent's own data folder (`~/.gemini`), read-only. Anything else
/// goes through the project sandbox.
fn agent_own_file(path: &str) -> Option<String> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let base = home.join(".gemini").canonicalize().ok()?;
    let file = Path::new(path).canonicalize().ok()?;
    if !file.starts_with(&base) || !file.is_file() {
        return None;
    }
    if file.metadata().ok()?.len() > 2 * 1024 * 1024 {
        return None;
    }
    std::fs::read_to_string(file).ok()
}

/// OpenCode runs MCP tools through a code tool titled "execute" whose input is like
/// `return await tools.glassbox.check_diagram({…})`. Names the tools that code calls
/// ("glassbox/check_diagram"), for display only: the code itself may do anything.
pub(crate) fn code_tool_label(raw_input: &Value) -> Option<String> {
    let code = raw_input["code"].as_str()?;
    let ident_len = |s: &str| {
        s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(s.len())
    };
    let mut names: Vec<String> = Vec::new();
    for (start, _) in code.match_indices("tools.") {
        let preceded = code[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        if preceded {
            continue;
        }
        let rest = &code[start + "tools.".len()..];
        let server = ident_len(rest);
        let Some(after) = rest[server..].strip_prefix('.').filter(|_| server > 0) else {
            continue;
        };
        let tool = ident_len(after);
        if tool == 0 {
            continue;
        }
        let name = format!("{}/{}", &rest[..server], &after[..tool]);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| names.join(", "))
}

/// A bare ACP tool kind, which says less than any real title.
fn is_kind_word(title: &str) -> bool {
    matches!(
        title,
        "read" | "edit" | "delete" | "move" | "search" | "execute" | "think" | "fetch" | "other"
    )
}

pub(crate) fn tool_kind(kind: &str) -> ToolKind {
    match kind {
        "read" => ToolKind::Read,
        "edit" => ToolKind::Edit,
        "delete" => ToolKind::Delete,
        "move" => ToolKind::Move,
        "search" => ToolKind::Search,
        "execute" => ToolKind::Execute,
        "think" => ToolKind::Think,
        "fetch" => ToolKind::Fetch,
        _ => ToolKind::Other,
    }
}

pub(crate) fn tool_output(content: &Value, root: &Path) -> Option<String> {
    let parts: Vec<String> = content
        .as_array()?
        .iter()
        .filter_map(|part| match part["type"].as_str() {
            Some("content") => part["content"]["text"].as_str().map(str::to_owned),
            Some("diff") => part["path"]
                .as_str()
                .map(|p| format!("Edited {}", relative(p, root))),
            _ => None,
        })
        .collect();
    (!parts.is_empty()).then(|| clip(&parts.join("\n"), 4000))
}

pub(crate) fn relative(path: &str, root: &Path) -> String {
    Path::new(path)
        .strip_prefix(root)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_owned())
}

/// Absolute path from the agent → project-relative path, refusing anything outside the root.
fn project_relative(path: &str, root: &Path) -> std::result::Result<String, String> {
    let candidate = Path::new(path);
    let rel = if candidate.is_absolute() {
        candidate
            .strip_prefix(root)
            .map_err(|_| format!("{path} is outside the project"))?
    } else {
        candidate
    };
    Ok(rel.to_string_lossy().into_owned())
}

async fn handle_request(
    rpc: &RpcClient,
    id: Value,
    method: &str,
    params: &Value,
    emitter: &Emitter,
    state: &Mutex<State>,
    root: &Path,
) {
    match method {
        "session/request_permission" => {
            let call = &params["toolCall"];
            let known = call["toolCallId"]
                .as_str()
                .and_then(|id| state.lock().unwrap().tools.get(id).cloned());
            let mut tool = call["kind"]
                .as_str()
                .map(tool_kind)
                .or(known.as_ref().map(|t| t.tool))
                .unwrap_or(ToolKind::Other);
            let title = call["title"]
                .as_str()
                .map(str::to_owned)
                .or(known.as_ref().map(|t| t.title.clone()))
                .unwrap_or_else(|| "Allow this action?".into());
            // Glassbox's own MCP tools only read.
            if is_glassbox_tool_title(&title) {
                tool = ToolKind::Read;
            }
            let detail = call["locations"][0]["path"]
                .as_str()
                .map(|p| relative(p, root));
            // Antigravity sends no rawInput; its title is the command line.
            let command = (tool == ToolKind::Execute)
                .then(|| match &call["rawInput"]["command"] {
                    Value::String(command) => Some(command.clone()),
                    Value::Array(parts) => Some(
                        parts
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" "),
                    ),
                    _ => Some(title.clone()),
                })
                .flatten();
            let decision = emitter
                .request_permission(tool, title, detail, command)
                .await;

            let options = params["options"].as_array().cloned().unwrap_or_default();
            let pick = |kinds: &[&str]| {
                kinds.iter().find_map(|kind| {
                    options
                        .iter()
                        .find(|o| o["kind"] == *kind)
                        .and_then(|o| o["optionId"].as_str().map(str::to_owned))
                })
            };
            let option = match decision {
                PermissionDecision::AllowOnce => pick(&["allow_once", "allow_always"]),
                PermissionDecision::AllowForSession => pick(&["allow_always", "allow_once"]),
                PermissionDecision::Deny => pick(&["reject_once", "reject_always"]),
            };
            let outcome = match option {
                Some(option_id) => json!({ "outcome": "selected", "optionId": option_id }),
                None => json!({ "outcome": "cancelled" }),
            };
            let _ = rpc.respond(id, json!({ "outcome": outcome })).await;
        }
        "fs/read_text_file" => {
            let path = params["path"].as_str().unwrap_or_default();
            // The agent's own files (Antigravity keeps MCP tool schemas under ~/.gemini).
            let result = match agent_own_file(path) {
                Some(text) => Ok(text),
                None => project_relative(path, root).and_then(|rel| {
                    glassbox_core::fs::read_text_file(
                        root,
                        &rel,
                        glassbox_core::fs::DEFAULT_MAX_FILE_BYTES,
                    )
                    .map(|file| file.text)
                    .map_err(|e| e.to_string())
                }),
            };
            match result {
                Ok(text) => {
                    let content =
                        slice_lines(&text, params["line"].as_u64(), params["limit"].as_u64());
                    let _ = rpc.respond(id, json!({ "content": content })).await;
                }
                Err(message) => {
                    let _ = rpc.respond_error(id, -32000, &message).await;
                }
            }
        }
        "fs/write_text_file" => {
            let result = project_relative(params["path"].as_str().unwrap_or_default(), root)
                .and_then(|rel| {
                    glassbox_core::fs::write_text_file(
                        root,
                        &rel,
                        params["content"].as_str().unwrap_or_default(),
                    )
                    .map_err(|e| e.to_string())
                });
            match result {
                Ok(()) => {
                    let _ = rpc.respond(id, Value::Null).await;
                }
                Err(message) => {
                    let _ = rpc.respond_error(id, -32000, &message).await;
                }
            }
        }
        _ => {
            let _ = rpc
                .respond_error(id, -32601, &format!("Glassbox does not support {method}"))
                .await;
        }
    }
}

/// Apply ACP's optional 1-based `line` and `limit` to file text.
fn slice_lines(text: &str, line: Option<u64>, limit: Option<u64>) -> String {
    if line.is_none() && limit.is_none() {
        return text.to_owned();
    }
    let start = line.unwrap_or(1).saturating_sub(1) as usize;
    let lines = text.split_inclusive('\n').skip(start);
    match limit {
        Some(limit) => lines.take(limit as usize).collect(),
        None => lines.collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_lines() {
        let text = "a\nb\nc\nd\n";
        assert_eq!(slice_lines(text, None, None), text);
        assert_eq!(slice_lines(text, Some(2), Some(2)), "b\nc\n");
        assert_eq!(slice_lines(text, Some(4), None), "d\n");
    }

    #[test]
    fn names_tools_called_from_code() {
        let label = |code: &str| code_tool_label(&json!({ "code": code }));
        assert_eq!(
            label("return await tools.glassbox.check_diagram({source: \"{}\"})").as_deref(),
            Some("glassbox/check_diagram")
        );
        assert_eq!(
            label("await tools.a.x(); await tools.b.y(); tools.a.x()").as_deref(),
            Some("a/x, b/y")
        );
        assert_eq!(label("mytools.a.x(); tools.(1)"), None);
        assert_eq!(code_tool_label(&json!({})), None);
        assert!(!is_kind_word("Read main.rs"));
        assert!(is_kind_word("execute"));
    }

    /// ACP round trip against OpenCode (`opencode acp`), which speaks the same protocol as
    /// `agy acp`. Run with `cargo test -p glassbox-agents acp_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "talks to the real OpenCode CLI"]
    async fn acp_live_round_trip() {
        use crate::{env::ShellEnvironment, providers::Envelope};

        let env = ShellEnvironment::detect().await;
        let Some(program) = env.find("opencode") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let config = SessionConfig {
            program,
            env_path: env.path.clone(),
            cwd: dir.path().canonicalize().unwrap(),
            level: crate::types::PermissionLevel::Explain,
            resume_cursor: None,
            model: None,
            effort: None,
            mcp_url: None,
            env: Vec::new(),
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Envelope>();
        let session =
            AcpSession::start(config, vec!["acp".into()], Emitter::new("t".into(), 1, tx))
                .await
                .expect("ACP session starts");
        session
            .prompt("Reply with exactly: pong".into(), &[])
            .await
            .unwrap();

        let mut text = String::new();
        let mut cursor = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let envelope = tokio::time::timeout_at(deadline, rx.recv())
                .await
                .expect("turn finishes")
                .unwrap();
            match envelope.event {
                ProviderEvent::ResumeCursor(_) => cursor = true,
                ProviderEvent::Delta {
                    kind: DeltaKind::Message,
                    text: t,
                    ..
                } => text.push_str(&t),
                ProviderEvent::TurnCompleted(outcome) => {
                    assert_eq!(outcome, TurnOutcome::Completed);
                    break;
                }
                other => println!("{other:?}"),
            }
        }
        assert!(cursor, "no session id reported");
        assert!(
            text.to_lowercase().contains("pong"),
            "unexpected reply: {text}"
        );
        session.shutdown().await;
    }

    #[test]
    fn keeps_paths_inside_root() {
        let root = Path::new("/p");
        assert_eq!(project_relative("/p/src/a.rs", root).unwrap(), "src/a.rs");
        assert!(project_relative("/etc/passwd", root).is_err());
        assert_eq!(project_relative("src/a.rs", root).unwrap(), "src/a.rs");
    }
}
