//! Read-only git queries for comparing commits: history, the files that changed between two
//! revisions, and a file's text at a revision. Uses the `git` CLI (the project's own repo,
//! never modified).

use std::{path::Path, process::Command};

use crate::{CoreError, Result};

/// A commit in the project's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub author: String,
    /// Unix seconds (committer date).
    pub timestamp: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeStatus {
    Added,
    Deleted,
    Modified,
    Renamed,
}

/// One file that differs between two revisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    /// The previous path, for renames.
    pub old_path: Option<String>,
    pub status: ChangeStatus,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
}

/// The most recent commits on the current branch, newest first. Empty when the folder isn't a
/// git repository or has no commits.
pub fn commits(root: &Path, limit: u32) -> Result<Vec<Commit>> {
    if !is_repository(root) {
        return Ok(Vec::new());
    }
    let limit = limit.clamp(1, 500).to_string();
    let output = match git(
        root,
        &[
            "log",
            "-n",
            &limit,
            "--no-color",
            "--format=%H%x1f%h%x1f%s%x1f%an%x1f%ct%x1e",
        ],
    ) {
        Ok(output) => output,
        // A repository without commits.
        Err(CoreError::Git(message)) if message.contains("does not have any commits") => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    };
    Ok(output
        .split('\x1e')
        .filter_map(|record| {
            let mut fields = record.trim_matches('\n').split('\x1f');
            Some(Commit {
                sha: fields.next()?.to_owned(),
                short_sha: fields.next()?.to_owned(),
                subject: fields.next()?.to_owned(),
                author: fields.next()?.to_owned(),
                timestamp: fields.next()?.trim().parse().ok()?,
            })
        })
        .collect())
}

/// Files that differ between `from` and `to` (`None`: the working tree, uncommitted changes
/// included).
pub fn changed_files(root: &Path, from: &str, to: Option<&str>) -> Result<Vec<ChangedFile>> {
    let mut range = vec![revision(from)?];
    if let Some(to) = to {
        range.push(revision(to)?);
    }
    let mut status_args = vec!["diff", "--no-color", "-M", "--name-status", "-z"];
    status_args.extend(range.iter().map(String::as_str));
    let mut numstat_args = vec!["diff", "--no-color", "-M", "--numstat", "-z"];
    numstat_args.extend(range.iter().map(String::as_str));

    let statuses = git(root, &status_args)?;
    let numstat = git(root, &numstat_args)?;

    let mut files = Vec::new();
    let mut fields = statuses.split('\0').filter(|f| !f.is_empty());
    while let Some(code) = fields.next() {
        let (status, old_path, path) = match code.chars().next() {
            Some('R' | 'C') => {
                let old = fields.next().unwrap_or_default().to_owned();
                let new = fields.next().unwrap_or_default().to_owned();
                (ChangeStatus::Renamed, Some(old), new)
            }
            Some('A') => (
                ChangeStatus::Added,
                None,
                fields.next().unwrap_or_default().to_owned(),
            ),
            Some('D') => (
                ChangeStatus::Deleted,
                None,
                fields.next().unwrap_or_default().to_owned(),
            ),
            _ => (
                ChangeStatus::Modified,
                None,
                fields.next().unwrap_or_default().to_owned(),
            ),
        };
        if !path.is_empty() {
            files.push(ChangedFile {
                path,
                old_path,
                status,
                additions: 0,
                deletions: 0,
                binary: false,
            });
        }
    }

    // `--numstat -z`: "added\tdeleted\tpath\0", or for renames "added\tdeleted\t\0old\0new\0".
    let mut records = numstat.split('\0');
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        let mut parts = record.splitn(3, '\t');
        let (Some(added), Some(deleted), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            let _old = records.next();
            records.next().unwrap_or_default()
        } else {
            path
        };
        if let Some(file) = files.iter_mut().find(|f| f.path == path) {
            file.binary = added == "-";
            file.additions = added.parse().unwrap_or(0);
            file.deletions = deleted.parse().unwrap_or(0);
        }
    }
    Ok(files)
}

/// A file's text at a revision; `None` if it didn't exist there or isn't text.
pub fn file_at(root: &Path, rev: &str, path: &str) -> Result<Option<String>> {
    let rev = revision(rev)?;
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|p| p == "..") {
        return Err(CoreError::PathOutsideProject(path.to_owned()));
    }
    let output = Command::new("git")
        .args(["show", &format!("{rev}:{path}")])
        .current_dir(root)
        .output()
        .map_err(|_| CoreError::GitUnavailable)?;
    if !output.status.success() || output.stdout.len() > crate::fs::DEFAULT_MAX_FILE_BYTES as usize
    {
        return Ok(None);
    }
    Ok(String::from_utf8(output.stdout).ok())
}

pub fn is_repository(root: &Path) -> bool {
    Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(root)
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout.starts_with(b"true"))
}

/// Only commit ids (hex) are accepted, so a revision can never be read as an option.
fn revision(rev: &str) -> Result<String> {
    let rev = rev.trim();
    if (4..=64).contains(&rev.len()) && rev.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(rev.to_owned())
    } else {
        Err(CoreError::Git(format!("not a commit id: {rev}")))
    }
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .map_err(|_| CoreError::GitUnavailable)?;
    if !output.status.success() {
        return Err(CoreError::Git(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(root: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(root)
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
        assert!(status.status.success(), "{args:?}: {status:?}");
    }

    #[test]
    fn history_and_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(commits(root, 10).unwrap().is_empty());
        run(root, &["init", "-q"]);
        assert!(commits(root, 10).unwrap().is_empty());

        std::fs::write(root.join("a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(root.join("old.rs"), "fn keep() {}\nfn more() {}\n").unwrap();
        run(root, &["add", "."]);
        run(root, &["commit", "-qm", "First"]);
        std::fs::write(root.join("a.rs"), "fn a() {\n    b();\n}\n").unwrap();
        std::fs::write(root.join("b.rs"), "fn b() {}\n").unwrap();
        run(root, &["mv", "old.rs", "new.rs"]);
        run(root, &["add", "."]);
        run(root, &["commit", "-qm", "Second: call b"]);

        let history = commits(root, 10).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].subject, "Second: call b");
        assert_eq!(history[0].author, "Test");
        assert!(history[0].timestamp > 0);

        let files = changed_files(root, &history[1].sha, Some(&history[0].sha)).unwrap();
        let find = |p: &str| files.iter().find(|f| f.path == p).unwrap();
        assert_eq!(find("a.rs").status, ChangeStatus::Modified);
        assert_eq!((find("a.rs").additions, find("a.rs").deletions), (3, 1));
        assert_eq!(find("b.rs").status, ChangeStatus::Added);
        assert_eq!(find("new.rs").status, ChangeStatus::Renamed);
        assert_eq!(find("new.rs").old_path.as_deref(), Some("old.rs"));

        // Working tree.
        std::fs::write(root.join("b.rs"), "fn b() { todo!() }\n").unwrap();
        let files = changed_files(root, &history[0].sha, None).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "b.rs");

        assert_eq!(
            file_at(root, &history[1].sha, "a.rs").unwrap().as_deref(),
            Some("fn a() {}\n")
        );
        assert_eq!(file_at(root, &history[1].sha, "b.rs").unwrap(), None);
        assert!(file_at(root, &history[1].sha, "../x").is_err());
        assert!(changed_files(root, "--output=/tmp/x", None).is_err());
    }
}
