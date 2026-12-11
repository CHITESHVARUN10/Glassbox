//! Glassbox core engine.
//!
//! Pure Rust, with no FFI concerns. The `glassbox-ffi` crate wraps this crate for Swift.
//!
//! Modules:
//! - [`checkpoint`]: shadow-git snapshots around agent turns (diff + revert)
//! - [`project`]: opening local folders and cloning repositories
//! - [`fs`]: sandboxed, gitignore-aware file system access within a project root
//! - [`language`]: language detection
//! - [`highlight`]: tree-sitter based syntax highlighting (UTF-16 offsets for AppKit)
//! - [`issues`]: code locations in command output (errors, test failures, stack traces)
//! - [`diagram`]: the diagram scene format and its layout
//! - [`store`]: SQLite persistence (projects, agent threads, transcripts, command rules)
//! - [`vcs`]: read-only git history and diffs, for comparing commits

pub mod checkpoint;
pub mod diagram;
pub mod engine;
pub mod error;
pub mod fs;
pub mod highlight;
pub mod issues;
pub mod language;
pub mod project;
pub mod store;
pub mod vcs;

pub use engine::Engine;
pub use error::{CoreError, Result};
