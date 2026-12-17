//! SQLite initialization and versioned migrations.
//!
//! Uses rusqlite's bundled SQLite (FTS5 enabled), WAL journal mode and a small
//! hand-rolled migration runner with explicit up/down SQL scripts.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, params};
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
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedMigration {
    pub version: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub pinned: bool,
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

    pub fn list_notes(&self) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, body, pinned FROM notes
             ORDER BY pinned DESC, updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Note {
                id: row.get(0)?,
                title: row.get(1)?,
                body: row.get(2)?,
                pinned: row.get::<_, i64>(3)? != 0,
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
            "SELECT n.id, n.title, n.body, n.pinned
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

        assert_eq!(db.schema_version().unwrap(), 2);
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
            assert_eq!(db.schema_version().unwrap(), 2);
        }
        let mut db = Database::open(&path).unwrap();
        assert!(db.migrate().unwrap().is_empty());
        assert_eq!(db.schema_version().unwrap(), 2);
    }

    #[test]
    fn incremental_upgrade_from_v1_to_v2() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("upgrade.db");
        {
            let mut db = Database::open(&path).unwrap();
            // Build a v0 database by rolling back everything, then move to v1.
            assert_eq!(db.rollback_to(0).unwrap(), vec![2, 1]);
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

        let mut db = Database::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), 2);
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
        assert_eq!(db.rollback_last().unwrap(), Some(2));
        assert_eq!(db.schema_version().unwrap(), 1);
        assert_eq!(db.rollback_last().unwrap(), Some(1));
        assert_eq!(db.schema_version().unwrap(), 0);
        assert_eq!(db.rollback_last().unwrap(), None);

        // Migrating again after a full rollback restores the schema cleanly.
        let applied = db.migrate().unwrap();
        assert_eq!(applied.len(), 2);
        assert_eq!(db.schema_version().unwrap(), 2);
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
}
