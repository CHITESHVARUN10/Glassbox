//! Claude Code via the user's `claude` CLI in headless stream-json mode.
//!
//! `claude -p --input-format stream-json --output-format stream-json --permission-prompt-tool stdio`
//! keeps one process per conversation. User turns are written to stdin as `{"type":"user",…}`
//! lines; the CLI streams `system`, `stream_event`, `assistant`, `user` (tool results),
//! `rate_limit_event` and `result` messages, and asks the host for permission with
//! `control_request`/`can_use_tool`, answered with `control_response`. Sessions resume with
//! `--resume <session id>`.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout},
};

use super::{
    DeltaKind, Emitter, MCP_SERVER_NAME, ProviderEvent, SessionConfig, StderrTail, clip,
    spawn_child,
};
use crate::{
    AgentError, Result,
    prompt::GLASSBOX_INSTRUCTIONS,
    types::{
        ItemContent, ItemStatus, ModelInfo, PermissionDecision, PermissionLevel, RateLimitWindow,
        ToolKind, TranscriptItem, TurnOutcome, now_millis,
    },
};

type SharedStdin = Arc<tokio::sync::Mutex<ChildStdin>>;

/// Models from the CLI's `initialize` control response (no prompt is sent, so this uses no
/// quota).
pub(crate) async fn list_models(config: &SessionConfig) -> Result<Vec<ModelInfo>> {
    let args = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
    ]
    .map(str::to_owned);
    let mut spawned = spawn_child(config, &args)?;
    let request_id = uuid::Uuid::new_v4().to_string();
    let request = json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "initialize" },
    });
    spawned
        .stdin
        .write_all(format!("{request}\n").as_bytes())
        .await?;
    spawned.stdin.flush().await?;
    let mut lines = BufReader::new(spawned.stdout).lines();
    let mut models = None;
    while let Some(line) = lines.next_line().await? {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message["type"] == "control_response"
            && message["response"]["request_id"] == request_id.as_str()
        {
            models = Some(parse_models(&message["response"]["response"]["models"]));
            break;
        }
    }
    let _ = spawned.child.kill().await;
    models.ok_or_else(|| {
        AgentError::Protocol(
            spawned
                .stderr
                .summary()
                .unwrap_or_else(|| "Claude Code didn't list its models".into()),
        )
    })
}

fn parse_models(models: &Value) -> Vec<ModelInfo> {
    let list = models.as_array().map(Vec::as_slice).unwrap_or_default();
    // The `default` entry is an alias; mark the model it resolves to instead.
    let default_resolved = list
        .iter()
        .find(|m| m["value"] == "default")
        .and_then(|m| m["resolvedModel"].as_str());
    list.iter()
        .filter(|m| m["value"] != "default")
        .filter_map(|m| {
            let id = m["value"].as_str()?.to_owned();
            let resolved = m["resolvedModel"].as_str().map(str::to_owned);
            Some(ModelInfo {
                display_name: m["displayName"].as_str().unwrap_or(&id).to_owned(),
                description: m["description"].as_str().map(str::to_owned),
                efforts: m["supportedEffortLevels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e.as_str().map(str::to_owned))
                    .collect(),
                default_effort: None,
                is_default: default_resolved.is_some() && resolved.as_deref() == default_resolved,
                is_secondary: m["overflow"].as_bool().unwrap_or(false),
                resolved_id: resolved,
                id,
            })
        })
        .collect()
}

#[derive(Default)]
struct State {
    interrupted: bool,
    /// Tool names the user allowed for the rest of the session.
    allowed_tools: HashSet<String>,
    /// Tool calls the user (or policy) declined.
    declined: HashSet<String>,
}

pub struct ClaudeSession {
    stdin: SharedStdin,
    child: tokio::sync::Mutex<Child>,
    state: Arc<Mutex<State>>,
}

fn permission_mode(level: PermissionLevel) -> &'static str {
    match level {
        // In manual mode every non-read-only action asks the host, where the hub's policy
        // refuses (Explain) or asks the user (Ask).
        PermissionLevel::Explain | PermissionLevel::Ask => "manual",
        PermissionLevel::AutoEdit => "acceptEdits",
        PermissionLevel::FullAccess => "bypassPermissions",
    }
}

impl ClaudeSession {
    pub(crate) async fn start(config: SessionConfig, emitter: Emitter) -> Result<Self> {
        let mut args: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-prompt-tool",
            "stdio",
            "--permission-mode",
            permission_mode(config.level),
            "--append-system-prompt",
            GLASSBOX_INSTRUCTIONS,
        ]
        .map(str::to_owned)
        .to_vec();
        match &config.resume_cursor {
            Some(session_id) => args.extend(["--resume".into(), session_id.clone()]),
            None => {
                let session_id = uuid::Uuid::new_v4().to_string();
                args.extend(["--session-id".into(), session_id]);
            }
        }
        if let Some(model) = &config.model {
            args.extend(["--model".into(), model.clone()]);
        }
        if let Some(effort) = &config.effort {
            args.extend(["--effort".into(), effort.clone()]);
        }
        if let Some(url) = &config.mcp_url {
            let servers =
                json!({ "mcpServers": { MCP_SERVER_NAME: { "type": "http", "url": url } } });
            args.extend([
                "--mcp-config".into(),
                servers.to_string(),
                // Glassbox's tools only read editor state or draw in the app: never prompt.
                "--allowedTools".into(),
                format!("mcp__{MCP_SERVER_NAME}"),
            ]);
        }

        let spawned = spawn_child(&config, &args)?;
        let stdin: SharedStdin = Arc::new(tokio::sync::Mutex::new(spawned.stdin));
        let state = Arc::new(Mutex::new(State::default()));
        let cwd = config.cwd.to_string_lossy().into_owned();

        tokio::spawn(read_loop(
            spawned.stdout,
            Arc::clone(&stdin),
            Arc::clone(&state),
            emitter,
            cwd,
            spawned.stderr,
        ));

        Ok(Self {
            stdin,
            child: tokio::sync::Mutex::new(spawned.child),
            state,
        })
    }

    pub(crate) async fn prompt(&self, text: String, images: &[PathBuf]) -> Result<()> {
        self.state.lock().unwrap().interrupted = false;
        let images = super::InlineImage::read_all(images);
        let content = if images.is_empty() {
            json!(text)
        } else {
            let mut blocks = vec![json!({ "type": "text", "text": text })];
            blocks.extend(images.into_iter().map(|image| {
                json!({
                    "type": "image",
                    "source": { "type": "base64", "media_type": image.mime_type, "data": image.base64 },
                })
            }));
            json!(blocks)
        };
        write_line(
            &self.stdin,
            &json!({ "type": "user", "message": { "role": "user", "content": content } }),
        )
        .await
    }

    pub(crate) async fn interrupt(&self) -> Result<()> {
        self.state.lock().unwrap().interrupted = true;
        write_line(
            &self.stdin,
            &json!({
                "type": "control_request",
                "request_id": uuid::Uuid::new_v4().to_string(),
                "request": { "subtype": "interrupt" },
            }),
        )
        .await
    }

    pub(crate) async fn shutdown(&self) {
        let _ = self.child.lock().await.kill().await;
    }
}

async fn write_line(stdin: &SharedStdin, value: &Value) -> Result<()> {
    let mut line = serde_json::to_vec(value).map_err(|e| AgentError::Protocol(e.to_string()))?;
    line.push(b'\n');
    let mut stdin = stdin.lock().await;
    stdin
        .write_all(&line)
        .await
        .map_err(|_| AgentError::Exited)?;
    stdin.flush().await.map_err(|_| AgentError::Exited)
}

/// Per-process parsing state for the stdout stream.
struct Reader {
    emitter: Emitter,
    stdin: SharedStdin,
    state: Arc<Mutex<State>>,
    cwd: String,
    /// Message id of the assistant message currently streaming.
    streaming_message: Option<String>,
    /// How many content blocks of each assistant message we've seen as full `assistant` events.
    blocks_seen: HashMap<String, usize>,
    /// Content block index → kind, for the message currently streaming.
    stream_blocks: HashMap<u64, DeltaKind>,
    tools: HashMap<String, (ToolKind, String, Option<String>)>,
    last_context_tokens: Option<u64>,
}

async fn read_loop(
    stdout: ChildStdout,
    stdin: SharedStdin,
    state: Arc<Mutex<State>>,
    emitter: Emitter,
    cwd: String,
    stderr: StderrTail,
) {
    let mut reader = Reader {
        emitter: emitter.clone(),
        stdin,
        state,
        cwd,
        streaming_message: None,
        blocks_seen: HashMap::new(),
        stream_blocks: HashMap::new(),
        tools: HashMap::new(),
        last_context_tokens: None,
    };
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        reader.handle(message).await;
    }
    emitter.emit(ProviderEvent::Exited(stderr.summary()));
}

impl Reader {
    async fn handle(&mut self, message: Value) {
        // Messages from subagents carry a parent tool use id; the parent's tool call summarizes them.
        let is_subagent = !message["parent_tool_use_id"].is_null();
        match message["type"].as_str().unwrap_or_default() {
            "system" => match message["subtype"].as_str() {
                Some("init") => {
                    if let Some(session_id) = message["session_id"].as_str() {
                        self.emitter
                            .emit(ProviderEvent::ResumeCursor(session_id.to_owned()));
                    }
                    self.emitter.emit(ProviderEvent::ModelInUse {
                        model: message["model"].as_str().map(str::to_owned),
                        effort: None,
                    });
                }
                Some("compact_boundary") => {
                    self.emitter
                        .emit(ProviderEvent::Notice("Conversation compacted.".into()));
                }
                _ => {}
            },
            "stream_event" if !is_subagent => self.stream_event(&message["event"]),
            "assistant" if !is_subagent => self.assistant(&message["message"]),
            "user" if !is_subagent => self.tool_results(&message["message"]),
            "result" => self.result(&message),
            "rate_limit_event" => {
                if let Some(windows) = rate_limit_windows(&message["rate_limit_info"]) {
                    self.emitter.emit(ProviderEvent::RateLimits(windows));
                }
            }
            "control_request" => self.control_request(message).await,
            _ => {}
        }
    }

    fn stream_event(&mut self, event: &Value) {
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => {
                self.streaming_message = event["message"]["id"].as_str().map(str::to_owned);
                self.stream_blocks.clear();
                if self.streaming_message.is_some() {
                    self.emitter.emit(ProviderEvent::TurnStarted);
                }
            }
            "content_block_start" => {
                let Some(index) = event["index"].as_u64() else {
                    return;
                };
                match event["content_block"]["type"].as_str() {
                    Some("text") => {
                        self.stream_blocks.insert(index, DeltaKind::Message);
                    }
                    Some("thinking") => {
                        self.stream_blocks.insert(index, DeltaKind::Reasoning);
                    }
                    _ => {}
                }
            }
            "content_block_delta" => {
                let (Some(index), Some(message_id)) =
                    (event["index"].as_u64(), &self.streaming_message)
                else {
                    return;
                };
                let delta = &event["delta"];
                let (kind, text) = match delta["type"].as_str() {
                    Some("text_delta") => (DeltaKind::Message, delta["text"].as_str()),
                    Some("thinking_delta") => (DeltaKind::Reasoning, delta["thinking"].as_str()),
                    _ => return,
                };
                if self.stream_blocks.get(&index) != Some(&kind) {
                    return;
                }
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    self.emitter.emit(ProviderEvent::Delta {
                        item_id: format!("{message_id}:{index}"),
                        kind,
                        text: text.to_owned(),
                    });
                }
            }
            _ => {}
        }
    }

    fn assistant(&mut self, message: &Value) {
        let Some(message_id) = message["id"].as_str() else {
            return;
        };
        if let Some(tokens) = context_tokens(&message["usage"]) {
            self.last_context_tokens = Some(tokens);
        }
        let Some(blocks) = message["content"].as_array() else {
            return;
        };
        for block in blocks {
            let seen = self.blocks_seen.entry(message_id.to_owned()).or_default();
            let index = *seen;
            *seen += 1;
            let item_id = format!("{message_id}:{index}");
            match block["type"].as_str() {
                Some("text") => {
                    let text = block["text"].as_str().unwrap_or_default();
                    if !text.is_empty() {
                        self.emitter.item(item(
                            item_id,
                            ItemContent::AgentMessage { text: text.into() },
                            ItemStatus::Completed,
                        ));
                    }
                }
                Some("thinking") => {
                    let text = block["thinking"].as_str().unwrap_or_default();
                    if !text.is_empty() {
                        self.emitter.item(item(
                            item_id,
                            ItemContent::Reasoning { text: text.into() },
                            ItemStatus::Completed,
                        ));
                    }
                }
                Some("tool_use") => {
                    let Some(tool_id) = block["id"].as_str() else {
                        continue;
                    };
                    let name = block["name"].as_str().unwrap_or("tool");
                    let (tool, title, detail) = describe_tool(name, &block["input"], &self.cwd);
                    self.tools
                        .insert(tool_id.to_owned(), (tool, title.clone(), detail.clone()));
                    self.emitter.item(item(
                        tool_id.to_owned(),
                        ItemContent::ToolCall {
                            tool,
                            title,
                            detail,
                            output: None,
                        },
                        ItemStatus::InProgress,
                    ));
                }
                _ => {}
            }
        }
    }

    fn tool_results(&mut self, message: &Value) {
        let Some(blocks) = message["content"].as_array() else {
            return;
        };
        for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
            let Some(tool_id) = block["tool_use_id"].as_str() else {
                continue;
            };
            let Some((tool, title, detail)) = self.tools.get(tool_id).cloned() else {
                continue;
            };
            let output = match &block["content"] {
                Value::String(text) => text.clone(),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|p| p["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            let declined = self.state.lock().unwrap().declined.contains(tool_id);
            let status = if declined {
                ItemStatus::Declined
            } else if block["is_error"].as_bool() == Some(true) {
                ItemStatus::Failed
            } else {
                ItemStatus::Completed
            };
            self.emitter.item(item(
                tool_id.to_owned(),
                ItemContent::ToolCall {
                    tool,
                    title,
                    detail,
                    output: (!output.is_empty()).then(|| clip(&output, 4000)),
                },
                status,
            ));
        }
    }

    fn result(&mut self, message: &Value) {
        let interrupted = std::mem::take(&mut self.state.lock().unwrap().interrupted);
        if let Some(used) = self.last_context_tokens {
            let window = message["modelUsage"]
                .as_object()
                .and_then(|models| models.values().find_map(|m| m["contextWindow"].as_u64()));
            self.emitter
                .emit(ProviderEvent::ContextUsage { used, window });
        }
        let outcome = if interrupted {
            TurnOutcome::Interrupted
        } else if message["subtype"] == "success" && message["is_error"].as_bool() != Some(true) {
            TurnOutcome::Completed
        } else {
            let detail = message["result"]
                .as_str()
                .or_else(|| message["errors"][0].as_str())
                .unwrap_or("Claude Code reported an error.");
            TurnOutcome::Failed {
                message: detail.to_owned(),
            }
        };
        self.emitter.emit(ProviderEvent::TurnCompleted(outcome));
    }

    async fn control_request(&mut self, message: Value) {
        let request_id = message["request_id"].clone();
        let request = &message["request"];
        if request["subtype"] != "can_use_tool" {
            let _ = write_line(
                &self.stdin,
                &json!({
                    "type": "control_response",
                    "response": { "subtype": "error", "request_id": request_id, "error": "Unsupported request" },
                }),
            )
            .await;
            return;
        }

        let name = request["tool_name"].as_str().unwrap_or("tool").to_owned();
        let input = request["input"].clone();
        let tool_use_id = request["tool_use_id"].as_str().map(str::to_owned);
        let (tool, title, detail) = describe_tool(&name, &input, &self.cwd);
        let command = (name == "Bash")
            .then(|| input["command"].as_str().map(str::to_owned))
            .flatten();

        let pre_allowed = self.state.lock().unwrap().allowed_tools.contains(&name);
        let decision = if pre_allowed {
            PermissionDecision::AllowOnce
        } else {
            // Wait on the user without blocking the stdout reader.
            let emitter = self.emitter.clone();
            let stdin = Arc::clone(&self.stdin);
            let state = Arc::clone(&self.state);
            tokio::spawn(async move {
                let decision = emitter
                    .request_permission(tool, title, detail, command)
                    .await;
                respond_permission(
                    &stdin,
                    &state,
                    request_id,
                    &name,
                    input,
                    tool_use_id,
                    decision,
                )
                .await;
            });
            return;
        };
        respond_permission(
            &self.stdin,
            &self.state,
            request_id,
            &name,
            input,
            tool_use_id,
            decision,
        )
        .await;
    }
}

async fn respond_permission(
    stdin: &SharedStdin,
    state: &Mutex<State>,
    request_id: Value,
    tool_name: &str,
    input: Value,
    tool_use_id: Option<String>,
    decision: PermissionDecision,
) {
    let response = match decision {
        PermissionDecision::AllowOnce | PermissionDecision::AllowForSession => {
            if decision == PermissionDecision::AllowForSession {
                state
                    .lock()
                    .unwrap()
                    .allowed_tools
                    .insert(tool_name.to_owned());
            }
            json!({ "behavior": "allow", "updatedInput": input })
        }
        PermissionDecision::Deny => {
            if let Some(id) = tool_use_id {
                state.lock().unwrap().declined.insert(id);
            }
            json!({ "behavior": "deny", "message": "The user declined this action in Glassbox." })
        }
    };
    let _ = write_line(
        stdin,
        &json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": request_id, "response": response },
        }),
    )
    .await;
}

fn item(id: String, content: ItemContent, status: ItemStatus) -> TranscriptItem {
    TranscriptItem {
        id,
        content,
        status,
        created_at: now_millis(),
    }
}

/// Tokens occupying the context window after an assistant message.
fn context_tokens(usage: &Value) -> Option<u64> {
    let input = usage["input_tokens"].as_u64()?;
    Some(
        input
            + usage["cache_creation_input_tokens"].as_u64().unwrap_or(0)
            + usage["cache_read_input_tokens"].as_u64().unwrap_or(0)
            + usage["output_tokens"].as_u64().unwrap_or(0),
    )
}

fn relative(path: &str, cwd: &str) -> String {
    Path::new(path)
        .strip_prefix(cwd)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_owned())
}

/// Claude Code tool → (kind, title, detail).
pub(crate) fn describe_tool(
    name: &str,
    input: &Value,
    cwd: &str,
) -> (ToolKind, String, Option<String>) {
    let path = input["file_path"]
        .as_str()
        .or_else(|| input["notebook_path"].as_str())
        .or_else(|| input["path"].as_str())
        .map(|p| relative(p, cwd));
    let text = |key: &str| input[key].as_str().map(str::to_owned);
    match name {
        "Read" => (
            ToolKind::Read,
            format!("Read {}", path.unwrap_or_default()),
            None,
        ),
        "LS" => (
            ToolKind::Read,
            format!("List {}", path.unwrap_or_else(|| ".".into())),
            None,
        ),
        "Glob" => (
            ToolKind::Search,
            format!("Find files `{}`", text("pattern").unwrap_or_default()),
            None,
        ),
        "Grep" => (
            ToolKind::Search,
            format!("Search for `{}`", text("pattern").unwrap_or_default()),
            path,
        ),
        "Edit" | "MultiEdit" | "NotebookEdit" => (
            ToolKind::Edit,
            format!("Edit {}", path.unwrap_or_default()),
            None,
        ),
        "Write" => (
            ToolKind::Edit,
            format!("Write {}", path.unwrap_or_default()),
            text("content").map(|c| clip(&c, 1500)),
        ),
        "Bash" => (
            ToolKind::Execute,
            text("command").map_or_else(|| "Run a command".into(), |c| clip(&c, 300)),
            text("description"),
        ),
        "WebFetch" => (
            ToolKind::Fetch,
            format!("Fetch {}", text("url").unwrap_or_default()),
            None,
        ),
        "WebSearch" => (
            ToolKind::Fetch,
            format!("Web search: {}", text("query").unwrap_or_default()),
            None,
        ),
        "TodoWrite" => (ToolKind::Think, "Update plan".into(), None),
        "Task" | "Agent" => (
            ToolKind::Think,
            format!("Subagent: {}", text("description").unwrap_or_default()),
            None,
        ),
        _ if name.starts_with("mcp__") => {
            let mut parts = name.trim_start_matches("mcp__").splitn(2, "__");
            let server = parts.next().unwrap_or_default();
            let tool = parts.next().unwrap_or_default();
            let kind = if server == MCP_SERVER_NAME {
                ToolKind::Read
            } else {
                ToolKind::Other
            };
            (kind, format!("{server}: {tool}"), None)
        }
        _ => (ToolKind::Other, name.to_owned(), None),
    }
}

/// `rate_limit_info.unifiedWindows` → windows (utilization is 0–1).
fn rate_limit_windows(info: &Value) -> Option<Vec<RateLimitWindow>> {
    let windows = info["unifiedWindows"].as_object()?;
    let mut result: Vec<RateLimitWindow> = windows
        .iter()
        .filter_map(|(key, window)| {
            let utilization = window["utilization"].as_f64()?;
            let label = match key.as_str() {
                "five_hour" => "5-hour".to_owned(),
                "seven_day" => "Weekly".to_owned(),
                other => other.replace('_', " "),
            };
            Some(RateLimitWindow {
                label,
                used_percent: (utilization * 100.0).clamp(0.0, 100.0),
                resets_at: window["resetsAt"].as_i64(),
            })
        })
        .collect();
    result.sort_by_key(|w| match w.label.as_str() {
        "5-hour" => 0,
        "Weekly" => 1,
        _ => 2,
    });
    (!result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_tools() {
        let (kind, title, _) = describe_tool("Read", &json!({ "file_path": "/p/src/a.rs" }), "/p");
        assert_eq!((kind, title.as_str()), (ToolKind::Read, "Read src/a.rs"));
        let (kind, _, detail) = describe_tool(
            "Bash",
            &json!({ "command": "ls", "description": "List" }),
            "/p",
        );
        assert_eq!((kind, detail.as_deref()), (ToolKind::Execute, Some("List")));
        let (kind, title, _) = describe_tool("mcp__github__search", &json!({}), "/p");
        assert_eq!((kind, title.as_str()), (ToolKind::Other, "github: search"));
    }

    #[test]
    fn parses_rate_limits() {
        let info = json!({ "unifiedWindows": {
            "seven_day": { "utilization": 0.04, "resetsAt": 2 },
            "five_hour": { "utilization": 0.34, "resetsAt": 1 }
        }});
        let windows = rate_limit_windows(&info).unwrap();
        assert_eq!(windows[0].label, "5-hour");
        assert!((windows[0].used_percent - 34.0).abs() < 1e-9);
        assert_eq!(windows[1].label, "Weekly");
    }
}
