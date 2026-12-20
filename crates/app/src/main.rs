//! Tips — M0 technical validation app (GPUI 0.3.0).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod backup;
mod debug_terminal;
mod hotkey;
mod images;
mod instance_ipc;
mod picker;
mod platform;
mod report;
mod single_instance;
mod tray;
mod v3;
mod view;

use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{Context as _, Result};
use gpui::{
    App, AppContext as _, Bounds, Context, Render, SharedString, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions, div,
    point, prelude::*, px, rgb, size,
};
use tips_core::db::Database;
use tips_core::i18n::{I18n, Locale};
use tips_core::snap::Rect;

use crate::hotkey::HotkeyRegistration;
use crate::report::{DbReport, HotkeyReport, Report, TrayReport};
use crate::view::AppView;

#[cfg(feature = "gpui-component-ui")]
const UI_BACKEND: &str = "gpui-component 1.0.0 (Root + Theme + Textarea + Markdown TextView)";
#[cfg(not(feature = "gpui-component-ui"))]
const UI_BACKEND: &str = "gpui 0.3.0 fallback (plain GPUI elements)";

const TRAY_BACKEND: &str = "tray-icon 0.28 ksni";

#[derive(Debug, Clone)]
struct Args {
    data_dir: PathBuf,
    locale: Locale,
    locale_explicit: bool,
    theme: Option<String>,
    report: Option<PathBuf>,
    peer_window: bool,
    snap_threshold: f64,
    main_bounds: Rect,
    peer_bounds: Rect,
    no_tray: bool,
    no_hotkey: bool,
    no_single_instance: bool,
    debug_terminal: bool,
    install_autostart: bool,
    remove_autostart: bool,
    backup: Option<PathBuf>,
    export_notes: Option<PathBuf>,
    restore: Option<PathBuf>,
    backup_schedule: Option<backup::BackupSchedule>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            data_dir: default_data_dir(),
            locale: Locale::default(),
            locale_explicit: false,
            theme: None,
            report: None,
            peer_window: false,
            snap_threshold: 12.0,
            // MVP compact layout: narrow always-on-top window (320–420 wide).
            main_bounds: Rect::new(100.0, 100.0, 380.0, 680.0),
            peer_bounds: Rect::new(760.0, 220.0, 300.0, 220.0),
            no_tray: false,
            no_hotkey: false,
            no_single_instance: false,
            debug_terminal: false,
            install_autostart: false,
            remove_autostart: false,
            backup: None,
            export_notes: None,
            restore: None,
            backup_schedule: None,
        }
    }
}

fn normalize_theme(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "light" => Some("light"),
        "dark" => Some("dark"),
        "system" => Some("system"),
        _ => None,
    }
}

fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA")
            && !appdata.is_empty()
        {
            return PathBuf::from(appdata).join("tips");
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA")
            && !local.is_empty()
        {
            return PathBuf::from(local).join("tips");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME")
            && !home.is_empty()
        {
            return PathBuf::from(home)
                .join("Library/Application Support")
                .join("tips");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("tips");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".local/share/tips");
    }
    PathBuf::from("./m0-output/data")
}

fn parse_rect(input: &str, flag: &str) -> Result<Rect, String> {
    let parts: Vec<&str> = input.split(',').map(|s| s.trim()).collect();
    if parts.len() != 4 {
        return Err(format!("{flag} expects `x,y,width,height`, got `{input}`"));
    }
    let nums: Vec<f64> = parts
        .iter()
        .map(|p| {
            p.parse::<f64>()
                .map_err(|_| format!("{flag}: invalid number `{p}`"))
        })
        .collect::<Result<_, _>>()?;
    Ok(Rect::new(nums[0], nums[1], nums[2], nums[3]))
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args::default();
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--data-dir" => {
                let value = iter.next().ok_or("--data-dir requires a path")?;
                args.data_dir = PathBuf::from(value);
            }
            "--locale" => {
                let value = iter.next().ok_or("--locale requires a value")?;
                args.locale = Locale::from_str(&value)?;
                args.locale_explicit = true;
            }
            "--theme" => {
                let value = iter.next().ok_or("--theme requires a value")?;
                let normalized = normalize_theme(&value).ok_or_else(|| {
                    format!("invalid --theme `{value}` (expected light, dark or system)")
                })?;
                args.theme = Some(normalized.to_string());
            }
            "--report" => {
                let value = iter.next().ok_or("--report requires a path")?;
                args.report = Some(PathBuf::from(value));
            }
            "--peer-window" => args.peer_window = true,
            "--snap-threshold" => {
                let value = iter.next().ok_or("--snap-threshold requires a number")?;
                args.snap_threshold = value
                    .parse::<f64>()
                    .map_err(|_| format!("invalid --snap-threshold `{value}`"))?;
            }
            "--main-bounds" => {
                let value = iter.next().ok_or("--main-bounds requires x,y,w,h")?;
                args.main_bounds = parse_rect(&value, "--main-bounds")?;
            }
            "--peer-bounds" => {
                let value = iter.next().ok_or("--peer-bounds requires x,y,w,h")?;
                args.peer_bounds = parse_rect(&value, "--peer-bounds")?;
            }
            "--no-tray" => args.no_tray = true,
            "--no-hotkey" => args.no_hotkey = true,
            "--no-single-instance" => args.no_single_instance = true,
            "--debug-terminal" => args.debug_terminal = true,
            "--install-autostart" => args.install_autostart = true,
            "--remove-autostart" => args.remove_autostart = true,
            "--backup" => {
                let value = iter.next().ok_or("--backup requires a directory")?;
                args.backup = Some(PathBuf::from(value));
            }
            "--export-notes" => {
                let value = iter.next().ok_or("--export-notes requires a directory")?;
                args.export_notes = Some(PathBuf::from(value));
            }
            "--restore" => {
                let value = iter
                    .next()
                    .ok_or("--restore requires a backup or export directory")?;
                args.restore = Some(PathBuf::from(value));
            }
            "--backup-schedule" => {
                let value = iter
                    .next()
                    .ok_or("--backup-schedule requires off|startup|daily|both")?;
                let schedule = backup::BackupSchedule::parse(&value).ok_or_else(|| {
                    format!(
                        "invalid --backup-schedule `{value}` (expected off, startup, daily or both)"
                    )
                })?;
                args.backup_schedule = Some(schedule);
            }
            "--help" | "-h" => {
                println!(
                    "tips-app [options]\n\
                     \n\
                     Options:\n\
                       --data-dir <DIR>          SQLite data directory (default: XDG data dir)\n\
                       --locale <zh-CN|en>       UI language (default: saved setting or zh-CN)\n\
                       --theme <light|dark|system>  UI theme (default: saved setting or light)\n\
                       --report <FILE>           Write JSON verification report\n\
                       --peer-window             Open a second window as a snapping target\n\
                       --snap-threshold <PX>     Edge snap threshold in logical px (default: 12)\n\
                       --main-bounds <x,y,w,h>   Main window bounds (default: 100,100,380,680)\n\
                       --peer-bounds <x,y,w,h>   Peer window bounds (default: 760,220,300,220)\n\
                       --no-tray                 Skip tray initialization\n\
                       --no-hotkey               Skip global hotkey registration\n\
                       --no-single-instance      Disable the data-dir instance lock and IPC wake\n\
                       --debug-terminal          Show the in-app debug terminal (off by default)\n\
                       --install-autostart       Write the OS autostart entry and exit\n\
                       --remove-autostart        Remove the OS autostart entry and exit\n\
                       --backup <DIR>            Back up SQLite + images + manifest to DIR and exit\n\
                       --export-notes <DIR>      Export notes as Markdown + referenced images and exit\n\
                       --restore <DIR>           Validate and restore a backup or export dir (auto-backs up current data)\n\
                       --backup-schedule <MODE>  Set scheduled backups: off|startup|daily|both (saved in settings) and exit"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(args)
}

fn init_database(db_path: &std::path::Path) -> Result<(Database, DbReport)> {
    let (db, newly_applied) = Database::open_with_applied(db_path)
        .with_context(|| format!("opening database {}", db_path.display()))?;
    let existing = db.list_notes().context("listing notes")?;
    if existing.is_empty() {
        db.create_note(
            "Welcome to Tips",
            "Tips validates borderless windows, screen edge snapping and global hotkeys with GPUI 0.3.0.",
            false,
        )
        .context("seeding sample note 1")?;
        db.create_note(
            "SQLite FTS5 check",
            "Bundled SQLite runs migrations in WAL mode and indexes notes with FTS5.",
            true,
        )
        .context("seeding sample note 2")?;
    }
    let notes = db.list_notes().context("listing notes after seed")?;
    let query = "snap*";
    let hits = db
        .search_notes(query)
        .context("running FTS5 search")?
        .into_iter()
        .map(|note| note.title)
        .collect();

    let report = DbReport {
        path: db_path.display().to_string(),
        schema_version: db.schema_version().context("reading schema version")?,
        applied_migrations: db.applied_migrations().context("reading migrations")?,
        newly_applied,
        journal_mode: db.journal_mode().context("reading journal mode")?,
        foreign_keys: db
            .foreign_keys_enabled()
            .context("reading foreign_keys pragma")?,
        integrity_check: db.integrity_check().context("integrity_check")?,
        fts5_compiled: db.fts5_compiled().context("checking FTS5 compile option")?,
        fts5_query: query.to_string(),
        fts5_hits: hits,
        note_count: notes.len(),
        error: None,
    };
    Ok((db, report))
}

struct PeerView {
    label: SharedString,
    _tasks: Vec<gpui::Task<()>>,
}

impl PeerView {
    fn new(window: &mut Window, cx: &mut Context<Self>, label: SharedString, bounds: Rect) -> Self {
        // WMs may center new windows (xfwm4 default placement); place the peer
        // window explicitly so its on-screen bounds match the configured rect.
        let task = cx.spawn_in(window, async move |this, cx| {
            for delay_ms in [250u64, 500u64, 750u64] {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(delay_ms))
                    .await;
                let res = this.update_in(cx, |_, window, _| {
                    let current = window.bounds();
                    let target = Bounds::new(
                        point(px(bounds.x as f32), px(bounds.y as f32)),
                        current.size,
                    );
                    if let Err(err) = platform::move_window(window, target) {
                        log::error!("peer placement failed: {err:#}");
                    }
                });
                if res.is_err() {
                    return;
                }
            }
        });
        Self {
            label,
            _tasks: vec![task],
        }
    }
}

impl Render for PeerView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x1f2937))
            .text_color(rgb(0xf9fafb))
            .border_2()
            .border_color(rgb(0xf59e0b))
            .font_family(if cfg!(target_os = "linux") {
                "Noto Sans CJK SC"
            } else {
                ".SystemUIFont"
            })
            .child(self.label.clone())
    }
}

fn bounds_from_rect(rect: Rect) -> Bounds<gpui::Pixels> {
    Bounds::new(
        point(px(rect.x as f32), px(rect.y as f32)),
        size(px(rect.w as f32), px(rect.h as f32)),
    )
}

fn main() {
    debug_terminal::init_logging("info,gpui=info");

    let args = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("arg error: {err}");
            std::process::exit(2);
        }
    };

    // Headless maintenance commands run before the single-instance lock so
    // backups/exports can operate while the GUI app is open.
    if args.install_autostart || args.remove_autostart {
        let enabled = args.install_autostart;
        match autostart::set_enabled(enabled) {
            Ok(path) => println!(
                "autostart {}: {}",
                if enabled { "enabled" } else { "disabled" },
                path.display()
            ),
            Err(err) => {
                eprintln!("autostart error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(dest) = &args.backup {
        let db_path = args.data_dir.join("tips.db");
        let db = match Database::open(&db_path) {
            Ok(db) => db,
            Err(err) => {
                eprintln!("backup error: opening {}: {err:#}", db_path.display());
                std::process::exit(1);
            }
        };
        match backup::backup_data(&db, &args.data_dir, dest) {
            Ok(summary) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).unwrap_or_default()
                );
            }
            Err(err) => {
                eprintln!("backup error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(dest) = &args.export_notes {
        let db_path = args.data_dir.join("tips.db");
        let db = match Database::open(&db_path) {
            Ok(db) => db,
            Err(err) => {
                eprintln!("export error: opening {}: {err:#}", db_path.display());
                std::process::exit(1);
            }
        };
        match backup::export_notes(&db, &args.data_dir, dest) {
            Ok(summary) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).unwrap_or_default()
                );
            }
            Err(err) => {
                eprintln!("export error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(schedule) = args.backup_schedule {
        let db_path = args.data_dir.join("tips.db");
        let db = match Database::open(&db_path) {
            Ok(db) => db,
            Err(err) => {
                eprintln!(
                    "backup schedule error: opening {}: {err:#}",
                    db_path.display()
                );
                std::process::exit(1);
            }
        };
        match backup::write_schedule(&db, schedule) {
            Ok(()) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&schedule).unwrap_or_default()
                );
            }
            Err(err) => {
                eprintln!("backup schedule error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(source) = &args.restore {
        // Restore replaces database/images, so refuse to run while another
        // instance holds the lock.
        let _restore_lock = if args.no_single_instance {
            None
        } else {
            match single_instance::InstanceLock::acquire_in(&args.data_dir) {
                Ok(lock) => Some(lock),
                Err(single_instance::LockError::AlreadyRunning) => {
                    eprintln!(
                        "restore error: Tips is already running (data dir: {}); close it before restoring",
                        args.data_dir.display()
                    );
                    std::process::exit(1);
                }
                Err(single_instance::LockError::Io(err)) => {
                    log::warn!("single-instance lock unavailable for restore, continuing: {err}");
                    None
                }
            }
        };
        match backup::restore_data(source, &args.data_dir) {
            Ok(summary) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).unwrap_or_default()
                );
            }
            Err(err) => {
                eprintln!("restore error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    // Single-instance guard: the advisory lock is released by the OS when the
    // process exits, so a leftover lock file never blocks future launches.
    let (instance_lock_path, _instance_lock) = if args.no_single_instance {
        (None, None)
    } else {
        match single_instance::InstanceLock::acquire_in(&args.data_dir) {
            Ok(lock) => {
                log::info!("single-instance lock acquired: {}", lock.path().display());
                (Some(lock.path().display().to_string()), Some(lock))
            }
            Err(single_instance::LockError::AlreadyRunning) => {
                match instance_ipc::send_show_window(&args.data_dir) {
                    Ok(()) => {
                        eprintln!(
                            "Tips is already running (data dir: {}); sent show-window",
                            args.data_dir.display()
                        );
                        log::info!("sent show-window to the running instance");
                    }
                    Err(err) => {
                        eprintln!(
                            "Tips is already running (data dir: {}); show-window IPC failed: {err}",
                            args.data_dir.display()
                        );
                        log::error!("failed to send show-window IPC: {err}");
                    }
                }
                std::process::exit(3);
            }
            Err(single_instance::LockError::Io(err)) => {
                log::warn!("single-instance lock unavailable, continuing: {err}");
                (None, None)
            }
        }
    };

    // IPC listener for `show-window` from later launches (only when this
    // process actually owns the instance lock).
    let mut ipc_start_error = None;
    let instance_server = if _instance_lock.is_some() {
        match instance_ipc::InstanceServer::start(&args.data_dir) {
            Ok(server) => {
                log::info!("instance IPC listening on {}", server.endpoint());
                Some(server)
            }
            Err(err) => {
                log::warn!("instance IPC unavailable: {err}");
                ipc_start_error = Some(err);
                None
            }
        }
    } else {
        None
    };

    let mut report = Report::new(UI_BACKEND);
    report.gpui_version = "0.3.0".to_string();
    report.instance.lock_path = instance_lock_path;
    report.instance.ipc_ready = instance_server.is_some();
    report.instance.ipc_endpoint = instance_server
        .as_ref()
        .map(|server| server.endpoint().to_string());
    report.instance.wake_error = ipc_start_error;

    let db_path = args.data_dir.join("tips.db");
    let (db, db_report, db_error) = match init_database(&db_path) {
        Ok((db, db_report)) => (db, db_report, None),
        Err(err) => {
            let message = format!("{err:#}");
            log::error!("SQLite initialization failed: {message}");
            report.errors.push(format!("sqlite: {message}"));
            let fallback = match Database::open_in_memory() {
                Ok(db) => db,
                Err(mem_err) => {
                    eprintln!(
                        "fatal: SQLite unavailable ({message}) and in-memory fallback failed: {mem_err:#}"
                    );
                    std::process::exit(1);
                }
            };
            let mut db_report = DbReport::default();
            db_report.path = db_path.display().to_string();
            db_report.error = Some(message);
            (fallback, db_report, Some(()))
        }
    };
    if db_error.is_none() {
        log::info!(
            "SQLite ready: {} schema v{} journal={} fts5_compiled={} newly_applied={:?}",
            db_report.path,
            db_report.schema_version,
            db_report.journal_mode,
            db_report.fts5_compiled,
            db_report.newly_applied
        );
    }
    report.db = db_report;

    // Persisted settings (written by the Settings tab / language toggle) are
    // restored on startup; explicit CLI flags always win.
    let stored_language = db.get_setting("language").ok().flatten();
    let stored_theme = db.get_setting("theme").ok().flatten();
    let stored_hotkey = db.get_setting("hotkey").ok().flatten();
    let effective_locale = if args.locale_explicit {
        args.locale
    } else {
        stored_language
            .as_deref()
            .and_then(|value| value.parse::<Locale>().ok())
            .unwrap_or(args.locale)
    };
    let effective_theme = args
        .theme
        .as_deref()
        .and_then(normalize_theme)
        .or_else(|| stored_theme.as_deref().and_then(normalize_theme))
        .unwrap_or("light")
        .to_string();
    let hotkey_binding = stored_hotkey
        .as_deref()
        .map(hotkey::canonical_binding)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| hotkey::DEFAULT_BINDING.to_string());

    // Configurable scheduled backups: optional on startup + once per UTC day.
    let backup_outcome = backup::run_scheduled_backups(&db, &args.data_dir, &backup::today_key());
    report.backup.on_startup = backup_outcome.schedule.on_startup;
    report.backup.daily = backup_outcome.schedule.daily;
    report.backup.startup_backup = backup_outcome
        .startup_backup
        .as_ref()
        .map(|summary| summary.dest.clone());
    report.backup.daily_backup = backup_outcome
        .daily_backup
        .as_ref()
        .map(|summary| summary.dest.clone());
    report.backup.last_daily = backup_outcome.last_daily.clone();
    report.backup.daily_skipped = backup_outcome.daily_skipped;
    if let Some(summary) = &backup_outcome.startup_backup {
        log::info!("startup backup created: {}", summary.dest);
    }
    if let Some(summary) = &backup_outcome.daily_backup {
        log::info!("daily backup created: {}", summary.dest);
    }
    if let Some(err) = &backup_outcome.error {
        log::error!("scheduled backup failed: {err}");
        report.errors.push(format!("backup: {err}"));
    }

    let i18n = I18n::new(effective_locale);
    report.i18n = view::i18n_report(&i18n);
    report.theme = effective_theme.clone();
    report.write(args.report.as_deref());

    let app = gpui_platform::application();
    #[cfg(feature = "gpui-component-ui")]
    let app = app.with_assets(gpui_kit_assets::Assets);
    app.run(move |cx: &mut App| {
        #[cfg(feature = "gpui-component-ui")]
        {
            gpui_component::init(cx);
            let mode = if effective_theme == "dark" {
                gpui_component::ThemeMode::Dark
            } else {
                gpui_component::ThemeMode::Light
            };
            gpui_component::Theme::change(mode, None, cx);
            // Use an installed CJK-capable sans family when available; keeps
            // the component theme deterministic across minimal Linux images.
            #[cfg(target_os = "linux")]
            {
                gpui_component::Theme::update(cx, |theme| {
                    theme.font_family = "Noto Sans CJK SC".into();
                });
            }
        }

        // --- Tray ---
        let (tray_handle, tray_report) = if args.no_tray {
            (
                None,
                TrayReport {
                    backend: TRAY_BACKEND.to_string(),
                    initialized: false,
                    error: Some("disabled by --no-tray".to_string()),
                    menu_locale: effective_locale.code().to_string(),
                    menu_items: Vec::new(),
                    refresh_count: 0,
                },
            )
        } else {
            match tray::create_tray(&i18n) {
                Ok(handle) => {
                    log::info!("tray initialized via {TRAY_BACKEND}");
                    let labels = handle.labels();
                    (
                        Some(handle),
                        TrayReport {
                            backend: TRAY_BACKEND.to_string(),
                            initialized: true,
                            error: None,
                            menu_locale: effective_locale.code().to_string(),
                            menu_items: labels,
                            refresh_count: 0,
                        },
                    )
                }
                Err(err) => {
                    log::error!("tray initialization failed: {err}");
                    (
                        None,
                        TrayReport {
                            backend: TRAY_BACKEND.to_string(),
                            initialized: false,
                            error: Some(err),
                            menu_locale: effective_locale.code().to_string(),
                            menu_items: Vec::new(),
                            refresh_count: 0,
                        },
                    )
                }
            }
        };
        report.tray = tray_report;
        if let Some(err) = &report.tray.error
            && !args.no_tray
        {
            report.errors.push(format!("tray: {err}"));
        }

        // --- Global hotkey ---
        let (hotkey_reg, hotkey_report) = if args.no_hotkey {
            (
                None,
                HotkeyReport {
                    binding: hotkey_binding.clone(),
                    registered: false,
                    error: Some("disabled by --no-hotkey".to_string()),
                },
            )
        } else {
            match HotkeyRegistration::register(&hotkey_binding) {
                Ok(reg) => {
                    let binding = reg.binding().to_string();
                    log::info!(
                        "global hotkey registered: {} (id={})",
                        binding,
                        reg.hotkey_id()
                    );
                    (
                        Some(reg),
                        HotkeyReport {
                            binding,
                            registered: true,
                            error: None,
                        },
                    )
                }
                Err(err) => {
                    log::error!("global hotkey registration failed: {err}");
                    (
                        None,
                        HotkeyReport {
                            binding: hotkey_binding.clone(),
                            registered: false,
                            error: Some(err),
                        },
                    )
                }
            }
        };
        report.hotkey = hotkey_report;
        if let Some(err) = &report.hotkey.error
            && !args.no_hotkey
        {
            report.errors.push(format!("hotkey: {err}"));
        }
        report.write(args.report.as_deref());

        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // --- Peer window (snap target) ---
        if args.peer_window {
            let peer_bounds = args.peer_bounds;
            let peer_options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds_from_rect(peer_bounds))),
                titlebar: None,
                window_decorations: Some(WindowDecorations::Client),
                kind: WindowKind::Normal,
                app_id: Some("tips-peer".to_string()),
                focus: false,
                show: true,
                is_movable: true,
                is_resizable: true,
                ..Default::default()
            };
            cx.open_window(peer_options, move |window, cx| {
                match platform::apply_borderless(window) {
                    Ok(info) => log::info!(
                        "peer window chrome: handle={:?} borderless={}",
                        info.raw_handle,
                        info.borderless_applied
                    ),
                    Err(err) => log::error!("peer window chrome failed: {err:#}"),
                }
                cx.new(|cx| PeerView::new(window, cx, "Peer window".into(), peer_bounds))
            })
            .detach_and_log_err(cx);
        }

        // --- Main window ---
        let main_options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds_from_rect(args.main_bounds))),
            titlebar: None,
            window_decorations: Some(WindowDecorations::Client),
            kind: WindowKind::Normal,
            app_id: Some("tips".to_string()),
            focus: true,
            show: true,
            is_movable: true,
            is_resizable: true,
            window_min_size: Some(size(px(360.), px(480.))),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };

        let peer_bounds = args.peer_window.then_some(args.peer_bounds);
        let snap_threshold = args.snap_threshold;
        let report_path = args.report.clone();
        let initial_report = report.clone();
        let requested_origin = (args.main_bounds.x, args.main_bounds.y);
        let data_dir = args.data_dir.clone();
        let initial_theme = effective_theme.clone();
        let initial_hotkey_binding = hotkey_binding.clone();
        let debug_terminal_forced = args.debug_terminal;

        cx.open_window(main_options, move |window, cx| {
            let view = cx.new(|cx| {
                AppView::new(
                    window,
                    cx,
                    i18n,
                    initial_report,
                    report_path,
                    hotkey_reg,
                    initial_hotkey_binding,
                    tray_handle,
                    instance_server,
                    db,
                    data_dir,
                    initial_theme,
                    peer_bounds,
                    snap_threshold,
                    requested_origin,
                    debug_terminal_forced,
                    Vec::new(),
                )
            });
            let view_for_close = view.clone();
            window.on_window_should_close(cx, move |_window, cx| {
                view_for_close.update(cx, |view, cx| view.flush_before_close(cx));
                true
            });
            #[cfg(feature = "gpui-component-ui")]
            {
                cx.new(|cx| gpui_component::Root::new(view, window, cx))
            }
            #[cfg(not(feature = "gpui-component-ui"))]
            {
                view
            }
        })
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
