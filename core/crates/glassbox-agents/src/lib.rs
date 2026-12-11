//! Glassbox agent hub.
//!
//! Glassbox doesn't call model APIs itself. It drives the coding agents the user already has
//! installed and signed in to, each through its richest officially supported interface:
//!
//! | Provider    | Transport                                             | Module                    |
//! |-------------|-------------------------------------------------------|---------------------------|
//! | Codex       | `codex app-server` (JSON-RPC over stdio)              | [`providers::codex`]      |
//! | Claude Code | `claude -p` stream-json + host permission prompts     | [`providers::claude`]     |
//! | Antigravity | `agy acp` (Agent Client Protocol, JSON-RPC 2.0)       | [`providers::acp`]        |
//! | OpenCode    | `opencode acp` (ACP) + permission config per level    | [`providers::opencode`]   |
//!
//! [`AgentHub`] owns the processes, translates each protocol into one [`AgentEvent`] stream,
//! applies Glassbox's [`PermissionLevel`]s, and persists threads (with the provider's resume
//! cursor, so conversations are sticky across restarts) and transcripts.

mod env;
mod hub;
mod mcp;
mod policy;
mod prompt;
pub mod providers;
mod rpc;
mod runner;
mod sessions;
mod types;

pub use env::ShellEnvironment;
pub use hub::{AgentHub, EventSink};
pub use policy::{command_matches, is_read_only_command, suggest_rule};
pub use sessions::ExternalSession;
pub use types::*;

/// Errors from the agent layer.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("{0} is not installed (or not on your login shell's PATH)")]
    NotInstalled(&'static str),
    #[error("{0}")]
    Unsupported(String),
    #[error("unknown thread: {0}")]
    UnknownThread(String),
    #[error("the agent process failed to start: {0}")]
    Spawn(String),
    #[error("agent protocol error: {0}")]
    Protocol(String),
    #[error("the agent process exited")]
    Exited,
    #[error(transparent)]
    Core(#[from] glassbox_core::CoreError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, AgentError>;
