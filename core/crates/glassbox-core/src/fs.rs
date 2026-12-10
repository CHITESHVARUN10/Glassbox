//! File system access scoped to a project root.
//!
//! All paths crossing this API are *relative to the project root*, use `/` as the separator,
//! and may not escape the root (no absolute paths, no `..`).

use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

use crate::{CoreError, Result, language::Language};

/// Files above this size are refused by [`read_text_file`] by default.
pub const DEFAULT_MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// Names that are never shown in the file tree, even when not gitignored.
const ALWAYS_HIDDEN: &[&str] = &[".git", ".DS_Store", ".hg", ".svn"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    /// Path relative to the project root, `/`-separated.
    pub relative_path: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub language: Option<Language>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFile {
    pub relative_path: String,
    pub text: String,
    pub language: Option<Language>,
    pub size: u64,
}

/// Resolve a root-relative path to an absolute one, rejecting anything that could escape.
pub fn resolve(root: &Path, relative: &str) -> Result<PathBuf> {
    let rel = Path::new(relative);
    let mut out = root.to_path_buf();
    for component in rel.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::PathOutsideProject(relative.to_owned()));
            }
        }
    }
    Ok(out)
}

fn relative_string(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .filter_map(|c| match c {
            Component::Normal(p) => Some(p.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// List the immediate children of `relative_dir` (use `""` for the root).
///
/// Respects `.gitignore`, `.ignore`, global git excludes and `.git/info/exclude`, even when the
/// folder is not a git repository. Directories come first, then files, each sorted
/// case-insensitively.
pub fn list_dir(root: &Path, relative_dir: &str) -> Result<Vec<DirEntry>> {
    let dir = resolve(root, relative_dir)?;
    if !dir.exists() {
        return Err(CoreError::NotFound(dir));
    }
    if !dir.is_dir() {
        return Err(CoreError::NotADirectory(dir));
    }

    let walker = ignore::WalkBuilder::new(&dir)
        .max_depth(Some(1))
        .hidden(false)
        .parents(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|e| {
            e.file_name()
                .to_str()
                .is_none_or(|n| !ALWAYS_HIDDEN.contains(&n))
        })
        .build();

    let mut entries = Vec::new();
    for result in walker {
        let entry = match result {
            Ok(entry) => entry,
            Err(error) => {
                tracing::warn!(%error, "skipping unreadable entry");
                continue;
            }
        };
        if entry.depth() == 0 {
            continue;
        }
        let path = entry.path();
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        let kind = if file_type.is_symlink() {
            // Treat symlinks to directories as directories so they can be expanded.
            if path.is_dir() {
                EntryKind::Directory
            } else {
                EntryKind::Symlink
            }
        } else if file_type.is_dir() {
            EntryKind::Directory
        } else {
            EntryKind::File
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let size = match kind {
            EntryKind::Directory => None,
            _ => entry.metadata().ok().map(|m| m.len()),
        };
        let language = match kind {
            EntryKind::Directory => None,
            _ => Language::from_path(path),
        };
        entries.push(DirEntry {
            relative_path: relative_string(root, path),
            name,
            kind,
            size,
            language,
        });
    }

    entries.sort_by(|a, b| {
        let a_dir = a.kind == EntryKind::Directory;
        let b_dir = b.kind == EntryKind::Directory;
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

/// Read a UTF-8 text file. Fails with [`CoreError::BinaryFile`] for binary or non-UTF-8 data
/// and [`CoreError::FileTooLarge`] above `max_bytes`.
pub fn read_text_file(root: &Path, relative: &str, max_bytes: u64) -> Result<TextFile> {
    let path = resolve(root, relative)?;
    let metadata = fs::metadata(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => CoreError::NotFound(path.clone()),
        _ => CoreError::Io(e),
    })?;
    if metadata.is_dir() {
        return Err(CoreError::NotADirectory(path));
    }
    let size = metadata.len();
    if size > max_bytes {
        return Err(CoreError::FileTooLarge {
            size,
            limit: max_bytes,
        });
    }
    let bytes = fs::read(&path)?;
    let sniff = &bytes[..bytes.len().min(8192)];
    if sniff.contains(&0) {
        return Err(CoreError::BinaryFile);
    }
    let text = String::from_utf8(bytes).map_err(|_| CoreError::BinaryFile)?;
    Ok(TextFile {
        relative_path: relative_string(root, &path),
        language: Language::from_path(&path),
        text,
        size,
    })
}

/// Atomically write `text` to a file (write to a temp file, then rename), preserving the
/// original file's permissions. Parent directories are created if needed.
pub fn write_text_file(root: &Path, relative: &str, text: &str) -> Result<()> {
    let path = resolve(root, relative)?;
    if path == root {
        return Err(CoreError::PathOutsideProject(relative.to_owned()));
    }
    let parent = path.parent().unwrap_or(root);
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = parent.join(format!(
        ".{file_name}.glassbox-{}.tmp",
        uuid::Uuid::new_v4()
    ));

    let result = (|| -> Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        if let Ok(original) = fs::metadata(&path) {
            fs::set_permissions(&tmp, original.permissions())?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/nested")).unwrap();
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("src/nested/a.py"), "x = 1\n").unwrap();
        fs::write(root.join("README.md"), "# hi\n").unwrap();
        fs::write(root.join("Zeta.txt"), "z").unwrap();
        fs::write(root.join("debug.log"), "noise").unwrap();
        dir
    }

    #[test]
    fn lists_root_respecting_gitignore() {
        let dir = project();
        let names: Vec<_> = list_dir(dir.path(), "")
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, vec!["src", ".gitignore", "README.md", "Zeta.txt"]);
    }

    #[test]
    fn lists_nested_dir_with_relative_paths() {
        let dir = project();
        let entries = list_dir(dir.path(), "src").unwrap();
        assert_eq!(entries[0].relative_path, "src/nested");
        assert_eq!(entries[0].kind, EntryKind::Directory);
        assert_eq!(entries[1].relative_path, "src/main.rs");
        assert_eq!(entries[1].language, Some(Language::Rust));
    }

    #[test]
    fn rejects_escaping_paths() {
        let dir = project();
        assert!(matches!(
            list_dir(dir.path(), "../"),
            Err(CoreError::PathOutsideProject(_))
        ));
        assert!(matches!(
            read_text_file(dir.path(), "/etc/passwd", DEFAULT_MAX_FILE_BYTES),
            Err(CoreError::PathOutsideProject(_))
        ));
    }

    #[test]
    fn reads_and_writes_text() {
        let dir = project();
        write_text_file(dir.path(), "src/main.rs", "fn main() { 1; }\n").unwrap();
        let file = read_text_file(dir.path(), "src/main.rs", DEFAULT_MAX_FILE_BYTES).unwrap();
        assert_eq!(file.text, "fn main() { 1; }\n");
        assert_eq!(file.language, Some(Language::Rust));

        write_text_file(dir.path(), "new/dir/file.go", "package x\n").unwrap();
        assert!(dir.path().join("new/dir/file.go").exists());
    }

    #[test]
    fn refuses_binary_and_large_files() {
        let dir = project();
        fs::write(dir.path().join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
        assert!(matches!(
            read_text_file(dir.path(), "bin.dat", DEFAULT_MAX_FILE_BYTES),
            Err(CoreError::BinaryFile)
        ));
        assert!(matches!(
            read_text_file(dir.path(), "README.md", 2),
            Err(CoreError::FileTooLarge { .. })
        ));
    }
}
