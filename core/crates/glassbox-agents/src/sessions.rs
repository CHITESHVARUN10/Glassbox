//! Sessions the user started in a terminal (or another app) for a project folder, and their
//! history, so they can be imported as Glassbox threads and continued.
//!
//! Each provider is asked the way it supports best:
//! - Codex: app-server `thread/list` (filtered by `cwd`) and `thread/read` with turns.
//! - Claude Code: its session files, `~/.claude/projects/<folder>/<session>.jsonl`.
//! - Antigravity and OpenCode: ACP `session/list`, and `session/load`, whose replayed updates
//!   are the history.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::{Value, json};

use crate::{
    AgentError, Result,
    providers::{SessionConfig, acp, claude, clip, codex, spawn_child},
    rpc::{Incoming, RpcClient},
    types::{ItemContent, ItemStatus, Provider, ToolKind, TranscriptItem, now_millis},
};

/// A session found outside Glassbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalSession {
    pub provider: Provider,
    /// The provider's session / thread id (becomes the thread's resume cursor).
    pub session_id: String,
    pub title: String,
    /// Unix seconds.
    pub updated_at: i64,
}

/// At most this many transcript items are imported (the most recent ones).
const MAX_ITEMS: usize = 600;
const MAX_TEXT: usize = 40_000;
const TIMEOUT: Duration = Duration::from_secs(40);

pub(crate) async fn list(
    provider: Provider,
    config: &SessionConfig,
) -> Result<Vec<ExternalSession>> {
    let root = config.cwd.clone();
    let mut sessions = tokio::time::timeout(TIMEOUT, async {
        match provider {
            Provider::Codex => list_codex(config).await,
            Provider::ClaudeCode => tokio::task::spawn_blocking(move || list_claude(&root))
                .await
                .map_err(|e| AgentError::Protocol(e.to_string()))?,
            Provider::Antigravity | Provider::OpenCode => list_acp(provider, config).await,
        }
    })
    .await
    .map_err(|_| {
        AgentError::Protocol(format!(
            "{} took too long to list sessions",
            provider.display_name()
        ))
    })??;
    sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
    Ok(sessions)
}

pub(crate) async fn history(
    provider: Provider,
    config: &SessionConfig,
    session_id: &str,
) -> Result<Vec<TranscriptItem>> {
    let root = config.cwd.clone();
    let id = session_id.to_owned();
    let mut items = tokio::time::timeout(TIMEOUT * 2, async {
        match provider {
            Provider::Codex => history_codex(config, session_id).await,
            Provider::ClaudeCode => tokio::task::spawn_blocking(move || history_claude(&root, &id))
                .await
                .map_err(|e| AgentError::Protocol(e.to_string()))?,
            Provider::Antigravity | Provider::OpenCode => history_acp(config, session_id).await,
        }
    })
    .await
    .map_err(|_| AgentError::Protocol("Reading the session took too long".into()))??;
    if items.len() > MAX_ITEMS {
        items.drain(..items.len() - MAX_ITEMS);
    }
    Ok(items)
}

// ---- Codex ------------------------------------------------------------------------------

async fn codex_client(
    config: &SessionConfig,
) -> Result<(std::sync::Arc<RpcClient>, tokio::process::Child)> {
    let spawned = spawn_child(config, &["app-server".to_owned()])?;
    let (rpc, mut incoming) = RpcClient::start(spawned.stdin, spawned.stdout, false);
    // Nothing to answer here; drain so the reader never blocks.
    tokio::spawn(async move { while incoming.recv().await.is_some() {} });
    codex::handshake(&rpc, &spawned.stderr).await?;
    Ok((rpc, spawned.child))
}

async fn list_codex(config: &SessionConfig) -> Result<Vec<ExternalSession>> {
    let (rpc, mut child) = codex_client(config).await?;
    let cwd = config.cwd.to_string_lossy().into_owned();
    let mut sessions = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..3 {
        let response = rpc
            .request(
                "thread/list",
                json!({ "limit": 50, "cwd": cwd, "cursor": cursor }),
            )
            .await;
        let response = match response {
            Ok(r) => r,
            Err(error) => {
                let _ = child.kill().await;
                return Err(error);
            }
        };
        for thread in response["data"].as_array().into_iter().flatten() {
            if thread["ephemeral"].as_bool() == Some(true)
                || thread["cwd"]
                    .as_str()
                    .is_some_and(|c| !same_dir(c, &config.cwd))
            {
                continue;
            }
            let Some(id) = thread["id"].as_str() else {
                continue;
            };
            let title = thread["name"]
                .as_str()
                .or(thread["preview"].as_str())
                .map(one_line)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| "Codex session".into());
            sessions.push(ExternalSession {
                provider: Provider::Codex,
                session_id: id.to_owned(),
                title,
                updated_at: thread["updatedAt"].as_i64().unwrap_or_default(),
            });
        }
        cursor = response["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    let _ = child.kill().await;
    Ok(sessions)
}

async fn history_codex(config: &SessionConfig, session_id: &str) -> Result<Vec<TranscriptItem>> {
    let (rpc, mut child) = codex_client(config).await?;
    let response = rpc
        .request(
            "thread/read",
            json!({ "threadId": session_id, "includeTurns": true }),
        )
        .await;
    let _ = child.kill().await;
    Ok(codex_items(&response?["thread"]))
}

fn codex_items(thread: &Value) -> Vec<TranscriptItem> {
    let mut items = Vec::new();
    for turn in thread["turns"].as_array().into_iter().flatten() {
        for item in turn["items"].as_array().into_iter().flatten() {
            let created_at = item["startedAtMs"].as_i64().unwrap_or_else(now_millis);
            if item["type"] == "userMessage" {
                let text: Vec<&str> = item["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c["text"].as_str())
                    .collect();
                let text = text.join("\n");
                if !text.trim().is_empty() {
                    items.push(user(
                        item["id"].as_str().unwrap_or_default(),
                        &text,
                        created_at,
                    ));
                }
            } else if let Some(mut converted) = codex::convert_item(item, true) {
                converted.created_at = created_at;
                items.push(converted);
            }
        }
    }
    items
}

// ---- Claude Code ------------------------------------------------------------------------

/// Claude Code's folder for a project: the path with every non-alphanumeric character as `-`.
fn claude_dir(root: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let encoded: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Some(Path::new(&home).join(".claude/projects").join(encoded))
}

fn list_claude(root: &Path) -> Result<Vec<ExternalSession>> {
    let Some(dir) = claude_dir(root) else {
        return Ok(Vec::new());
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut sessions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Some(session_id) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
            continue;
        };
        let updated_at = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or_default();
        if let Some(title) = claude_title(&path) {
            sessions.push(ExternalSession {
                provider: Provider::ClaudeCode,
                session_id,
                title,
                updated_at,
            });
        }
    }
    Ok(sessions)
}

/// The session's title (its AI title or summary, else the first prompt), or `None` when it
/// has no conversation.
fn claude_title(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut first_prompt = None;
    let mut title = None;
    for line in BufReader::new(file)
        .lines()
        .map_while(std::result::Result::ok)
    {
        // Cheap checks before parsing: files can be tens of MB.
        let is_title = line.contains("\"ai-title\"") || line.contains("\"type\":\"summary\"");
        let is_user = first_prompt.is_none() && line.contains("\"type\":\"user\"");
        if !is_title && !is_user {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match value["type"].as_str() {
            Some("ai-title") => title = value["aiTitle"].as_str().map(one_line),
            Some("summary") => title = value["summary"].as_str().map(one_line),
            Some("user") if first_prompt.is_none() => first_prompt = claude_user_text(&value),
            _ => {}
        }
    }
    let first_prompt = first_prompt?;
    Some(
        title
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| one_line(&first_prompt)),
    )
}

/// What the user typed in a `user` line; `None` for tool results, commands and meta lines.
fn claude_user_text(line: &Value) -> Option<String> {
    if line["isMeta"].as_bool() == Some(true) || line["isSidechain"].as_bool() == Some(true) {
        return None;
    }
    let text = match &line["message"]["content"] {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let trimmed = text.trim();
    let internal = [
        "<command-",
        "<local-command",
        "<system-reminder",
        "Caveat:",
        "<bash-",
    ];
    (!trimmed.is_empty() && !internal.iter().any(|p| trimmed.starts_with(p)))
        .then(|| trimmed.to_owned())
}

fn history_claude(root: &Path, session_id: &str) -> Result<Vec<TranscriptItem>> {
    if session_id.contains(['/', '\\']) || session_id.contains("..") {
        return Err(AgentError::Unsupported("Invalid session id".into()));
    }
    let path = claude_dir(root)
        .map(|d| d.join(format!("{session_id}.jsonl")))
        .ok_or_else(|| AgentError::Unsupported("No home folder".into()))?;
    read_claude_history(&path, root)
}

fn read_claude_history(path: &Path, root: &Path) -> Result<Vec<TranscriptItem>> {
    let file = std::fs::File::open(path)
        .map_err(|e| AgentError::Unsupported(format!("Couldn't open the session: {e}")))?;
    let cwd = root.to_string_lossy().into_owned();
    let mut items: Vec<TranscriptItem> = Vec::new();
    // Tool call id → index in `items`, to attach results.
    let mut tools: HashMap<String, usize> = HashMap::new();
    for line in BufReader::new(file)
        .lines()
        .map_while(std::result::Result::ok)
    {
        if !line.contains("\"type\":\"user\"") && !line.contains("\"type\":\"assistant\"") {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if value["isSidechain"].as_bool() == Some(true) {
            continue;
        }
        let created_at = value["timestamp"]
            .as_str()
            .and_then(parse_rfc3339_millis)
            .unwrap_or_else(now_millis);
        let uuid = value["uuid"].as_str().unwrap_or_default().to_owned();
        match value["type"].as_str() {
            Some("user") => {
                if let Some(text) = claude_user_text(&value) {
                    items.push(user(&uuid, &text, created_at));
                    continue;
                }
                for block in value["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    let Some(&index) = block["tool_use_id"].as_str().and_then(|id| tools.get(id))
                    else {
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
                    let item = &mut items[index];
                    if block["is_error"].as_bool() == Some(true) {
                        item.status = ItemStatus::Failed;
                    }
                    if let ItemContent::ToolCall { output: slot, .. } = &mut item.content
                        && !output.is_empty()
                    {
                        *slot = Some(clip(&output, 4000));
                    }
                }
            }
            Some("assistant") => {
                let message_id = value["message"]["id"].as_str().unwrap_or(&uuid).to_owned();
                for (index, block) in value["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    match block["type"].as_str() {
                        Some("text") => {
                            let text = block["text"].as_str().unwrap_or_default();
                            if text.trim().is_empty() {
                                continue;
                            }
                            items.push(TranscriptItem {
                                id: format!("{message_id}:{uuid}:{index}"),
                                content: ItemContent::AgentMessage {
                                    text: clip(text, MAX_TEXT),
                                },
                                status: ItemStatus::Completed,
                                created_at,
                            });
                        }
                        Some("tool_use") => {
                            let Some(tool_id) = block["id"].as_str() else {
                                continue;
                            };
                            let name = block["name"].as_str().unwrap_or("tool");
                            let (tool, title, detail) =
                                claude::describe_tool(name, &block["input"], &cwd);
                            tools.insert(tool_id.to_owned(), items.len());
                            items.push(TranscriptItem {
                                id: tool_id.to_owned(),
                                content: ItemContent::ToolCall {
                                    tool,
                                    title,
                                    detail,
                                    output: None,
                                },
                                status: ItemStatus::Completed,
                                created_at,
                            });
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(items)
}

// ---- ACP (Antigravity, OpenCode) ----------------------------------------------------------

async fn acp_client(
    config: &SessionConfig,
) -> Result<(
    std::sync::Arc<RpcClient>,
    tokio::sync::mpsc::UnboundedReceiver<Incoming>,
    tokio::process::Child,
    Value,
)> {
    let spawned = spawn_child(config, &["acp".to_owned()])?;
    let (rpc, incoming) = RpcClient::start(spawned.stdin, spawned.stdout, true);
    let init = rpc
        .request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "glassbox", "title": "Glassbox", "version": env!("CARGO_PKG_VERSION") },
            }),
        )
        .await
        .map_err(|e| AgentError::Spawn(spawned.stderr.summary().unwrap_or_else(|| e.to_string())))?;
    Ok((rpc, incoming, spawned.child, init))
}

async fn list_acp(provider: Provider, config: &SessionConfig) -> Result<Vec<ExternalSession>> {
    let (rpc, mut incoming, mut child, init) = acp_client(config).await?;
    let capabilities = &init["agentCapabilities"]["sessionCapabilities"];
    if capabilities["list"].is_null() {
        let _ = child.kill().await;
        return Ok(Vec::new());
    }
    let answerer = tokio::spawn({
        let rpc = std::sync::Arc::clone(&rpc);
        async move {
            while let Some(message) = incoming.recv().await {
                if let Incoming::Request { id, .. } = message {
                    let _ = rpc.respond_error(id, -32601, "not supported").await;
                }
            }
        }
    });
    let cwd = config.cwd.to_string_lossy().into_owned();
    let mut sessions = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..4 {
        let mut params = json!({ "cwd": cwd });
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let Ok(response) = rpc.request("session/list", params).await else {
            break;
        };
        for session in response["sessions"].as_array().into_iter().flatten() {
            // Antigravity lists every folder's sessions.
            if !session["cwd"]
                .as_str()
                .is_some_and(|c| same_dir(c, &config.cwd))
            {
                continue;
            }
            let Some(id) = session["sessionId"].as_str() else {
                continue;
            };
            let title = session["title"]
                .as_str()
                .map(one_line)
                .filter(|t| !t.is_empty() && !t.starts_with("New session - "))
                .unwrap_or_else(|| format!("{} session", provider.display_name()));
            sessions.push(ExternalSession {
                provider,
                session_id: id.to_owned(),
                title,
                updated_at: session["updatedAt"]
                    .as_str()
                    .and_then(parse_rfc3339_millis)
                    .map(|ms| ms / 1000)
                    .unwrap_or_default(),
            });
        }
        cursor = response["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    answerer.abort();
    let _ = child.kill().await;
    Ok(sessions)
}

async fn history_acp(config: &SessionConfig, session_id: &str) -> Result<Vec<TranscriptItem>> {
    let (rpc, mut incoming, mut child, init) = acp_client(config).await?;
    if init["agentCapabilities"]["loadSession"].as_bool() != Some(true) {
        let _ = child.kill().await;
        return Ok(Vec::new());
    }
    let collector = tokio::spawn({
        let rpc = std::sync::Arc::clone(&rpc);
        async move {
            let mut updates = Vec::new();
            while let Some(message) = incoming.recv().await {
                match message {
                    Incoming::Notification { method, mut params } if method == "session/update" => {
                        updates.push(params["update"].take());
                    }
                    Incoming::Request { id, .. } => {
                        let _ = rpc.respond_error(id, -32601, "not supported").await;
                    }
                    Incoming::Notification { .. } => {}
                }
            }
            updates
        }
    });
    let cwd = config.cwd.to_string_lossy().into_owned();
    let result = rpc
        .request(
            "session/load",
            json!({ "sessionId": session_id, "cwd": cwd, "mcpServers": [] }),
        )
        .await;
    // Give trailing notifications a moment to arrive, then end the process (which ends the
    // collector).
    tokio::time::sleep(Duration::from_millis(300)).await;
    let _ = child.kill().await;
    drop(rpc);
    result?;
    let updates = tokio::time::timeout(Duration::from_secs(5), collector)
        .await
        .map_err(|_| AgentError::Protocol("The agent didn't finish replaying".into()))?
        .map_err(|e| AgentError::Protocol(e.to_string()))?;
    Ok(acp_items(&updates, &config.cwd))
}

/// Replayed ACP updates → transcript items: consecutive chunks of the same kind (and message)
/// join into one message.
fn acp_items(updates: &[Value], root: &Path) -> Vec<TranscriptItem> {
    let mut items: Vec<TranscriptItem> = Vec::new();
    let mut tools: HashMap<String, usize> = HashMap::new();
    // (kind, message id) of the last text item, to know when a new one starts.
    let mut last_text: Option<(String, Option<String>)> = None;
    let base = now_millis() - updates.len() as i64;
    for (n, update) in updates.iter().enumerate() {
        let created_at = base + n as i64;
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        match kind {
            "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" => {
                let Some(text) = update["content"]["text"].as_str() else {
                    continue;
                };
                let message_id = update["messageId"].as_str().map(str::to_owned);
                let key = (kind.to_owned(), message_id.clone());
                let continues = last_text.as_ref() == Some(&key)
                    && (message_id.is_some()
                        || matches!(items.last(), Some(i) if matches!(
                            (&i.content, kind),
                            (ItemContent::UserMessage { .. }, "user_message_chunk")
                                | (ItemContent::AgentMessage { .. }, "agent_message_chunk")
                                | (ItemContent::Reasoning { .. }, "agent_thought_chunk")
                        )));
                if continues && let Some(item) = items.last_mut() {
                    match &mut item.content {
                        ItemContent::UserMessage { text: t, .. }
                        | ItemContent::AgentMessage { text: t }
                        | ItemContent::Reasoning { text: t } => t.push_str(text),
                        _ => {}
                    }
                    continue;
                }
                last_text = Some(key);
                let id = format!("import-{n}");
                let content = match kind {
                    "user_message_chunk" => ItemContent::UserMessage {
                        text: text.to_owned(),
                        selection: None,
                        clip: None,
                    },
                    "agent_message_chunk" => ItemContent::AgentMessage {
                        text: text.to_owned(),
                    },
                    _ => ItemContent::Reasoning {
                        text: text.to_owned(),
                    },
                };
                items.push(TranscriptItem {
                    id,
                    content,
                    status: ItemStatus::Completed,
                    created_at,
                });
            }
            "tool_call" | "tool_call_update" => {
                last_text = None;
                let Some(id) = update["toolCallId"].as_str() else {
                    continue;
                };
                let index = *tools.entry(id.to_owned()).or_insert_with(|| {
                    items.push(TranscriptItem {
                        id: id.to_owned(),
                        content: ItemContent::ToolCall {
                            tool: ToolKind::Other,
                            title: "Tool call".into(),
                            detail: None,
                            output: None,
                        },
                        status: ItemStatus::Completed,
                        created_at,
                    });
                    items.len() - 1
                });
                let item = &mut items[index];
                if update["status"] == "failed" {
                    item.status = ItemStatus::Failed;
                }
                if let ItemContent::ToolCall {
                    tool,
                    title,
                    detail,
                    output,
                } = &mut item.content
                {
                    if let Some(kind) = update["kind"].as_str() {
                        *tool = acp::tool_kind(kind);
                    }
                    if let Some(t) = update["title"].as_str().filter(|t| !t.is_empty()) {
                        *title = t.to_owned();
                    }
                    if let Some(label) = acp::code_tool_label(&update["rawInput"]) {
                        *title = label;
                    }
                    if let Some(path) = update["locations"][0]["path"].as_str() {
                        *detail = Some(acp::relative(path, root));
                    }
                    if let Some(text) = acp::tool_output(&update["content"], root) {
                        *output = Some(text);
                    }
                }
            }
            _ => {}
        }
    }
    // Text items: clip and drop blank ones.
    items.retain_mut(|item| match &mut item.content {
        ItemContent::UserMessage { text, .. } => {
            *text = clip(strip_preamble(text), MAX_TEXT);
            !text.trim().is_empty()
        }
        ItemContent::AgentMessage { text } | ItemContent::Reasoning { text } => {
            if text.chars().count() > MAX_TEXT {
                *text = clip(text, MAX_TEXT);
            }
            !text.trim().is_empty()
        }
        _ => true,
    });
    items
}

// ---- Helpers ----------------------------------------------------------------------------

fn user(id: &str, text: &str, created_at: i64) -> TranscriptItem {
    TranscriptItem {
        id: if id.is_empty() {
            format!("import-user-{created_at}")
        } else {
            format!("user-{id}")
        },
        content: ItemContent::UserMessage {
            text: clip(strip_preamble(text), MAX_TEXT),
            selection: None,
            clip: None,
        },
        status: ItemStatus::Completed,
        created_at,
    }
}

/// A user message without the instructions Glassbox prepends to a new ACP session's first
/// prompt.
fn strip_preamble(text: &str) -> &str {
    const END: &str = "</glassbox-instructions>";
    let text = match (
        text.trim_start().starts_with("<glassbox-instructions>"),
        text.find(END),
    ) {
        (true, Some(end)) => text[end + END.len()..].trim_start(),
        _ => text,
    };
    // A reading clip's context follows what the user typed.
    match text.find(&format!("\n\n{}", crate::prompt::CLIP_TAG)) {
        Some(start) => text[..start].trim_end(),
        None => text,
    }
}

/// First line, at most 80 characters.
fn one_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    if line.chars().count() <= 80 {
        line.to_owned()
    } else {
        let mut short: String = line.chars().take(79).collect();
        short.push('…');
        short
    }
}

fn same_dir(path: &str, root: &Path) -> bool {
    let path = Path::new(path);
    path == root
        || path
            .canonicalize()
            .ok()
            .zip(root.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
}

/// `2026-12-10T15:07:09Z` / `2026-12-10T08:06:30.342Z` / `+05:30` offsets → Unix ms.
fn parse_rfc3339_millis(text: &str) -> Option<i64> {
    let (date, time) = text.trim().split_once(['T', ' '])?;
    let mut d = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (d.next()??, d.next()??, d.next()??);
    let (clock, offset_secs) = if let Some(clock) = time.strip_suffix('Z') {
        (clock, 0)
    } else if let Some(at) = time.rfind(['+', '-']) {
        let (clock, offset) = time.split_at(at);
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let mut parts = offset[1..].split(':').map(|p| p.parse::<i64>().ok());
        let hours = parts.next().flatten()?;
        let minutes = parts.next().flatten().unwrap_or(0);
        (clock, sign * (hours * 3600 + minutes * 60))
    } else {
        (time, 0)
    };
    let (hms, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut t = hms.splitn(3, ':').map(|p| p.parse::<i64>().ok());
    let (hour, minute, second) = (t.next()??, t.next()??, t.next().flatten().unwrap_or(0));
    let millis = format!("{fraction:0<3}")[..3].parse::<i64>().unwrap_or(0);
    // Days from civil (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - offset_secs;
    Some(secs * 1000 + millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_timestamps() {
        assert_eq!(parse_rfc3339_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_millis("2026-12-10T08:06:30.342Z"),
            Some(1_796_889_990_342)
        );
        assert_eq!(
            parse_rfc3339_millis("2026-12-10T13:36:30.342+05:30"),
            Some(1_796_889_990_342)
        );
    }

    #[test]
    fn encodes_claude_folder() {
        let dir = claude_dir(Path::new("/Users/me/D-drive/My App.v2")).unwrap();
        assert!(dir.ends_with(".claude/projects/-Users-me-D-drive-My-App-v2"));
    }

    #[test]
    fn reads_claude_session_file() {
        let home = tempfile::tempdir().unwrap();
        let root = Path::new("/work/demo");
        let lines = [
            json!({"type": "queue-operation", "content": "ignored"}),
            json!({"type": "user", "uuid": "u1", "timestamp": "2026-12-10T08:00:00Z",
                   "message": {"role": "user", "content": "How does auth work?"}}),
            json!({"type": "assistant", "uuid": "a1", "timestamp": "2026-12-10T08:00:01Z",
                   "message": {"id": "m1", "content": [
                       {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "/work/demo/src/auth.rs"}}]}}),
            json!({"type": "user", "uuid": "u2", "message": {"content": [
                       {"type": "tool_result", "tool_use_id": "t1", "content": "fn login() {}"}]}}),
            json!({"type": "assistant", "uuid": "a2", "message": {"id": "m2", "content": [
                       {"type": "text", "text": "Auth starts in `src/auth.rs:1`."}]}}),
            json!({"type": "user", "uuid": "u3", "isSidechain": true, "message": {"content": "sub"}}),
            json!({"type": "ai-title", "aiTitle": "Auth walkthrough"}),
        ];
        let dir = home.path().join("p");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("abc.jsonl");
        std::fs::write(
            &file,
            lines
                .iter()
                .map(|l| l.to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();

        assert_eq!(claude_title(&file).as_deref(), Some("Auth walkthrough"));

        let items = read_claude_history(&file, root).unwrap();
        assert_eq!(items.len(), 3, "{items:#?}");
        assert!(
            matches!(&items[0].content, ItemContent::UserMessage { text, .. } if text == "How does auth work?")
        );
        assert!(
            matches!(&items[1].content, ItemContent::ToolCall { title, output: Some(out), .. }
            if title == "Read src/auth.rs" && out == "fn login() {}")
        );
        assert!(
            matches!(&items[2].content, ItemContent::AgentMessage { text } if text.contains("src/auth.rs:1"))
        );
        assert!(history_claude(root, "../x").is_err());
    }

    #[test]
    fn joins_replayed_acp_chunks() {
        let updates = vec![
            json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "Explain "}}),
            json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "main"}}),
            json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Read main.rs", "kind": "read",
                   "locations": [{"path": "/p/main.rs"}]}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed"}),
            json!({"sessionUpdate": "agent_message_chunk", "messageId": "m1", "content": {"type": "text", "text": "It "}}),
            json!({"sessionUpdate": "agent_message_chunk", "messageId": "m1", "content": {"type": "text", "text": "starts."}}),
            json!({"sessionUpdate": "agent_message_chunk", "messageId": "m2", "content": {"type": "text", "text": "Next."}}),
        ];
        let items = acp_items(&updates, Path::new("/p"));
        assert_eq!(items.len(), 4);
        assert!(
            matches!(&items[0].content, ItemContent::UserMessage { text, .. } if text == "Explain main")
        );
        assert!(
            matches!(&items[1].content, ItemContent::ToolCall { tool: ToolKind::Read, detail: Some(d), .. } if d == "main.rs")
        );
        assert!(
            matches!(&items[2].content, ItemContent::AgentMessage { text } if text == "It starts.")
        );
        assert!(matches!(&items[3].content, ItemContent::AgentMessage { text } if text == "Next."));
    }

    #[test]
    fn strips_glassbox_preamble() {
        assert_eq!(
            strip_preamble("<glassbox-instructions>\nBe nice\n</glassbox-instructions>\n\nHow?"),
            "How?"
        );
        assert_eq!(strip_preamble("Plain"), "Plain");
        // A reading clip's context is Glassbox's, not what the user typed.
        assert_eq!(
            strip_preamble("Explain this\n\n<reading-clip title=\"Raft\">\nText\n</reading-clip>"),
            "Explain this"
        );
    }

    #[test]
    fn reads_codex_turns() {
        let thread = json!({"turns": [{"items": [
            {"type": "userMessage", "id": "u1", "content": [{"type": "text", "text": "Hi"}], "startedAtMs": 5},
            {"type": "agentMessage", "id": "a1", "text": "Hello", "startedAtMs": 6},
            {"type": "commandExecution", "id": "c1", "command": "ls", "status": "completed", "aggregatedOutput": "a"}
        ]}]});
        let items = codex_items(&thread);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].created_at, 5);
        assert!(matches!(&items[1].content, ItemContent::AgentMessage { text } if text == "Hello"));
    }
}

/// Lists this machine's real sessions for a folder and reads one of each. Run with
/// `GLASSBOX_SESSIONS_DIR=/path cargo test -p glassbox-agents sessions_live -- --ignored --nocapture`.
#[cfg(test)]
#[tokio::test]
#[ignore = "reads the real agent CLIs' sessions"]
async fn sessions_live() {
    let Some(dir) = std::env::var_os("GLASSBOX_SESSIONS_DIR") else {
        return;
    };
    let env = crate::env::ShellEnvironment::detect().await;
    for provider in Provider::ALL {
        let Some(program) = env.find(provider.binary()) else {
            continue;
        };
        let config = SessionConfig {
            program,
            env_path: env.path.clone(),
            cwd: PathBuf::from(&dir),
            level: crate::types::PermissionLevel::Explain,
            resume_cursor: None,
            model: None,
            effort: None,
            mcp_url: None,
            env: Vec::new(),
        };
        let started = std::time::Instant::now();
        let found = list(provider, &config).await;
        println!(
            "{provider:?}: {:?} in {:?}",
            found.as_ref().map(Vec::len),
            started.elapsed()
        );
        let Ok(found) = found else { continue };
        for s in found.iter().take(3) {
            println!("  {} · {} · {}", s.session_id, s.title, s.updated_at);
        }
        if let Some(last) = found
            .iter()
            .rev()
            .find(|s| s.session_id != "6d48de32-db2a-4adf-9929-5c8a0426c40f")
        {
            let items = history(provider, &config, &last.session_id).await;
            match items {
                Ok(items) => {
                    println!("  history of {}: {} items", last.session_id, items.len());
                    for item in items.iter().take(4) {
                        println!(
                            "    {:?}",
                            format!("{:?}", item.content)
                                .chars()
                                .take(140)
                                .collect::<String>()
                        );
                    }
                }
                Err(e) => println!("  history error: {e}"),
            }
        }
    }
}
