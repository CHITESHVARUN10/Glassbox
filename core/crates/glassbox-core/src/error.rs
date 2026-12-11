use std::path::PathBuf;

/// Every error the core engine can produce.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("path does not exist: {}", .0.display())]
    NotFound(PathBuf),

    #[error("not a directory: {}", .0.display())]
    NotADirectory(PathBuf),

    #[error("path is outside the project root: {0}")]
    PathOutsideProject(String),

    #[error("unknown project: {0}")]
    UnknownProject(String),

    #[error("invalid repository URL: {0}")]
    InvalidRepositoryUrl(String),

    #[error("destination already exists: {}", .0.display())]
    DestinationExists(PathBuf),

    #[error("git is not installed or not on PATH")]
    GitUnavailable,

    #[error("git: {0}")]
    Git(String),

    #[error("checkpoint failed: {0}")]
    Checkpoint(String),

    #[error("git clone failed: {0}")]
    CloneFailed(String),

    #[error("file is too large to open ({size} bytes; limit is {limit} bytes)")]
    FileTooLarge { size: u64, limit: u64 },

    #[error("file is not valid UTF-8 text")]
    BinaryFile,

    #[error("syntax highlighting failed: {0}")]
    Highlight(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
}

pub type Result<T> = std::result::Result<T, CoreError>;
