//! Data backup (SQLite snapshot + images) and Markdown note export.
//!
//! Both operations are pure filesystem/database helpers so they can run from
//! CLI flags (`--backup`, `--export-notes`) and from unit tests.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tips_core::db::Database;

use crate::images::referenced_image_files;
use crate::report::now_ms;

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct BackupSummary {
    pub dest: String,
    pub database: String,
    pub notes: usize,
    pub todos: usize,
    pub images_copied: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct ExportSummary {
    pub dest: String,
    pub notes_exported: usize,
    pub images_copied: Vec<String>,
}

fn copy_images(images_dir: &Path, dest_images: &Path, names: &[String]) -> Result<Vec<String>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(dest_images)
        .map_err(|err| format!("create {}: {err}", dest_images.display()))?;
    let mut copied = Vec::new();
    for name in names {
        let source = images_dir.join(name);
        if !source.is_file() {
            continue;
        }
        let dest = dest_images.join(name);
        std::fs::copy(&source, &dest)
            .map_err(|err| format!("copy image {}: {err}", source.display()))?;
        copied.push(name.clone());
    }
    Ok(copied)
}

/// Create a consistent SQLite backup via `VACUUM INTO` plus copy all files
/// from `<data_dir>/images/` and write a `backup.json` manifest.
pub fn backup_data(
    db: &Database,
    data_dir: &Path,
    dest: &Path,
) -> Result<BackupSummary, String> {
    std::fs::create_dir_all(dest)
        .map_err(|err| format!("create backup dir {}: {err}", dest.display()))?;
    let db_dest = dest.join("tips.db");
    db.backup_to(&db_dest)
        .map_err(|err| format!("backup database: {err:#}"))?;
    let notes = db.list_notes().map_err(|err| format!("list notes: {err:#}"))?;
    let todos = db.list_todos().map_err(|err| format!("list todos: {err:#}"))?;

    let images_dir = data_dir.join("images");
    let mut names = Vec::new();
    if images_dir.is_dir() {
        let entries = std::fs::read_dir(&images_dir)
            .map_err(|err| format!("read images dir {}: {err}", images_dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| format!("read images entry: {err}"))?;
            if entry.file_type().map(|ft| ft.is_file()).unwrap_or(false)
                && let Some(name) = entry.file_name().to_str()
            {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    let images_copied = copy_images(&images_dir, &dest.join("images"), &names)?;
    let summary = BackupSummary {
        dest: dest.display().to_string(),
        database: db_dest.display().to_string(),
        notes: notes.len(),
        todos: todos.len(),
        images_copied,
    };
    let manifest = serde_json::json!({
        "generated_at_ms": now_ms(),
        "schema_version": db.schema_version().ok(),
        "notes": summary.notes,
        "todos": summary.todos,
        "images": summary.images_copied,
    });
    let manifest_path = dest.join("backup.json");
    std::fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|err| format!("write {}: {err}", manifest_path.display()))?;
    Ok(summary)
}

fn safe_file_stem(input: &str, fallback: &str) -> String {
    let sanitized: String = input
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim().trim_matches('.');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Export all notes as UTF-8 Markdown files under `<dest>/notes/`, copying
/// only the images that are still referenced by the exported notes.
pub fn export_notes(
    db: &Database,
    data_dir: &Path,
    dest: &Path,
) -> Result<ExportSummary, String> {
    let notes_dir = dest.join("notes");
    std::fs::create_dir_all(&notes_dir)
        .map_err(|err| format!("create export dir {}: {err}", notes_dir.display()))?;
    let notes = db.list_notes().map_err(|err| format!("list notes: {err:#}"))?;
    for note in &notes {
        let title = if note.title.trim().is_empty() {
            "Untitled".to_string()
        } else {
            note.title.trim().to_string()
        };
        let stem = safe_file_stem(&title, "note");
        let path = notes_dir.join(format!("{:04}_{stem}.md", note.id));
        let content = format!("# {title}\n\n{}\n", note.body.trim_end());
        std::fs::write(&path, content)
            .map_err(|err| format!("write {}: {err}", path.display()))?;
    }
    let referenced: Vec<String> = referenced_image_files(&notes).into_iter().collect();
    let images_copied = copy_images(&data_dir.join("images"), &dest.join("images"), &referenced)?;
    let manifest = serde_json::json!({
        "generated_at_ms": now_ms(),
        "notes": notes.len(),
        "images": images_copied,
    });
    let manifest_path = dest.join("export.json");
    std::fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|err| format!("write {}: {err}", manifest_path.display()))?;
    Ok(ExportSummary {
        dest: dest.display().to_string(),
        notes_exported: notes.len(),
        images_copied,
    })
}

/// Default timestamped destination under `<data_dir>/backups/<ms>`.
pub fn default_backup_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups").join(now_ms().to_string())
}

/// Default timestamped destination under `<data_dir>/exports/<ms>`.
pub fn default_export_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("exports").join(now_ms().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "tips-backup-{tag}-{}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture() -> (PathBuf, Database) {
        let root = temp_dir("fixture");
        let data_dir = root.join("data");
        let db = Database::open(&data_dir.join("tips.db")).unwrap();
        db.create_note("First", "Body with ![img](images/used.png)", false)
            .unwrap();
        db.create_note("Second", "plain body", true).unwrap();
        db.create_todo("task").unwrap();
        let images = data_dir.join("images");
        std::fs::create_dir_all(&images).unwrap();
        std::fs::write(images.join("used.png"), b"used").unwrap();
        std::fs::write(images.join("orphan.png"), b"orphan").unwrap();
        (data_dir, db)
    }

    #[test]
    fn backup_contains_consistent_database_images_and_manifest() {
        let (data_dir, db) = fixture();
        let dest = data_dir.join("backups").join("test");
        let summary = backup_data(&db, &data_dir, &dest).unwrap();
        assert_eq!(summary.notes, 2);
        assert_eq!(summary.todos, 1);
        assert_eq!(summary.images_copied, vec!["orphan.png", "used.png"]);
        assert!(dest.join("tips.db").is_file());
        assert!(dest.join("images").join("used.png").is_file());
        assert!(dest.join("backup.json").is_file());
        let backed = Database::open(&dest.join("tips.db")).unwrap();
        assert_eq!(backed.schema_version().unwrap(), 3);
        assert_eq!(backed.list_notes().unwrap().len(), 2);
        assert_eq!(backed.list_todos().unwrap().len(), 1);
        assert_eq!(backed.get_note(1).unwrap().unwrap().title, "First");
        // Overwriting an existing backup destination works.
        let again = backup_data(&db, &data_dir, &dest).unwrap();
        assert_eq!(again.notes, 2);
        let _ = std::fs::remove_dir_all(data_dir.parent().unwrap());
    }

    #[test]
    fn export_writes_markdown_and_only_referenced_images() {
        let (data_dir, db) = fixture();
        let dest = data_dir.join("exports").join("test");
        let summary = export_notes(&db, &data_dir, &dest).unwrap();
        assert_eq!(summary.notes_exported, 2);
        assert_eq!(summary.images_copied, vec!["used.png"]);
        let first = std::fs::read_to_string(dest.join("notes").join("0001_First.md")).unwrap();
        assert!(first.contains("# First"));
        assert!(first.contains("images/used.png"));
        let second = std::fs::read_to_string(dest.join("notes").join("0002_Second.md")).unwrap();
        assert!(second.contains("# Second"));
        assert!(dest.join("images").join("used.png").is_file());
        assert!(!dest.join("images").join("orphan.png").exists());
        assert!(dest.join("export.json").is_file());
        let _ = std::fs::remove_dir_all(data_dir.parent().unwrap());
    }
}
