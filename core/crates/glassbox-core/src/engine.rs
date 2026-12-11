//! [`Engine`]: the single entry point the app talks to.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use crate::{
    CoreError, Result, checkpoint, fs,
    highlight::{self, HighlightSpan},
    language::Language,
    project,
    store::{NewProject, Project, Store},
    vcs,
};

const DATABASE_FILE: &str = "glassbox.sqlite3";

/// Owns persistent state and exposes project, file and highlighting operations.
///
/// `Engine` is `Send + Sync`. Blocking calls (cloning, file I/O) should run off the UI thread.
pub struct Engine {
    data_dir: PathBuf,
    store: Arc<Mutex<Store>>,
    /// Project roots by id. File operations look the root up on every call; this keeps them
    /// from queueing behind the database lock.
    roots: Mutex<HashMap<String, PathBuf>>,
    /// The in-memory engine's data folder is the shared temp folder: never delete in it.
    owns_data_dir: bool,
}

impl Engine {
    /// Open (or create) the engine's data directory, e.g.
    /// `~/Library/Application Support/Glassbox`.
    pub fn open(data_dir: impl AsRef<Path>) -> Result<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&data_dir)?;
        let store = Store::open(data_dir.join(DATABASE_FILE))?;
        Ok(Self {
            data_dir,
            store: Arc::new(Mutex::new(store)),
            roots: Mutex::new(HashMap::new()),
            owns_data_dir: true,
        })
    }

    /// An engine backed by an in-memory database (tests, previews).
    pub fn in_memory() -> Result<Self> {
        Ok(Self {
            data_dir: std::env::temp_dir(),
            store: Arc::new(Mutex::new(Store::open_in_memory()?)),
            roots: Mutex::new(HashMap::new()),
            owns_data_dir: false,
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Shared handle to the database, for other subsystems (e.g. the agent hub).
    pub fn shared_store(&self) -> Arc<Mutex<Store>> {
        Arc::clone(&self.store)
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        // A panic while holding the lock can't leave SQLite inconsistent (transactions roll
        // back), so recovering from poisoning is safe.
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---- Projects ---------------------------------------------------------------------

    pub fn recent_projects(&self, limit: u32) -> Result<Vec<Project>> {
        self.store().recent_projects(limit)
    }

    /// Open a local folder as a project (git or not) and add it to recents.
    pub fn open_folder(&self, path: impl AsRef<Path>) -> Result<Project> {
        let info = project::inspect_folder(path)?;
        let root = info.root.to_string_lossy();
        self.store().upsert_project(NewProject {
            name: &info.name,
            root_path: &root,
            is_git_repo: info.is_git_repo,
            origin_url: None,
        })
    }

    /// Clone a repository into `parent_dir` and register it as a project. Blocks until the
    /// clone finishes.
    pub fn clone_repository(&self, url: &str, parent_dir: impl AsRef<Path>) -> Result<Project> {
        let root = project::clone_repository(url, parent_dir)?;
        let info = project::inspect_folder(&root)?;
        let root = info.root.to_string_lossy();
        self.store().upsert_project(NewProject {
            name: &info.name,
            root_path: &root,
            is_git_repo: true,
            origin_url: Some(url.trim()),
        })
    }

    /// Look up a project and mark it as opened. Fails if its folder no longer exists.
    pub fn reopen_project(&self, project_id: &str) -> Result<Project> {
        let store = self.store();
        let project = store
            .project(project_id)?
            .ok_or_else(|| CoreError::UnknownProject(project_id.to_owned()))?;
        if !Path::new(&project.root_path).is_dir() {
            return Err(CoreError::NotFound(project.root_path.into()));
        }
        store.touch_project(project_id)?;
        Ok(project)
    }

    /// Remove a project from recents, along with Glassbox's own data for it (edit
    /// checkpoints). Never touches the project's files.
    pub fn forget_project(&self, project_id: &str) -> Result<()> {
        self.store().remove_project(project_id)?;
        self.roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(project_id);
        if self.owns_data_dir
            && let Err(error) = checkpoint::remove_project_snapshots(&self.data_dir, project_id)
        {
            tracing::warn!(%error, "couldn't delete a forgotten project's checkpoints");
        }
        Ok(())
    }

    pub fn project_root(&self, project_id: &str) -> Result<PathBuf> {
        if let Some(root) = self
            .roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project_id)
        {
            return Ok(root.clone());
        }
        let root = self
            .store()
            .project(project_id)?
            .map(|p| PathBuf::from(p.root_path))
            .ok_or_else(|| CoreError::UnknownProject(project_id.to_owned()))?;
        self.roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(project_id.to_owned(), root.clone());
        Ok(root)
    }

    // ---- Files ------------------------------------------------------------------------

    pub fn list_dir(&self, project_id: &str, relative_dir: &str) -> Result<Vec<fs::DirEntry>> {
        fs::list_dir(&self.project_root(project_id)?, relative_dir)
    }

    pub fn read_file(&self, project_id: &str, relative_path: &str) -> Result<fs::TextFile> {
        fs::read_text_file(
            &self.project_root(project_id)?,
            relative_path,
            fs::DEFAULT_MAX_FILE_BYTES,
        )
    }

    pub fn write_file(&self, project_id: &str, relative_path: &str, text: &str) -> Result<()> {
        fs::write_text_file(&self.project_root(project_id)?, relative_path, text)
    }

    // ---- Git ------------------------------------------------------------------------

    pub fn commits(&self, project_id: &str, limit: u32) -> Result<Vec<vcs::Commit>> {
        vcs::commits(&self.project_root(project_id)?, limit)
    }

    pub fn changed_files(
        &self,
        project_id: &str,
        from: &str,
        to: Option<&str>,
    ) -> Result<Vec<vcs::ChangedFile>> {
        vcs::changed_files(&self.project_root(project_id)?, from, to)
    }

    pub fn file_at(&self, project_id: &str, rev: &str, path: &str) -> Result<Option<String>> {
        vcs::file_at(&self.project_root(project_id)?, rev, path)
    }

    // ---- Command output ---------------------------------------------------------------

    /// The project files and lines a command's output points at (errors, failing tests,
    /// stack frames).
    pub fn output_issues(
        &self,
        project_id: &str,
        output: &str,
    ) -> Result<Vec<crate::issues::OutputIssue>> {
        Ok(crate::issues::find_issues(
            output,
            &self.project_root(project_id)?,
        ))
    }

    // ---- Highlighting -----------------------------------------------------------------

    pub fn highlight(&self, source: &str, language: Language) -> Result<Vec<HighlightSpan>> {
        highlight::highlight(source, language)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_list_read_write_forget() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("main.go"), "package main\n").unwrap();

        let engine = Engine::in_memory().unwrap();
        let project = engine.open_folder(dir.path()).unwrap();
        assert!(!project.is_git_repo);

        let entries = engine.list_dir(&project.id, "").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].language, Some(Language::Go));

        engine
            .write_file(&project.id, "main.go", "package app\n")
            .unwrap();
        assert_eq!(
            engine.read_file(&project.id, "main.go").unwrap().text,
            "package app\n"
        );

        assert_eq!(engine.recent_projects(5).unwrap().len(), 1);
        engine.forget_project(&project.id).unwrap();
        assert!(engine.recent_projects(5).unwrap().is_empty());
        assert!(
            dir.path().join("main.go").exists(),
            "forget must not delete files"
        );
        assert!(matches!(
            engine.list_dir(&project.id, ""),
            Err(CoreError::UnknownProject(_))
        ));
    }
}
