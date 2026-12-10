//! SQLite persistence.
//!
//! Schema changes are applied as numbered migrations tracked by `PRAGMA user_version`.

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::Result;

/// A project known to Glassbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub is_git_repo: bool,
    /// Set when the project was created by cloning.
    pub origin_url: Option<String>,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds.
    pub last_opened_at: i64,
}

/// Input for [`Store::upsert_project`].
#[derive(Debug, Clone)]
pub struct NewProject<'a> {
    pub name: &'a str,
    pub root_path: &'a str,
    pub is_git_repo: bool,
    pub origin_url: Option<&'a str>,
}

const MIGRATIONS: &[&str] = &[
    // v1: projects
    "CREATE TABLE projects (
        id             TEXT PRIMARY KEY NOT NULL,
        name           TEXT NOT NULL,
        root_path      TEXT NOT NULL UNIQUE,
        is_git_repo    INTEGER NOT NULL DEFAULT 0,
        origin_url     TEXT,
        created_at     INTEGER NOT NULL,
        last_opened_at INTEGER NOT NULL
    );
    CREATE INDEX projects_last_opened ON projects(last_opened_at DESC);",
    // v2: agent threads and their transcripts
    "CREATE TABLE agent_threads (
        id               TEXT PRIMARY KEY NOT NULL,
        project_id       TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        provider         TEXT NOT NULL,
        title            TEXT NOT NULL,
        permission_level TEXT NOT NULL,
        model            TEXT,
        resume_cursor    TEXT,
        created_at       INTEGER NOT NULL,
        updated_at       INTEGER NOT NULL
    );
    CREATE INDEX agent_threads_by_project ON agent_threads(project_id, updated_at DESC);
    CREATE TABLE agent_items (
        thread_id  TEXT NOT NULL REFERENCES agent_threads(id) ON DELETE CASCADE,
        id         TEXT NOT NULL,
        payload    TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (thread_id, id)
    );",
    // v3: reasoning effort per thread
    "ALTER TABLE agent_threads ADD COLUMN effort TEXT;",
    // v4: per-project "always allow" command rules
    "CREATE TABLE command_rules (
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        pattern    TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (project_id, pattern)
    );",
];

/// A persisted agent conversation. Enum-like fields are stored as strings; the agents crate
/// owns their meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentThreadRow {
    pub id: String,
    pub project_id: String,
    pub provider: String,
    pub title: String,
    pub permission_level: String,
    pub model: Option<String>,
    /// Reasoning effort (`low`, `high`, …); `None` uses the CLI's default.
    pub effort: Option<String>,
    /// Provider-specific id used to resume the conversation (Codex thread id, Claude session
    /// id, ACP session id).
    pub resume_cursor: Option<String>,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds.
    pub updated_at: i64,
}

pub struct Store {
    conn: Connection,
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let current: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(current.max(0) as usize) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (index + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
        Ok(Project {
            id: row.get("id")?,
            name: row.get("name")?,
            root_path: row.get("root_path")?,
            is_git_repo: row.get("is_git_repo")?,
            origin_url: row.get("origin_url")?,
            created_at: row.get("created_at")?,
            last_opened_at: row.get("last_opened_at")?,
        })
    }

    /// Insert a project, or refresh an existing one with the same root path. Marks it as
    /// just opened either way.
    pub fn upsert_project(&self, new: NewProject<'_>) -> Result<Project> {
        let ts = now();
        self.conn.execute(
            "INSERT INTO projects (id, name, root_path, is_git_repo, origin_url, created_at, last_opened_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(root_path) DO UPDATE SET
                name = excluded.name,
                is_git_repo = excluded.is_git_repo,
                origin_url = COALESCE(excluded.origin_url, projects.origin_url),
                last_opened_at = excluded.last_opened_at",
            params![
                uuid::Uuid::new_v4().to_string(),
                new.name,
                new.root_path,
                new.is_git_repo,
                new.origin_url,
                ts
            ],
        )?;
        Ok(self.conn.query_row(
            "SELECT * FROM projects WHERE root_path = ?1",
            [new.root_path],
            Self::project_from_row,
        )?)
    }

    pub fn project(&self, id: &str) -> Result<Option<Project>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM projects WHERE id = ?1",
                [id],
                Self::project_from_row,
            )
            .optional()?)
    }

    pub fn recent_projects(&self, limit: u32) -> Result<Vec<Project>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT * FROM projects ORDER BY last_opened_at DESC, name LIMIT ?1")?;
        let rows = stmt.query_map([limit], Self::project_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn touch_project(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE projects SET last_opened_at = ?1 WHERE id = ?2",
            params![now(), id],
        )?;
        Ok(())
    }

    pub fn remove_project(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM projects WHERE id = ?1", [id])?;
        Ok(())
    }
    // ---- Agent threads ----------------------------------------------------------------

    fn thread_from_row(row: &Row<'_>) -> rusqlite::Result<AgentThreadRow> {
        Ok(AgentThreadRow {
            id: row.get("id")?,
            project_id: row.get("project_id")?,
            provider: row.get("provider")?,
            title: row.get("title")?,
            permission_level: row.get("permission_level")?,
            model: row.get("model")?,
            effort: row.get("effort")?,
            resume_cursor: row.get("resume_cursor")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }

    pub fn insert_thread(&self, thread: &AgentThreadRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO agent_threads
                (id, project_id, provider, title, permission_level, model, resume_cursor, created_at, updated_at, effort)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                thread.id,
                thread.project_id,
                thread.provider,
                thread.title,
                thread.permission_level,
                thread.model,
                thread.resume_cursor,
                thread.created_at,
                thread.updated_at,
                thread.effort
            ],
        )?;
        Ok(())
    }

    /// Overwrite the mutable fields of a thread.
    pub fn update_thread(&self, thread: &AgentThreadRow) -> Result<()> {
        self.conn.execute(
            "UPDATE agent_threads
             SET title = ?2, permission_level = ?3, model = ?4, resume_cursor = ?5, updated_at = ?6,
                 effort = ?7
             WHERE id = ?1",
            params![
                thread.id,
                thread.title,
                thread.permission_level,
                thread.model,
                thread.resume_cursor,
                thread.updated_at,
                thread.effort
            ],
        )?;
        Ok(())
    }

    pub fn thread(&self, id: &str) -> Result<Option<AgentThreadRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM agent_threads WHERE id = ?1",
                [id],
                Self::thread_from_row,
            )
            .optional()?)
    }

    pub fn threads_for_project(&self, project_id: &str) -> Result<Vec<AgentThreadRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT * FROM agent_threads WHERE project_id = ?1 ORDER BY updated_at DESC, created_at DESC",
        )?;
        let rows = stmt.query_map([project_id], Self::thread_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_thread(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM agent_threads WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Insert or replace a transcript item. Items keep their original insertion order.
    pub fn upsert_item(
        &self,
        thread_id: &str,
        item_id: &str,
        payload: &str,
        created_at: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO agent_items (thread_id, id, payload, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(thread_id, id) DO UPDATE SET payload = excluded.payload",
            params![thread_id, item_id, payload, created_at],
        )?;
        Ok(())
    }

    /// Transcript item payloads in insertion order.
    pub fn items(&self, thread_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT payload FROM agent_items WHERE thread_id = ?1 ORDER BY rowid",
        )?;
        let rows = stmt.query_map([thread_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// One transcript item's payload.
    pub fn item(&self, thread_id: &str, item_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT payload FROM agent_items WHERE thread_id = ?1 AND id = ?2",
                [thread_id, item_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    // ---- Command rules ----------------------------------------------------------------

    /// "Always allow" command patterns for a project, oldest first.
    pub fn command_rules(&self, project_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT pattern FROM command_rules WHERE project_id = ?1 ORDER BY created_at, rowid",
        )?;
        let rows = stmt.query_map([project_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn add_command_rule(&self, project_id: &str, pattern: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO command_rules (project_id, pattern, created_at) VALUES (?1, ?2, ?3)",
            params![project_id, pattern, now()],
        )?;
        Ok(())
    }

    pub fn remove_command_rule(&self, project_id: &str, pattern: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM command_rules WHERE project_id = ?1 AND pattern = ?2",
            [project_id, pattern],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new<'a>(name: &'a str, root: &'a str) -> NewProject<'a> {
        NewProject {
            name,
            root_path: root,
            is_git_repo: false,
            origin_url: None,
        }
    }

    #[test]
    fn upsert_is_idempotent_by_root() {
        let store = Store::open_in_memory().unwrap();
        let a = store.upsert_project(new("a", "/x/a")).unwrap();
        let again = store
            .upsert_project(NewProject {
                origin_url: Some("https://h/a.git"),
                ..new("a2", "/x/a")
            })
            .unwrap();
        assert_eq!(a.id, again.id);
        assert_eq!(again.name, "a2");
        assert_eq!(again.origin_url.as_deref(), Some("https://h/a.git"));
        assert_eq!(store.recent_projects(10).unwrap().len(), 1);
    }

    #[test]
    fn recent_lists_and_removes() {
        let store = Store::open_in_memory().unwrap();
        let a = store.upsert_project(new("a", "/a")).unwrap();
        store.upsert_project(new("b", "/b")).unwrap();
        assert_eq!(store.recent_projects(10).unwrap().len(), 2);
        store.remove_project(&a.id).unwrap();
        let left = store.recent_projects(10).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].name, "b");
        assert!(store.project(&a.id).unwrap().is_none());
    }

    #[test]
    fn threads_and_items_round_trip() {
        let store = Store::open_in_memory().unwrap();
        let project = store.upsert_project(new("a", "/a")).unwrap();
        let mut thread = AgentThreadRow {
            id: "t1".into(),
            project_id: project.id.clone(),
            provider: "codex".into(),
            title: "New chat".into(),
            permission_level: "explain".into(),
            model: None,
            effort: None,
            resume_cursor: None,
            created_at: 1,
            updated_at: 1,
        };
        store.insert_thread(&thread).unwrap();
        thread.resume_cursor = Some("abc".into());
        thread.updated_at = 2;
        store.update_thread(&thread).unwrap();
        assert_eq!(
            store
                .thread("t1")
                .unwrap()
                .unwrap()
                .resume_cursor
                .as_deref(),
            Some("abc")
        );

        store.upsert_item("t1", "i1", "one", 1).unwrap();
        store.upsert_item("t1", "i2", "two", 2).unwrap();
        store.upsert_item("t1", "i1", "one-updated", 1).unwrap();
        assert_eq!(store.items("t1").unwrap(), vec!["one-updated", "two"]);

        // Removing the project cascades to its threads and items.
        store.remove_project(&project.id).unwrap();
        assert!(store.thread("t1").unwrap().is_none());
        assert!(store.items("t1").unwrap().is_empty());
    }

    #[test]
    fn command_rules() {
        let store = Store::open_in_memory().unwrap();
        let project = store.upsert_project(new("a", "/a")).unwrap();
        store.add_command_rule(&project.id, "cargo test *").unwrap();
        store.add_command_rule(&project.id, "npm run *").unwrap();
        store.add_command_rule(&project.id, "cargo test *").unwrap();
        assert_eq!(
            store.command_rules(&project.id).unwrap(),
            vec!["cargo test *", "npm run *"]
        );
        store
            .remove_command_rule(&project.id, "cargo test *")
            .unwrap();
        assert_eq!(store.command_rules(&project.id).unwrap(), vec!["npm run *"]);
        store.remove_project(&project.id).unwrap();
        assert!(store.command_rules(&project.id).unwrap().is_empty());
    }

    #[test]
    fn migrations_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite3");
        Store::open(&path)
            .unwrap()
            .upsert_project(new("a", "/a"))
            .unwrap();
        assert_eq!(
            Store::open(&path)
                .unwrap()
                .recent_projects(10)
                .unwrap()
                .len(),
            1
        );
    }
}
