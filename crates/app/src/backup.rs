//! Data backup (SQLite snapshot + images), restore, scheduled backups and
//! Markdown note export.
//!
//! All operations are pure filesystem/database helpers so they can run from
//! CLI flags (`--backup`, `--export-notes`, `--restore`, `--backup-schedule`),
//! from the Settings tab and from unit tests.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tips_core::db::{Database, validate_database_file};

use crate::images::referenced_image_files;
use crate::report::now_ms;

pub const SETTING_BACKUP_ON_STARTUP: &str = "backup_on_startup";
pub const SETTING_BACKUP_DAILY: &str = "backup_daily";
pub const SETTING_BACKUP_LAST_DAILY: &str = "backup_last_daily";
const PRE_RESTORE_PREFIX: &str = "pre-restore-";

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

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct RestoreSummary {
    pub source: String,
    pub format: String,
    pub schema_version: u32,
    pub notes: usize,
    pub todos: usize,
    pub images_restored: Vec<String>,
    pub pre_restore_backup: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Default, PartialEq, Eq)]
pub struct BackupSchedule {
    pub on_startup: bool,
    pub daily: bool,
}

impl BackupSchedule {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "false" | "0" => Some(Self {
                on_startup: false,
                daily: false,
            }),
            "startup" => Some(Self {
                on_startup: true,
                daily: false,
            }),
            "daily" => Some(Self {
                on_startup: false,
                daily: true,
            }),
            "both" | "on" | "true" | "1" => Some(Self {
                on_startup: true,
                daily: true,
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScheduledBackupOutcome {
    pub schedule: BackupSchedule,
    pub startup_backup: Option<BackupSummary>,
    pub daily_backup: Option<BackupSummary>,
    pub last_daily: Option<String>,
    pub daily_skipped: bool,
    pub error: Option<String>,
}

fn copy_images(
    images_dir: &Path,
    dest_images: &Path,
    names: &[String],
) -> Result<Vec<String>, String> {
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
pub fn backup_data(db: &Database, data_dir: &Path, dest: &Path) -> Result<BackupSummary, String> {
    std::fs::create_dir_all(dest)
        .map_err(|err| format!("create backup dir {}: {err}", dest.display()))?;
    let db_dest = dest.join("tips.db");
    db.backup_to(&db_dest)
        .map_err(|err| format!("backup database: {err:#}"))?;
    let notes = db
        .list_notes()
        .map_err(|err| format!("list notes: {err:#}"))?;
    let todos = db
        .list_todos()
        .map_err(|err| format!("list todos: {err:#}"))?;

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
pub fn export_notes(db: &Database, data_dir: &Path, dest: &Path) -> Result<ExportSummary, String> {
    let notes_dir = dest.join("notes");
    std::fs::create_dir_all(&notes_dir)
        .map_err(|err| format!("create export dir {}: {err}", notes_dir.display()))?;
    let notes = db
        .list_notes()
        .map_err(|err| format!("list notes: {err:#}"))?;
    for note in &notes {
        let title = if note.title.trim().is_empty() {
            "Untitled".to_string()
        } else {
            note.title.trim().to_string()
        };
        let stem = safe_file_stem(&title, "note");
        let path = notes_dir.join(format!("{:04}_{stem}.md", note.id));
        let content = format!("# {title}\n\n{}\n", note.body.trim_end());
        std::fs::write(&path, content).map_err(|err| format!("write {}: {err}", path.display()))?;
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

fn unique_backup_dir(data_dir: &Path, prefix: &str) -> PathBuf {
    let base = data_dir.join("backups");
    let stamp = now_ms();
    let first = base.join(format!("{prefix}{stamp}"));
    if !first.exists() {
        return first;
    }
    for n in 1..10_000 {
        let candidate = base.join(format!("{prefix}{stamp}_{n}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    base.join(format!("{prefix}{stamp}_{}", std::process::id()))
}

/// Default timestamped destination under `<data_dir>/backups/<ms>`.
pub fn default_backup_dir(data_dir: &Path) -> PathBuf {
    unique_backup_dir(data_dir, "")
}

/// Default timestamped destination under `<data_dir>/exports/<ms>`.
pub fn default_export_dir(data_dir: &Path) -> PathBuf {
    let base = data_dir.join("exports");
    let stamp = now_ms();
    let first = base.join(stamp.to_string());
    if !first.exists() {
        return first;
    }
    for n in 1..10_000 {
        let candidate = base.join(format!("{stamp}_{n}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    base.join(format!("{stamp}_{}", std::process::id()))
}

// --- Scheduled backups -----------------------------------------------------

fn setting_enabled(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("true" | "1" | "yes" | "on")
    )
}

pub fn read_schedule(db: &Database) -> BackupSchedule {
    BackupSchedule {
        on_startup: setting_enabled(
            db.get_setting(SETTING_BACKUP_ON_STARTUP)
                .ok()
                .flatten()
                .as_deref(),
        ),
        daily: setting_enabled(
            db.get_setting(SETTING_BACKUP_DAILY)
                .ok()
                .flatten()
                .as_deref(),
        ),
    }
}

pub fn write_schedule(db: &Database, schedule: BackupSchedule) -> Result<(), String> {
    db.set_setting(
        SETTING_BACKUP_ON_STARTUP,
        if schedule.on_startup { "true" } else { "false" },
    )
    .map_err(|err| format!("save {SETTING_BACKUP_ON_STARTUP}: {err:#}"))?;
    db.set_setting(
        SETTING_BACKUP_DAILY,
        if schedule.daily { "true" } else { "false" },
    )
    .map_err(|err| format!("save {SETTING_BACKUP_DAILY}: {err:#}"))?;
    Ok(())
}

/// UTC day key (`YYYY-MM-DD`) derived from Unix milliseconds.
pub fn day_key_from_ms(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64;
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn today_key() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    day_key_from_ms(ms)
}

fn run_due_daily(
    db: &Database,
    data_dir: &Path,
    today: &str,
    outcome: &mut ScheduledBackupOutcome,
) {
    if !outcome.schedule.daily {
        outcome.daily_skipped = true;
        return;
    }
    if outcome.last_daily.as_deref() == Some(today) {
        outcome.daily_skipped = true;
        return;
    }
    match backup_data(db, data_dir, &unique_backup_dir(data_dir, "")) {
        Ok(summary) => {
            match db.set_setting(SETTING_BACKUP_LAST_DAILY, today) {
                Ok(()) => {
                    outcome.last_daily = Some(today.to_string());
                }
                Err(err) => {
                    outcome.error = Some(format!("record daily backup date: {err:#}"));
                }
            }
            outcome.daily_backup = Some(summary);
        }
        Err(err) => {
            outcome.error = Some(format!("daily backup: {err}"));
        }
    }
}

/// Run the startup backup (if enabled) and the daily backup (if enabled and
/// not yet taken today). Used once during app startup.
pub fn run_scheduled_backups(
    db: &Database,
    data_dir: &Path,
    today: &str,
) -> ScheduledBackupOutcome {
    let schedule = read_schedule(db);
    let mut outcome = ScheduledBackupOutcome {
        schedule,
        last_daily: db.get_setting(SETTING_BACKUP_LAST_DAILY).ok().flatten(),
        ..Default::default()
    };
    if schedule.on_startup {
        match backup_data(db, data_dir, &unique_backup_dir(data_dir, "")) {
            Ok(summary) => outcome.startup_backup = Some(summary),
            Err(err) => outcome.error = Some(format!("startup backup: {err}")),
        }
    }
    run_due_daily(db, data_dir, today, &mut outcome);
    outcome
}

/// Periodic check used by the UI timer (daily backup only).
pub fn run_daily_backup_if_due(
    db: &Database,
    data_dir: &Path,
    today: &str,
) -> ScheduledBackupOutcome {
    let schedule = read_schedule(db);
    let mut outcome = ScheduledBackupOutcome {
        schedule,
        last_daily: db.get_setting(SETTING_BACKUP_LAST_DAILY).ok().flatten(),
        ..Default::default()
    };
    run_due_daily(db, data_dir, today, &mut outcome);
    outcome
}

// --- Restore ---------------------------------------------------------------

enum PreparedRestore {
    Backup {
        source_db: PathBuf,
        images_dir: PathBuf,
    },
    Export {
        notes: Vec<(String, String)>,
        images_dir: PathBuf,
    },
}

fn parse_export_notes(notes_dir: &Path) -> Result<Vec<(String, String)>, String> {
    let entries = std::fs::read_dir(notes_dir)
        .map_err(|err| format!("read export notes dir {}: {err}", notes_dir.display()))?;
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("read export entry: {err}"))?;
        if entry.file_type().map(|ft| ft.is_file()).unwrap_or(false)
            && entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            files.push(entry.path());
        }
    }
    files.sort();
    let mut notes = Vec::new();
    for file in files {
        let content = std::fs::read_to_string(&file)
            .map_err(|err| format!("read exported note {}: {err}", file.display()))?;
        let mut lines = content.lines();
        let Some(first) = lines.next() else {
            continue;
        };
        if let Some(title) = first.strip_prefix("# ") {
            let body: String = lines.collect::<Vec<_>>().join("\n");
            notes.push((
                title.trim().to_string(),
                body.trim_start_matches('\n').trim_end().to_string(),
            ));
        } else {
            let stem = file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled");
            let title = stem
                .split_once('_')
                .map(|(_, rest)| rest)
                .unwrap_or(stem)
                .replace('_', " ");
            notes.push((title, content.trim_end().to_string()));
        }
    }
    Ok(notes)
}

fn prepare_restore(source: &Path) -> Result<PreparedRestore, String> {
    if !source.exists() {
        return Err(format!("restore source not found: {}", source.display()));
    }
    let source_db = source.join("tips.db");
    if source_db.is_file() {
        let validation = validate_database_file(&source_db)
            .map_err(|err| format!("invalid backup database: {err:#}"))?;
        let manifest_path = source.join("backup.json");
        if manifest_path.is_file() {
            let text = std::fs::read_to_string(&manifest_path)
                .map_err(|err| format!("read {}: {err}", manifest_path.display()))?;
            let manifest: serde_json::Value = serde_json::from_str(&text).map_err(|err| {
                format!("invalid backup manifest {}: {err}", manifest_path.display())
            })?;
            if let Some(version) = manifest.get("schema_version").and_then(|v| v.as_u64())
                && version as u32 != validation.schema_version
            {
                return Err(format!(
                    "backup manifest schema v{version} does not match database schema v{}",
                    validation.schema_version
                ));
            }
        }
        return Ok(PreparedRestore::Backup {
            source_db,
            images_dir: source.join("images"),
        });
    }
    let notes_dir = source.join("notes");
    if notes_dir.is_dir() {
        let manifest_path = source.join("export.json");
        if !manifest_path.is_file() {
            return Err(format!(
                "export directory {} is missing export.json",
                source.display()
            ));
        }
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|err| format!("read {}: {err}", manifest_path.display()))?;
        serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|err| format!("invalid export manifest {}: {err}", manifest_path.display()))?;
        let notes = parse_export_notes(&notes_dir)?;
        if notes.is_empty() {
            return Err(format!(
                "no Markdown notes found in {}",
                notes_dir.display()
            ));
        }
        return Ok(PreparedRestore::Export {
            notes,
            images_dir: source.join("images"),
        });
    }
    Err(format!(
        "{} is not a Tips backup (tips.db) or export (notes/*.md + export.json)",
        source.display()
    ))
}

fn replace_images_dir(images_src: &Path, data_dir: &Path) -> Result<Vec<String>, String> {
    let dest = data_dir.join("images");
    let mut names: Vec<String> = Vec::new();
    if images_src.is_dir() {
        let entries = std::fs::read_dir(images_src)
            .map_err(|err| format!("read restore images dir {}: {err}", images_src.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| format!("read restore image entry: {err}"))?;
            if entry.file_type().map(|ft| ft.is_file()).unwrap_or(false)
                && let Some(name) = entry.file_name().to_str()
            {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    let nonce = format!("{}-{}", std::process::id(), now_ms());
    let staging = data_dir.join(format!("images.restore-{nonce}"));
    let old = data_dir.join(format!("images.old-{nonce}"));
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::remove_dir_all(&old);
    if !names.is_empty() {
        std::fs::create_dir_all(&staging)
            .map_err(|err| format!("create {}: {err}", staging.display()))?;
        for name in &names {
            let from = images_src.join(name);
            let to = staging.join(name);
            if let Err(err) = std::fs::copy(&from, &to) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(format!("copy restored image {}: {err}", from.display()));
            }
        }
    }
    if dest.exists() {
        std::fs::rename(&dest, &old)
            .map_err(|err| format!("move old images dir {}: {err}", dest.display()))?;
    }
    if !names.is_empty()
        && let Err(err) = std::fs::rename(&staging, &dest)
    {
        let _ = std::fs::rename(&old, &dest);
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("replace images dir {}: {err}", dest.display()));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(names)
}

fn pre_restore_backup(db: &Database, data_dir: &Path) -> Result<PathBuf, String> {
    let dest = unique_backup_dir(data_dir, PRE_RESTORE_PREFIX);
    backup_data(db, data_dir, &dest)?;
    Ok(dest)
}

fn raw_database_backup(db_path: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    let dest = unique_backup_dir(data_dir, PRE_RESTORE_PREFIX);
    std::fs::create_dir_all(&dest).map_err(|err| format!("create {}: {err}", dest.display()))?;
    std::fs::copy(db_path, dest.join("tips.db"))
        .map_err(|err| format!("copy raw database {}: {err}", db_path.display()))?;
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = db_path.as_os_str().to_os_string();
        sidecar.push(suffix);
        let sidecar = PathBuf::from(sidecar);
        if sidecar.is_file() {
            let name = format!("tips.db{suffix}");
            let _ = std::fs::copy(&sidecar, dest.join(name));
        }
    }
    let manifest = serde_json::json!({
        "generated_at_ms": now_ms(),
        "raw_copy": true,
    });
    let manifest_path = dest.join("backup.json");
    let _ = std::fs::write(
        manifest_path,
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    );
    Ok(dest)
}

fn apply_prepared_restore(
    db: &mut Database,
    data_dir: &Path,
    prepared: PreparedRestore,
) -> Result<(String, u32, usize, usize, Vec<String>), String> {
    match prepared {
        PreparedRestore::Backup {
            source_db,
            images_dir,
        } => {
            db.restore_from_file(&source_db)
                .map_err(|err| format!("restore database: {err:#}"))?;
            let images = replace_images_dir(&images_dir, data_dir)?;
            let notes = db
                .list_notes()
                .map_err(|err| format!("list restored notes: {err:#}"))?
                .len();
            let todos = db
                .list_todos()
                .map_err(|err| format!("list restored todos: {err:#}"))?
                .len();
            let schema = db
                .schema_version()
                .map_err(|err| format!("read restored schema version: {err:#}"))?;
            Ok(("backup".to_string(), schema, notes, todos, images))
        }
        PreparedRestore::Export { notes, images_dir } => {
            let count = notes.len();
            db.replace_notes(&notes)
                .map_err(|err| format!("restore notes: {err:#}"))?;
            let images = replace_images_dir(&images_dir, data_dir)?;
            let todos = db
                .list_todos()
                .map_err(|err| format!("list todos: {err:#}"))?
                .len();
            let schema = db
                .schema_version()
                .map_err(|err| format!("read schema version: {err:#}"))?;
            Ok(("export".to_string(), schema, count, todos, images))
        }
    }
}

/// Restore into an already-open database (Settings tab). Validates the source
/// first, then backs up the current data before replacing DB content/images.
pub fn restore_into_db(
    db: &mut Database,
    data_dir: &Path,
    source: &Path,
) -> Result<RestoreSummary, String> {
    let prepared = prepare_restore(source)?;
    let pre_backup = pre_restore_backup(db, data_dir)?;
    let (format, schema_version, notes, todos, images_restored) =
        apply_prepared_restore(db, data_dir, prepared)?;
    Ok(RestoreSummary {
        source: source.display().to_string(),
        format,
        schema_version,
        notes,
        todos,
        images_restored,
        pre_restore_backup: Some(pre_backup.display().to_string()),
    })
}

/// Headless restore (`--restore`) for a closed app. Handles a corrupt current
/// database by preserving a raw copy before recreating it.
pub fn restore_data(source: &Path, data_dir: &Path) -> Result<RestoreSummary, String> {
    let prepared = prepare_restore(source)?;
    std::fs::create_dir_all(data_dir)
        .map_err(|err| format!("create data dir {}: {err}", data_dir.display()))?;
    let db_path = data_dir.join("tips.db");
    let mut raw_pre: Option<PathBuf> = None;
    let mut db = if db_path.is_file() {
        match Database::open(&db_path) {
            Ok(db) => db,
            Err(open_err) => {
                let pre = raw_database_backup(&db_path, data_dir)?;
                for candidate in [
                    db_path.clone(),
                    PathBuf::from(format!("{}-wal", db_path.display())),
                    PathBuf::from(format!("{}-shm", db_path.display())),
                ] {
                    let _ = std::fs::remove_file(candidate);
                }
                let fresh = Database::open(&db_path).map_err(|err| {
                    format!(
                        "open fresh database after backing up unreadable one ({open_err:#}): {err:#}"
                    )
                })?;
                raw_pre = Some(pre);
                fresh
            }
        }
    } else {
        Database::open(&db_path)
            .map_err(|err| format!("open database {}: {err:#}", db_path.display()))?
    };
    let pre_backup = if let Some(path) = raw_pre {
        path
    } else {
        pre_restore_backup(&db, data_dir)?
    };
    let (format, schema_version, notes, todos, images_restored) =
        apply_prepared_restore(&mut db, data_dir, prepared)?;
    Ok(RestoreSummary {
        source: source.display().to_string(),
        format,
        schema_version,
        notes,
        todos,
        images_restored,
        pre_restore_backup: Some(pre_backup.display().to_string()),
    })
}

/// Backup directories under `<data_dir>/backups/`, oldest to newest, skipping
/// automatic pre-restore safety copies.
pub fn list_backup_dirs(data_dir: &Path) -> Vec<PathBuf> {
    let base = data_dir.join("backups");
    let Ok(entries) = std::fs::read_dir(&base) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join("tips.db").is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if name.starts_with(PRE_RESTORE_PREFIX) {
            continue;
        }
        dirs.push((name, path));
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    dirs.into_iter().map(|(_, path)| path).collect()
}

/// Most recent valid backup, used by the Settings restore action.
pub fn latest_restore_source(data_dir: &Path) -> Result<PathBuf, String> {
    for candidate in list_backup_dirs(data_dir).into_iter().rev() {
        if prepare_restore(&candidate).is_ok() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "no valid backups found under {}",
        data_dir.join("backups").display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("tips-backup-{tag}-{}-{n}", std::process::id()));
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
        assert_eq!(backed.schema_version().unwrap(), 4);
        assert_eq!(backed.list_notes().unwrap().len(), 2);
        assert_eq!(backed.list_todos().unwrap().len(), 1);
        assert_eq!(backed.get_note(1).unwrap().unwrap().title, "First");
        // Overwriting an existing backup destination works.
        let again = backup_data(&db, &data_dir, &dest).unwrap();
        assert_eq!(again.notes, 2);
        let _ = std::fs::remove_dir_all(data_dir.parent().unwrap());
    }

    #[test]
    fn restore_backup_replaces_data_and_auto_backs_up_current() {
        let (data_dir, mut db) = fixture();
        let backup_dir = data_dir.join("backups").join("snap");
        backup_data(&db, &data_dir, &backup_dir).unwrap();

        // Mutate the current database and images after taking the backup.
        db.update_note(1, "Changed locally", "modified body")
            .unwrap();
        db.delete_todo(1).unwrap();
        std::fs::write(data_dir.join("images").join("local-only.png"), b"local").unwrap();

        let summary = restore_into_db(&mut db, &data_dir, &backup_dir).unwrap();
        assert_eq!(summary.format, "backup");
        assert_eq!(summary.schema_version, 4);
        assert_eq!(summary.notes, 2);
        assert_eq!(summary.todos, 1);
        assert_eq!(summary.images_restored, vec!["orphan.png", "used.png"]);
        let notes = db.list_notes().unwrap();
        assert!(notes.iter().any(|n| n.title == "First"));
        assert!(!notes.iter().any(|n| n.title == "Changed locally"));
        assert_eq!(db.list_todos().unwrap().len(), 1);
        assert!(!data_dir.join("images").join("local-only.png").exists());
        assert!(data_dir.join("images").join("used.png").is_file());

        // Pre-restore safety copy contains the pre-restore state.
        let pre_path = summary.pre_restore_backup.expect("pre-restore backup path");
        assert!(pre_path.contains("pre-restore-"));
        let pre_db = Database::open(&PathBuf::from(&pre_path).join("tips.db")).unwrap();
        let pre_notes = pre_db.list_notes().unwrap();
        assert!(pre_notes.iter().any(|n| n.title == "Changed locally"));
        assert!(pre_db.list_todos().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(data_dir.parent().unwrap());
    }

    #[test]
    fn restore_rejects_newer_schema_and_leaves_current_data_untouched() {
        let (data_dir, mut db) = fixture();
        let backup_dir = data_dir.join("backups").join("snap");
        backup_data(&db, &data_dir, &backup_dir).unwrap();
        {
            let conn_db = Database::open(&backup_dir.join("tips.db")).unwrap();
            conn_db
                .connection()
                .execute(
                    "INSERT INTO schema_migrations (version, name) VALUES (99, 'future')",
                    [],
                )
                .unwrap();
        }
        db.update_note(1, "Keep me", "still here").unwrap();
        let backups_before = std::fs::read_dir(data_dir.join("backups")).unwrap().count();
        let err = restore_into_db(&mut db, &data_dir, &backup_dir).unwrap_err();
        assert!(err.contains("newer than supported"), "err={err}");
        let notes = db.list_notes().unwrap();
        assert!(notes.iter().any(|n| n.title == "Keep me"));
        let backups_after = std::fs::read_dir(data_dir.join("backups")).unwrap().count();
        assert_eq!(
            backups_before, backups_after,
            "invalid source must not create a backup"
        );
        let _ = std::fs::remove_dir_all(data_dir.parent().unwrap());
    }

    #[test]
    fn restore_data_handles_export_and_keeps_todos_settings() {
        let (data_dir, mut db) = fixture();
        let export_dir = data_dir.join("exports").join("exp");
        export_notes(&db, &data_dir, &export_dir).unwrap();
        db.set_setting("theme", "dark").unwrap();
        let summary = restore_into_db(&mut db, &data_dir, &export_dir).unwrap();
        assert_eq!(summary.format, "export");
        assert_eq!(summary.notes, 2);
        assert_eq!(summary.todos, 1, "export restore keeps todos");
        assert_eq!(summary.images_restored, vec!["used.png"]);
        assert_eq!(db.get_setting("theme").unwrap().as_deref(), Some("dark"));
        let notes = db.list_notes().unwrap();
        assert!(notes.iter().any(|n| n.title == "First"));
        assert!(notes.iter().any(|n| n.title == "Second"));
        assert!(data_dir.join("images").join("used.png").is_file());
        assert!(!data_dir.join("images").join("orphan.png").exists());

        // Headless restore into a brand new data dir from a backup directory.
        let fresh = data_dir.parent().unwrap().join("fresh-data");
        let backup_dir = data_dir.join("backups").join("snap2");
        backup_data(&db, &data_dir, &backup_dir).unwrap();
        let cli_summary = restore_data(&backup_dir, &fresh).unwrap();
        assert_eq!(cli_summary.format, "backup");
        assert_eq!(cli_summary.notes, 2);
        assert_eq!(cli_summary.schema_version, 4);
        assert!(PathBuf::from(cli_summary.pre_restore_backup.unwrap()).is_dir());
        let fresh_db = Database::open(&fresh.join("tips.db")).unwrap();
        assert_eq!(fresh_db.list_notes().unwrap().len(), 2);
        assert!(fresh.join("images").join("used.png").is_file());
        let _ = std::fs::remove_dir_all(data_dir.parent().unwrap());
    }

    #[test]
    fn scheduled_backups_respect_settings_and_daily_once_per_day() {
        let dir = temp_dir("schedule");
        let db = Database::open(&dir.join("tips.db")).unwrap();
        db.create_note("scheduled", "body", false).unwrap();
        // Off by default.
        let off = run_scheduled_backups(&db, &dir, "2024-01-01");
        assert!(off.startup_backup.is_none());
        assert!(off.daily_backup.is_none());
        assert!(off.daily_skipped);

        write_schedule(
            &db,
            BackupSchedule {
                on_startup: true,
                daily: true,
            },
        )
        .unwrap();
        let first = run_scheduled_backups(&db, &dir, "2024-01-01");
        assert!(first.startup_backup.is_some());
        assert!(first.daily_backup.is_some());
        assert_eq!(first.last_daily.as_deref(), Some("2024-01-01"));
        assert!(!first.daily_skipped);
        assert_eq!(
            db.get_setting(SETTING_BACKUP_LAST_DAILY)
                .unwrap()
                .as_deref(),
            Some("2024-01-01")
        );
        let count_after_first = list_backup_dirs(&dir).len();
        assert_eq!(count_after_first, 2, "startup + daily backup");

        // Same day: startup backup runs again, daily is skipped.
        let second = run_scheduled_backups(&db, &dir, "2024-01-01");
        assert!(second.startup_backup.is_some());
        assert!(second.daily_backup.is_none());
        assert!(second.daily_skipped);
        assert_eq!(list_backup_dirs(&dir).len(), count_after_first + 1);

        // Periodic check same day does nothing, next day creates one backup.
        let same_day = run_daily_backup_if_due(&db, &dir, "2024-01-01");
        assert!(same_day.daily_backup.is_none());
        assert!(same_day.daily_skipped);
        let next_day = run_daily_backup_if_due(&db, &dir, "2024-01-02");
        assert!(next_day.daily_backup.is_some());
        assert_eq!(next_day.last_daily.as_deref(), Some("2024-01-02"));
        assert_eq!(list_backup_dirs(&dir).len(), count_after_first + 2);

        // Parse CLI schedule values and day keys.
        assert_eq!(
            BackupSchedule::parse("off"),
            Some(BackupSchedule::default())
        );
        assert_eq!(
            BackupSchedule::parse("both"),
            Some(BackupSchedule {
                on_startup: true,
                daily: true
            })
        );
        assert_eq!(
            BackupSchedule::parse("daily"),
            Some(BackupSchedule {
                on_startup: false,
                daily: true
            })
        );
        assert!(BackupSchedule::parse("hourly").is_none());
        assert_eq!(day_key_from_ms(0), "1970-01-01");
        assert_eq!(day_key_from_ms(1_704_067_200_000), "2024-01-01");
        assert_eq!(day_key_from_ms(1_704_157_600_000), "2024-01-02");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn latest_restore_source_skips_pre_restore_copies() {
        let dir = temp_dir("latest");
        let db = Database::open(&dir.join("tips.db")).unwrap();
        db.create_note("n", "b", false).unwrap();
        let normal = dir.join("backups").join("1000");
        backup_data(&db, &dir, &normal).unwrap();
        let pre = dir.join("backups").join("pre-restore-2000");
        backup_data(&db, &dir, &pre).unwrap();
        assert_eq!(latest_restore_source(&dir).unwrap(), normal);
        let _ = std::fs::remove_dir_all(&dir);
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
