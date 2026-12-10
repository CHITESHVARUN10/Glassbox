//! Swift-facing API for Glassbox, generated with UniFFI.
//!
//! This crate is a thin translation layer: it owns no logic. Every type here mirrors a
//! `glassbox-core` type, so the core stays free of FFI concerns.

use std::sync::Arc;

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
    Internal { message: String },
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
            CoreError::Highlight(_) | CoreError::Io(_) | CoreError::Database(_) => {
                Self::Internal { message }
            }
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
}

#[uniffi::export]
impl GlassboxEngine {
    /// Open the engine with its data directory (created if missing).
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> FfiResult<Arc<Self>> {
        Ok(Arc::new(Self {
            inner: Engine::open(data_dir)?,
        }))
    }

    /// An engine with an in-memory database, for SwiftUI previews and tests.
    #[uniffi::constructor]
    pub fn in_memory() -> FfiResult<Arc<Self>> {
        Ok(Arc::new(Self {
            inner: Engine::in_memory()?,
        }))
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
}
