//! Machine-readable M0 verification report written by the running app.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tips_core::db::AppliedMigration;
use tips_core::snap::SnapHit;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct WindowReport {
    pub platform: String,
    pub raw_handle: Option<String>,
    pub borderless_requested: bool,
    pub borderless_applied: bool,
    pub always_on_top_requested: bool,
    pub always_on_top_applied: bool,
    pub initial_bounds: Option<[f64; 4]>,
    pub chrome_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DbReport {
    pub path: String,
    pub schema_version: u32,
    pub applied_migrations: Vec<AppliedMigration>,
    pub newly_applied: Vec<AppliedMigration>,
    pub journal_mode: String,
    pub foreign_keys: bool,
    pub integrity_check: String,
    pub fts5_compiled: bool,
    pub fts5_query: String,
    pub fts5_hits: Vec<String>,
    pub note_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct I18nReport {
    pub locale: String,
    pub label: String,
    pub title: String,
    pub subtitle: String,
    pub missing_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct HotkeyReport {
    pub binding: String,
    pub registered: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TrayReport {
    pub backend: String,
    pub initialized: bool,
    pub error: Option<String>,
    pub menu_locale: String,
    pub menu_items: Vec<String>,
    pub refresh_count: u32,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ImageReport {
    pub picker_attempts: u32,
    pub picker_selected: u32,
    pub picker_fallback: u32,
    pub last_picker_result: String,
    pub cleanup_runs: u32,
    pub removed_orphans: Vec<String>,
    pub cleanup_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct AutostartReport {
    pub enabled: bool,
    pub path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct InstanceReport {
    pub lock_path: Option<String>,
    pub ipc_endpoint: Option<String>,
    pub ipc_ready: bool,
    pub wake_requests: u32,
    pub last_wake_ms: Option<u64>,
    pub wake_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct UiReport {
    pub opacity_percent: u32,
    pub font_size: u32,
    pub font_rem_size: u32,
    pub font_family: String,
    pub pinned: bool,
    pub snap_enabled: bool,
    pub resolved_theme: String,
    pub debug_terminal_enabled: bool,
    pub debug_terminal_visible: bool,
    pub debug_terminal_forced: bool,
    pub terminal_commands: u32,
    pub quick_capture_open: bool,
    pub quick_capture_kind: String,
    pub layout_mode: String,
    pub active_tab: String,
    pub drag_events: u32,
    pub resize_events: u32,
    pub last_resize_edge: Option<String>,
    pub window_resizable: bool,
    pub min_window_width: f64,
    pub min_window_height: f64,
    pub action_bar_capacity: u32,
    pub pinned_actions: BTreeMap<String, Vec<String>>,
    pub action_menu_open: Option<String>,
    pub format_actions: u32,
    pub last_format_action: Option<String>,
    pub minimize_events: u32,
    pub note_search_query: String,
    pub visible_note_count: u32,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BackupReport {
    pub on_startup: bool,
    pub daily: bool,
    pub startup_backup: Option<String>,
    pub daily_backup: Option<String>,
    pub last_daily: Option<String>,
    pub daily_skipped: bool,
    pub restore_runs: u32,
    pub last_restore_source: Option<String>,
    pub last_restore_format: Option<String>,
    pub last_restore_pre_backup: Option<String>,
    pub last_restore_error: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapEvent {
    pub timestamp_ms: u64,
    pub from: [f64; 4],
    pub to: [f64; 4],
    pub hits: Vec<SnapHit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyEvent {
    pub timestamp_ms: u64,
    pub id: u32,
    pub state: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapReport {
    pub threshold_px: f64,
    pub screen_bounds: Option<[f64; 4]>,
    pub peer_bounds: Option<[f64; 4]>,
    pub events: Vec<SnapEvent>,
}

impl Default for SnapReport {
    fn default() -> Self {
        Self {
            threshold_px: 12.0,
            screen_bounds: None,
            peer_bounds: None,
            events: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Report {
    pub generated_at_ms: u64,
    pub gpui_version: String,
    pub ui_backend: String,
    pub theme: String,
    pub window: WindowReport,
    pub db: DbReport,
    pub i18n: I18nReport,
    pub hotkey: HotkeyReport,
    pub tray: TrayReport,
    pub images: ImageReport,
    pub autostart: AutostartReport,
    pub instance: InstanceReport,
    pub backup: BackupReport,
    pub ui: UiReport,
    pub snap: SnapReport,
    pub hotkey_events: Vec<HotkeyEvent>,
    pub tray_events: u32,
    pub errors: Vec<String>,
}

impl Report {
    pub fn new(ui_backend: &str) -> Self {
        let mut report = Self::default();
        report.generated_at_ms = now_ms();
        report.gpui_version = "0.3.0".to_string();
        report.ui_backend = ui_backend.to_string();
        report.theme = "light".to_string();
        report.snap.threshold_px = 12.0;
        report
    }

    pub fn write(&mut self, path: Option<&Path>) {
        self.generated_at_ms = now_ms();
        let Some(path) = path else {
            return;
        };
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(err) = std::fs::create_dir_all(parent)
        {
            log::error!(
                "failed to create report directory {}: {err}",
                parent.display()
            );
            return;
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                let tmp = path.with_extension("json.tmp");
                let result = std::fs::write(&tmp, json).and_then(|_| {
                    std::fs::rename(&tmp, path).or_else(|_| {
                        // Windows cannot rename over an existing file.
                        let _ = std::fs::remove_file(path);
                        std::fs::rename(&tmp, path)
                    })
                });
                if let Err(err) = result {
                    log::error!("failed to write report {}: {err}", path.display());
                }
            }
            Err(err) => log::error!("failed to serialize report: {err}"),
        }
    }
}
