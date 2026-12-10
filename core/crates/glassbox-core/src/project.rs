//! Project sources: local folders and git clones.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::{CoreError, Result};

/// What we learn about a folder when it is opened as a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInfo {
    pub name: String,
    /// Canonical absolute path.
    pub root: PathBuf,
    pub is_git_repo: bool,
}

/// Validate and canonicalize a folder chosen by the user.
pub fn inspect_folder(path: impl AsRef<Path>) -> Result<FolderInfo> {
    let path = path.as_ref();
    if !path.exists() {
        return Err(CoreError::NotFound(path.to_path_buf()));
    }
    let root = path.canonicalize()?;
    if !root.is_dir() {
        return Err(CoreError::NotADirectory(root));
    }
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    // `.git` is a directory normally, but a file for worktrees and submodules.
    let is_git_repo = root.join(".git").exists();
    Ok(FolderInfo {
        name,
        root,
        is_git_repo,
    })
}

/// Derive a folder name from a repository URL, e.g.
/// `https://github.com/user/repo.git` → `repo`, `git@github.com:user/repo` → `repo`.
pub fn repo_name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');
    let last = trimmed.rsplit(['/', ':']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    let valid = !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "-_.".contains(c));
    valid.then(|| name.to_owned())
}

/// Accepts `https://`, `http://`, `ssh://`, `git://`, `file://` and scp-style `user@host:path`.
pub fn is_valid_repository_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_whitespace) {
        return false;
    }
    let has_scheme = ["https://", "http://", "ssh://", "git://", "file://"]
        .iter()
        .any(|s| url.starts_with(s) && url.len() > s.len());
    let scp_style = url
        .split_once(':')
        .is_some_and(|(host, path)| host.contains('@') && !host.contains('/') && !path.is_empty());
    (has_scheme || scp_style) && repo_name_from_url(url).is_some()
}

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Clone `url` into `parent_dir/<repo-name>` using the system `git`, so the user's SSH keys and
/// credential helpers work. Interactive prompts are disabled (there's no terminal to answer
/// them). Returns the new repository's root.
pub fn clone_repository(url: &str, parent_dir: impl AsRef<Path>) -> Result<PathBuf> {
    let url = url.trim();
    if !is_valid_repository_url(url) {
        return Err(CoreError::InvalidRepositoryUrl(url.to_owned()));
    }
    let name =
        repo_name_from_url(url).ok_or_else(|| CoreError::InvalidRepositoryUrl(url.to_owned()))?;

    let parent = parent_dir.as_ref();
    if !parent.is_dir() {
        return Err(CoreError::NotADirectory(parent.to_path_buf()));
    }
    let destination = parent.join(&name);
    if destination.exists() {
        return Err(CoreError::DestinationExists(destination));
    }
    if !git_available() {
        return Err(CoreError::GitUnavailable);
    }

    let output = Command::new("git")
        .arg("clone")
        .arg("--")
        .arg(url)
        .arg(&destination)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .stdin(Stdio::null())
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("unknown error")
            .trim()
            .to_owned();
        return Err(CoreError::CloneFailed(message));
    }
    Ok(destination.canonicalize()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_urls() {
        assert_eq!(
            repo_name_from_url("https://github.com/a/Glassbox.git").as_deref(),
            Some("Glassbox")
        );
        assert_eq!(
            repo_name_from_url("https://github.com/a/repo/").as_deref(),
            Some("repo")
        );
        assert_eq!(
            repo_name_from_url("git@github.com:a/my-repo.git").as_deref(),
            Some("my-repo")
        );
        assert_eq!(
            repo_name_from_url("https://github.com/a/..").as_deref(),
            None
        );
    }

    #[test]
    fn validates_urls() {
        assert!(is_valid_repository_url("https://github.com/a/b.git"));
        assert!(is_valid_repository_url("git@github.com:a/b.git"));
        assert!(is_valid_repository_url("ssh://git@host/a/b"));
        assert!(!is_valid_repository_url("--upload-pack=evil"));
        assert!(!is_valid_repository_url("not a url"));
        assert!(!is_valid_repository_url("/local/path"));
    }

    #[test]
    fn inspects_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let info = inspect_folder(dir.path()).unwrap();
        assert!(info.is_git_repo);
        assert!(info.root.is_absolute());
        assert!(matches!(
            inspect_folder(dir.path().join("missing")),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn clones_local_repository() {
        if !git_available() {
            return;
        }
        let src = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let ok = Command::new("git")
                .args(args)
                .current_dir(src.path())
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?} failed");
        };
        run(&["init", "-q"]);
        std::fs::write(src.path().join("a.txt"), "a").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "init"]);

        let dest_parent = tempfile::tempdir().unwrap();
        let url = format!("file://{}", src.path().display());
        let cloned = clone_repository(&url, dest_parent.path()).unwrap();
        assert!(cloned.join("a.txt").exists());
        assert!(matches!(
            clone_repository(&url, dest_parent.path()),
            Err(CoreError::DestinationExists(_))
        ));
    }
}
