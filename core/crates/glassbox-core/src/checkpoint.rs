//! Edit checkpoints: snapshots of a project's files taken around every agent turn, so any change
//! an agent makes can be reviewed as a diff and reverted, even when it was auto-approved.
//!
//! Snapshots live in a *shadow* git repository per project, kept in Glassbox's data folder
//! (`<data>/checkpoints/<project id>.git`) with the project folder as its work tree. The
//! project's own `.git` (if any) is never touched, and projects without git work too. Git
//! stores identical files once, and its index makes repeat snapshots cheap. `.gitignore` rules
//! are honoured, plus a few heavy folders (`node_modules`, virtualenvs, build output).

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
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

/// Shadow-git snapshots for every project.
pub struct Checkpoints {
    dir: PathBuf,
    /// Git isn't safe to run concurrently on one repository (index.lock); snapshots are quick,
    /// so one lock for all projects keeps this simple.
    lock: Mutex<()>,
}

impl Checkpoints {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            dir: data_dir.as_ref().join("checkpoints"),
            lock: Mutex::new(()),
        }
    }

    /// Snapshot the project's files. Returns the snapshot id (a commit hash).
    pub fn snapshot(&self, project_id: &str, root: &Path, label: &str) -> Result<String> {
        let _guard = self.lock.lock().unwrap();
        let repo = self.repo(project_id, root)?;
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
        Ok(repo.run(&["rev-parse", "HEAD"], None)?.trim().to_owned())
    }

    /// Files that differ between two snapshots.
    pub fn changes(
        &self,
        project_id: &str,
        root: &Path,
        from: &str,
        to: &str,
    ) -> Result<Vec<ChangedFile>> {
        let _guard = self.lock.lock().unwrap();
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
        let _guard = self.lock.lock().unwrap();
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
        let _guard = self.lock.lock().unwrap();
        let repo = self.repo(project_id, root)?;
        let selected: Vec<&ChangedFile> = changed
            .iter()
            .filter(|f| paths.is_none_or(|p| p.iter().any(|x| x == &f.path)))
            .collect();

        let mut restored = Vec::new();
        let mut checkout = Vec::new();
        for file in &selected {
            let absolute = crate::fs::resolve(root, &file.path)?;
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
