//! Swift-facing API for Glassbox, generated with UniFFI.
//!
//! This crate is a thin translation layer: it owns no logic. Every type here mirrors a
//! `glassbox-core` type, so the core stays free of FFI concerns.

mod agents;
mod diagram;

use std::sync::Arc;

pub use agents::*;
pub use diagram::*;
use glassbox_agents::{AgentError, AgentHub};
use glassbox_core::{CoreError, Engine, fs, highlight, language::Language, store::Project};

uniffi::setup_scaffolding!();

// ---- Errors ---------------------------------------------------------------------------

/// Errors surfaced to Swift. Each case carries a human-readable `message`.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum GlassboxError {
    #[error("{message}")]
    NotFound { message: String },
    #[error("{message}")]
    InvalidInput { message: String },
    #[error("{message}")]
    AlreadyExists { message: String },
    #[error("{message}")]
    GitUnavailable { message: String },
    #[error("{message}")]
    CloneFailed { message: String },
    #[error("{message}")]
    FileTooLarge {
        message: String,
        size: u64,
        limit: u64,
    },
    #[error("{message}")]
    BinaryFile { message: String },
    #[error("{message}")]
    Agent { message: String },
    #[error("{message}")]
    Internal { message: String },
}

impl From<AgentError> for GlassboxError {
    fn from(error: AgentError) -> Self {
        match error {
            AgentError::Core(core) => core.into(),
            AgentError::UnknownThread(_) => Self::NotFound {
                message: error.to_string(),
            },
            other => Self::Agent {
                message: other.to_string(),
            },
        }
    }
}

impl From<CoreError> for GlassboxError {
    fn from(error: CoreError) -> Self {
        let message = error.to_string();
        match error {
            CoreError::NotFound(_) | CoreError::UnknownProject(_) => Self::NotFound { message },
            CoreError::NotADirectory(_)
            | CoreError::PathOutsideProject(_)
            | CoreError::InvalidRepositoryUrl(_) => Self::InvalidInput { message },
            CoreError::DestinationExists(_) => Self::AlreadyExists { message },
            CoreError::GitUnavailable => Self::GitUnavailable { message },
            CoreError::CloneFailed(_) => Self::CloneFailed { message },
            CoreError::FileTooLarge { size, limit } => Self::FileTooLarge {
                message,
                size,
                limit,
            },
            CoreError::BinaryFile => Self::BinaryFile { message },
            CoreError::Highlight(_)
            | CoreError::Checkpoint(_)
            | CoreError::Git(_)
            | CoreError::Io(_)
            | CoreError::Database(_) => Self::Internal { message },
        }
    }
}

type FfiResult<T> = Result<T, GlassboxError>;

// ---- Records & enums ------------------------------------------------------------------

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub is_git_repo: bool,
    pub origin_url: Option<String>,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds.
    pub last_opened_at: i64,
}

impl From<Project> for ProjectRecord {
    fn from(p: Project) -> Self {
        Self {
            id: p.id,
            name: p.name,
            root_path: p.root_path,
            is_git_repo: p.is_git_repo,
            origin_url: p.origin_url,
            created_at: p.created_at,
            last_opened_at: p.last_opened_at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SourceLanguage {
    Swift,
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Java,
    Kotlin,
    Json,
    Toml,
    Yaml,
    Html,
    Css,
}

impl From<Language> for SourceLanguage {
    fn from(l: Language) -> Self {
        match l {
            Language::Swift => Self::Swift,
            Language::Rust => Self::Rust,
            Language::TypeScript => Self::TypeScript,
            Language::Tsx => Self::Tsx,
            Language::JavaScript => Self::JavaScript,
            Language::Python => Self::Python,
            Language::Go => Self::Go,
            Language::Java => Self::Java,
            Language::Kotlin => Self::Kotlin,
            Language::Json => Self::Json,
            Language::Toml => Self::Toml,
            Language::Yaml => Self::Yaml,
            Language::Html => Self::Html,
            Language::Css => Self::Css,
        }
    }
}

impl From<SourceLanguage> for Language {
    fn from(l: SourceLanguage) -> Self {
        match l {
            SourceLanguage::Swift => Self::Swift,
            SourceLanguage::Rust => Self::Rust,
            SourceLanguage::TypeScript => Self::TypeScript,
            SourceLanguage::Tsx => Self::Tsx,
            SourceLanguage::JavaScript => Self::JavaScript,
            SourceLanguage::Python => Self::Python,
            SourceLanguage::Go => Self::Go,
            SourceLanguage::Java => Self::Java,
            SourceLanguage::Kotlin => Self::Kotlin,
            SourceLanguage::Json => Self::Json,
            SourceLanguage::Toml => Self::Toml,
            SourceLanguage::Yaml => Self::Yaml,
            SourceLanguage::Html => Self::Html,
            SourceLanguage::Css => Self::Css,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
}

impl From<fs::EntryKind> for EntryKind {
    fn from(k: fs::EntryKind) -> Self {
        match k {
            fs::EntryKind::File => Self::File,
            fs::EntryKind::Directory => Self::Directory,
            fs::EntryKind::Symlink => Self::Symlink,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DirEntry {
    pub name: String,
    /// Relative to the project root, `/`-separated.
    pub relative_path: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub language: Option<SourceLanguage>,
}

impl From<fs::DirEntry> for DirEntry {
    fn from(e: fs::DirEntry) -> Self {
        Self {
            name: e.name,
            relative_path: e.relative_path,
            kind: e.kind.into(),
            size: e.size,
            language: e.language.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TextFile {
    pub relative_path: String,
    pub text: String,
    pub language: Option<SourceLanguage>,
    pub size: u64,
}

impl From<fs::TextFile> for TextFile {
    fn from(f: fs::TextFile) -> Self {
        Self {
            relative_path: f.relative_path,
            text: f.text,
            language: f.language.map(Into::into),
            size: f.size,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum HighlightKind {
    Keyword,
    Function,
    Type,
    String,
    Escape,
    Number,
    Constant,
    Comment,
    Variable,
    Parameter,
    Builtin,
    Property,
    Operator,
    Punctuation,
    Attribute,
    Tag,
    Label,
    Module,
    Embedded,
}

impl From<highlight::HighlightKind> for HighlightKind {
    fn from(k: highlight::HighlightKind) -> Self {
        use highlight::HighlightKind as K;
        match k {
            K::Keyword => Self::Keyword,
            K::Function => Self::Function,
            K::Type => Self::Type,
            K::String => Self::String,
            K::Escape => Self::Escape,
            K::Number => Self::Number,
            K::Constant => Self::Constant,
            K::Comment => Self::Comment,
            K::Variable => Self::Variable,
            K::Parameter => Self::Parameter,
            K::Builtin => Self::Builtin,
            K::Property => Self::Property,
            K::Operator => Self::Operator,
            K::Punctuation => Self::Punctuation,
            K::Attribute => Self::Attribute,
            K::Tag => Self::Tag,
            K::Label => Self::Label,
            K::Module => Self::Module,
            K::Embedded => Self::Embedded,
        }
    }
}

/// A highlighted range in **UTF-16 code units** (`NSRange`-compatible), `[start, end)`.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct HighlightSpan {
    pub start: u32,
    pub end: u32,
    pub kind: HighlightKind,
}

impl From<highlight::HighlightSpan> for HighlightSpan {
    fn from(s: highlight::HighlightSpan) -> Self {
        Self {
            start: s.start,
            end: s.end,
            kind: s.kind.into(),
        }
    }
}

// ---- Free functions -------------------------------------------------------------------

/// Version of the Rust core, for About / diagnostics.
/// A sensible "always allow" rule for a command (`cargo test --lib` → `cargo test *`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GitCommit {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub author: String,
    /// Unix seconds.
    pub timestamp: i64,
}

impl From<glassbox_core::vcs::Commit> for GitCommit {
    fn from(c: glassbox_core::vcs::Commit) -> Self {
        Self {
            sha: c.sha,
            short_sha: c.short_sha,
            subject: c.subject,
            author: c.author,
            timestamp: c.timestamp,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum GitChangeStatus {
    Added,
    Deleted,
    Modified,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GitChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: GitChangeStatus,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
}

impl From<glassbox_core::vcs::ChangedFile> for GitChangedFile {
    fn from(f: glassbox_core::vcs::ChangedFile) -> Self {
        use glassbox_core::vcs::ChangeStatus as S;
        Self {
            path: f.path,
            old_path: f.old_path,
            status: match f.status {
                S::Added => GitChangeStatus::Added,
                S::Deleted => GitChangeStatus::Deleted,
                S::Modified => GitChangeStatus::Modified,
                S::Renamed => GitChangeStatus::Renamed,
            },
            additions: f.additions,
            deletions: f.deletions,
            binary: f.binary,
        }
    }
}

#[uniffi::export]
pub fn suggest_command_rule(command: String) -> String {
    glassbox_agents::suggest_rule(&command)
}

/// Whether a command matches an "always allow" rule.
#[uniffi::export]
pub fn command_matches_rule(pattern: String, command: String) -> bool {
    glassbox_agents::command_matches(&pattern, &command)
}

#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Detect a file's language from its path or name. `None` means plain text.
#[uniffi::export]
pub fn detect_language(path: String) -> Option<SourceLanguage> {
    Language::from_path(path).map(Into::into)
}

/// Human-readable language name.
#[uniffi::export]
pub fn language_display_name(language: SourceLanguage) -> String {
    Language::from(language).display_name().to_owned()
}

/// Syntax-highlight `source`. Stateless and thread-safe; call it off the main thread.
#[uniffi::export]
pub fn highlight(source: String, language: SourceLanguage) -> FfiResult<Vec<HighlightSpan>> {
    Ok(highlight::highlight(&source, language.into())?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Lines of a file, 1-based and inclusive.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LineRange {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
}

/// How lines fared since a diagram was drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LineDrift {
    Unchanged,
    Moved,
    Edited,
    Removed,
}

/// Where a [`LineRange`] is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TracedRange {
    pub start_line: u32,
    pub end_line: u32,
    pub drift: LineDrift,
}

impl From<glassbox_core::checkpoint::MappedRange> for TracedRange {
    fn from(range: glassbox_core::checkpoint::MappedRange) -> Self {
        use glassbox_core::checkpoint::RangeDrift as D;
        Self {
            start_line: range.start,
            end_line: range.end,
            drift: match range.drift {
                D::Unchanged => LineDrift::Unchanged,
                D::Moved => LineDrift::Moved,
                D::Edited => LineDrift::Edited,
                D::Removed => LineDrift::Removed,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum IssueSeverity {
    Error,
    Warning,
    Note,
}

/// A code location found in command output.
#[derive(Debug, Clone, uniffi::Record)]
pub struct OutputIssue {
    /// Project-relative.
    pub path: String,
    pub line: u32,
    pub column: Option<u32>,
    pub severity: IssueSeverity,
    pub message: Option<String>,
    /// 0-based line of the output it was found on.
    pub output_line: u32,
}

impl From<glassbox_core::issues::OutputIssue> for OutputIssue {
    fn from(issue: glassbox_core::issues::OutputIssue) -> Self {
        use glassbox_core::issues::IssueSeverity as S;
        Self {
            path: issue.path,
            line: issue.line,
            column: issue.column,
            severity: match issue.severity {
                S::Error => IssueSeverity::Error,
                S::Warning => IssueSeverity::Warning,
                S::Note => IssueSeverity::Note,
            },
            message: issue.message,
            output_line: issue.output_line,
        }
    }
}

/// Stops a [`highlight_cancellable`] call that's still running (the editor changed again).
#[derive(uniffi::Object, Default)]
pub struct HighlightCancellation {
    flag: std::sync::atomic::AtomicUsize,
}

#[uniffi::export]
impl HighlightCancellation {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn cancel(&self) {
        self.flag.store(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Like [`highlight`], but stops early (with an error) once `cancellation` is cancelled.
#[uniffi::export]
pub fn highlight_cancellable(
    source: String,
    language: SourceLanguage,
    cancellation: Arc<HighlightCancellation>,
) -> FfiResult<Vec<HighlightSpan>> {
    Ok(
        highlight::highlight_with_cancellation(&source, language.into(), Some(&cancellation.flag))?
            .into_iter()
            .map(Into::into)
            .collect(),
    )
}

/// Folder name a repository URL would be cloned into, or `None` if the URL is invalid.
#[uniffi::export]
pub fn repository_folder_name(url: String) -> Option<String> {
    glassbox_core::project::is_valid_repository_url(&url)
        .then(|| glassbox_core::project::repo_name_from_url(&url))
        .flatten()
}

// ---- Engine ---------------------------------------------------------------------------

/// The app's handle to the Rust core. Thread-safe; blocking methods should run off the
/// main thread.
#[derive(uniffi::Object)]
pub struct GlassboxEngine {
    inner: Engine,
    agents: AgentHub,
}

impl GlassboxEngine {
    fn with(inner: Engine) -> FfiResult<Arc<Self>> {
        let agents = AgentHub::new(inner.shared_store(), inner.data_dir())?;
        Ok(Arc::new(Self { inner, agents }))
    }
}

#[uniffi::export]
impl GlassboxEngine {
    /// Open the engine with its data directory (created if missing).
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> FfiResult<Arc<Self>> {
        Self::with(Engine::open(data_dir)?)
    }

    /// An engine with an in-memory database, for SwiftUI previews and tests.
    #[uniffi::constructor]
    pub fn in_memory() -> FfiResult<Arc<Self>> {
        Self::with(Engine::in_memory()?)
    }

    pub fn recent_projects(&self, limit: u32) -> FfiResult<Vec<ProjectRecord>> {
        Ok(self
            .inner
            .recent_projects(limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn open_folder(&self, path: String) -> FfiResult<ProjectRecord> {
        Ok(self.inner.open_folder(path)?.into())
    }

    /// Blocking: clones with the system `git`.
    pub fn clone_repository(&self, url: String, parent_dir: String) -> FfiResult<ProjectRecord> {
        Ok(self.inner.clone_repository(&url, parent_dir)?.into())
    }

    pub fn reopen_project(&self, project_id: String) -> FfiResult<ProjectRecord> {
        Ok(self.inner.reopen_project(&project_id)?.into())
    }

    pub fn forget_project(&self, project_id: String) -> FfiResult<()> {
        Ok(self.inner.forget_project(&project_id)?)
    }

    pub fn list_dir(&self, project_id: String, relative_dir: String) -> FfiResult<Vec<DirEntry>> {
        Ok(self
            .inner
            .list_dir(&project_id, &relative_dir)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Project files and lines that command output points at (errors, failing tests, stack
    /// frames), in order of appearance.
    pub fn output_issues(&self, project_id: String, output: String) -> FfiResult<Vec<OutputIssue>> {
        Ok(self
            .inner
            .output_issues(&project_id, &output)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn read_file(&self, project_id: String, relative_path: String) -> FfiResult<TextFile> {
        Ok(self.inner.read_file(&project_id, &relative_path)?.into())
    }

    pub fn write_file(
        &self,
        project_id: String,
        relative_path: String,
        text: String,
    ) -> FfiResult<()> {
        Ok(self.inner.write_file(&project_id, &relative_path, &text)?)
    }

    // ---- Agents -----------------------------------------------------------------------

    /// Recent commits on the project's current branch, newest first (empty if not a git repo).
    pub fn commits(&self, project_id: String, limit: u32) -> FfiResult<Vec<GitCommit>> {
        Ok(self
            .inner
            .commits(&project_id, limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Files that differ between two commits (`to` = `None`: the working tree).
    pub fn changed_files(
        &self,
        project_id: String,
        from: String,
        to: Option<String>,
    ) -> FfiResult<Vec<GitChangedFile>> {
        Ok(self
            .inner
            .changed_files(&project_id, &from, to.as_deref())?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// A file's text at a commit, or `None` if it didn't exist there.
    pub fn file_at_commit(
        &self,
        project_id: String,
        commit: String,
        relative_path: String,
    ) -> FfiResult<Option<String>> {
        Ok(self.inner.file_at(&project_id, &commit, &relative_path)?)
    }

    /// Receive agent events. Replaces any previous listener.
    pub fn set_agent_listener(&self, listener: Arc<dyn AgentEventListener>) {
        self.agents
            .set_sink(Arc::new(agents::ListenerSink(listener)));
    }

    /// Detect installed agent CLIs. Blocking (runs `--version`; the first call also reads the
    /// login shell's PATH).
    pub fn agent_providers(&self) -> Vec<ProviderStatus> {
        self.agents
            .providers()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    pub fn agent_threads(&self, project_id: String) -> FfiResult<Vec<AgentThread>> {
        Ok(self
            .agents
            .threads(&project_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn create_agent_thread(
        &self,
        project_id: String,
        provider: AgentProvider,
        permission_level: PermissionLevel,
        model: Option<String>,
        effort: Option<String>,
    ) -> FfiResult<AgentThread> {
        Ok(self
            .agents
            .create_thread(
                &project_id,
                provider.into(),
                permission_level.into(),
                model,
                effort,
            )?
            .into())
    }

    /// Sessions for the project's folder started outside Glassbox (terminal, other apps),
    /// newest first. Blocking: asks each installed agent.
    pub fn external_agent_sessions(&self, project_id: String) -> FfiResult<Vec<ExternalSession>> {
        Ok(self
            .agents
            .external_sessions(&project_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Import an outside session as a thread (history included); the next message continues
    /// the same session. Blocking.
    pub fn import_agent_session(
        &self,
        project_id: String,
        session: ExternalSession,
        permission_level: PermissionLevel,
    ) -> FfiResult<AgentThread> {
        Ok(self
            .agents
            .import_session(&project_id, session.into(), permission_level.into())?
            .into())
    }

    /// Models the provider offers. Blocking the first time (asks the CLI); cached after.
    pub fn agent_models(
        &self,
        provider: AgentProvider,
        refresh: bool,
    ) -> FfiResult<Vec<ModelInfo>> {
        Ok(self
            .agents
            .models(provider.into(), refresh)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Change a thread's model / reasoning effort (`None` = the CLI's default).
    pub fn set_agent_model(
        &self,
        thread_id: String,
        model: Option<String>,
        effort: Option<String>,
    ) -> FfiResult<()> {
        Ok(self.agents.set_model(&thread_id, model, effort)?)
    }

    pub fn agent_thread_items(&self, thread_id: String) -> FfiResult<Vec<TranscriptItem>> {
        Ok(self
            .agents
            .items(&thread_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Returns immediately; the reply streams through the listener. `clip` is part of an
    /// article the user clipped in the reader (its image is attached for the agent).
    pub fn send_agent_message(
        &self,
        thread_id: String,
        text: String,
        selection: Option<SelectionContext>,
        clip: Option<ReadingClip>,
    ) -> FfiResult<()> {
        Ok(self.agents.send_message(
            &thread_id,
            &text,
            selection.map(Into::into),
            clip.map(Into::into),
        )?)
    }

    /// Ask the thread's agent how the project changed between two commits (`to` = `None`: the
    /// working tree), with a before/after diagram.
    pub fn compare_commits(
        &self,
        thread_id: String,
        from: String,
        to: Option<String>,
        focus: Option<String>,
    ) -> FfiResult<()> {
        Ok(self
            .agents
            .compare_commits(&thread_id, &from, to.as_deref(), focus.as_deref())?)
    }

    pub fn interrupt_agent(&self, thread_id: String) {
        self.agents.interrupt(&thread_id);
    }

    pub fn compact_agent_thread(&self, thread_id: String) -> FfiResult<()> {
        Ok(self.agents.compact(&thread_id)?)
    }

    pub fn respond_to_permission(&self, request_id: String, decision: PermissionDecision) {
        self.agents.respond_permission(&request_id, decision.into());
    }

    pub fn set_agent_permission_level(
        &self,
        thread_id: String,
        level: PermissionLevel,
    ) -> FfiResult<()> {
        Ok(self.agents.set_permission_level(&thread_id, level.into())?)
    }

    pub fn rename_agent_thread(&self, thread_id: String, title: String) -> FfiResult<()> {
        Ok(self.agents.rename_thread(&thread_id, &title)?)
    }

    pub fn delete_agent_thread(&self, thread_id: String) -> FfiResult<()> {
        Ok(self.agents.delete_thread(&thread_id)?)
    }

    // ---- Editor context and command rules ----------------------------------------------

    /// What the user is looking at in a project (for the agents' Glassbox MCP tools).
    pub fn set_editor_context(&self, project_id: String, context: EditorContext) {
        self.agents.set_editor_context(&project_id, context.into());
    }

    /// "Always allow" command rules for a project.
    pub fn command_rules(&self, project_id: String) -> FfiResult<Vec<String>> {
        Ok(self.agents.command_rules(&project_id)?)
    }

    pub fn add_command_rule(&self, project_id: String, pattern: String) -> FfiResult<()> {
        Ok(self.agents.add_command_rule(&project_id, &pattern)?)
    }

    pub fn remove_command_rule(&self, project_id: String, pattern: String) -> FfiResult<()> {
        Ok(self.agents.remove_command_rule(&project_id, &pattern)?)
    }

    // ---- Checkpoints --------------------------------------------------------------------

    /// Unified diff of a checkpoint (one file, or all). Blocking (runs git).
    pub fn checkpoint_diff(
        &self,
        thread_id: String,
        item_id: String,
        path: Option<String>,
    ) -> FfiResult<String> {
        Ok(self
            .agents
            .checkpoint_diff(&thread_id, &item_id, path.as_deref())?)
    }

    /// Where a diagram's code references (from an answer written at `since_ms`) are now,
    /// following edits made since. `None` when that turn has no snapshot. Blocking (runs git).
    pub fn trace_lines(
        &self,
        thread_id: String,
        since_ms: i64,
        ranges: Vec<LineRange>,
    ) -> FfiResult<Option<Vec<TracedRange>>> {
        let ranges: Vec<(String, u32, u32)> = ranges
            .into_iter()
            .map(|r| (r.path, r.start_line, r.end_line))
            .collect();
        Ok(self
            .agents
            .trace_lines(&thread_id, since_ms, &ranges)?
            .map(|mapped| mapped.into_iter().map(Into::into).collect()))
    }

    /// Restore files a turn changed (all, or `paths`). Returns the reverted paths. Blocking.
    pub fn revert_checkpoint(
        &self,
        thread_id: String,
        item_id: String,
        paths: Option<Vec<String>>,
    ) -> FfiResult<Vec<String>> {
        Ok(self.agents.revert_checkpoint(&thread_id, &item_id, paths)?)
    }

    // ---- Run panel ----------------------------------------------------------------------

    /// Run a shell command in the project folder; returns the run id. Output streams through
    /// the agent listener as `RunOutput` / `RunFinished`.
    pub fn start_run(&self, project_id: String, command: String) -> FfiResult<String> {
        Ok(self.agents.start_run(&project_id, &command)?)
    }

    pub fn stop_run(&self, run_id: String) {
        self.agents.stop_run(&run_id);
    }

    /// Stop all agent processes (call on app quit).
    pub fn shutdown_agents(&self) {
        self.agents.shutdown();
    }
}
