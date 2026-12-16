//! Swift-facing mirrors of `glassbox-agents` types, and the event listener callback.

use std::sync::Arc;

use glassbox_agents as a;

/// Implemented in Swift. Called on a background thread, in order, for every hub event.
#[uniffi::export(with_foreign)]
pub trait AgentEventListener: Send + Sync {
    fn on_event(&self, event: AgentEvent);
}

pub(crate) struct ListenerSink(pub Arc<dyn AgentEventListener>);

impl a::EventSink for ListenerSink {
    fn emit(&self, event: a::AgentEvent) {
        self.0.on_event(event.into());
    }
}

/// Generates a fieldless enum mirror with `From` conversions in both directions.
macro_rules! mirror_enum {
    ($(#[$meta:meta])* $name:ident <=> $source:path { $($variant:ident),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
        pub enum $name { $($variant),+ }

        impl From<$source> for $name {
            fn from(value: $source) -> Self {
                use $source as S;
                match value { $(S::$variant => Self::$variant),+ }
            }
        }

        impl From<$name> for $source {
            fn from(value: $name) -> Self {
                use $source as S;
                match value { $($name::$variant => S::$variant),+ }
            }
        }
    };
}

mirror_enum!(AgentProvider <=> a::Provider { Codex, ClaudeCode, Antigravity, OpenCode });
mirror_enum!(
    /// How much the agent may do without asking.
    PermissionLevel <=> a::PermissionLevel { Explain, Ask, AutoEdit, FullAccess }
);
mirror_enum!(ToolKind <=> a::ToolKind { Read, Search, Edit, Delete, Move, Execute, Fetch, Think, Other });
mirror_enum!(FileChangeKind <=> a::FileChangeKind { Add, Delete, Update });
mirror_enum!(ItemStatus <=> a::ItemStatus { InProgress, Completed, Failed, Declined });
mirror_enum!(PermissionDecision <=> a::PermissionDecision { AllowOnce, AllowForSession, Deny });
mirror_enum!(ThreadActivity <=> a::ThreadActivity { Idle, Starting, Running });

#[derive(Debug, Clone, uniffi::Record)]
pub struct FileChange {
    pub path: String,
    pub kind: FileChangeKind,
    pub diff: String,
}

impl From<a::FileChange> for FileChange {
    fn from(c: a::FileChange) -> Self {
        Self {
            path: c.path,
            kind: c.kind.into(),
            diff: c.diff,
        }
    }
}

/// One file an agent turn changed.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CheckpointFile {
    pub path: String,
    pub kind: FileChangeKind,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
}

impl From<a::CheckpointFile> for CheckpointFile {
    fn from(f: a::CheckpointFile) -> Self {
        Self {
            path: f.path,
            kind: f.kind.into(),
            additions: f.additions,
            deletions: f.deletions,
            binary: f.binary,
        }
    }
}

/// What the user is looking at (sent from Swift for the Glassbox MCP tools).
#[derive(Debug, Clone, uniffi::Record)]
pub struct EditorContext {
    pub active_path: Option<String>,
    pub open_paths: Vec<String>,
    pub selection: Option<SelectionContext>,
}

impl From<EditorContext> for a::EditorContext {
    fn from(c: EditorContext) -> Self {
        Self {
            active_path: c.active_path,
            open_paths: c.open_paths,
            selection: c.selection.map(Into::into),
        }
    }
}

/// Code the user had selected when asking.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SelectionContext {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub text: String,
}

impl From<a::SelectionContext> for SelectionContext {
    fn from(s: a::SelectionContext) -> Self {
        Self {
            path: s.path,
            start_line: s.start_line,
            end_line: s.end_line,
            text: s.text,
        }
    }
}

impl From<SelectionContext> for a::SelectionContext {
    fn from(s: SelectionContext) -> Self {
        Self {
            path: s.path,
            start_line: s.start_line,
            end_line: s.end_line,
            text: s.text,
        }
    }
}

/// Part of an article or PDF the user clipped in the reader (or the whole article).
#[derive(Debug, Clone, uniffi::Record)]
pub struct ReadingClip {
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
    pub whole_article: bool,
}

impl From<a::ReadingClip> for ReadingClip {
    fn from(c: a::ReadingClip) -> Self {
        Self {
            source_title: c.source_title,
            source_url: c.source_url,
            section: c.section,
            text: c.text,
            context: c.context,
            image_path: c.image_path,
            whole_article: c.whole_article,
        }
    }
}

impl From<ReadingClip> for a::ReadingClip {
    fn from(c: ReadingClip) -> Self {
        Self {
            source_title: c.source_title,
            source_url: c.source_url,
            section: c.section,
            text: c.text,
            context: c.context,
            image_path: c.image_path,
            whole_article: c.whole_article,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum ItemContent {
    UserMessage {
        text: String,
        selection: Option<SelectionContext>,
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
    Checkpoint {
        before: String,
        after: String,
        files: Vec<CheckpointFile>,
        reverted: Vec<String>,
    },
}

impl From<a::ItemContent> for ItemContent {
    fn from(c: a::ItemContent) -> Self {
        match c {
            a::ItemContent::UserMessage {
                text,
                selection,
                clip,
            } => Self::UserMessage {
                text,
                selection: selection.map(Into::into),
                clip: clip.map(Into::into),
            },
            a::ItemContent::AgentMessage { text } => Self::AgentMessage { text },
            a::ItemContent::Reasoning { text } => Self::Reasoning { text },
            a::ItemContent::ToolCall {
                tool,
                title,
                detail,
                output,
            } => Self::ToolCall {
                tool: tool.into(),
                title,
                detail,
                output,
            },
            a::ItemContent::FileChanges { changes } => Self::FileChanges {
                changes: changes.into_iter().map(Into::into).collect(),
            },
            a::ItemContent::Error { message } => Self::Error { message },
            a::ItemContent::Notice { text } => Self::Notice { text },
            a::ItemContent::Checkpoint {
                before,
                after,
                files,
                reverted,
            } => Self::Checkpoint {
                before,
                after,
                files: files.into_iter().map(Into::into).collect(),
                reverted,
            },
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TranscriptItem {
    pub id: String,
    pub content: ItemContent,
    pub status: ItemStatus,
    /// Unix milliseconds.
    pub created_at: i64,
}

impl From<a::TranscriptItem> for TranscriptItem {
    fn from(i: a::TranscriptItem) -> Self {
        Self {
            id: i.id,
            content: i.content.into(),
            status: i.status.into(),
            created_at: i.created_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PermissionRequest {
    pub id: String,
    pub thread_id: String,
    pub tool: ToolKind,
    pub title: String,
    pub detail: Option<String>,
    /// The shell command, for command requests.
    pub command: Option<String>,
    /// A rule that would always allow this command in the project.
    pub suggested_rule: Option<String>,
}

impl From<a::PermissionRequest> for PermissionRequest {
    fn from(r: a::PermissionRequest) -> Self {
        Self {
            id: r.id,
            thread_id: r.thread_id,
            tool: r.tool.into(),
            title: r.title,
            detail: r.detail,
            command: r.command,
            suggested_rule: r.suggested_rule,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum TurnOutcome {
    Completed,
    Interrupted,
    Failed { message: String },
}

impl From<a::TurnOutcome> for TurnOutcome {
    fn from(o: a::TurnOutcome) -> Self {
        match o {
            a::TurnOutcome::Completed => Self::Completed,
            a::TurnOutcome::Interrupted => Self::Interrupted,
            a::TurnOutcome::Failed { message } => Self::Failed { message },
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct RateLimitWindow {
    pub label: String,
    /// 0–100.
    pub used_percent: f64,
    /// Unix seconds.
    pub resets_at: Option<i64>,
}

impl From<a::RateLimitWindow> for RateLimitWindow {
    fn from(w: a::RateLimitWindow) -> Self {
        Self {
            label: w.label,
            used_percent: w.used_percent,
            resets_at: w.resets_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProviderStatus {
    pub provider: AgentProvider,
    pub installed: bool,
    pub ready: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub note: Option<String>,
}

impl From<a::ProviderStatus> for ProviderStatus {
    fn from(s: a::ProviderStatus) -> Self {
        Self {
            provider: s.provider.into(),
            installed: s.installed,
            ready: s.ready,
            path: s.path,
            version: s.version,
            note: s.note,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AgentThread {
    pub id: String,
    pub project_id: String,
    pub provider: AgentProvider,
    pub title: String,
    pub permission_level: PermissionLevel,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub resume_cursor: Option<String>,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds.
    pub updated_at: i64,
}

impl From<a::AgentThread> for AgentThread {
    fn from(t: a::AgentThread) -> Self {
        Self {
            id: t.id,
            project_id: t.project_id,
            provider: t.provider.into(),
            title: t.title,
            permission_level: t.permission_level.into(),
            model: t.model,
            effort: t.effort,
            resume_cursor: t.resume_cursor,
            created_at: t.created_at,
            updated_at: t.updated_at,
        }
    }
}

/// A session started outside Glassbox (e.g. in a terminal) for a project's folder.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ExternalSession {
    pub provider: AgentProvider,
    pub session_id: String,
    pub title: String,
    /// Unix seconds.
    pub updated_at: i64,
}

impl From<a::ExternalSession> for ExternalSession {
    fn from(s: a::ExternalSession) -> Self {
        Self {
            provider: s.provider.into(),
            session_id: s.session_id,
            title: s.title,
            updated_at: s.updated_at,
        }
    }
}

impl From<ExternalSession> for a::ExternalSession {
    fn from(s: ExternalSession) -> Self {
        Self {
            provider: s.provider.into(),
            session_id: s.session_id,
            title: s.title,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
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
        provider: AgentProvider,
        windows: Vec<RateLimitWindow>,
    },
    ModelInUse {
        thread_id: String,
        model: Option<String>,
        effort: Option<String>,
    },
    HighlightCode {
        thread_id: String,
        path: String,
        start_line: u32,
        end_line: u32,
        note: Option<String>,
    },
    ShowDiagram {
        thread_id: String,
        source: String,
        autoplay: bool,
    },
    RunOutput {
        run_id: String,
        text: String,
    },
    RunFinished {
        run_id: String,
        exit_code: Option<i32>,
        duration_ms: u64,
    },
}

/// A model a provider offers.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
    pub is_default: bool,
    pub is_secondary: bool,
    pub resolved_id: Option<String>,
}

impl From<a::ModelInfo> for ModelInfo {
    fn from(m: a::ModelInfo) -> Self {
        Self {
            id: m.id,
            display_name: m.display_name,
            description: m.description,
            efforts: m.efforts,
            default_effort: m.default_effort,
            is_default: m.is_default,
            is_secondary: m.is_secondary,
            resolved_id: m.resolved_id,
        }
    }
}

impl From<a::AgentEvent> for AgentEvent {
    fn from(e: a::AgentEvent) -> Self {
        use a::AgentEvent as E;
        match e {
            E::ThreadChanged { thread } => Self::ThreadChanged {
                thread: thread.into(),
            },
            E::ActivityChanged {
                thread_id,
                activity,
            } => Self::ActivityChanged {
                thread_id,
                activity: activity.into(),
            },
            E::ItemUpserted { thread_id, item } => Self::ItemUpserted {
                thread_id,
                item: item.into(),
            },
            E::ItemDelta {
                thread_id,
                item_id,
                delta,
            } => Self::ItemDelta {
                thread_id,
                item_id,
                delta,
            },
            E::PermissionRequested { request } => Self::PermissionRequested {
                request: request.into(),
            },
            E::PermissionResolved {
                thread_id,
                request_id,
            } => Self::PermissionResolved {
                thread_id,
                request_id,
            },
            E::TurnCompleted { thread_id, outcome } => Self::TurnCompleted {
                thread_id,
                outcome: outcome.into(),
            },
            E::ContextUsage {
                thread_id,
                used_tokens,
                window_tokens,
            } => Self::ContextUsage {
                thread_id,
                used_tokens,
                window_tokens,
            },
            E::RateLimits { provider, windows } => Self::RateLimits {
                provider: provider.into(),
                windows: windows.into_iter().map(Into::into).collect(),
            },
            E::ModelInUse {
                thread_id,
                model,
                effort,
            } => Self::ModelInUse {
                thread_id,
                model,
                effort,
            },
            E::HighlightCode {
                thread_id,
                path,
                start_line,
                end_line,
                note,
            } => Self::HighlightCode {
                thread_id,
                path,
                start_line,
                end_line,
                note,
            },
            E::ShowDiagram {
                thread_id,
                source,
                autoplay,
            } => Self::ShowDiagram {
                thread_id,
                source,
                autoplay,
            },
            E::RunOutput { run_id, text } => Self::RunOutput { run_id, text },
            E::RunFinished {
                run_id,
                exit_code,
                duration_ms,
            } => Self::RunFinished {
                run_id,
                exit_code,
                duration_ms,
            },
        }
    }
}
