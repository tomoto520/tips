//! SQLite initialization and versioned migrations.
//!
//! Uses rusqlite's bundled SQLite (FTS5 enabled), WAL journal mode and a small
//! hand-rolled migration runner with explicit up/down SQL scripts.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub up: &'static str,
    pub down: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "init",
        up: include_str!("../migrations/0001_init.sql"),
        down: include_str!("../migrations/0001_init.down.sql"),
    },
    Migration {
        version: 2,
        name: "add_pinned",
        up: include_str!("../migrations/0002_add_pinned.sql"),
        down: include_str!("../migrations/0002_add_pinned.down.sql"),
    },
    Migration {
        version: 3,
        name: "add_todos_and_settings",
        up: include_str!("../migrations/0003_add_todos_and_settings.sql"),
        down: include_str!("../migrations/0003_add_todos_and_settings.down.sql"),
    },
];

/// Highest schema version this build understands. Backups claiming a newer
/// version are rejected instead of being silently opened or upgraded.
pub const CURRENT_SCHEMA_VERSION: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedMigration {
    pub version: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaValidation {
    pub schema_version: u32,
    pub integrity_check: String,
}

/// Validate a SQLite file before restoring from it: readable, integrity ok,
/// known schema version and the tables required by that version present.
/// Opens the file read-only so a rejected backup is never modified.
pub fn validate_database_file(path: &Path) -> Result<SchemaValidation> {
    if !path.is_file() {
        bail!("database file not found: {}", path.display());
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("opening database {} read-only", path.display()))?;
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .with_context(|| format!("running integrity_check on {}", path.display()))?;
    if integrity != "ok" {
        bail!("integrity_check failed for {}: {integrity}", path.display());
    }
    let has_migrations: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |row| row.get(0),
        )
        .with_context(|| format!("reading schema_migrations from {}", path.display()))?;
    if has_migrations == 0 {
        bail!("missing schema_migrations table in {}", path.display());
    }
    let version: Option<u32> = conn.query_row(
        "SELECT MAX(version) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    let schema_version = version.unwrap_or(0);
    if schema_version == 0 {
        bail!("invalid schema version 0 in {}", path.display());
    }
    if schema_version > CURRENT_SCHEMA_VERSION {
        bail!(
            "schema v{schema_version} is newer than supported v{CURRENT_SCHEMA_VERSION} in {}",
            path.display()
        );
    }
    let has_table = |name: &str| -> Result<bool> {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![name],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    };
    for required in ["notes"] {
        if !has_table(required)? {
            bail!("schema v{schema_version} is missing table `{required}`");
        }
    }
    if schema_version >= 3 {
        for required in ["todos", "settings"] {
            if !has_table(required)? {
                bail!("schema v{schema_version} is missing table `{required}`");
            }
        }
    }
    Ok(SchemaValidation {
        schema_version,
        integrity_check: integrity,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub id: i64,
    pub title: String,
    pub completed: bool,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open (or create) the database file, apply connection pragmas and run all
    /// pending migrations.
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self::open_with_applied(path)?.0)
    }

    /// Like [`Self::open`], but also returns the migrations applied during
    /// this call (empty when the database was already up to date).
    pub fn open_with_applied(path: &Path) -> Result<(Self, Vec<AppliedMigration>)> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating database directory {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("opening SQLite database {}", path.display()))?;
        let mut db = Self::from_connection(conn)?;
        let applied = db.migrate()?;
        Ok((db, applied))
    }

    /// In-memory database for tests. WAL is not applicable to `:memory:`.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().context("opening in-memory SQLite database")?;
        let mut db = Self::from_connection(conn)?;
        db.migrate()?;
        Ok(db)
    }

    fn from_connection(conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // WAL is persistent per database file; setting it on :memory: is a no-op
        // that returns "memory".
        let journal_mode: String =
            conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        log_journal_mode(&journal_mode);
        Ok(Self { conn })
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn journal_mode(&self) -> Result<String> {
        self.conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .context("querying PRAGMA journal_mode")
    }

    pub fn foreign_keys_enabled(&self) -> Result<bool> {
        let value: i64 = self
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
        Ok(value == 1)
    }

    pub fn integrity_check(&self) -> Result<String> {
        self.conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .context("running PRAGMA integrity_check")
    }

    /// Whether the bundled SQLite was compiled with FTS5.
    pub fn fts5_compiled(&self) -> Result<bool> {
        let used: i64 = self.conn.query_row(
            "SELECT sqlite_compileoption_used('ENABLE_FTS5')",
            [],
            |row| row.get(0),
        )?;
        Ok(used == 1)
    }

    fn ensure_migrations_table(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            );",
        )?;
        Ok(())
    }

    pub fn applied_migrations(&self) -> Result<Vec<AppliedMigration>> {
        self.ensure_migrations_table()?;
        let mut stmt = self
            .conn
            .prepare("SELECT version, name FROM schema_migrations ORDER BY version ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok(AppliedMigration {
                version: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn schema_version(&self) -> Result<u32> {
        self.ensure_migrations_table()?;
        let version: Option<u32> = self
            .conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })?;
        Ok(version.unwrap_or(0))
    }

    /// Apply all migrations whose version is not yet recorded. Returns the
    /// versions applied by this call. Each migration runs inside its own
    /// transaction, so a failure leaves the previous version intact.
    pub fn migrate(&mut self) -> Result<Vec<AppliedMigration>> {
        self.ensure_migrations_table()?;
        let applied = self.applied_migrations()?;
        let mut newly_applied = Vec::new();

        for migration in MIGRATIONS {
            if applied.iter().any(|m| m.version == migration.version) {
                continue;
            }
            self.apply_one(migration)?;
            newly_applied.push(AppliedMigration {
                version: migration.version,
                name: migration.name.to_string(),
            });
        }
        Ok(newly_applied)
    }

    /// Apply migrations only up to `target_version` (useful for upgrade tests).
    pub fn migrate_to(&mut self, target_version: u32) -> Result<Vec<AppliedMigration>> {
        self.ensure_migrations_table()?;
        let applied = self.applied_migrations()?;
        let mut newly_applied = Vec::new();
        for migration in MIGRATIONS
            .iter()
            .filter(|m| m.version <= target_version)
        {
            if applied.iter().any(|m| m.version == migration.version) {
                continue;
            }
            self.apply_one(migration)?;
            newly_applied.push(AppliedMigration {
                version: migration.version,
                name: migration.name.to_string(),
            });
        }
        Ok(newly_applied)
    }

    fn apply_one(&mut self, migration: &Migration) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(migration.up)
            .with_context(|| {
                format!(
                    "applying migration {} ({}) failed",
                    migration.version, migration.name
                )
            })?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name) VALUES (?1, ?2)",
            params![migration.version, migration.name],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Roll back the most recent migration, executing its `down` script.
    /// Returns the version that was rolled back, or `None` if already at v0.
    pub fn rollback_last(&mut self) -> Result<Option<u32>> {
        let applied = self.applied_migrations()?;
        let Some(last) = applied.last().cloned() else {
            return Ok(None);
        };
        let Some(migration) = MIGRATIONS.iter().find(|m| m.version == last.version) else {
            bail!("no rollback script for unknown migration {}", last.version);
        };
        let tx = self.conn.transaction()?;
        tx.execute_batch(migration.down)
            .with_context(|| {
                format!(
                    "rolling back migration {} ({}) failed",
                    migration.version, migration.name
                )
            })?;
        tx.execute(
            "DELETE FROM schema_migrations WHERE version = ?1",
            params![migration.version],
        )?;
        tx.commit()?;
        Ok(Some(migration.version))
    }

    /// Roll back to `target_version` (inclusive target remains applied).
    pub fn rollback_to(&mut self, target_version: u32) -> Result<Vec<u32>> {
        let mut rolled_back = Vec::new();
        while self.schema_version()? > target_version {
            match self.rollback_last()? {
                Some(version) => rolled_back.push(version),
                None => break,
            }
        }
        Ok(rolled_back)
    }

    pub fn create_note(&self, title: &str, body: &str, pinned: bool) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO notes (title, body, pinned) VALUES (?1, ?2, ?3)",
            params![title, body, pinned as i64],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn get_note(&self, id: i64) -> Result<Option<Note>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, title, body, pinned, updated_at FROM notes WHERE id = ?1")?;
        let mut rows = stmt.query_map(params![id], |row| {
            Ok(Note {
                id: row.get(0)?,
                title: row.get(1)?,
                body: row.get(2)?,
                pinned: row.get::<_, i64>(3)? != 0,
                updated_at: row.get(4)?,
            })
        })?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    /// Update a note's title/body and bump `updated_at`. FTS triggers keep
    /// `notes_fts` in sync automatically.
    pub fn update_note(&self, id: i64, title: &str, body: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE notes
             SET title = ?1, body = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?3",
            params![title, body, id],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_note(&self, id: i64) -> Result<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM notes WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn create_todo(&self, title: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO todos (title) VALUES (?1)",
            params![title],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_todos(&self) -> Result<Vec<Todo>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, completed FROM todos
             ORDER BY completed ASC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Todo {
                id: row.get(0)?,
                title: row.get(1)?,
                completed: row.get::<_, i64>(2)? != 0,
            })
        })?;
        let mut todos = Vec::new();
        for row in rows {
            todos.push(row?);
        }
        Ok(todos)
    }

    pub fn set_todo_completed(&self, id: i64, completed: bool) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE todos
             SET completed = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?2",
            params![completed as i64, id],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_todo(&self, id: i64) -> Result<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM todos WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM settings WHERE key = ?1")?;
        let mut rows = stmt.query_map(params![key], |row| row.get::<_, String>(0))?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
            params![key, value],
        )?;
        Ok(())
    }

    /// Replace the contents of this open database with a validated snapshot
    /// from `source` using SQLite's online backup API. Older schema versions
    /// are upgraded with normal migrations after the copy.
    pub fn restore_from_file(&mut self, source: &Path) -> Result<()> {
        let validation = validate_database_file(source)?;
        if validation.schema_version > CURRENT_SCHEMA_VERSION {
            bail!(
                "schema v{} is newer than supported v{CURRENT_SCHEMA_VERSION}",
                validation.schema_version
            );
        }
        let src = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("opening restore source {}", source.display()))?;
        {
            let backup = rusqlite::backup::Backup::new(&src, &mut self.conn)
                .with_context(|| format!("starting restore from {}", source.display()))?;
            backup
                .run_to_completion(64, Duration::from_millis(5), None)
                .with_context(|| format!("restoring database from {}", source.display()))?;
        }
        drop(src);
        // Keep WAL mode and migrate older snapshots to the current schema.
        let _: String = self.conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        self.migrate().context("migrating restored database")?;
        let integrity = self.integrity_check()?;
        if integrity != "ok" {
            bail!("restored database integrity_check failed: {integrity}");
        }
        Ok(())
    }

    /// Replace all notes (used when restoring a Markdown export). Todos and
    /// settings are left untouched. FTS triggers keep the search index in sync.
    pub fn replace_notes(&mut self, notes: &[(String, String)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM notes", [])?;
        for (title, body) in notes {
            tx.execute(
                "INSERT INTO notes (title, body, pinned) VALUES (?1, ?2, 0)",
                params![title, body],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Write a consistent snapshot of the database to `dest` using SQLite's
    /// `VACUUM INTO`. Any existing file at `dest` is replaced.
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating backup directory {}", parent.display()))?;
        }
        if dest.exists() {
            std::fs::remove_file(dest)
                .with_context(|| format!("removing existing backup {}", dest.display()))?;
        }
        let Some(dest_str) = dest.to_str() else {
            bail!("backup path is not valid UTF-8: {}", dest.display());
        };
        self.conn
            .execute("VACUUM INTO ?1", params![dest_str])
            .with_context(|| format!("backing up database to {}", dest.display()))?;
        Ok(())
    }

    pub fn list_notes(&self) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, body, pinned, updated_at FROM notes
             ORDER BY pinned DESC, updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Note {
                id: row.get(0)?,
                title: row.get(1)?,
                body: row.get(2)?,
                pinned: row.get::<_, i64>(3)? != 0,
                updated_at: row.get(4)?,
            })
        })?;
        let mut notes = Vec::new();
        for row in rows {
            notes.push(row?);
        }
        Ok(notes)
    }

    /// Full-text search over `notes_fts` using FTS5 MATCH.
    pub fn search_notes(&self, query: &str) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare(
            "SELECT n.id, n.title, n.body, n.pinned, n.updated_at
             FROM notes_fts f
             JOIN notes n ON n.id = f.rowid
             WHERE notes_fts MATCH ?1
             ORDER BY bm25(notes_fts), n.id",
        )?;
        let rows = stmt.query_map(params![query], |row| {
            Ok(Note {
                id: row.get(0)?,
                title: row.get(1)?,
                body: row.get(2)?,
                pinned: row.get::<_, i64>(3)? != 0,
                updated_at: row.get(4)?,
            })
        })?;
        let mut notes = Vec::new();
        for row in rows {
            notes.push(row?);
        }
        Ok(notes)
    }
}

fn log_journal_mode(mode: &str) {
    // Core has no logger dependency; keep the pragma result observable for
    // callers via `Database::journal_mode()` instead of printing.
    let _ = mode;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_database_applies_all_migrations_and_enables_wal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tips.db");
        let db = Database::open(&path).unwrap();

        assert_eq!(db.schema_version().unwrap(), 3);
        assert_eq!(
            db.applied_migrations().unwrap(),
            vec![
                AppliedMigration {
                    version: 1,
                    name: "init".into()
                },
                AppliedMigration {
                    version: 2,
                    name: "add_pinned".into()
                },
                AppliedMigration {
                    version: 3,
                    name: "add_todos_and_settings".into()
                },
            ]
        );
        assert_eq!(db.journal_mode().unwrap().to_lowercase(), "wal");
        assert!(db.foreign_keys_enabled().unwrap());
        assert_eq!(db.integrity_check().unwrap(), "ok");
        assert!(db.fts5_compiled().unwrap(), "bundled SQLite must enable FTS5");
    }

    #[test]
    fn migrations_are_idempotent_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tips.db");
        {
            let db = Database::open(&path).unwrap();
            assert_eq!(db.schema_version().unwrap(), 3);
        }
        let mut db = Database::open(&path).unwrap();
        assert!(db.migrate().unwrap().is_empty());
        assert_eq!(db.schema_version().unwrap(), 3);
    }

    #[test]
    fn incremental_upgrade_from_v1_to_v2() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("upgrade.db");
        {
            let mut db = Database::open(&path).unwrap();
            // Build a v0 database by rolling back everything, then move to v1.
            assert_eq!(db.rollback_to(0).unwrap(), vec![3, 2, 1]);
            assert_eq!(db.schema_version().unwrap(), 0);
            db.migrate_to(1).unwrap();
            assert_eq!(db.schema_version().unwrap(), 1);
            // At v1 the `pinned` column does not exist yet.
            db.connection()
                .execute(
                    "INSERT INTO notes (title, body) VALUES (?1, ?2)",
                    params!["v1 note", "legacy body"],
                )
                .unwrap();
        }

        let db = Database::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), 3);
        let notes = db.list_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert!(!notes[0].pinned, "new column defaults to 0 for existing rows");
    }

    #[test]
    fn fts5_search_and_triggers_stay_in_sync() {
        let db = Database::open_in_memory().unwrap();
        db.create_note("GPUI window snapping", "Snap windows to screen edges", false)
            .unwrap();
        db.create_note("SQLite migrations", "WAL mode and FTS5 triggers", true)
            .unwrap();

        let hits = db.search_notes("snap*").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "GPUI window snapping");

        let hits = db.search_notes("FTS5").unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].pinned);

        // Update & delete triggers keep the external-content FTS index valid.
        db.connection()
            .execute("UPDATE notes SET title = 'Renamed', body = 'tray icon' WHERE id = 1", [])
            .unwrap();
        assert!(db.search_notes("snapping").unwrap().is_empty());
        assert_eq!(db.search_notes("tray").unwrap().len(), 1);

        db.connection().execute("DELETE FROM notes WHERE id = 1", []).unwrap();
        assert!(db.search_notes("tray").unwrap().is_empty());
        assert_eq!(db.integrity_check().unwrap(), "ok");
    }

    #[test]
    fn rollback_scripts_revert_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollback.db");
        let mut db = Database::open(&path).unwrap();
        assert_eq!(db.rollback_last().unwrap(), Some(3));
        assert_eq!(db.schema_version().unwrap(), 2);
        assert_eq!(db.rollback_last().unwrap(), Some(2));
        assert_eq!(db.schema_version().unwrap(), 1);
        assert_eq!(db.rollback_last().unwrap(), Some(1));
        assert_eq!(db.schema_version().unwrap(), 0);
        assert_eq!(db.rollback_last().unwrap(), None);

        // Migrating again after a full rollback restores the schema cleanly.
        let applied = db.migrate().unwrap();
        assert_eq!(applied.len(), 3);
        assert_eq!(db.schema_version().unwrap(), 3);
        db.create_note("after rollback", "still works", false).unwrap();
        assert_eq!(db.list_notes().unwrap().len(), 1);
    }

    #[test]
    fn failed_migration_keeps_previous_version() {
        let mut db = Database::open_in_memory().unwrap();
        db.rollback_to(1).unwrap();
        let broken = Migration {
            version: 99,
            name: "broken",
            up: "CREATE TABLE ok_table (id INTEGER); THIS IS NOT SQL;",
            down: "",
        };
        let err = db.apply_one(&broken).unwrap_err();
        assert!(format!("{err:#}").contains("applying migration 99 (broken) failed"));
        assert_eq!(db.schema_version().unwrap(), 1);
        let ok_table: i64 = db
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='ok_table'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(ok_table, 0, "transaction must roll back partial DDL");
    }

    #[test]
    fn notes_update_delete_and_autosave_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.db");
        let id = {
            let db = Database::open(&path).unwrap();
            let id = db.create_note("", "", false).unwrap();
            assert!(db.update_note(id, "Draft", "first save").unwrap());
            let note = db.get_note(id).unwrap().unwrap();
            assert_eq!(note.title, "Draft");
            assert_eq!(note.body, "first save");
            assert!(db.search_notes("save").unwrap().iter().any(|n| n.id == id));
            id
        };

        // Simulate an app restart and a later autosave overwrite.
        let db = Database::open(&path).unwrap();
        assert_eq!(db.get_note(id).unwrap().unwrap().title, "Draft");
        assert!(db.update_note(id, "Final title", "updated body").unwrap());
        assert!(db.search_notes("updated").unwrap().iter().any(|n| n.id == id));
        assert!(db.delete_note(id).unwrap());
        assert!(db.get_note(id).unwrap().is_none());
        assert!(!db.delete_note(id).unwrap());
    }

    #[test]
    fn backup_to_vacuum_into_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("source.db")).unwrap();
        db.create_note("Backup me", "body with snap* words", true)
            .unwrap();
        db.create_todo("backup task").unwrap();
        db.set_setting("language", "en").unwrap();
        db.backup_to(&dir.path().join("nested").join("backup.db"))
            .unwrap();
        let backup = Database::open(&dir.path().join("nested").join("backup.db")).unwrap();
        assert_eq!(backup.schema_version().unwrap(), 3);
        assert_eq!(backup.integrity_check().unwrap(), "ok");
        let notes = backup.list_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "Backup me");
        assert!(notes[0].pinned);
        assert_eq!(backup.list_todos().unwrap().len(), 1);
        assert_eq!(
            backup.get_setting("language").unwrap().as_deref(),
            Some("en")
        );
        // Overwriting an existing file is supported.
        db.backup_to(&dir.path().join("nested").join("backup.db"))
            .unwrap();
        let again = Database::open(&dir.path().join("nested").join("backup.db")).unwrap();
        assert_eq!(again.list_notes().unwrap().len(), 1);
    }

    #[test]
    fn todos_crud_and_ordering() {
        let db = Database::open_in_memory().unwrap();
        let first = db.create_todo("Buy milk").unwrap();
        let second = db.create_todo("Ship MVP").unwrap();

        let todos = db.list_todos().unwrap();
        assert_eq!(todos.len(), 2);
        assert_eq!(todos[0].title, "Ship MVP", "newest incomplete first");

        assert!(db.set_todo_completed(first, true).unwrap());
        let todos = db.list_todos().unwrap();
        assert_eq!(todos[0].title, "Ship MVP", "incomplete items come first");
        assert_eq!(todos[1].completed, true);

        assert!(db.set_todo_completed(first, false).unwrap());
        assert_eq!(
            db.list_todos().unwrap().iter().find(|t| t.id == first).unwrap().completed,
            false
        );
        assert!(db.delete_todo(second).unwrap());
        assert_eq!(db.list_todos().unwrap().len(), 1);
        assert!(!db.delete_todo(second).unwrap());
    }

    #[test]
    fn settings_roundtrip_and_overwrite() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.get_setting("language").unwrap(), None);
        db.set_setting("language", "zh-CN").unwrap();
        assert_eq!(db.get_setting("language").unwrap().as_deref(), Some("zh-CN"));
        db.set_setting("language", "en").unwrap();
        assert_eq!(db.get_setting("language").unwrap().as_deref(), Some("en"));
        db.set_setting("theme", "dark").unwrap();
        assert_eq!(db.get_setting("theme").unwrap().as_deref(), Some("dark"));
    }

    #[test]
    fn validate_database_file_checks_schema_and_integrity() {
        let dir = tempfile::tempdir().unwrap();
        let valid = dir.path().join("valid.db");
        let db = Database::open(&valid).unwrap();
        let validation = validate_database_file(&valid).unwrap();
        assert_eq!(validation.schema_version, 3);
        assert_eq!(validation.integrity_check, "ok");
        assert_eq!(db.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);

        // A snapshot claiming a newer schema version is rejected.
        let newer = dir.path().join("newer.db");
        db.backup_to(&newer).unwrap();
        let newer_conn = Connection::open(&newer).unwrap();
        newer_conn
            .execute(
                "INSERT INTO schema_migrations (version, name) VALUES (99, 'future')",
                [],
            )
            .unwrap();
        let err = validate_database_file(&newer).unwrap_err();
        assert!(format!("{err:#}").contains("newer than supported"), "err={err:#}");

        // Corrupt / non-SQLite files are rejected.
        let broken = dir.path().join("broken.db");
        std::fs::write(&broken, b"definitely not a sqlite database").unwrap();
        assert!(validate_database_file(&broken).is_err());

        // A database with a schema_migrations row but no required tables fails.
        let empty = dir.path().join("empty.db");
        let conn = Connection::open(&empty).unwrap();
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL);
             INSERT INTO schema_migrations (version, name) VALUES (3, 'fake');",
        )
        .unwrap();
        let err = validate_database_file(&empty).unwrap_err();
        assert!(format!("{err:#}").contains("missing table"), "err={err:#}");
    }

    #[test]
    fn restore_from_file_replaces_live_database_and_upgrades_old_schema() {
        let dir = tempfile::tempdir().unwrap();
        let source_path = dir.path().join("source.db");
        let source = Database::open(&source_path).unwrap();
        source.create_note("Restored", "snap* keyword", true).unwrap();
        source.create_todo("restored todo").unwrap();
        source.set_setting("theme", "dark").unwrap();
        drop(source);

        let mut live = Database::open(&dir.path().join("live.db")).unwrap();
        live.create_note("Old local", "should disappear", false).unwrap();
        live.restore_from_file(&source_path).unwrap();
        assert_eq!(live.schema_version().unwrap(), 3);
        assert_eq!(live.integrity_check().unwrap(), "ok");
        let notes = live.list_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "Restored");
        assert!(live.search_notes("snap*").unwrap().iter().any(|n| n.title == "Restored"));
        assert_eq!(live.list_todos().unwrap().len(), 1);
        assert_eq!(live.get_setting("theme").unwrap().as_deref(), Some("dark"));

        // A v2 snapshot restores and auto-migrates to v3.
        let old_path = dir.path().join("v2.db");
        {
            let mut old = Database::open(&old_path).unwrap();
            old.rollback_to(2).unwrap();
            old.create_note("Legacy", "from v2", false).unwrap();
        }
        live.restore_from_file(&old_path).unwrap();
        assert_eq!(live.schema_version().unwrap(), 3);
        assert_eq!(live.list_notes().unwrap()[0].title, "Legacy");
        assert!(live.create_todo("works after upgrade").unwrap() > 0);
    }

    #[test]
    fn replace_notes_swaps_notes_and_keeps_settings_and_fts() {
        let mut db = Database::open_in_memory().unwrap();
        db.create_note("Remove me", "old body", false).unwrap();
        db.create_todo("keep todo").unwrap();
        db.set_setting("language", "en").unwrap();
        db.replace_notes(&[
            ("Imported one".to_string(), "body with restore*".to_string()),
            ("Imported two".to_string(), "plain".to_string()),
        ])
        .unwrap();
        let notes = db.list_notes().unwrap();
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().any(|n| n.title == "Imported two"));
        assert!(db.search_notes("restore*").unwrap().iter().any(|n| n.title == "Imported one"));
        assert_eq!(db.list_todos().unwrap().len(), 1);
        assert_eq!(db.get_setting("language").unwrap().as_deref(), Some("en"));
    }

    #[test]
    fn upgrade_from_v2_to_v3_preserves_notes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v2.db");
        {
            let mut db = Database::open(&path).unwrap();
            db.rollback_to(2).unwrap();
            let id = db.create_note("legacy", "kept", false).unwrap();
            assert!(id > 0);
        }
        let db = Database::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), 3);
        assert_eq!(db.list_notes().unwrap().len(), 1);
        assert!(db.create_todo("new table works").unwrap() > 0);
        assert!(db.get_setting("missing").unwrap().is_none());
    }
}
