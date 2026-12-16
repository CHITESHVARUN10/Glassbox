//! Provider-agnostic types shared by the hub, the providers and the FFI layer.

use serde::{Deserialize, Serialize};

/// A supported coding agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Codex,
    ClaudeCode,
    Antigravity,
    OpenCode,
}

impl Provider {
    pub const ALL: [Provider; 4] = [
        Provider::Codex,
        Provider::ClaudeCode,
        Provider::Antigravity,
        Provider::OpenCode,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Codex => "codex",
            Provider::ClaudeCode => "claude_code",
            Provider::Antigravity => "antigravity",
            Provider::OpenCode => "opencode",
        }
    }

    pub fn parse(value: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.as_str() == value)
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Provider::Codex => "Codex",
            Provider::ClaudeCode => "Claude Code",
            Provider::Antigravity => "Antigravity",
            Provider::OpenCode => "OpenCode",
        }
    }

    /// The CLI executable name.
    pub fn binary(self) -> &'static str {
        match self {
            Provider::Codex => "codex",
            Provider::ClaudeCode => "claude",
            Provider::Antigravity => "agy",
            Provider::OpenCode => "opencode",
        }
    }
}

/// How much the agent may do without asking. Mapped onto each provider's native settings and
/// enforced again by the hub on every permission request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    /// Read-only: file edits and commands are refused.
    Explain,
    /// Edits and commands need the user's approval.
    Ask,
    /// Edits inside the project are automatic; commands need approval.
    AutoEdit,
    /// Everything is automatic.
    FullAccess,
}

impl PermissionLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionLevel::Explain => "explain",
            PermissionLevel::Ask => "ask",
            PermissionLevel::AutoEdit => "auto_edit",
            PermissionLevel::FullAccess => "full_access",
        }
    }

    pub fn parse(value: &str) -> Option<PermissionLevel> {
        [Self::Explain, Self::Ask, Self::AutoEdit, Self::FullAccess]
            .into_iter()
            .find(|l| l.as_str() == value)
    }
}

/// What kind of action a tool call performs. Drives icons and permission policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Search,
    Edit,
    Delete,
    Move,
    Execute,
    Fetch,
    Think,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeKind {
    Add,
    Delete,
    Update,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub kind: FileChangeKind,
    /// Unified diff, when the provider supplies one.
    pub diff: String,
}

/// One file an agent turn changed, from the turn's checkpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointFile {
    pub path: String,
    pub kind: FileChangeKind,
    pub additions: u32,
    pub deletions: u32,
    #[serde(default)]
    pub binary: bool,
}

/// Code the user had selected when asking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionContext {
    /// Project-relative path.
    pub path: String,
    /// 1-based, inclusive.
    pub start_line: u32,
    /// 1-based, inclusive.
    pub end_line: u32,
    pub text: String,
}

/// Part of an article or PDF the user clipped in the reader (or the whole article).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingClip {
    /// The article's title.
    pub source_title: String,
    /// Web address, or the PDF's path on disk.
    pub source_url: Option<String>,
    /// Where in the article: "Heading › Subheading", "Page 4 · 3.2 Results".
    pub section: Option<String>,
    /// The text inside the clip (the whole article's text when `whole_article`).
    pub text: String,
    /// Text around the clip, for context.
    pub context: Option<String>,
    /// A PNG of the clipped region (absolute path).
    pub image_path: Option<String>,
    #[serde(default)]
    pub whole_article: bool,
}

/// The payload of a transcript entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemContent {
    UserMessage {
        text: String,
        selection: Option<SelectionContext>,
        #[serde(default)]
        clip: Option<ReadingClip>,
    },
    AgentMessage {
        text: String,
    },
    Reasoning {
        text: String,
    },
    ToolCall {
        tool: ToolKind,
        title: String,
        detail: Option<String>,
        output: Option<String>,
    },
    FileChanges {
        changes: Vec<FileChange>,
    },
    Error {
        message: String,
    },
    Notice {
        text: String,
    },
    /// Files a turn changed, with the snapshots on either side (for diff and revert).
    Checkpoint {
        before: String,
        after: String,
        files: Vec<CheckpointFile>,
        /// Paths already reverted.
        #[serde(default)]
        reverted: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    InProgress,
    Completed,
    Failed,
    Declined,
}

/// One entry in a thread's transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptItem {
    pub id: String,
    pub content: ItemContent,
    pub status: ItemStatus,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// A request for the user to approve an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRequest {
    pub id: String,
    pub thread_id: String,
    pub tool: ToolKind,
    pub title: String,
    pub detail: Option<String>,
    /// The shell command, for command requests.
    pub command: Option<String>,
    /// A rule that would always allow this command in the project (e.g. `cargo test *`).
    pub suggested_rule: Option<String>,
}

/// What the user is looking at, kept up to date by the app for the Glassbox MCP tools.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditorContext {
    /// Project-relative path of the focused file.
    pub active_path: Option<String>,
    /// Project-relative paths of open tabs.
    pub open_paths: Vec<String>,
    pub selection: Option<SelectionContext>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    AllowOnce,
    /// Allow this kind of action for the rest of the session.
    AllowForSession,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnOutcome {
    Completed,
    Interrupted,
    Failed { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadActivity {
    /// No process running, or waiting for input.
    Idle,
    /// Launching / resuming the agent.
    Starting,
    /// A turn is in progress.
    Running,
}

/// One usage-limit window, e.g. Codex/Claude "5-hour" or "weekly".
#[derive(Debug, Clone, PartialEq)]
pub struct RateLimitWindow {
    pub label: String,
    /// 0–100.
    pub used_percent: f64,
    /// Unix seconds.
    pub resets_at: Option<i64>,
}

/// Detected state of a provider's CLI on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderStatus {
    pub provider: Provider,
    pub installed: bool,
    /// Installed and new enough for Glassbox to drive.
    pub ready: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// Why it isn't ready, or other guidance.
    pub note: Option<String>,
}

/// A conversation with one provider about one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentThread {
    pub id: String,
    pub project_id: String,
    pub provider: Provider,
    pub title: String,
    pub permission_level: PermissionLevel,
    /// Chosen model id; `None` uses the CLI's default.
    pub model: Option<String>,
    /// Chosen reasoning effort; `None` uses the CLI's default.
    pub effort: Option<String>,
    pub resume_cursor: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A model a provider offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// Value passed back to the CLI (`--model` / `model`).
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    /// Reasoning effort levels, lowest first. Empty when not configurable.
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
    /// The CLI's default model.
    pub is_default: bool,
    /// Less common models, shown under "More".
    pub is_secondary: bool,
    /// Full model name this id resolves to (e.g. alias `opus` → `claude-opus-5-5`).
    pub resolved_id: Option<String>,
}

/// Everything the UI needs to know, as one ordered stream.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    ThreadChanged {
        thread: AgentThread,
    },
    ActivityChanged {
        thread_id: String,
        activity: ThreadActivity,
    },
    ItemUpserted {
        thread_id: String,
        item: TranscriptItem,
    },
    /// Text appended to a streaming agent message or reasoning item (already included in the
    /// next `ItemUpserted` for that item).
    ItemDelta {
        thread_id: String,
        item_id: String,
        delta: String,
    },
    PermissionRequested {
        request: PermissionRequest,
    },
    PermissionResolved {
        thread_id: String,
        request_id: String,
    },
    TurnCompleted {
        thread_id: String,
        outcome: TurnOutcome,
    },
    ContextUsage {
        thread_id: String,
        used_tokens: u64,
        window_tokens: Option<u64>,
    },
    RateLimits {
        provider: Provider,
        windows: Vec<RateLimitWindow>,
    },
    /// The model (and effort) the running session actually uses, as reported by the CLI.
    ModelInUse {
        thread_id: String,
        model: Option<String>,
        effort: Option<String>,
    },
    /// An agent pointed at code (Glassbox MCP `highlight_code`).
    HighlightCode {
        thread_id: String,
        path: String,
        start_line: u32,
        end_line: u32,
        note: Option<String>,
    },
    /// An agent asked to open a diagram on the canvas (Glassbox MCP `show_diagram`).
    ShowDiagram {
        thread_id: String,
        source: String,
        autoplay: bool,
    },
    /// Output from a command started in the run panel.
    RunOutput {
        run_id: String,
        text: String,
    },
    RunFinished {
        run_id: String,
        /// `None` when the process was killed by a signal (e.g. Stop).
        exit_code: Option<i32>,
        duration_ms: u64,
    },
}

pub(crate) fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

pub(crate) fn now_secs() -> i64 {
    now_millis() / 1000
}
