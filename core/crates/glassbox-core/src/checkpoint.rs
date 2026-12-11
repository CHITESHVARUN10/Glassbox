//! Edit checkpoints: snapshots of a project's files taken around every agent turn, so any change
//! an agent makes can be reviewed as a diff and reverted, even when it was auto-approved.
//!
//! Snapshots live in a *shadow* git repository per project, kept in Glassbox's data folder
//! (`<data>/checkpoints/<project id>.git`) with the project folder as its work tree. The
//! project's own `.git` (if any) is never touched, and projects without git work too. Git
//! stores identical files once, and its index makes repeat snapshots cheap. `.gitignore` rules
//! are honoured, plus a few heavy folders (`node_modules`, virtualenvs, build output).

use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

use crate::{CoreError, Result};

/// Folders that are never snapshotted, on top of the project's ignore files.
const DEFAULT_EXCLUDES: &str = "\
# Added by Glassbox: never snapshot these.
.git/
node_modules/
.venv/
venv/
__pycache__/
.build/
DerivedData/
Pods/
.gradle/
.next/
.turbo/
/target/
.DS_Store
";

/// Files bigger than this aren't snapshotted (videos, databases, model weights that aren't
/// gitignored): copying and compressing them around every turn would make turns slow and the
/// shadow repository huge.
pub const MAX_SNAPSHOT_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// Heads the list of too-large files Glassbox keeps in the shadow repo's `info/exclude`.
const LARGE_FILES_HEADER: &str = "# Added by Glassbox: too large to snapshot.";

/// How a file changed between two snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

/// One file that differs between two snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// Project-relative path.
    pub path: String,
    pub kind: ChangeKind,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
}

/// A changed stretch of a file between a snapshot and now (`git diff -U0` hunk), 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineHunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
}

/// How a range of lines fared since a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeDrift {
    /// Same lines, same place.
    Unchanged,
    /// Same lines, shifted by edits above them.
    Moved,
    /// Some of the lines were edited; the range is where they are now.
    Edited,
    /// All of the lines were deleted; the range is where they used to be.
    Removed,
}

/// Where a snapshot's lines `start…end` are now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MappedRange {
    pub start: u32,
    pub end: u32,
    pub drift: RangeDrift,
}

enum LineFate {
    At(u32),
    /// Inside a hunk that replaced it with `new_start…new_start + new_count - 1`.
    Changed {
        new_start: u32,
        new_count: u32,
    },
}

fn map_line(hunks: &[LineHunk], line: u32) -> LineFate {
    let mut shift: i64 = 0;
    for hunk in hunks {
        if hunk.old_count == 0 {
            // Pure insertion after `old_start`.
            if line > hunk.old_start {
                shift += hunk.new_count as i64;
                continue;
            }
            break;
        }
        let old_end = hunk.old_start + hunk.old_count - 1;
        if line < hunk.old_start {
            break;
        }
        if line <= old_end {
            return LineFate::Changed {
                new_start: hunk.new_start,
                new_count: hunk.new_count,
            };
        }
        shift += hunk.new_count as i64 - hunk.old_count as i64;
    }
    LineFate::At((line as i64 + shift).max(1) as u32)
}

/// Map a snapshot's line range through the hunks that changed the file since.
pub fn map_range(hunks: &[LineHunk], start: u32, end: u32) -> MappedRange {
    let end = end.max(start);
    let mut moved = false;
    let mut changed = false;
    let mut survived = false;
    for line in start..=end {
        match map_line(hunks, line) {
            LineFate::At(new) => {
                survived = true;
                moved |= new != line;
            }
            LineFate::Changed { new_count, .. } => {
                changed = true;
                survived |= new_count > 0;
            }
        }
    }
    let new_start = match map_line(hunks, start) {
        LineFate::At(new) => new,
        // A deletion's `new_start` is the line before the gap.
        LineFate::Changed {
            new_start,
            new_count,
        } => {
            if new_count == 0 {
                new_start + 1
            } else {
                new_start
            }
        }
    };
    let new_end = match map_line(hunks, end) {
        LineFate::At(new) => new,
        LineFate::Changed {
            new_start,
            new_count,
        } => {
            if new_count == 0 {
                new_start
            } else {
                new_start + new_count - 1
            }
        }
    };
    let drift = if !changed {
        if moved {
            RangeDrift::Moved
        } else {
            RangeDrift::Unchanged
        }
    } else if survived {
        RangeDrift::Edited
    } else {
        RangeDrift::Removed
    };
    MappedRange {
        start: new_start.max(1),
        end: new_end.max(new_start).max(1),
        drift,
    }
}

/// Hunks of `git diff -U0` output.
fn parse_hunks(diff: &str) -> Vec<LineHunk> {
    let range = |text: &str| -> Option<(u32, u32)> {
        let (start, count) = text.split_once(',').unwrap_or((text, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    diff.lines()
        .filter_map(|line| {
            let header = line.strip_prefix("@@ -")?;
            let (old, rest) = header.split_once(" +")?;
            let new = rest.split(' ').next()?;
            let (old_start, old_count) = range(old)?;
            let (new_start, new_count) = range(new)?;
            Some(LineHunk {
                old_start,
                old_count,
                new_start,
                new_count,
            })
        })
        .collect()
}

/// Shadow-git snapshots for every project.
pub struct Checkpoints {
    dir: PathBuf,
    /// Git isn't safe to run concurrently on one repository (index.lock), so each project's
    /// shadow repo has its own lock; different projects don't wait for each other.
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl Checkpoints {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            dir: data_dir.as_ref().join("checkpoints"),
            locks: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self, project_id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(locks.entry(project_id.to_owned()).or_default())
    }

    /// Delete a project's snapshots (when it's removed from Glassbox).
    pub fn remove(&self, project_id: &str) -> Result<()> {
        let lock = self.lock(project_id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        remove_repo(&self.dir, project_id)?;
        self.locks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(project_id);
        Ok(())
    }

    /// Snapshot the project's files. Returns the snapshot id (a commit hash).
    pub fn snapshot(&self, project_id: &str, root: &Path, label: &str) -> Result<String> {
        let lock = self.lock(project_id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let repo = self.repo(project_id, root)?;
        if let Err(error) = repo.exclude_large_files() {
            tracing::debug!(%error, "checking for large files failed");
        }
        repo.run(&["add", "--all", "--ignore-errors", "--", "."], None)
            .or_else(|error| {
                // `--ignore-errors` still exits non-zero when some files couldn't be read;
                // whatever could be added is staged, which is what we want.
                tracing::debug!(%error, "checkpoint add reported errors");
                Ok::<_, CoreError>(String::new())
            })?;
        repo.run(
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "--no-verify",
                "--no-gpg-sign",
                "-m",
                label,
            ],
            None,
        )?;
        let id = repo.run(&["rev-parse", "HEAD"], None)?.trim().to_owned();
        // Pack loose objects now and then: repeated versions of a file delta-compress well.
        // Every snapshot stays reachable from the branch, so nothing is lost.
        if let Err(error) = repo.run(
            &[
                "-c",
                "gc.auto=2000",
                "-c",
                "gc.autoDetach=false",
                "gc",
                "--auto",
                "--quiet",
            ],
            None,
        ) {
            tracing::debug!(%error, "checkpoint gc failed");
        }
        Ok(id)
    }

    /// Files that differ between two snapshots.
    pub fn changes(
        &self,
        project_id: &str,
        root: &Path,
        from: &str,
        to: &str,
    ) -> Result<Vec<ChangedFile>> {
        let lock = self.lock(project_id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let repo = self.repo(project_id, root)?;
        let statuses = repo.run(
            &["diff", "--name-status", "--no-renames", "-z", from, to],
            None,
        )?;
        let numstat = repo.run(&["diff", "--numstat", "--no-renames", "-z", from, to], None)?;

        let mut files = Vec::new();
        let mut fields = statuses.split('\0').filter(|f| !f.is_empty());
        while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
            let kind = match status.chars().next() {
                Some('A') => ChangeKind::Added,
                Some('D') => ChangeKind::Deleted,
                _ => ChangeKind::Modified,
            };
            files.push(ChangedFile {
                path: path.to_owned(),
                kind,
                additions: 0,
                deletions: 0,
                binary: false,
            });
        }
        // numstat -z: "added\tdeleted\tpath\0" ("-\t-\t" for binary files).
        for record in numstat.split('\0').filter(|r| !r.is_empty()) {
            let mut parts = record.splitn(3, '\t');
            let (Some(added), Some(deleted), Some(path)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if let Some(file) = files.iter_mut().find(|f| f.path == path) {
                file.binary = added == "-";
                file.additions = added.parse().unwrap_or(0);
                file.deletions = deleted.parse().unwrap_or(0);
            }
        }
        Ok(files)
    }

    /// Unified diff between two snapshots, optionally for one file.
    pub fn diff(
        &self,
        project_id: &str,
        root: &Path,
        from: &str,
        to: &str,
        path: Option<&str>,
    ) -> Result<String> {
        let lock = self.lock(project_id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let repo = self.repo(project_id, root)?;
        let mut args = vec![
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            "--unified=3",
            from,
            to,
            "--",
        ];
        if let Some(path) = path {
            args.push(path);
        }
        repo.run(&args, None)
    }

    /// The snapshot taken when the agent turn running at `time_secs` ended: the first "After
    /// agent turn" snapshot from then on. `None` when there isn't one (yet).
    pub fn snapshot_after(
        &self,
        project_id: &str,
        root: &Path,
        time_secs: i64,
    ) -> Result<Option<String>> {
        let lock = self.lock(project_id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let repo = self.repo(project_id, root)?;
        let since = format!("--since=@{}", time_secs.max(0));
        let Ok(log) = repo.run(&["log", "--reverse", "--format=%H%x00%s", &since], None) else {
            // No commits yet.
            return Ok(None);
        };
        Ok(log.lines().find_map(|line| {
            let (id, subject) = line.split_once('\0')?;
            (subject == "After agent turn").then(|| id.to_owned())
        }))
    }

    /// How `path` changed between `snapshot` and the files now, as `-U0` hunks.
    pub fn line_changes(
        &self,
        project_id: &str,
        root: &Path,
        snapshot: &str,
        path: &str,
    ) -> Result<Vec<LineHunk>> {
        crate::fs::resolve_lexical(root, path)?;
        if !snapshot.chars().all(|c| c.is_ascii_hexdigit()) || snapshot.is_empty() {
            return Err(CoreError::Checkpoint(format!("bad snapshot id {snapshot}")));
        }
        let lock = self.lock(project_id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let repo = self.repo(project_id, root)?;
        let diff = repo.run(
            &[
                "diff",
                "-U0",
                "--no-color",
                "--no-ext-diff",
                "--no-renames",
                snapshot,
                "--",
                path,
            ],
            None,
        )?;
        Ok(parse_hunks(&diff))
    }

    /// Put the files that changed between `from` and `to` back the way they were at `from`
    /// (all of them, or just `paths`). Files created in between are deleted. Returns the
    /// paths that were restored.
    pub fn restore(
        &self,
        project_id: &str,
        root: &Path,
        from: &str,
        to: &str,
        paths: Option<&[String]>,
    ) -> Result<Vec<String>> {
        let changed = self.changes(project_id, root, from, to)?;
        let lock = self.lock(project_id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let repo = self.repo(project_id, root)?;
        let selected: Vec<&ChangedFile> = changed
            .iter()
            .filter(|f| paths.is_none_or(|p| p.iter().any(|x| x == &f.path)))
            .collect();

        let mut restored = Vec::new();
        let mut checkout = Vec::new();
        for file in &selected {
            let absolute = crate::fs::resolve_lexical(root, &file.path)?;
            if file.kind == ChangeKind::Added {
                match std::fs::remove_file(&absolute) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
                remove_empty_parents(root, &absolute);
            } else {
                checkout.push(file.path.as_str());
            }
            restored.push(file.path.clone());
        }
        if !checkout.is_empty() {
            // Paths go through stdin so any number of them (with any characters) works.
            let mut list = String::new();
            for path in &checkout {
                list.push_str(path);
                list.push('\0');
            }
            repo.run(
                &[
                    "checkout",
                    from,
                    "--pathspec-from-file=-",
                    "--pathspec-file-nul",
                ],
                Some(&list),
            )?;
        }
        Ok(restored)
    }

    /// The shadow repository for a project, created on first use.
    fn repo(&self, project_id: &str, root: &Path) -> Result<ShadowRepo> {
        if project_id.is_empty() || !project_id.chars().all(|c| c.is_alphanumeric() || c == '-') {
            return Err(CoreError::UnknownProject(project_id.to_owned()));
        }
        let git_dir = self.dir.join(format!("{project_id}.git"));
        let repo = ShadowRepo {
            git_dir: git_dir.clone(),
            work_tree: root.to_path_buf(),
        };
        if !git_dir.join("HEAD").exists() {
            std::fs::create_dir_all(&self.dir)?;
            let output = Command::new("git")
                .arg("--git-dir")
                .arg(&git_dir)
                .arg("--work-tree")
                .arg(root)
                .args(["init", "--quiet", "--initial-branch=checkpoints"])
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .stdin(Stdio::null())
                .output()
                .map_err(|_| CoreError::GitUnavailable)?;
            if !output.status.success() {
                return Err(CoreError::Checkpoint(
                    String::from_utf8_lossy(&output.stderr).trim().to_owned(),
                ));
            }
            let info = git_dir.join("info");
            std::fs::create_dir_all(&info)?;
            std::fs::write(info.join("exclude"), DEFAULT_EXCLUDES)?;
        }
        Ok(repo)
    }
}

/// Delete the shadow repository for `project_id` under `checkpoints_dir`, if there is one.
fn remove_repo(checkpoints_dir: &Path, project_id: &str) -> Result<()> {
    if project_id.is_empty() || !project_id.chars().all(|c| c.is_alphanumeric() || c == '-') {
        return Err(CoreError::UnknownProject(project_id.to_owned()));
    }
    match std::fs::remove_dir_all(checkpoints_dir.join(format!("{project_id}.git"))) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Delete a project's snapshots given Glassbox's data folder (see [`Checkpoints::remove`]).
pub fn remove_project_snapshots(data_dir: &Path, project_id: &str) -> Result<()> {
    remove_repo(&data_dir.join("checkpoints"), project_id)
}

/// `path` as an anchored, literal gitignore pattern.
fn ignore_pattern(path: &str) -> String {
    let mut pattern = String::from("/");
    for c in path.chars() {
        if "\\*?[".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    // Trailing spaces are dropped unless escaped.
    let spaces = pattern.len() - pattern.trim_end_matches(' ').len();
    if spaces > 0 {
        pattern.truncate(pattern.len() - spaces);
        pattern.push_str(&"\\ ".repeat(spaces));
    }
    pattern
}

/// The path an [`ignore_pattern`] matches.
fn pattern_path(pattern: &str) -> String {
    let mut path = String::new();
    let mut chars = pattern.strip_prefix('/').unwrap_or(pattern).chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => path.extend(chars.next()),
            c => path.push(c),
        }
    }
    path
}

/// Remove directories left empty after deleting a file, up to (not including) the root.
fn remove_empty_parents(root: &Path, file: &Path) {
    let mut dir = file.parent();
    while let Some(current) = dir {
        if current == root || !current.starts_with(root) {
            break;
        }
        if std::fs::remove_dir(current).is_err() {
            break;
        }
        dir = current.parent();
    }
}

struct ShadowRepo {
    git_dir: PathBuf,
    work_tree: PathBuf,
}

impl ShadowRepo {
    /// Keep files over [`MAX_SNAPSHOT_FILE_BYTES`] out of snapshots: list them in
    /// `info/exclude` (re-checked every time, so a file that shrinks comes back) and stop
    /// tracking any that were snapshotted before they grew.
    fn exclude_large_files(&self) -> Result<()> {
        let exclude = self.git_dir.join("info").join("exclude");
        let current = std::fs::read_to_string(&exclude).unwrap_or_default();
        let previous: Vec<String> = current
            .split_once(LARGE_FILES_HEADER)
            .map(|(_, list)| {
                list.lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(pattern_path)
                    .collect()
            })
            .unwrap_or_default();
        let listed = self.run(
            &[
                "ls-files",
                "-z",
                "--others",
                "--modified",
                "--exclude-standard",
            ],
            None,
        )?;
        let mut large: Vec<String> = listed
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .chain(previous.iter().cloned())
            .filter(|path| !path.contains('\n'))
            .filter(|path| {
                std::fs::symlink_metadata(self.work_tree.join(path))
                    .is_ok_and(|m| m.is_file() && m.len() > MAX_SNAPSHOT_FILE_BYTES)
            })
            .collect();
        large.sort();
        large.dedup();
        if large == previous {
            return Ok(());
        }
        let mut contents = DEFAULT_EXCLUDES.to_owned();
        if !large.is_empty() {
            contents.push_str(LARGE_FILES_HEADER);
            contents.push('\n');
            for path in &large {
                contents.push_str(&ignore_pattern(path));
                contents.push('\n');
            }
        }
        std::fs::create_dir_all(self.git_dir.join("info"))?;
        std::fs::write(&exclude, contents)?;
        if !large.is_empty() {
            let mut list = large.join("\0");
            list.push('\0');
            self.run(
                &[
                    "rm",
                    "--cached",
                    "--quiet",
                    "--ignore-unmatch",
                    "--pathspec-from-file=-",
                    "--pathspec-file-nul",
                ],
                Some(&list),
            )?;
        }
        Ok(())
    }

    fn run(&self, args: &[&str], stdin: Option<&str>) -> Result<String> {
        let mut command = Command::new("git");
        command
            .arg("--git-dir")
            .arg(&self.git_dir)
            .arg("--work-tree")
            .arg(&self.work_tree)
            .arg("--literal-pathspecs")
            // Make snapshots independent of the user's git setup.
            .args([
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.safecrlf=false",
                "-c",
                "core.quotepath=false",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "gc.auto=0",
                "-c",
                "advice.addEmbeddedRepo=false",
                "-c",
                "user.name=Glassbox",
                "-c",
                "user.email=checkpoints@glassbox.invalid",
            ])
            .args(args)
            .current_dir(&self.work_tree)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        let mut child = command.spawn().map_err(|_| CoreError::GitUnavailable)?;
        if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
            pipe.write_all(input.as_bytes())?;
        }
        let output = child.wait_with_output()?;
        if !output.status.success() {
            return Err(CoreError::Checkpoint(
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, tempfile::TempDir, Checkpoints) {
        let data = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let checkpoints = Checkpoints::new(data.path());
        (data, project, checkpoints)
    }

    #[test]
    fn large_files_are_left_out_and_come_back_when_small() {
        let (data, project, checkpoints) = setup();
        let root = project.path().canonicalize().unwrap();
        std::fs::write(root.join("small.txt"), "hi\n").unwrap();
        std::fs::write(root.join("weights [v1].bin"), "tiny\n").unwrap();
        let first = checkpoints.snapshot("p2", &root, "first").unwrap();

        // The tracked file grows past the limit and a big untracked one appears.
        let grow = |name: &str| {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(root.join(name))
                .unwrap();
            file.set_len(MAX_SNAPSHOT_FILE_BYTES + 1).unwrap();
        };
        grow("weights [v1].bin");
        grow("video.mp4");
        let second = checkpoints.snapshot("p2", &root, "second").unwrap();
        let changes = checkpoints.changes("p2", &root, &first, &second).unwrap();
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0].path, "weights [v1].bin");
        assert_eq!(changes[0].kind, ChangeKind::Deleted);

        // Shrunk again: snapshotted again.
        std::fs::write(root.join("video.mp4"), "short\n").unwrap();
        let third = checkpoints.snapshot("p2", &root, "third").unwrap();
        let changes = checkpoints.changes("p2", &root, &second, &third).unwrap();
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0].path, "video.mp4");

        assert!(data.path().join("checkpoints/p2.git").exists());
        checkpoints.remove("p2").unwrap();
        assert!(!data.path().join("checkpoints/p2.git").exists());
        checkpoints.remove("p2").unwrap();
        assert!(checkpoints.remove("../x").is_err());
    }

    #[test]
    fn ranges_follow_edits() {
        let hunks = parse_hunks(
            "diff --git a/x b/x\n@@ -2,0 +3,2 @@ fn\n+a\n+b\n@@ -10,2 +12,3 @@\n-x\n@@ -20,3 +22,0 @@\n",
        );
        assert_eq!(hunks.len(), 3);
        assert_eq!(
            hunks[0],
            LineHunk {
                old_start: 2,
                old_count: 0,
                new_start: 3,
                new_count: 2
            }
        );
        let mapped = |s, e| map_range(&hunks, s, e);
        // Above every change.
        assert_eq!(
            mapped(1, 2),
            MappedRange {
                start: 1,
                end: 2,
                drift: RangeDrift::Unchanged
            }
        );
        // Below the insertion: shifted by two.
        assert_eq!(
            mapped(4, 6),
            MappedRange {
                start: 6,
                end: 8,
                drift: RangeDrift::Moved
            }
        );
        // Overlapping the replaced lines 10–11 (now 12–14).
        assert_eq!(
            mapped(8, 11),
            MappedRange {
                start: 10,
                end: 14,
                drift: RangeDrift::Edited
            }
        );
        // Entirely deleted (20–22): where they were.
        assert_eq!(mapped(20, 22).drift, RangeDrift::Removed);
        assert_eq!(mapped(20, 22).start, 23);
        // After everything: +2, +1, -3.
        assert_eq!(
            mapped(30, 31),
            MappedRange {
                start: 30,
                end: 31,
                drift: RangeDrift::Unchanged
            }
        );
        assert_eq!(
            mapped(25, 25),
            MappedRange {
                start: 25,
                end: 25,
                drift: RangeDrift::Unchanged
            }
        );
        assert_eq!(
            mapped(15, 15),
            MappedRange {
                start: 18,
                end: 18,
                drift: RangeDrift::Moved
            }
        );
    }

    #[test]
    fn finds_the_snapshot_after_a_turn_and_maps_lines() {
        let (_data, project, checkpoints) = setup();
        let root = project.path().canonicalize().unwrap();
        let lines: Vec<String> = (1..=10).map(|i| format!("line {i}")).collect();
        std::fs::write(root.join("a.txt"), lines.join("\n") + "\n").unwrap();
        let start = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        assert_eq!(
            checkpoints.snapshot_after("p3", &root, start).unwrap(),
            None
        );
        checkpoints
            .snapshot("p3", &root, "Before agent turn")
            .unwrap();
        let after = checkpoints
            .snapshot("p3", &root, "After agent turn")
            .unwrap();
        assert_eq!(
            checkpoints
                .snapshot_after("p3", &root, start)
                .unwrap()
                .as_deref(),
            Some(after.as_str())
        );
        // Two lines added at the top since.
        std::fs::write(
            root.join("a.txt"),
            format!("new 1\nnew 2\n{}\n", lines.join("\n")),
        )
        .unwrap();
        let hunks = checkpoints
            .line_changes("p3", &root, &after, "a.txt")
            .unwrap();
        assert_eq!(
            map_range(&hunks, 5, 7),
            MappedRange {
                start: 7,
                end: 9,
                drift: RangeDrift::Moved
            }
        );
        assert!(
            checkpoints
                .line_changes("p3", &root, &after, "../x")
                .is_err()
        );
        assert!(
            checkpoints
                .line_changes("p3", &root, "HEAD; rm", "a.txt")
                .is_err()
        );
    }

    #[test]
    fn ignore_patterns_round_trip() {
        for path in ["a/b.txt", "we*ird?[1].bin", "back\\slash", "trailing  "] {
            assert_eq!(pattern_path(&ignore_pattern(path)), path);
        }
        assert_eq!(ignore_pattern("a[1].bin"), "/a\\[1].bin");
    }

    #[test]
    fn snapshot_diff_and_restore() {
        let (_data, project, checkpoints) = setup();
        let root = project.path().canonicalize().unwrap();
        std::fs::write(root.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(root.join("gone.txt"), "bye\n").unwrap();
        std::fs::create_dir(root.join("node_modules")).unwrap();
        std::fs::write(root.join("node_modules/x.js"), "big").unwrap();

        let before = checkpoints.snapshot("p1", &root, "before").unwrap();
        std::fs::write(root.join("a.txt"), "one\nTWO\nthree\n").unwrap();
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        std::fs::create_dir_all(root.join("src/new")).unwrap();
        std::fs::write(root.join("src/new/b.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("node_modules/x.js"), "changed").unwrap();
        let after = checkpoints.snapshot("p1", &root, "after").unwrap();
        assert!(
            !root.join(".git").exists(),
            "the project folder gets no .git"
        );

        let mut changes = checkpoints.changes("p1", &root, &before, &after).unwrap();
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        let summary: Vec<_> = changes
            .iter()
            .map(|c| (c.path.as_str(), c.kind, c.additions, c.deletions))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("a.txt", ChangeKind::Modified, 2, 1),
                ("gone.txt", ChangeKind::Deleted, 0, 1),
                ("src/new/b.rs", ChangeKind::Added, 1, 0),
            ]
        );

        let diff = checkpoints
            .diff("p1", &root, &before, &after, Some("a.txt"))
            .unwrap();
        assert!(diff.contains("-two") && diff.contains("+TWO"), "{diff}");

        // Revert one file, then the rest.
        let restored = checkpoints
            .restore("p1", &root, &before, &after, Some(&["a.txt".to_owned()]))
            .unwrap();
        assert_eq!(restored, vec!["a.txt"]);
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "one\ntwo\n"
        );
        assert!(root.join("src/new/b.rs").exists());

        checkpoints
            .restore("p1", &root, &before, &after, None)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("gone.txt")).unwrap(),
            "bye\n"
        );
        assert!(!root.join("src").exists(), "empty folders are cleaned up");
        // Ignored folders are left alone.
        assert_eq!(
            std::fs::read_to_string(root.join("node_modules/x.js")).unwrap(),
            "changed"
        );
    }

    #[test]
    fn no_changes_and_project_git_untouched() {
        let (_data, project, checkpoints) = setup();
        let root = project.path().canonicalize().unwrap();
        std::fs::create_dir(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(root.join("main.py"), "print(1)\n").unwrap();
        let a = checkpoints.snapshot("p2", &root, "a").unwrap();
        let b = checkpoints.snapshot("p2", &root, "b").unwrap();
        assert!(checkpoints.changes("p2", &root, &a, &b).unwrap().is_empty());
        assert_eq!(
            std::fs::read_to_string(root.join(".git/HEAD")).unwrap(),
            "ref: refs/heads/main\n"
        );
        assert!(checkpoints.snapshot("../evil", &root, "x").is_err());
    }
}
