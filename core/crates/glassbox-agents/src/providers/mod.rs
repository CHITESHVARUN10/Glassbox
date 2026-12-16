//! Provider adapters. Each one launches its CLI, speaks its protocol, and reports everything as
//! [`ProviderEvent`]s; the hub turns those into UI events, persistence and permission decisions.

pub mod acp;
pub mod claude;
pub mod codex;
pub mod opencode;

use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
};

use tokio::{
    io::AsyncReadExt,
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{mpsc, oneshot},
};

use crate::{
    AgentError, Result,
    types::{
        ModelInfo, PermissionDecision, PermissionLevel, Provider, RateLimitWindow, ToolKind,
        TranscriptItem, TurnOutcome,
    },
};

/// Everything needed to launch (or resume) a provider session for a thread.
#[derive(Debug, Clone)]
pub(crate) struct SessionConfig {
    pub program: PathBuf,
    pub env_path: String,
    pub cwd: PathBuf,
    pub level: PermissionLevel,
    pub resume_cursor: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// URL of Glassbox's MCP server for this thread (streamable HTTP), attached to the session.
    pub mcp_url: Option<String>,
    /// Extra environment variables for the agent process.
    pub env: Vec<(String, String)>,
}

/// Name of Glassbox's own MCP server in every agent's tool list.
pub(crate) const MCP_SERVER_NAME: &str = "glassbox";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeltaKind {
    Message,
    Reasoning,
}

/// What a provider session reports to the hub.
#[derive(Debug)]
pub(crate) enum ProviderEvent {
    /// The provider's id for this conversation; persisted so it can be resumed.
    ResumeCursor(String),
    /// Informational message shown in the transcript (e.g. "couldn't resume, started fresh").
    Notice(String),
    TurnStarted,
    /// Insert or replace a transcript item.
    Item(TranscriptItem),
    /// Append streamed text to an agent message / reasoning item (created if missing).
    Delta {
        item_id: String,
        kind: DeltaKind,
        text: String,
    },
    Permission {
        tool: ToolKind,
        title: String,
        detail: Option<String>,
        /// The shell command, for command requests (matched against "always allow" rules).
        command: Option<String>,
        respond: oneshot::Sender<PermissionDecision>,
    },
    TurnCompleted(TurnOutcome),
    ContextUsage {
        used: u64,
        window: Option<u64>,
    },
    RateLimits(Vec<RateLimitWindow>),
    /// The model / effort in use, as reported by the CLI.
    ModelInUse {
        model: Option<String>,
        effort: Option<String>,
    },
    /// The process ended. `Some` carries the reason (stderr tail) when unexpected.
    Exited(Option<String>),
}

/// An event from a specific session generation of a thread.
pub(crate) struct Envelope {
    pub thread_id: String,
    /// Increments every time a thread's process is (re)started, so events from a process that
    /// was replaced can be told apart.
    pub generation: u64,
    pub event: ProviderEvent,
}

/// Sends a session's events to the hub, tagged with its thread id and generation.
#[derive(Clone)]
pub(crate) struct Emitter {
    thread_id: String,
    generation: u64,
    tx: mpsc::UnboundedSender<Envelope>,
}

impl Emitter {
    pub(crate) fn new(
        thread_id: String,
        generation: u64,
        tx: mpsc::UnboundedSender<Envelope>,
    ) -> Self {
        Self {
            thread_id,
            generation,
            tx,
        }
    }

    pub(crate) fn emit(&self, event: ProviderEvent) {
        let _ = self.tx.send(Envelope {
            thread_id: self.thread_id.clone(),
            generation: self.generation,
            event,
        });
    }

    pub(crate) fn item(&self, item: TranscriptItem) {
        self.emit(ProviderEvent::Item(item));
    }

    /// Ask the hub (policy and/or user) whether an action may proceed.
    pub(crate) async fn request_permission(
        &self,
        tool: ToolKind,
        title: String,
        detail: Option<String>,
        command: Option<String>,
    ) -> PermissionDecision {
        let (respond, rx) = oneshot::channel();
        self.emit(ProviderEvent::Permission {
            tool,
            title,
            detail,
            command,
            respond,
        });
        rx.await.unwrap_or(PermissionDecision::Deny)
    }
}

/// Last few KB of a child's stderr, for error messages when it dies.
#[derive(Clone, Default)]
pub(crate) struct StderrTail(Arc<Mutex<String>>);

impl StderrTail {
    const LIMIT: usize = 4096;

    pub(crate) fn text(&self) -> String {
        self.0.lock().unwrap().trim().to_owned()
    }

    /// The most informative line(s) for a user-facing error.
    pub(crate) fn summary(&self) -> Option<String> {
        let text = self.text();
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(3)..].join("\n"))
    }
}

pub(crate) struct SpawnedChild {
    pub child: Child,
    pub stdin: ChildStdin,
    pub stdout: ChildStdout,
    pub stderr: StderrTail,
}

/// Launch an agent process with piped stdio, the resolved `PATH`, and kill-on-drop.
pub(crate) fn spawn_child(config: &SessionConfig, args: &[String]) -> Result<SpawnedChild> {
    let mut child = Command::new(&config.program)
        .args(args)
        .current_dir(&config.cwd)
        .env("PATH", &config.env_path)
        .envs(config.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| AgentError::Spawn(format!("{}: {e}", config.program.display())))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| AgentError::Spawn("no stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AgentError::Spawn("no stdout".into()))?;
    let tail = StderrTail::default();
    if let Some(mut stderr) = child.stderr.take() {
        let tail = tail.clone();
        tokio::spawn(async move {
            let mut buffer = [0u8; 2048];
            while let Ok(n) = stderr.read(&mut buffer).await {
                if n == 0 {
                    break;
                }
                let mut text = tail.0.lock().unwrap();
                text.push_str(&String::from_utf8_lossy(&buffer[..n]));
                if text.len() > StderrTail::LIMIT {
                    let mut cut = text.len() - StderrTail::LIMIT;
                    while !text.is_char_boundary(cut) {
                        cut += 1;
                    }
                    text.drain(..cut);
                }
            }
        });
    }
    Ok(SpawnedChild {
        child,
        stdin,
        stdout,
        stderr: tail,
    })
}

/// Truncate long tool output for the transcript.
pub(crate) fn clip(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(max_chars).collect();
    clipped.push_str("\n…");
    clipped
}

/// The models a provider offers, asked from a short-lived CLI process.
pub(crate) async fn list_models(
    provider: Provider,
    config: SessionConfig,
) -> Result<Vec<ModelInfo>> {
    let models = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        match provider {
            Provider::Codex => codex::list_models(&config).await,
            Provider::ClaudeCode => claude::list_models(&config).await,
            // ACP reports models per session; nothing to list up front.
            Provider::Antigravity => Ok(Vec::new()),
            Provider::OpenCode => opencode::list_models(&config).await,
        }
    })
    .await
    .map_err(|_| AgentError::Protocol("Timed out listing models".into()))??;
    Ok(models)
}

/// A running provider session.
pub(crate) enum Session {
    Codex(codex::CodexSession),
    Claude(claude::ClaudeSession),
    Acp(acp::AcpSession),
}

impl Session {
    pub(crate) async fn start(
        provider: Provider,
        config: SessionConfig,
        emitter: Emitter,
    ) -> Result<Session> {
        Ok(match provider {
            Provider::Codex => Session::Codex(codex::CodexSession::start(config, emitter).await?),
            Provider::ClaudeCode => {
                Session::Claude(claude::ClaudeSession::start(config, emitter).await?)
            }
            Provider::Antigravity => {
                let args = vec!["acp".to_owned()];
                Session::Acp(acp::AcpSession::start(config, args, emitter).await?)
            }
            Provider::OpenCode => {
                let mut config = config;
                config.env.extend(opencode::environment(config.level));
                let args = vec!["acp".to_owned()];
                Session::Acp(acp::AcpSession::start(config, args, emitter).await?)
            }
        })
    }

    /// Start a turn. Returns once the agent accepted the input; progress arrives as events.
    /// `images` are attached where the agent accepts images.
    pub(crate) async fn prompt(&self, text: String, images: Vec<PathBuf>) -> Result<()> {
        match self {
            Session::Codex(s) => s.prompt(text, &images).await,
            Session::Claude(s) => s.prompt(text, &images).await,
            Session::Acp(s) => s.prompt(text, &images).await,
        }
    }

    pub(crate) async fn interrupt(&self) -> Result<()> {
        match self {
            Session::Codex(s) => s.interrupt().await,
            Session::Claude(s) => s.interrupt().await,
            Session::Acp(s) => s.interrupt().await,
        }
    }

    pub(crate) async fn compact(&self) -> Result<()> {
        match self {
            Session::Codex(s) => s.compact().await,
            Session::Claude(s) => s.prompt("/compact".into(), &[]).await,
            Session::Acp(s) => s.prompt("/compact".into(), &[]).await,
        }
    }

    pub(crate) async fn shutdown(&self) {
        match self {
            Session::Codex(s) => s.shutdown().await,
            Session::Claude(s) => s.shutdown().await,
            Session::Acp(s) => s.shutdown().await,
        }
    }
}

/// An image attached to a prompt, read for agents that take inline (base64) images.
pub(crate) struct InlineImage {
    pub mime_type: &'static str,
    pub base64: String,
}

impl InlineImage {
    /// Unreadable files are skipped (logged): the prompt still describes the clip in text.
    pub(crate) fn read_all(paths: &[PathBuf]) -> Vec<InlineImage> {
        paths
            .iter()
            .filter_map(|path| match std::fs::read(path) {
                Ok(bytes) => Some(InlineImage {
                    mime_type: image_mime_type(path),
                    base64: base64(&bytes),
                }),
                Err(error) => {
                    tracing::warn!(%error, path = %path.display(), "couldn't read a prompt image");
                    None
                }
            })
            .collect()
    }
}

fn image_mime_type(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "image/png",
    }
}

/// Standard base64 with padding.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod image_tests {
    use super::base64;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
    }
}
