//! Main borderless, always-on-top window view (MVP: notes, todos, settings).

#![cfg_attr(
    not(feature = "gpui-component-ui"),
    allow(dead_code, unused_imports, unused_mut, unused_variables)
)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
#[cfg(feature = "gpui-component-ui")]
use gpui::AppContext as _;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, CursorStyle, FontWeight, ImageSource,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render,
    ResizeEdge, SharedString, StatefulInteractiveElement as _, Styled, Subscription, Task, Window,
    div, hsla, point, px, relative, rems,
};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use tips_core::db::{Database, Note, Todo};
use tips_core::i18n::{I18n, Locale};
use tips_core::snap::{Rect, snap_rect};

use crate::autostart;
use crate::backup;
use crate::debug_terminal;
use crate::hotkey::HotkeyRegistration;
use crate::images::{append_image_markdown, cleanup_orphan_images, import_image_file};
use crate::instance_ipc::{InstanceServer, IpcCommand};
use crate::picker::{self, PickOutcome};
use crate::platform;
use crate::report::{
    AutostartReport, HotkeyEvent as ReportHotkeyEvent, Report, SnapEvent, now_ms,
};
use crate::tray::{
    MENU_NEW_NOTE_ID, MENU_QUIT_ID, MENU_SETTINGS_ID, MENU_SHOW_ID, MENU_TODOS_ID, TrayHandle,
};

#[cfg(feature = "gpui-component-ui")]
use gpui_component::{
    ActiveTheme as _, Theme, ThemeMode, ThemeStyled as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Escape, Input, InputEvent, InputState, Textarea, TextareaState},
    scroll::ScrollableElement as _,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    text::TextView,
};

const AUTOSAVE_DELAY_MS: u64 = 450;
const MIN_OPACITY_PERCENT: u32 = 60;
const DEFAULT_OPACITY_PERCENT: u32 = 100;
const OPACITY_STEP_PERCENT: u32 = 5;
const DEFAULT_FONT_SIZE: u32 = 14;
const FONT_SIZE_OPTIONS: [u32; 4] = [12, 14, 16, 18];
const WIDE_LAYOUT_MIN_WIDTH: f32 = 640.0;
const MIN_WINDOW_WIDTH: f64 = 360.0;
const MIN_WINDOW_HEIGHT: f64 = 480.0;
const DEBUG_TERMINAL_LINES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Notes,
    Todos,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteMode {
    Edit,
    Preview,
}

pub struct AppView {
    i18n: I18n,
    report: Report,
    report_path: Option<PathBuf>,
    hotkey: Option<HotkeyRegistration>,
    hotkey_count: u32,
    hotkey_binding: String,
    hotkey_error: Option<String>,
    hotkey_saved_notice: bool,
    tray: Option<TrayHandle>,
    instance_server: Option<InstanceServer>,
    autostart_enabled: bool,
    backup_on_startup: bool,
    backup_daily: bool,
    data_notice: Option<String>,
    data_error: Option<String>,
    db: Database,
    data_dir: PathBuf,
    theme_name: String,
    tab: Tab,
    notes: Vec<Note>,
    todos: Vec<Todo>,
    selected_note_id: Option<i64>,
    note_mode: NoteMode,
    dirty: bool,
    autosave_due: Option<Instant>,
    save_error: Option<String>,
    image_dialog_open: bool,
    image_picker_pending: bool,
    image_error: Option<String>,
    snap_threshold: f64,
    peer_bounds: Option<Rect>,
    requested_origin: (f64, f64),
    last_size: Option<(f64, f64)>,
    last_snap_target: Option<(f64, f64)>,
    last_snap_at: Option<Instant>,
    snap_armed_at: Instant,
    snapping: bool,
    chrome_retries: u8,
    debug_terminal_enabled: bool,
    debug_terminal_forced: bool,
    opacity_percent: u32,
    font_size: u32,
    #[cfg(feature = "gpui-component-ui")]
    opacity_slider: gpui::Entity<SliderState>,
    #[cfg(feature = "gpui-component-ui")]
    title_input: gpui::Entity<InputState>,
    #[cfg(feature = "gpui-component-ui")]
    editor: gpui::Entity<TextareaState>,
    #[cfg(feature = "gpui-component-ui")]
    todo_input: gpui::Entity<InputState>,
    #[cfg(feature = "gpui-component-ui")]
    hotkey_input: gpui::Entity<InputState>,
    #[cfg(feature = "gpui-component-ui")]
    image_path_input: gpui::Entity<InputState>,
    #[cfg(feature = "gpui-component-ui")]
    image_alt_input: gpui::Entity<InputState>,
    _subscriptions: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl AppView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        i18n: I18n,
        mut report: Report,
        report_path: Option<PathBuf>,
        hotkey: Option<HotkeyRegistration>,
        initial_hotkey_binding: String,
        tray: Option<TrayHandle>,
        instance_server: Option<InstanceServer>,
        db: Database,
        data_dir: PathBuf,
        initial_theme: String,
        peer_bounds: Option<Rect>,
        snap_threshold: f64,
        requested_origin: (f64, f64),
        debug_terminal_forced: bool,
        keep_tasks: Vec<Task<()>>,
    ) -> Self {
        // Apply borderless + always-on-top chrome through raw-window-handle.
        match platform::apply_borderless_and_topmost(window) {
            Ok(info) => {
                report.window.platform = info.platform.to_string();
                report.window.raw_handle = info.raw_handle.clone();
                report.window.borderless_requested = true;
                report.window.borderless_applied = info.borderless_applied;
                report.window.always_on_top_requested = true;
                report.window.always_on_top_applied = info.always_on_top_applied;
                log::info!(
                    "window chrome applied: platform={} handle={:?} borderless={} topmost={}",
                    info.platform,
                    info.raw_handle,
                    info.borderless_applied,
                    info.always_on_top_applied
                );
            }
            Err(err) => {
                let message = format!("{err:#}");
                log::error!("window chrome failed: {message}");
                report.window.chrome_error = Some(message.clone());
                report.errors.push(format!("window chrome: {message}"));
            }
        }
        let bounds = window.bounds();
        report.window.initial_bounds = Some([
            bounds.origin.x.as_f32() as f64,
            bounds.origin.y.as_f32() as f64,
            bounds.size.width.as_f32() as f64,
            bounds.size.height.as_f32() as f64,
        ]);
        report.snap.threshold_px = snap_threshold;
        report.snap.peer_bounds = peer_bounds.map(|r| [r.x, r.y, r.w, r.h]);
        report.theme = initial_theme.clone();
        let opacity_percent = parse_opacity_setting(
            db.get_setting("opacity").ok().flatten().as_deref(),
        );
        let font_size =
            parse_font_size_setting(db.get_setting("font_size").ok().flatten().as_deref());
        let debug_terminal_enabled = parse_bool_setting(
            db.get_setting("debug_terminal").ok().flatten().as_deref(),
        );
        window.set_rem_size(px(font_rem_size(font_size)));
        #[cfg(feature = "gpui-component-ui")]
        apply_component_font_size(font_size, cx);
        report.ui.opacity_percent = opacity_percent;
        report.ui.font_size = font_size;
        report.ui.font_rem_size = font_rem_size(font_size) as u32;
        report.ui.debug_terminal_enabled = debug_terminal_enabled;
        report.ui.debug_terminal_visible =
            debug_terminal_visible(debug_terminal_enabled, debug_terminal_forced);
        report.ui.debug_terminal_forced = debug_terminal_forced;
        report.ui.layout_mode = layout_mode_for_width(window.bounds().size.width.as_f32())
            .to_string();
        report.ui.active_tab = "notes".to_string();
        report.ui.window_resizable = true;
        report.ui.min_window_width = MIN_WINDOW_WIDTH;
        report.ui.min_window_height = MIN_WINDOW_HEIGHT;
        let backup_on_startup = report.backup.on_startup;
        let backup_daily = report.backup.daily;
        let autostart_enabled = autostart::is_enabled();
        report.autostart = AutostartReport {
            enabled: autostart_enabled,
            path: autostart::current_path().map(|path| path.display().to_string()),
            error: None,
        };
        report.write(report_path.as_deref());
        log::info!(
            "main window opened: bounds={:?} report={:?}",
            bounds,
            report_path
        );

        // --- Startup recovery: notes, todos and persisted settings ---
        let notes = match db.list_notes() {
            Ok(notes) => notes,
            Err(err) => {
                let message = format!("loading notes: {err:#}");
                log::error!("{message}");
                report.errors.push(message);
                Vec::new()
            }
        };
        let todos = match db.list_todos() {
            Ok(todos) => todos,
            Err(err) => {
                let message = format!("loading todos: {err:#}");
                log::error!("{message}");
                report.errors.push(message);
                Vec::new()
            }
        };
        let selected_note_id = notes.first().map(|note| note.id);
        let (initial_title, initial_body) = selected_note_id
            .and_then(|id| notes.iter().find(|note| note.id == id))
            .map(|note| (note.title.clone(), note.body.clone()))
            .unwrap_or_default();
        log::info!(
            "startup restored: {} note(s), {} todo(s), selected={:?}",
            notes.len(),
            todos.len(),
            selected_note_id
        );

        #[cfg(feature = "gpui-component-ui")]
        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(MIN_OPACITY_PERCENT as f32)
                .max(100.0)
                .step(OPACITY_STEP_PERCENT as f32)
                .default_value(opacity_percent as f32)
        });

        #[cfg(feature = "gpui-component-ui")]
        let (title_input, editor, todo_input, hotkey_input, image_path_input, image_alt_input) = {
            let title_placeholder = i18n.t("notes.title_placeholder");
            let editor_placeholder = i18n.t("notes.editor_placeholder");
            let todo_placeholder = i18n.t("todos.placeholder");
            let hotkey_placeholder = i18n.t("settings.hotkey.placeholder");
            let image_path_placeholder = i18n.t("image.path_placeholder");
            let image_alt_placeholder = i18n.t("image.alt_placeholder");
            let title_input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(title_placeholder)
                    .default_value(initial_title)
            });
            let editor = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(editor_placeholder)
                    .default_value(initial_body)
            });
            let todo_input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(todo_placeholder)
            });
            let hotkey_input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hotkey_placeholder)
                    .default_value(initial_hotkey_binding.clone())
            });
            let image_path_input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(image_path_placeholder)
            });
            let image_alt_input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(image_alt_placeholder)
            });
            (
                title_input,
                editor,
                todo_input,
                hotkey_input,
                image_path_input,
                image_alt_input,
            )
        };

        let bounds_subscription = cx.observe_window_bounds(window, Self::on_bounds_changed);
        let mut subscriptions = vec![bounds_subscription];

        #[cfg(feature = "gpui-component-ui")]
        {
            subscriptions.push(cx.subscribe(
                &opacity_slider,
                |this, _slider, event: &SliderEvent, cx| match event {
                    SliderEvent::Change(SliderValue::Single(value))
                    | SliderEvent::Release(SliderValue::Single(value)) => {
                        this.set_opacity_percent(*value as u32, cx);
                    }
                    _ => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &title_input,
                window,
                |this, _input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => this.on_title_changed(cx),
                    InputEvent::Blur => this.flush_autosave(cx),
                    _ => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &editor,
                window,
                |this, _input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => this.on_editor_changed(cx),
                    InputEvent::Blur => this.flush_autosave(cx),
                    _ => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &todo_input,
                window,
                |this, _input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.add_todo_from_input(window, cx);
                    }
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &hotkey_input,
                window,
                |this, _input, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.apply_hotkey_from_input(window, cx),
                    InputEvent::Change => {
                        this.hotkey_error = None;
                        this.hotkey_saved_notice = false;
                    }
                    _ => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &image_path_input,
                window,
                |this, _input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.confirm_image(window, cx);
                    }
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &image_alt_input,
                window,
                |this, _input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.confirm_image(window, cx);
                    }
                },
            ));
        }

        // Retry EWMH state after the window is mapped; some X11 WMs only apply
        // _NET_WM_STATE_ABOVE once the window exists on screen.
        let chrome_task = cx.spawn_in(window, async move |this, cx| {
            for delay_ms in [250u64, 500u64, 750u64] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let res = this.update_in(cx, |view, window, cx| {
                    // Some WMs (xfwm4's default placement) ignore the initial
                    // position request, so place the window explicitly once
                    // it is mapped, then re-assert EWMH state.
                    let current = window.bounds();
                    let target = Bounds::new(
                        point(px(view.requested_origin.0 as f32), px(view.requested_origin.1 as f32)),
                        current.size,
                    );
                    if let Err(err) = platform::move_window(window, target) {
                        log::error!("initial placement failed: {err:#}");
                    }
                    view.reapply_chrome(window, cx);
                });
                if res.is_err() {
                    return;
                }
            }
        });

        // Poll the global-hotkey and tray event channels on the GPUI main
        // thread. The background timer keeps this cheap without blocking.
        let poll_task = cx.spawn_in(window, async move |this, cx| {
            let mut ticker = 0u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                ticker += 1;
                let res = this.update_in(cx, |view, window, cx| {
                    let mut changed = false;
                    while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
                        if event.state() == HotKeyState::Pressed {
                            view.hotkey_count += 1;
                            view.report.hotkey_events.push(ReportHotkeyEvent {
                                timestamp_ms: now_ms(),
                                id: event.id(),
                                state: "pressed".to_string(),
                                count: view.hotkey_count,
                            });
                            log::info!(
                                "global hotkey pressed (count={})",
                                view.hotkey_count
                            );
                            view.wake_and_focus(window, "hotkey");
                            changed = true;
                        }
                    }
                    while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                        if event.id == MENU_QUIT_ID {
                            log::info!("tray menu: quit");
                            view.flush_before_close(cx);
                            cx.quit();
                        } else if event.id == MENU_SHOW_ID {
                            log::info!("tray menu: show");
                            view.wake_and_focus(window, "tray show");
                            changed = true;
                        } else if event.id == MENU_NEW_NOTE_ID {
                            log::info!("tray menu: new note");
                            view.wake_and_focus(window, "tray new note");
                            #[cfg(feature = "gpui-component-ui")]
                            view.new_note(window, cx);
                            #[cfg(not(feature = "gpui-component-ui"))]
                            {
                                view.tab = Tab::Notes;
                                cx.notify();
                            }
                            changed = true;
                        } else if event.id == MENU_TODOS_ID {
                            log::info!("tray menu: todos");
                            view.wake_and_focus(window, "tray todos");
                            view.set_tab(Tab::Todos, cx);
                            changed = true;
                        } else if event.id == MENU_SETTINGS_ID {
                            log::info!("tray menu: settings");
                            view.wake_and_focus(window, "tray settings");
                            view.set_tab(Tab::Settings, cx);
                            changed = true;
                        }
                    }
                    while tray_icon::TrayIconEvent::receiver().try_recv().is_ok() {
                        view.report.tray_events += 1;
                        changed = true;
                    }
                    // Second-instance wake requests over local IPC.
                    let mut wake_requests = 0u32;
                    if let Some(server) = view.instance_server.as_ref() {
                        while let Ok(IpcCommand::ShowWindow) = server.try_recv() {
                            wake_requests += 1;
                        }
                    }
                    if wake_requests > 0 {
                        log::info!(
                            "instance IPC: show-window received (count={wake_requests})"
                        );
                        view.report.instance.wake_requests += wake_requests;
                        view.report.instance.last_wake_ms = Some(now_ms());
                        window.activate_window();
                        match platform::show_and_focus(window) {
                            Ok(()) => {
                                view.report.instance.wake_error = None;
                            }
                            Err(err) => {
                                let message = format!("{err:#}");
                                log::error!("instance wake activation failed: {message}");
                                view.report.instance.wake_error = Some(message.clone());
                                view.report.errors.push(format!("instance wake: {message}"));
                            }
                        }
                        changed = true;
                    }
                    // Debounced autosave for the editor.
                    #[cfg(feature = "gpui-component-ui")]
                    if view.dirty
                        && view
                            .autosave_due
                            .is_some_and(|due| Instant::now() >= due)
                    {
                        view.flush_autosave(cx);
                        changed = true;
                    }
                    // Periodic daily backup check (about once a minute).
                    if ticker.is_multiple_of(1500) {
                        let outcome = backup::run_daily_backup_if_due(
                            &view.db,
                            &view.data_dir,
                            &backup::today_key(),
                        );
                        view.report.backup.on_startup = outcome.schedule.on_startup;
                        view.report.backup.daily = outcome.schedule.daily;
                        view.report.backup.last_daily = outcome.last_daily.clone();
                        if let Some(summary) = outcome.daily_backup {
                            log::info!("daily backup created: {}", summary.dest);
                            view.report.backup.daily_backup = Some(summary.dest);
                            view.report.backup.daily_skipped = false;
                            changed = true;
                        }
                        if let Some(err) = outcome.error {
                            log::error!("daily backup failed: {err}");
                            view.report.errors.push(format!("backup: {err}"));
                            changed = true;
                        }
                    }
                    // Periodically refresh the window bounds snapshot in the
                    // report so external verifiers can read where the app is.
                    if ticker.is_multiple_of(10) {
                        update_bounds_snapshot(view, window);
                        changed = true;
                    }
                    if changed {
                        update_bounds_snapshot(view, window);
                        view.report.write(view.report_path.as_deref());
                        cx.notify();
                    }
                });
                if res.is_err() {
                    break;
                }
            }
        });

        let mut tasks = keep_tasks;
        tasks.push(chrome_task);
        tasks.push(poll_task);

        Self {
            i18n,
            report,
            report_path,
            hotkey,
            hotkey_count: 0,
            hotkey_binding: initial_hotkey_binding,
            hotkey_error: None,
            hotkey_saved_notice: false,
            tray,
            instance_server,
            autostart_enabled,
            backup_on_startup,
            backup_daily,
            data_notice: None,
            data_error: None,
            db,
            data_dir,
            theme_name: initial_theme,
            tab: Tab::Notes,
            notes,
            todos,
            selected_note_id,
            note_mode: NoteMode::Edit,
            dirty: false,
            autosave_due: None,
            save_error: None,
            image_dialog_open: false,
            image_picker_pending: false,
            image_error: None,
            snap_threshold,
            peer_bounds,
            requested_origin,
            last_size: None,
            last_snap_target: None,
            last_snap_at: None,
            snap_armed_at: Instant::now() + Duration::from_millis(1200),
            snapping: false,
            chrome_retries: 0,
            debug_terminal_enabled,
            debug_terminal_forced,
            opacity_percent,
            font_size,
            #[cfg(feature = "gpui-component-ui")]
            opacity_slider,
            #[cfg(feature = "gpui-component-ui")]
            title_input,
            #[cfg(feature = "gpui-component-ui")]
            editor,
            #[cfg(feature = "gpui-component-ui")]
            todo_input,
            #[cfg(feature = "gpui-component-ui")]
            hotkey_input,
            #[cfg(feature = "gpui-component-ui")]
            image_path_input,
            #[cfg(feature = "gpui-component-ui")]
            image_alt_input,
            _subscriptions: subscriptions,
            _tasks: tasks,
        }
    }

    fn reapply_chrome(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.chrome_retries += 1;
        match platform::apply_borderless_and_topmost(window) {
            Ok(info) => {
                self.report.window.platform = info.platform.to_string();
                self.report.window.raw_handle = info.raw_handle;
                self.report.window.borderless_applied = info.borderless_applied;
                self.report.window.always_on_top_applied = info.always_on_top_applied;
                self.report.window.chrome_error = None;
            }
            Err(err) => {
                let message = format!("{err:#}");
                self.report.window.chrome_error = Some(message.clone());
                self.report.errors.push(format!("chrome retry: {message}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn on_bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        update_bounds_snapshot(self, window);
        if self.snapping || Instant::now() < self.snap_armed_at {
            return;
        }
        if let Some(at) = self.last_snap_at
            && at.elapsed() < Duration::from_millis(180)
        {
            return;
        }
        let bounds = window.bounds();
        let logical = Rect::new(
            bounds.origin.x.as_f32() as f64,
            bounds.origin.y.as_f32() as f64,
            bounds.size.width.as_f32() as f64,
            bounds.size.height.as_f32() as f64,
        );
        // Skip the first observation and pure resizes: only moves snap.
        if let Some((w, h)) = self.last_size {
            if (w - logical.w).abs() > 0.5 || (h - logical.h).abs() > 0.5 {
                self.last_size = Some((logical.w, logical.h));
                return;
            }
        } else {
            self.last_size = Some((logical.w, logical.h));
            return;
        }
        if let Some((x, y)) = self.last_snap_target
            && (x - logical.x).abs() < 1.5
            && (y - logical.y).abs() < 1.5
        {
            return;
        }

        let Some(display) = window.display(cx) else {
            return;
        };
        let display_bounds = display.bounds();
        let screen = Rect::new(
            display_bounds.origin.x.as_f32() as f64,
            display_bounds.origin.y.as_f32() as f64,
            display_bounds.size.width.as_f32() as f64,
            display_bounds.size.height.as_f32() as f64,
        );
        self.report.snap.screen_bounds = Some([screen.x, screen.y, screen.w, screen.h]);
        let others: Vec<Rect> = self.peer_bounds.into_iter().collect();
        let result = snap_rect(logical, screen, &others, self.snap_threshold);
        if !result.snapped(logical) {
            return;
        }

        let target = Bounds::new(
            point(px(result.rect.x as f32), px(result.rect.y as f32)),
            bounds.size,
        );
        self.snapping = true;
        match platform::move_window(window, target) {
            Ok(()) => {
                log::info!(
                    "snap: {:?} -> {:?} hits={:?}",
                    logical,
                    result.rect,
                    result.hits
                );
                self.last_snap_target = Some((result.rect.x, result.rect.y));
                self.last_snap_at = Some(Instant::now());
                self.report.snap.events.push(SnapEvent {
                    timestamp_ms: now_ms(),
                    from: [logical.x, logical.y, logical.w, logical.h],
                    to: [result.rect.x, result.rect.y, result.rect.w, result.rect.h],
                    hits: result.hits,
                });
                self.report.write(self.report_path.as_deref());
                cx.notify();
            }
            Err(err) => {
                let message = format!("{err:#}");
                log::error!("snap move failed: {message}");
                self.report.errors.push(format!("snap move: {message}"));
                self.report.write(self.report_path.as_deref());
            }
        }
        self.snapping = false;
    }

    fn record_error(&mut self, context: &str, err: impl std::fmt::Display, cx: &mut Context<Self>) {
        let message = format!("{context}: {err}");
        log::error!("{message}");
        self.save_error = Some(message.clone());
        self.report.errors.push(message);
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn reload_notes(&mut self, cx: &mut Context<Self>) {
        match self.db.list_notes() {
            Ok(notes) => self.notes = notes,
            Err(err) => self.record_error("list notes", err, cx),
        }
    }

    fn reload_todos(&mut self, cx: &mut Context<Self>) {
        match self.db.list_todos() {
            Ok(todos) => self.todos = todos,
            Err(err) => self.record_error("list todos", err, cx),
        }
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        #[cfg(feature = "gpui-component-ui")]
        self.flush_autosave(cx);
        self.tab = tab;
        self.report.ui.active_tab = match tab {
            Tab::Notes => "notes",
            Tab::Todos => "todos",
            Tab::Settings => "settings",
        }
        .to_string();
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn set_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        if self.i18n.locale() == locale {
            return;
        }
        self.i18n.set_locale(locale);
        if let Err(err) = self.db.set_setting("language", locale.code()) {
            self.record_error("save language", err, cx);
        }
        #[cfg(feature = "gpui-component-ui")]
        self.refresh_placeholders(window, cx);
        #[cfg(not(feature = "gpui-component-ui"))]
        let _ = window;
        // Refresh tray menu labels/tooltip in place for the new locale.
        let i18n_snapshot = self.i18n.clone();
        let refresh_outcome = self.tray.as_mut().map(|tray| {
            match tray.refresh_labels(&i18n_snapshot) {
                Ok(()) => Ok(tray.labels()),
                Err(err) => Err(err),
            }
        });
        match refresh_outcome {
            Some(Ok(labels)) => {
                self.report.tray.menu_locale = locale.code().to_string();
                self.report.tray.menu_items = labels;
                self.report.tray.refresh_count += 1;
                log::info!("tray menu refreshed for locale {}", locale.code());
            }
            Some(Err(err)) => {
                log::error!("tray menu refresh failed: {err}");
                self.report.errors.push(format!("tray refresh: {err}"));
            }
            None => {}
        }
        self.report.i18n = i18n_report(&self.i18n);
        self.report.write(self.report_path.as_deref());
        log::info!("locale switched to {}", locale.code());
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn refresh_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.i18n.t("notes.title_placeholder");
        self.title_input
            .update(cx, |state, cx| state.set_placeholder(title, window, cx));
        let editor = self.i18n.t("notes.editor_placeholder");
        self.editor
            .update(cx, |state, cx| state.set_placeholder(editor, window, cx));
        let todo = self.i18n.t("todos.placeholder");
        self.todo_input
            .update(cx, |state, cx| state.set_placeholder(todo, window, cx));
        let hotkey = self.i18n.t("settings.hotkey.placeholder");
        self.hotkey_input
            .update(cx, |state, cx| state.set_placeholder(hotkey, window, cx));
        let image_path = self.i18n.t("image.path_placeholder");
        self.image_path_input
            .update(cx, |state, cx| state.set_placeholder(image_path, window, cx));
        let image_alt = self.i18n.t("image.alt_placeholder");
        self.image_alt_input
            .update(cx, |state, cx| state.set_placeholder(image_alt, window, cx));
    }

    fn set_theme(&mut self, theme: &str, cx: &mut Context<Self>) {
        let Some(theme) = normalize_theme_name(theme) else {
            return;
        };
        if self.theme_name == theme {
            return;
        }
        self.theme_name = theme.to_string();
        if let Err(err) = self.db.set_setting("theme", theme) {
            self.record_error("save theme", err, cx);
        }
        apply_component_theme(theme, cx);
        apply_component_font_size(self.font_size, cx);
        self.report.theme = theme.to_string();
        self.report.write(self.report_path.as_deref());
        log::info!("theme switched to {theme}");
        cx.notify();
    }

    fn debug_terminal_visible(&self) -> bool {
        debug_terminal_visible(self.debug_terminal_enabled, self.debug_terminal_forced)
    }

    fn set_debug_terminal(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.debug_terminal_enabled == enabled {
            return;
        }
        self.debug_terminal_enabled = enabled;
        if let Err(err) = self
            .db
            .set_setting("debug_terminal", if enabled { "1" } else { "0" })
        {
            self.record_error("save debug terminal", err, cx);
        }
        self.report.ui.debug_terminal_enabled = enabled;
        self.report.ui.debug_terminal_visible =
            debug_terminal_visible(enabled, self.debug_terminal_forced);
        self.report.write(self.report_path.as_deref());
        log::info!(
            "debug terminal {}",
            if enabled { "enabled" } else { "disabled" }
        );
        cx.notify();
    }

    fn set_opacity_percent(&mut self, value: u32, cx: &mut Context<Self>) {
        let next = normalize_opacity(value);
        if self.opacity_percent == next {
            return;
        }
        self.opacity_percent = next;
        if let Err(err) = self.db.set_setting("opacity", &next.to_string()) {
            self.record_error("save opacity", err, cx);
        }
        self.report.ui.opacity_percent = next;
        self.report.write(self.report_path.as_deref());
        log::info!("window opacity set to {next}%");
        cx.notify();
    }

    fn set_font_size(&mut self, value: u32, window: &mut Window, cx: &mut Context<Self>) {
        let next = normalize_font_size(value);
        if self.font_size == next {
            return;
        }
        self.font_size = next;
        if let Err(err) = self.db.set_setting("font_size", &next.to_string()) {
            self.record_error("save font size", err, cx);
        }
        window.set_rem_size(px(font_rem_size(next)));
        #[cfg(feature = "gpui-component-ui")]
        apply_component_font_size(next, cx);
        self.report.ui.font_size = next;
        self.report.ui.font_rem_size = font_rem_size(next) as u32;
        self.report.write(self.report_path.as_deref());
        log::info!("font size set to {next}px (rem {}px)", font_rem_size(next));
        cx.notify();
    }

    fn sync_preferences_from_db(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opacity = parse_opacity_setting(
            self.db.get_setting("opacity").ok().flatten().as_deref(),
        );
        let font_size = parse_font_size_setting(
            self.db.get_setting("font_size").ok().flatten().as_deref(),
        );
        let debug_terminal = parse_bool_setting(
            self.db
                .get_setting("debug_terminal")
                .ok()
                .flatten()
                .as_deref(),
        );
        let schedule = backup::read_schedule(&self.db);
        self.opacity_percent = opacity;
        self.font_size = font_size;
        self.debug_terminal_enabled = debug_terminal;
        self.backup_on_startup = schedule.on_startup;
        self.backup_daily = schedule.daily;
        window.set_rem_size(px(font_rem_size(font_size)));
        #[cfg(feature = "gpui-component-ui")]
        {
            apply_component_font_size(font_size, cx);
            self.opacity_slider.update(cx, |state, cx| {
                state.set_value(opacity as f32, window, cx);
            });
        }
        self.report.backup.on_startup = schedule.on_startup;
        self.report.backup.daily = schedule.daily;
        self.report.ui.opacity_percent = opacity;
        self.report.ui.font_size = font_size;
        self.report.ui.font_rem_size = font_rem_size(font_size) as u32;
        self.report.ui.debug_terminal_enabled = debug_terminal;
        self.report.ui.debug_terminal_visible = self.debug_terminal_visible();
        cx.notify();
    }

    fn wake_and_focus(&mut self, window: &mut Window, context: &str) {
        window.activate_window();
        if let Err(err) = platform::show_and_focus(window) {
            let message = format!("{err:#}");
            log::error!("{context} activation failed: {message}");
            self.report.errors.push(format!("{context}: {message}"));
        }
    }

    pub(crate) fn flush_before_close(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "gpui-component-ui")]
        self.flush_autosave(cx);
        self.report.write(self.report_path.as_deref());
        let _ = cx;
    }

    fn begin_window_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.report.ui.drag_events += 1;
        self.report.write(self.report_path.as_deref());
        log::info!("window drag started");
        window.start_window_move();
        cx.notify();
    }

    fn begin_window_resize(
        &mut self,
        edge: ResizeEdge,
        label: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.report.ui.resize_events += 1;
        self.report.ui.last_resize_edge = Some(label.to_string());
        self.report.write(self.report_path.as_deref());
        log::info!("window resize started: edge={label}");
        window.start_window_resize(edge);
        cx.notify();
    }

    // --- Notes + autosave (component UI) -----------------------------------

    #[cfg(feature = "gpui-component-ui")]
    fn on_title_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_note_id {
            let title = self.title_input.read(cx).value().to_string();
            if let Some(note) = self.notes.iter_mut().find(|note| note.id == id) {
                note.title = title;
            }
        }
        self.mark_dirty(cx);
    }

    #[cfg(feature = "gpui-component-ui")]
    fn on_editor_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_note_id {
            let body = self.editor.read(cx).value().to_string();
            if let Some(note) = self.notes.iter_mut().find(|note| note.id == id) {
                note.body = body;
            }
        }
        self.mark_dirty(cx);
    }

    #[cfg(feature = "gpui-component-ui")]
    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        if self.selected_note_id.is_none() {
            return;
        }
        self.dirty = true;
        self.save_error = None;
        self.autosave_due = Some(Instant::now() + Duration::from_millis(AUTOSAVE_DELAY_MS));
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn flush_autosave(&mut self, cx: &mut Context<Self>) {
        self.autosave_due = None;
        if !self.dirty {
            return;
        }
        let Some(id) = self.selected_note_id else {
            self.dirty = false;
            return;
        };
        let title = self.title_input.read(cx).value().to_string();
        let body = self.editor.read(cx).value().to_string();
        match self.db.update_note(id, &title, &body) {
            Ok(changed) => {
                self.dirty = false;
                self.save_error = None;
                if changed {
                    if let Some(note) = self.notes.iter_mut().find(|note| note.id == id) {
                        note.title = title;
                        note.body = body;
                    }
                    self.reload_notes(cx);
                }
                log::info!("autosave: note {id} saved");
                cx.notify();
            }
            Err(err) => {
                let message = format!("autosave failed: {err:#}");
                log::error!("{message}");
                self.save_error = Some(message.clone());
                self.report.errors.push(message);
                self.report.write(self.report_path.as_deref());
                self.autosave_due = Some(Instant::now() + Duration::from_secs(2));
                cx.notify();
            }
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn load_selected_note_into_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, body) = self
            .selected_note_id
            .and_then(|id| self.notes.iter().find(|note| note.id == id))
            .map(|note| (note.title.clone(), note.body.clone()))
            .unwrap_or_default();
        self.title_input
            .update(cx, |state, cx| state.set_value(title, window, cx));
        self.editor
            .update(cx, |state, cx| state.set_value(body, window, cx));
        self.dirty = false;
        self.autosave_due = None;
        self.save_error = None;
    }

    #[cfg(feature = "gpui-component-ui")]
    fn select_note(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_note_id == Some(id) {
            return;
        }
        self.flush_autosave(cx);
        self.selected_note_id = Some(id);
        self.load_selected_note_into_inputs(window, cx);
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_autosave(cx);
        match self.db.create_note("", "", false) {
            Ok(id) => {
                self.reload_notes(cx);
                self.selected_note_id = Some(id);
                self.load_selected_note_into_inputs(window, cx);
                self.note_mode = NoteMode::Edit;
                self.tab = Tab::Notes;
                self.title_input
                    .update(cx, |state, cx| state.focus(window, cx));
                log::info!("note created: id={id}");
                cx.notify();
            }
            Err(err) => self.record_error("create note", err, cx),
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn delete_selected_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_note_id else {
            return;
        };
        self.dirty = false;
        self.autosave_due = None;
        match self.db.delete_note(id) {
            Ok(deleted) => {
                self.reload_notes(cx);
                if deleted {
                    // Remove images under images/ that no remaining note references.
                    let cleanup = cleanup_orphan_images(&self.data_dir, &self.notes);
                    self.report.images.cleanup_runs += 1;
                    self.report
                        .images
                        .removed_orphans
                        .extend(cleanup.removed.iter().cloned());
                    for err in &cleanup.errors {
                        self.report.images.cleanup_errors.push(err.clone());
                        self.report.errors.push(format!("image cleanup: {err}"));
                    }
                    if !cleanup.removed.is_empty() || !cleanup.errors.is_empty() {
                        log::info!(
                            "orphan image cleanup after note {id}: removed={:?} kept={} errors={:?}",
                            cleanup.removed,
                            cleanup.kept.len(),
                            cleanup.errors
                        );
                    }
                }
                self.selected_note_id = self.notes.first().map(|note| note.id);
                self.load_selected_note_into_inputs(window, cx);
                self.report.write(self.report_path.as_deref());
                log::info!("note deleted: id={id}");
                cx.notify();
            }
            Err(err) => self.record_error("delete note", err, cx),
        }
    }

    // --- Todos --------------------------------------------------------------

    fn add_todo_from_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "gpui-component-ui")]
        {
            let title = self.todo_input.read(cx).value().trim().to_string();
            if title.is_empty() {
                return;
            }
            match self.db.create_todo(&title) {
                Ok(id) => {
                    self.reload_todos(cx);
                    self.todo_input
                        .update(cx, |state, cx| state.set_value("", window, cx));
                    self.todo_input
                        .update(cx, |state, cx| state.focus(window, cx));
                    log::info!("todo created: id={id}");
                    cx.notify();
                }
                Err(err) => self.record_error("create todo", err, cx),
            }
        }
        #[cfg(not(feature = "gpui-component-ui"))]
        {
            let _ = (window, cx);
        }
    }

    fn toggle_todo(&mut self, id: i64, completed: bool, cx: &mut Context<Self>) {
        match self.db.set_todo_completed(id, completed) {
            Ok(_) => {
                self.reload_todos(cx);
                log::info!("todo toggled: id={id} completed={completed}");
                cx.notify();
            }
            Err(err) => self.record_error("toggle todo", err, cx),
        }
    }

    fn delete_todo(&mut self, id: i64, cx: &mut Context<Self>) {
        match self.db.delete_todo(id) {
            Ok(_) => {
                self.reload_todos(cx);
                log::info!("todo deleted: id={id}");
                cx.notify();
            }
            Err(err) => self.record_error("delete todo", err, cx),
        }
    }

    // --- Settings: hotkey ---------------------------------------------------

    #[cfg(feature = "gpui-component-ui")]
    fn apply_hotkey_from_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.hotkey_input.read(cx).value().to_string();
        let result = if let Some(reg) = self.hotkey.as_mut() {
            reg.rebind(&raw)
        } else {
            match HotkeyRegistration::register(&raw) {
                Ok(reg) => {
                    let canonical = reg.binding().to_string();
                    self.hotkey = Some(reg);
                    Ok(canonical)
                }
                Err(err) => Err(err),
            }
        };
        match result {
            Ok(canonical) => {
                self.hotkey_binding = canonical.clone();
                self.hotkey_error = None;
                self.hotkey_saved_notice = true;
                if let Err(err) = self.db.set_setting("hotkey", &canonical) {
                    self.record_error("save hotkey", err, cx);
                }
                self.hotkey_input.update(cx, |state, cx| {
                    state.set_value(canonical.clone(), window, cx)
                });
                self.report.hotkey.binding = canonical.clone();
                self.report.hotkey.registered = true;
                self.report.hotkey.error = None;
                log::info!("global hotkey updated: {canonical}");
                self.report.write(self.report_path.as_deref());
                cx.notify();
            }
            Err(message) => {
                log::error!("hotkey update failed: {message}");
                self.hotkey_error = Some(message.clone());
                self.hotkey_saved_notice = false;
                self.report.hotkey.error = Some(message.clone());
                self.report
                    .errors
                    .push(format!("hotkey update: {message}"));
                self.report.write(self.report_path.as_deref());
                cx.notify();
            }
        }
    }

    // --- Images -------------------------------------------------------------

    #[cfg(feature = "gpui-component-ui")]
    fn focus_editor_or_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_note_id.is_none() {
            return;
        }
        if self.note_mode == NoteMode::Edit {
            self.editor
                .update(cx, |state, cx| state.focus(window, cx));
        } else {
            self.title_input
                .update(cx, |state, cx| state.focus(window, cx));
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn close_image_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.image_dialog_open = false;
        self.image_error = None;
        self.focus_editor_or_title(window, cx);
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn open_image_fallback_dialog(
        &mut self,
        prefill_path: Option<&str>,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.image_dialog_open = true;
        self.image_error = error;
        self.image_path_input.update(cx, |state, cx| {
            state.set_value(prefill_path.unwrap_or("").to_string(), window, cx)
        });
        self.image_alt_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.image_path_input
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Prefer the system file picker (rfd); if it is unavailable, fails or
    /// returns no selection, fall back to the built-in path input dialog.
    #[cfg(feature = "gpui-component-ui")]
    fn start_image_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.image_picker_pending || self.image_dialog_open {
            return;
        }
        if picker::picker_env_forces_fallback(std::env::var("TIPS_FILE_PICKER").ok().as_deref()) {
            self.report.images.last_picker_result = "fallback-env".to_string();
            log::info!("image picker: forced fallback via TIPS_FILE_PICKER");
            self.report.write(self.report_path.as_deref());
            self.open_image_fallback_dialog(None, None, window, cx);
            return;
        }
        self.image_picker_pending = true;
        self.report.images.picker_attempts += 1;
        self.report.write(self.report_path.as_deref());
        cx.notify();
        let title = self.i18n.t("image.title");
        let task = cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        picker::pick_image_file(&title)
                    }))
                    .ok()
                    .flatten()
                })
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.image_picker_pending = false;
                match picker::interpret_pick(picked) {
                    PickOutcome::Selected(path) => {
                        view.report.images.picker_selected += 1;
                        view.report.images.last_picker_result = "selected".to_string();
                        let alt = path
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("")
                            .to_string();
                        log::info!("image picker selected: {}", path.display());
                        view.insert_picked_image(&path, &alt, window, cx);
                    }
                    PickOutcome::Fallback => {
                        view.report.images.picker_fallback += 1;
                        view.report.images.last_picker_result = "fallback".to_string();
                        log::info!(
                            "image picker returned no selection or was unavailable; opening fallback path dialog"
                        );
                        view.open_image_fallback_dialog(None, None, window, cx);
                        view.report.write(view.report_path.as_deref());
                    }
                }
            });
        });
        self._tasks.push(task);
    }

    #[cfg(feature = "gpui-component-ui")]
    fn insert_picked_image(
        &mut self,
        source: &std::path::Path,
        alt: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match import_image_file(&self.data_dir, source, now_ms()) {
            Ok(relative) => {
                self.report.images.last_picker_result = "imported".to_string();
                self.apply_imported_image(&relative, alt, window, cx);
            }
            Err(message) => {
                log::error!("image insert failed: {message}");
                self.report.errors.push(format!("image: {message}"));
                self.report.images.last_picker_result = "invalid-source".to_string();
                let prefill = source.display().to_string();
                self.open_image_fallback_dialog(Some(&prefill), Some(message), window, cx);
                self.report.write(self.report_path.as_deref());
            }
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn apply_imported_image(
        &mut self,
        relative: &str,
        alt: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.editor.read(cx).value().to_string();
        let next = append_image_markdown(&current, relative, alt);
        self.editor
            .update(cx, |state, cx| state.set_value(next, window, cx));
        self.image_dialog_open = false;
        self.image_error = None;
        self.on_editor_changed(cx);
        self.focus_editor_or_title(window, cx);
        log::info!("image inserted: {relative}");
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn confirm_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw_path = self.image_path_input.read(cx).value().trim().to_string();
        let alt = self.image_alt_input.read(cx).value().to_string();
        let trimmed = raw_path.trim_matches('"');
        if trimmed.is_empty() {
            let message = self.i18n.t("image.error.empty");
            log::error!("image insert failed: {message}");
            self.image_error = Some(message.clone());
            self.report.errors.push(format!("image: {message}"));
            self.report.write(self.report_path.as_deref());
            cx.notify();
            return;
        }
        let source = PathBuf::from(trimmed);
        match import_image_file(&self.data_dir, &source, now_ms()) {
            Ok(relative) => {
                self.report.images.last_picker_result = "imported-fallback".to_string();
                self.apply_imported_image(&relative, &alt, window, cx);
            }
            Err(message) => {
                log::error!("image insert failed: {message}");
                self.image_error = Some(message.clone());
                self.report.errors.push(format!("image: {message}"));
                self.report.write(self.report_path.as_deref());
                cx.notify();
            }
        }
    }

    // --- Startup autostart + data backup/export ----------------------------

    fn set_autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        match autostart::set_enabled(enabled) {
            Ok(path) => {
                self.autostart_enabled = enabled;
                self.report.autostart = AutostartReport {
                    enabled,
                    path: Some(path.display().to_string()),
                    error: None,
                };
                log::info!(
                    "autostart {}: {}",
                    if enabled { "enabled" } else { "disabled" },
                    path.display()
                );
            }
            Err(err) => {
                log::error!("autostart update failed: {err}");
                self.report.autostart = AutostartReport {
                    enabled: self.autostart_enabled,
                    path: autostart::current_path().map(|path| path.display().to_string()),
                    error: Some(err.clone()),
                };
                self.report.errors.push(format!("autostart: {err}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn run_backup(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "gpui-component-ui")]
        self.flush_autosave(cx);
        let dest = backup::default_backup_dir(&self.data_dir);
        match backup::backup_data(&self.db, &self.data_dir, &dest) {
            Ok(summary) => {
                log::info!(
                    "backup created: {} ({} notes, {} images)",
                    summary.dest,
                    summary.notes,
                    summary.images_copied.len()
                );
                let path = summary.dest;
                self.data_notice = Some(self.i18n.tf("settings.backup.done", &[("path", &path)]));
                self.data_error = None;
            }
            Err(err) => {
                log::error!("backup failed: {err}");
                self.data_notice = None;
                self.data_error = Some(
                    self.i18n
                        .tf("settings.data.error", &[("error", &err)]),
                );
                self.report.errors.push(format!("backup: {err}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn run_export(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "gpui-component-ui")]
        self.flush_autosave(cx);
        let dest = backup::default_export_dir(&self.data_dir);
        match backup::export_notes(&self.db, &self.data_dir, &dest) {
            Ok(summary) => {
                log::info!(
                    "export created: {} ({} notes, {} images)",
                    summary.dest,
                    summary.notes_exported,
                    summary.images_copied.len()
                );
                let path = summary.dest;
                let count = summary.notes_exported.to_string();
                self.data_notice = Some(self.i18n.tf(
                    "settings.export.done",
                    &[("count", &count), ("path", &path)],
                ));
                self.data_error = None;
            }
            Err(err) => {
                log::error!("export failed: {err}");
                self.data_notice = None;
                self.data_error = Some(
                    self.i18n
                        .tf("settings.data.error", &[("error", &err)]),
                );
                self.report.errors.push(format!("export: {err}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn set_backup_schedule(&mut self, on_startup: bool, daily: bool, cx: &mut Context<Self>) {
        let schedule = backup::BackupSchedule { on_startup, daily };
        match backup::write_schedule(&self.db, schedule) {
            Ok(()) => {
                self.backup_on_startup = on_startup;
                self.backup_daily = daily;
                self.report.backup.on_startup = on_startup;
                self.report.backup.daily = daily;
                self.data_error = None;
                log::info!("backup schedule updated: startup={on_startup} daily={daily}");
            }
            Err(err) => {
                log::error!("backup schedule update failed: {err}");
                self.data_notice = None;
                self.data_error = Some(
                    self.i18n
                        .tf("settings.data.error", &[("error", &err)]),
                );
                self.report.errors.push(format!("backup schedule: {err}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn run_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "gpui-component-ui")]
        self.flush_autosave(cx);
        let source = match backup::latest_restore_source(&self.data_dir) {
            Ok(source) => source,
            Err(err) => {
                log::error!("restore unavailable: {err}");
                self.data_notice = None;
                self.data_error = Some(
                    self.i18n
                        .tf("settings.data.error", &[("error", &err)]),
                );
                self.report.backup.last_restore_error = Some(err.clone());
                self.report.errors.push(format!("restore: {err}"));
                self.report.write(self.report_path.as_deref());
                cx.notify();
                return;
            }
        };
        match backup::restore_into_db(&mut self.db, &self.data_dir, &source) {
            Ok(summary) => {
                self.report.backup.restore_runs += 1;
                self.report.backup.last_restore_source = Some(summary.source.clone());
                self.report.backup.last_restore_format = Some(summary.format.clone());
                self.report.backup.last_restore_pre_backup = summary.pre_restore_backup.clone();
                self.report.backup.last_restore_error = None;
                log::info!(
                    "restore completed: format={} notes={} source={} pre_backup={:?}",
                    summary.format,
                    summary.notes,
                    summary.source,
                    summary.pre_restore_backup
                );
                self.reload_notes(cx);
                self.reload_todos(cx);
                self.selected_note_id = self.notes.first().map(|note| note.id);
                #[cfg(feature = "gpui-component-ui")]
                {
                    self.note_mode = NoteMode::Edit;
                    self.load_selected_note_into_inputs(window, cx);
                }
                #[cfg(not(feature = "gpui-component-ui"))]
                let _ = window;
                // Apply restored language/theme to the live UI.
                if let Ok(Some(theme)) = self.db.get_setting("theme")
                    && normalize_theme_name(&theme).is_some()
                {
                    self.set_theme(&theme, cx);
                }
                if let Ok(Some(lang)) = self.db.get_setting("language")
                    && let Ok(locale) = lang.parse::<Locale>()
                {
                    self.set_locale(locale, window, cx);
                }
                self.sync_preferences_from_db(window, cx);
                let notes_count = summary.notes.to_string();
                self.data_notice = Some(self.i18n.tf(
                    "settings.restore.done",
                    &[("notes", &notes_count), ("source", &summary.source)],
                ));
                self.data_error = None;
            }
            Err(err) => {
                log::error!("restore failed: {err}");
                self.data_notice = None;
                self.data_error = Some(
                    self.i18n
                        .tf("settings.data.error", &[("error", &err)]),
                );
                self.report.backup.last_restore_error = Some(err.clone());
                self.report.errors.push(format!("restore: {err}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    #[cfg(not(feature = "gpui-component-ui"))]
    fn status_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let window_line = self.i18n.t("status.window");
        let chrome_suffix = match &self.report.window.chrome_error {
            Some(err) => format!(" [{}]", self.i18n.tf("common.failed", &[("error", err)])),
            None => String::new(),
        };
        lines.push(format!("• {window_line}{chrome_suffix}"));
        lines.push(format!(
            "• {}",
            self.i18n.tf(
                "status.snap",
                &[("threshold", &format!("{:.0}", self.snap_threshold))]
            )
        ));
        lines.push(format!(
            "• {}",
            self.i18n
                .tf("status.hotkey", &[("hotkey", &self.hotkey_binding)])
        ));
        let tray_status = if self.report.tray.initialized {
            self.i18n.t("common.enabled")
        } else {
            let error = self
                .report
                .tray
                .error
                .as_deref()
                .unwrap_or("unknown error");
            self.i18n.tf("common.failed", &[("error", &truncate(error, 140))])
        };
        lines.push(format!(
            "• {}",
            self.i18n.tf("status.tray", &[("status", &tray_status)])
        ));
        lines.push(format!(
            "• {}",
            self.i18n.tf(
                "status.db",
                &[
                    ("version", &self.report.db.schema_version.to_string()),
                    ("journal", &self.report.db.journal_mode),
                ]
            )
        ));
        lines.push(format!(
            "• {}",
            self.i18n.tf(
                "status.i18n",
                &[
                    ("locale", self.i18n.locale().code()),
                    ("label", self.i18n.locale().label()),
                ]
            )
        ));
        lines.push(format!(
            "• {}",
            self.i18n
                .tf("status.ui", &[("backend", &self.report.ui_backend)])
        ));
        if self.hotkey_count > 0 {
            lines.push(format!(
                "• {}",
                self.i18n.tf(
                    "status.hotkey.triggered",
                    &[("count", &self.hotkey_count.to_string())]
                )
            ));
        }
        if self.report.tray_events > 0 {
            lines.push(format!("• tray events: {}", self.report.tray_events));
        }
        lines
    }

    // --- Component UI rendering ---------------------------------------------

    #[cfg(feature = "gpui-component-ui")]
    fn render_component(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        window.set_rem_size(px(font_rem_size(self.font_size)));
        let background = cx.theme().background;
        let foreground = cx.theme().foreground;
        let border = cx.theme().border;
        let width = window.bounds().size.width.as_f32();
        let layout_mode = layout_mode_for_width(width);
        if self.report.ui.layout_mode != layout_mode {
            self.report.ui.layout_mode = layout_mode.to_string();
            self.report.write(self.report_path.as_deref());
        }

        let content = match self.tab {
            Tab::Notes => self.render_notes(width, window, cx),
            Tab::Todos => self.render_todos(cx),
            Tab::Settings => self.render_settings(window, cx),
        };

        let opacity = self.opacity_percent as f32 / 100.0;
        let font_family = if cfg!(target_os = "linux") {
            "Noto Sans CJK SC"
        } else {
            ".SystemUIFont"
        };
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .font_family(font_family)
            .opacity(opacity)
            .border_1()
            .border_color(border)
            .child(self.render_header(cx))
            .child(self.render_tabs(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .p_3()
                    .child(content),
            );

        if self.debug_terminal_visible() {
            root = root.child(self.render_debug_terminal(cx));
        }
        root = root.child(self.render_resize_handles(cx));
        if self.image_dialog_open {
            root = root.child(self.render_image_dialog(cx));
        }
        root.into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let primary = cx.theme().primary;
        let primary_foreground = cx.theme().primary_foreground;
        let muted_foreground = cx.theme().muted_foreground;
        let next_locale = match self.i18n.locale() {
            Locale::ZhCn => Locale::En,
            Locale::En => Locale::ZhCn,
        };
        let switch_label = match self.i18n.locale() {
            Locale::ZhCn => "EN",
            Locale::En => "中文",
        };
        let app_name = self.i18n.t("app.name");

        div()
            .h(px(44.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .bg(background)
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor(CursorStyle::OpenHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            this.begin_window_drag(window, cx)
                        }),
                    )
                    .child(
                        div()
                            .w(px(22.))
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .bg(primary)
                            .text_color(primary_foreground)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child("T"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(rems(1.2))
                            .child(app_name),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_foreground)
                            .child("⋮⋮"),
                    )
                    .child(
                        Button::new("header-lang-toggle")
                            .label(switch_label)
                            .ghost()
                            .compact()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.set_locale(next_locale, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted;
        let background = cx.theme().background;
        let foreground = cx.theme().foreground;
        let muted_foreground = cx.theme().muted_foreground;

        let tabs = [
            (Tab::Notes, "tabs.notes"),
            (Tab::Todos, "tabs.todos"),
            (Tab::Settings, "tabs.settings"),
        ];
        let mut row = div()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .mx_3()
            .mt_2()
            .flex_shrink_0()
            .rounded_lg()
            .bg(muted);
        for (tab, key) in tabs {
            let active = self.tab == tab;
            let label = self.i18n.t(key);
            let focus_handle = window
                .use_keyed_state(
                    SharedString::from(format!("mvp-tab-focus-{key}")),
                    cx,
                    |_, cx| cx.focus_handle(),
                )
                .read(cx)
                .clone()
                .tab_index(0)
                .tab_stop(true);
            let focused = focus_handle.is_focused(window);
            row = row.child(
                div()
                    .id(SharedString::from(format!("mvp-tab-{key}")))
                    .track_focus(&focus_handle)
                    .tab_index(0)
                    .tab_stop(true)
                    .flex_1()
                    .flex()
                    .justify_center()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .text_color(if active { foreground } else { muted_foreground })
                    .when(active, |el| el.bg(background).shadow_xs())
                    .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                    .when(focused, |el| el.focus_ring_style(window, cx))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.set_tab(tab, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.set_tab(tab, cx)
                    }))
                    .child(label),
            );
        }
        row.into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_notes(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_foreground = cx.theme().muted_foreground;
        let list_hover = cx.theme().list_hover;
        let list_active = cx.theme().list_active;
        let list_active_border = cx.theme().list_active_border;
        let wide = width >= WIDE_LAYOUT_MIN_WIDTH;

        let count_label = self
            .i18n
            .tf("notes.count", &[("count", &self.notes.len().to_string())]);
        let heading = self.i18n.t("notes.heading");
        let new_label = self.i18n.t("notes.new");
        let untitled = self.i18n.t("notes.untitled");
        let empty_label = self.i18n.t("notes.empty");
        let empty_action = self.i18n.t("notes.empty_action");
        let selected = self.selected_note_id;
        let notes = self.notes.clone();
        let empty = notes.is_empty();

        let mut top = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(rems(1.25))
                            .truncate()
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_foreground)
                            .line_height(rems(1.35))
                            .child(count_label),
                    ),
            );
        if !empty {
            top = top.child(
                Button::new("notes-new")
                    .label(new_label)
                    .primary()
                    .compact()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.new_note(window, cx)
                    })),
            );
        }

        let mut list = div()
            .id("mvp-notes-list")
            .flex()
            .flex_col()
            .gap_1()
            .min_h(px(0.))
            .overflow_y_scrollbar()
            .when(wide, |el| {
                el.w(px(220.))
                    .h_full()
                    .flex_shrink_0()
                    .pr_1()
            })
            .when(!wide, |el| {
                el.w_full()
                    .h(relative(0.42))
                    .min_h(px(132.))
                    .max_h(px(280.))
                    .flex_shrink_0()
            });
        for note in notes {
            let is_selected = selected == Some(note.id);
            let title = if note.title.trim().is_empty() {
                untitled.clone()
            } else {
                note.title.clone()
            };
            let summary = note_summary(&note.body, 42);
            let id = note.id;
            let focus_handle = window
                .use_keyed_state(
                    SharedString::from(format!("mvp-note-focus-{id}")),
                    cx,
                    |_, cx| cx.focus_handle(),
                )
                .read(cx)
                .clone()
                .tab_index(0)
                .tab_stop(true);
            let focused = focus_handle.is_focused(window);
            let mut card = div()
                .id(SharedString::from(format!("mvp-note-card-{id}")))
                .track_focus(&focus_handle)
                .tab_index(0)
                .tab_stop(true)
                .flex()
                .flex_col()
                .gap_1()
                .flex_shrink_0()
                .px_2()
                .py_2()
                .rounded_md()
                .border_1()
                .cursor_pointer()
                .bg(if is_selected { list_active } else { background })
                .border_color(if is_selected { list_active_border } else { border })
                .hover(move |style| style.bg(list_hover))
                .when(focused, |el| el.focus_ring_style(window, cx))
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        this.select_note(id, window, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_note(id, window, cx)
                }))
                .child(
                    div()
                        .text_sm()
                        .line_height(rems(1.3))
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .truncate()
                        .child(title),
                );
            if is_selected {
                card = card.shadow_xs();
            }
            if !summary.is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .line_height(rems(1.35))
                        .text_color(muted_foreground)
                        .truncate()
                        .child(summary),
                );
            }
            list = list.child(card);
        }

        let editor_area = if self.selected_note_id.is_some() {
            self.render_note_editor(cx)
        } else {
            div()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .line_height(rems(1.45))
                        .text_color(muted_foreground)
                        .child(empty_label.clone()),
                )
                .child(
                    Button::new("notes-empty-new")
                        .label(empty_action)
                        .primary()
                        .compact()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.new_note(window, cx)
                        })),
                )
                .into_any_element()
        };

        let mut page = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(top);
        if empty {
            page = page.child(editor_area);
        } else if wide {
            page = page.child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(list)
                    .child(editor_area),
            );
        } else {
            page = page.child(list).child(editor_area);
        }
        page.into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_note_editor(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let danger = cx.theme().danger;
        let muted_foreground = cx.theme().muted_foreground;
        let mode = self.note_mode;

        let edit_label = self.i18n.t("notes.mode.edit");
        let preview_label = self.i18n.t("notes.mode.preview");
        let image_label = self.i18n.t("notes.insert_image");
        let delete_label = self.i18n.t("notes.delete");
        let save_status = if let Some(err) = &self.save_error {
            truncate(err, 28)
        } else if self.dirty {
            self.i18n.t("notes.saving")
        } else {
            self.i18n.t("notes.saved")
        };
        let status_color = if self.save_error.is_some() {
            danger
        } else {
            muted_foreground
        };

        let title_row = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(Input::new(&self.title_input).w_full()),
            )
            .child(
                Button::new("note-delete")
                    .label(delete_label)
                    .compact()
                    .ghost()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.delete_selected_note(window, cx)
                    })),
            );

        let toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w(px(0.))
                    .child(
                        Button::new("note-mode-edit")
                            .label(edit_label)
                            .compact()
                            .when(mode == NoteMode::Edit, |button| button.secondary())
                            .when(mode != NoteMode::Edit, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.note_mode = NoteMode::Edit;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("note-mode-preview")
                            .label(preview_label)
                            .compact()
                            .when(mode == NoteMode::Preview, |button| button.secondary())
                            .when(mode != NoteMode::Preview, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.note_mode = NoteMode::Preview;
                                cx.notify();
                            })),
                    )
                    .when(mode == NoteMode::Edit, |row| {
                        row.child(
                            Button::new("note-insert-image")
                                .label(image_label)
                                .compact()
                                .ghost()
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| {
                                        this.start_image_picker(window, cx)
                                    },
                                )),
                        )
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(status_color)
                    .line_height(rems(1.35))
                    .truncate()
                    .child(save_status),
            );

        let body = match mode {
            NoteMode::Edit => div()
                .flex_1()
                .min_h(px(0.))
                .min_w(px(0.))
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(Textarea::new(&self.editor).w_full().h_full())
                .into_any_element(),
            NoteMode::Preview => {
                let markdown = self.editor.read(cx).value().to_string();
                let base = self.data_dir.clone();
                let resolver = move |uri: &gpui::SharedUri| {
                    let raw = uri.to_string();
                    if raw.starts_with("http://")
                        || raw.starts_with("https://")
                        || raw.starts_with("data:")
                    {
                        return ImageSource::from(raw);
                    }
                    let path = PathBuf::from(&raw);
                    let resolved = if path.is_absolute() {
                        path
                    } else {
                        base.join(path)
                    };
                    ImageSource::from(resolved)
                };
                div()
                    .id("mvp-note-preview-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .overflow_y_scrollbar()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .child(
                        TextView::markdown("mvp-note-preview", markdown)
                            .selectable(true)
                            .image_source(resolver),
                    )
                    .into_any_element()
            }
        };

        div()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(title_row)
            .child(toolbar)
            .child(body)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_todos(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let foreground = cx.theme().foreground;
        let muted_foreground = cx.theme().muted_foreground;

        let heading = self.i18n.t("todos.heading");
        let add_label = self.i18n.t("todos.add");
        let delete_label = self.i18n.t("todos.delete");
        let empty_label = self.i18n.t("todos.empty");
        let done = self.todos.iter().filter(|todo| todo.completed).count();
        let total = self.todos.len();
        let count_label = self.i18n.tf(
            "todos.count",
            &[("done", &done.to_string()), ("total", &total.to_string())],
        );
        let todos = self.todos.clone();

        let top = div()
            .flex()
            .items_baseline()
            .justify_between()
            .flex_shrink_0()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(rems(1.25))
                    .child(heading),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted_foreground)
                    .line_height(rems(1.35))
                    .child(count_label),
            );

        let add_row = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(Input::new(&self.todo_input).w_full()),
            )
            .child(
                Button::new("todos-add")
                    .label(add_label)
                    .primary()
                    .compact()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.add_todo_from_input(window, cx)
                    })),
            );

        let mut list = div()
            .id("mvp-todos-list")
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_1()
            .overflow_y_scrollbar();
        if todos.is_empty() {
            list = list.child(
                div()
                    .flex()
                    .justify_center()
                    .pt_4()
                    .text_sm()
                    .line_height(rems(1.45))
                    .text_color(muted_foreground)
                    .child(empty_label),
            );
        }
        for todo in todos {
            let id = todo.id;
            let completed = todo.completed;
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .px_2()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .shadow_xs()
                    .child(
                        Checkbox::new(SharedString::from(format!("mvp-todo-check-{id}")))
                            .checked(completed)
                            .accessibility_label(todo.title.clone())
                            .on_click(cx.listener(
                                move |this, checked: &bool, _window, cx| {
                                    this.toggle_todo(id, *checked, cx)
                                },
                            )),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("mvp-todo-title-{id}")))
                            .flex_1()
                            .min_w(px(0.))
                            .cursor_pointer()
                            .text_sm()
                            .line_height(rems(1.4))
                            .truncate()
                            .text_color(if completed {
                                muted_foreground
                            } else {
                                foreground
                            })
                            .when(completed, |el| el.line_through())
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _window, cx| {
                                    this.toggle_todo(id, !completed, cx)
                                },
                            ))
                            .child(todo.title),
                    )
                    .child(
                        Button::new(SharedString::from(format!("mvp-todo-delete-{id}")))
                            .label("×")
                            .tooltip(delete_label.clone())
                            .accessibility_label(delete_label.clone())
                            .compact()
                            .ghost()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.delete_todo(id, cx)
                            })),
                    ),
            );
        }

        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(top)
            .child(add_row)
            .child(list)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_foreground = cx.theme().muted_foreground;
        let primary = cx.theme().primary;
        let danger = cx.theme().danger;
        let locale = self.i18n.locale();
        let theme_name = self.theme_name.clone();
        let hotkey_binding = self.hotkey_binding.clone();
        let hotkey_error = self.hotkey_error.clone();
        let hotkey_saved = self.hotkey_saved_notice;
        let font_size = self.font_size;
        let opacity_percent = self.opacity_percent;
        let debug_enabled = self.debug_terminal_enabled;
        let debug_forced = self.debug_terminal_forced;

        let appearance_label = self.i18n.t("settings.appearance");
        let language_label = self.i18n.t("settings.language");
        let theme_label = self.i18n.t("settings.theme");
        let font_label = self.i18n.t("settings.font_size");
        let opacity_label = self.i18n.t("settings.opacity");
        let general_label = self.i18n.t("settings.general");
        let debug_label = self.i18n.t("settings.debug_terminal");
        let debug_hint = self.i18n.t("settings.debug_terminal.hint");
        let debug_cli_hint = self.i18n.t("settings.debug_terminal.cli_hint");
        let autostart_label = self.i18n.t("settings.autostart");
        let hotkey_label = self.i18n.t("settings.hotkey");
        let apply_label = self.i18n.t("settings.hotkey.apply");
        let hotkey_hint = self
            .i18n
            .tf("settings.hotkey.hint", &[("binding", &hotkey_binding)]);
        let data_label = self.i18n.t("settings.data");
        let backup_label = self.i18n.t("settings.backup");
        let export_label = self.i18n.t("settings.export");
        let restore_label = self.i18n.t("settings.restore");
        let backup_startup_label = self.i18n.t("settings.backup.startup");
        let backup_daily_label = self.i18n.t("settings.backup.daily");
        let autostart_enabled = self.autostart_enabled;
        let autostart_error = self.report.autostart.error.clone();
        let autostart_status = self.i18n.t(if autostart_enabled {
            "settings.autostart.on"
        } else {
            "settings.autostart.off"
        });
        let backup_on_startup = self.backup_on_startup;
        let backup_daily = self.backup_daily;
        let data_notice = self.data_notice.clone();
        let data_error = self.data_error.clone();

        let card = || {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(background)
                .shadow_xs()
        };
        let card_title = |label: String| {
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(rems(1.3))
                .child(label)
        };
        let row_label = |label: String| {
            div()
                .text_xs()
                .text_color(muted_foreground)
                .line_height(rems(1.35))
                .child(label)
        };

        let light_active = theme_name == "light";
        let lang_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(row_label(language_label))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("settings-lang-zh")
                            .label(self.i18n.t("lang.zh"))
                            .compact()
                            .when(locale == Locale::ZhCn, |button| button.primary())
                            .when(locale != Locale::ZhCn, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.set_locale(Locale::ZhCn, window, cx)
                            })),
                    )
                    .child(
                        Button::new("settings-lang-en")
                            .label(self.i18n.t("lang.en"))
                            .compact()
                            .when(locale == Locale::En, |button| button.primary())
                            .when(locale != Locale::En, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.set_locale(Locale::En, window, cx)
                            })),
                    ),
            );
        let theme_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(row_label(theme_label))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("settings-theme-light")
                            .label(self.i18n.t("theme.light"))
                            .compact()
                            .when(light_active, |button| button.primary())
                            .when(!light_active, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.set_theme("light", cx)
                            })),
                    )
                    .child(
                        Button::new("settings-theme-dark")
                            .label(self.i18n.t("theme.dark"))
                            .compact()
                            .when(!light_active, |button| button.primary())
                            .when(light_active, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.set_theme("dark", cx)
                            })),
                    ),
            );

        let mut font_row = div().flex().flex_wrap().items_center().gap_1();
        for option in FONT_SIZE_OPTIONS {
            let name = match option {
                12 => self.i18n.t("settings.font.small"),
                14 => self.i18n.t("settings.font.medium"),
                16 => self.i18n.t("settings.font.large"),
                _ => self.i18n.t("settings.font.xlarge"),
            };
            let active = option == font_size;
            font_row = font_row.child(
                Button::new(SharedString::from(format!("settings-font-{option}")))
                    .label(format!("{name} {option}"))
                    .compact()
                    .when(active, |button| button.primary())
                    .when(!active, |button| button.ghost())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.set_font_size(option, window, cx)
                    })),
            );
        }
        let font_block = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(row_label(font_label))
            .child(font_row);

        let opacity_block = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(row_label(opacity_label))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(rems(1.35))
                            .child(format!("{opacity_percent}%")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_foreground)
                            .child("60%"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(Slider::new(&self.opacity_slider).w_full()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_foreground)
                            .child("100%"),
                    ),
            );

        let appearance_card = card()
            .child(card_title(appearance_label))
            .child(lang_row)
            .child(theme_row)
            .child(font_block)
            .child(opacity_block);

        let mut general_card = card()
            .child(card_title(general_label))
            .child(
                Checkbox::new("settings-debug-terminal")
                    .checked(debug_enabled)
                    .label(debug_label)
                    .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                        this.set_debug_terminal(*checked, cx)
                    })),
            )
            .child(row_label(debug_hint));
        if debug_forced {
            general_card = general_card.child(
                div()
                    .text_xs()
                    .text_color(primary)
                    .line_height(rems(1.35))
                    .child(debug_cli_hint),
            );
        }
        general_card = general_card.child(
            Checkbox::new("settings-autostart")
                .checked(autostart_enabled)
                .label(autostart_label)
                .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                    this.set_autostart(*checked, cx)
                })),
        );
        if let Some(err) = autostart_error {
            general_card = general_card.child(
                div()
                    .text_xs()
                    .text_color(danger)
                    .line_height(rems(1.35))
                    .child(
                        self.i18n
                            .tf("settings.autostart.error", &[("error", &err)]),
                    ),
            );
        } else {
            general_card = general_card.child(row_label(autostart_status));
        }

        let mut hotkey_card = card()
            .child(card_title(hotkey_label))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(Input::new(&self.hotkey_input).w_full()),
                    )
                    .child(
                        Button::new("settings-hotkey-apply")
                            .label(apply_label)
                            .primary()
                            .compact()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.apply_hotkey_from_input(window, cx)
                            })),
                    ),
            )
            .child(row_label(hotkey_hint));
        if let Some(err) = hotkey_error {
            hotkey_card = hotkey_card.child(
                div()
                    .text_xs()
                    .text_color(danger)
                    .line_height(rems(1.35))
                    .child(self.i18n.tf("settings.hotkey.error", &[("error", &err)])),
            );
        } else if hotkey_saved {
            hotkey_card = hotkey_card.child(
                div()
                    .text_xs()
                    .text_color(primary)
                    .line_height(rems(1.35))
                    .child(self.i18n.t("settings.hotkey.saved")),
            );
        }

        let mut data_card = card()
            .child(card_title(data_label))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("settings-backup")
                            .label(backup_label)
                            .secondary()
                            .compact()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.run_backup(cx)
                            })),
                    )
                    .child(
                        Button::new("settings-export")
                            .label(export_label)
                            .secondary()
                            .compact()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.run_export(cx)
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("settings-restore")
                            .label(restore_label)
                            .secondary()
                            .compact()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.run_restore(window, cx)
                            })),
                    ),
            )
            .child(
                Checkbox::new("settings-backup-startup")
                    .checked(backup_on_startup)
                    .label(backup_startup_label)
                    .on_click(cx.listener(
                        move |this, checked: &bool, _window, cx| {
                            this.set_backup_schedule(*checked, backup_daily, cx)
                        },
                    )),
            )
            .child(
                Checkbox::new("settings-backup-daily")
                    .checked(backup_daily)
                    .label(backup_daily_label)
                    .on_click(cx.listener(
                        move |this, checked: &bool, _window, cx| {
                            this.set_backup_schedule(backup_on_startup, *checked, cx)
                        },
                    )),
            );
        if let Some(notice) = data_notice {
            data_card = data_card.child(
                div()
                    .text_xs()
                    .text_color(primary)
                    .line_height(rems(1.35))
                    .child(notice),
            );
        }
        if let Some(err) = data_error {
            data_card = data_card.child(
                div()
                    .text_xs()
                    .text_color(danger)
                    .line_height(rems(1.35))
                    .child(err),
            );
        }

        div()
            .id("mvp-settings-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap_3()
            .child(appearance_card)
            .child(general_card)
            .child(hotkey_card)
            .child(data_card)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_debug_terminal(&mut self, _cx: &mut Context<Self>) -> AnyElement {
        let title = self.i18n.t("debug_terminal.title");
        let empty = self.i18n.t("debug_terminal.empty");
        let lines = debug_terminal::recent_lines(DEBUG_TERMINAL_LINES);
        let term_bg = gpui::rgb(0x0b1220);
        let term_fg = gpui::rgb(0xe2e8f0);
        let term_muted = gpui::rgb(0x94a3b8);
        let term_border = gpui::rgb(0x1e293b);

        let mut log_col = div()
            .id("debug-terminal-log")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_1()
            .font_family("DejaVu Sans Mono")
            .text_xs()
            .text_color(term_fg);
        if lines.is_empty() {
            log_col = log_col.child(
                div()
                    .text_color(term_muted)
                    .line_height(rems(1.35))
                    .child(empty),
            );
        }
        for line in lines {
            log_col = log_col.child(
                div()
                    .line_height(rems(1.35))
                    .truncate()
                    .child(line),
            );
        }

        div()
            .id("debug-terminal")
            .flex_shrink_0()
            .h(px(166.))
            .w_full()
            .flex()
            .flex_col()
            .bg(term_bg)
            .border_t_1()
            .border_color(term_border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .border_b_1()
                    .border_color(term_border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(term_fg)
                            .line_height(rems(1.25))
                            .child(format!("● {title}")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(term_muted)
                            .line_height(rems(1.25))
                            .child("in-app log"),
                    ),
            )
            .child(log_col)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn resize_handle(
        &self,
        id: &'static str,
        edge: ResizeEdge,
        cursor: CursorStyle,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .occlude()
            .cursor(cursor)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.begin_window_resize(edge, label, window, cx)
                }),
            )
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_resize_handles(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                self.resize_handle(
                    "resize-top",
                    ResizeEdge::Top,
                    CursorStyle::ResizeUp,
                    "top",
                    cx,
                )
                .absolute()
                .top_0()
                .left(px(10.))
                .right(px(10.))
                .h(px(5.)),
            )
            .child(
                self.resize_handle(
                    "resize-bottom",
                    ResizeEdge::Bottom,
                    CursorStyle::ResizeDown,
                    "bottom",
                    cx,
                )
                .absolute()
                .bottom_0()
                .left(px(10.))
                .right(px(10.))
                .h(px(5.)),
            )
            .child(
                self.resize_handle(
                    "resize-left",
                    ResizeEdge::Left,
                    CursorStyle::ResizeLeft,
                    "left",
                    cx,
                )
                .absolute()
                .left_0()
                .top(px(10.))
                .bottom(px(10.))
                .w(px(5.)),
            )
            .child(
                self.resize_handle(
                    "resize-right",
                    ResizeEdge::Right,
                    CursorStyle::ResizeRight,
                    "right",
                    cx,
                )
                .absolute()
                .right_0()
                .top(px(10.))
                .bottom(px(10.))
                .w(px(5.)),
            )
            .child(
                self.resize_handle(
                    "resize-top-left",
                    ResizeEdge::TopLeft,
                    CursorStyle::ResizeUpLeftDownRight,
                    "top-left",
                    cx,
                )
                .absolute()
                .top_0()
                .left_0()
                .w(px(10.))
                .h(px(10.)),
            )
            .child(
                self.resize_handle(
                    "resize-top-right",
                    ResizeEdge::TopRight,
                    CursorStyle::ResizeUpRightDownLeft,
                    "top-right",
                    cx,
                )
                .absolute()
                .top_0()
                .right_0()
                .w(px(10.))
                .h(px(10.)),
            )
            .child(
                self.resize_handle(
                    "resize-bottom-left",
                    ResizeEdge::BottomLeft,
                    CursorStyle::ResizeUpRightDownLeft,
                    "bottom-left",
                    cx,
                )
                .absolute()
                .bottom_0()
                .left_0()
                .w(px(10.))
                .h(px(10.)),
            )
            .child(
                self.resize_handle(
                    "resize-bottom-right",
                    ResizeEdge::BottomRight,
                    CursorStyle::ResizeUpLeftDownRight,
                    "bottom-right",
                    cx,
                )
                .absolute()
                .bottom_0()
                .right_0()
                .w(px(10.))
                .h(px(10.)),
            )
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_image_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_foreground = cx.theme().muted_foreground;
        let danger = cx.theme().danger;

        let title = self.i18n.t("image.title");
        let hint = self.i18n.t("image.hint");
        let confirm_label = self.i18n.t("image.confirm");
        let cancel_label = self.i18n.t("image.cancel");

        let mut card = div()
            .relative()
            .occlude()
            .w_full()
            .max_w(px(332.))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(border)
            .bg(background)
            .shadow_lg()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted_foreground)
                    .child(hint),
            )
            .child(Input::new(&self.image_path_input).w_full())
            .child(Input::new(&self.image_alt_input).w_full());
        if let Some(err) = self.image_error.clone() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(danger)
                    .child(self.i18n.tf("image.error", &[("error", &err)])),
            );
        }
        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("image-cancel")
                        .label(cancel_label)
                        .ghost()
                        .compact()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.close_image_dialog(window, cx);
                        })),
                )
                .child(
                    Button::new("image-confirm")
                        .label(confirm_label)
                        .primary()
                        .compact()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.confirm_image(window, cx)
                        })),
                ),
        );

        div()
            .id("image-dialog-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_2()
            .bg(hsla(0., 0., 0., 0.32))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close_image_dialog(window, cx);
            }))
            .child(
                div()
                    .id("image-dialog-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_image_dialog(window, cx);
                    })),
            )
            .child(card)
            .into_any_element()
    }

    // --- Fallback UI rendering (no gpui-component) --------------------------

    #[cfg(not(feature = "gpui-component-ui"))]
    fn render_fallback(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let light = self.theme_name != "dark";
        let background = if light {
            gpui::rgb(0xf8fafc)
        } else {
            gpui::rgb(0x0f172a)
        };
        let foreground = if light {
            gpui::rgb(0x0f172a)
        } else {
            gpui::rgb(0xf8fafc)
        };
        let muted = if light {
            gpui::rgb(0x64748b)
        } else {
            gpui::rgb(0x94a3b8)
        };
        let border = if light {
            gpui::rgb(0xe2e8f0)
        } else {
            gpui::rgb(0x1e293b)
        };
        let primary = if light {
            gpui::rgb(0x2563eb)
        } else {
            gpui::rgb(0x60a5fa)
        };
        let card_bg = if light {
            gpui::rgb(0xffffff)
        } else {
            gpui::rgb(0x111827)
        };

        let lines = self.status_lines();
        let next_locale = match self.i18n.locale() {
            Locale::ZhCn => Locale::En,
            Locale::En => Locale::ZhCn,
        };
        let switch_label = match self.i18n.locale() {
            Locale::ZhCn => "EN",
            Locale::En => "中文",
        };
        let next_theme = if light { "dark" } else { "light" };
        let theme_label = if light {
            self.i18n.t("theme.dark")
        } else {
            self.i18n.t("theme.light")
        };
        let app_name = self.i18n.t("app.name");
        let notes_heading = self.i18n.t("notes.heading");
        let untitled = self.i18n.t("notes.untitled");
        let todos_heading = self.i18n.t("todos.heading");
        let empty_notes = self.i18n.t("notes.empty");
        let empty_todos = self.i18n.t("todos.empty");
        let notes = self.notes.clone();
        let todos = self.todos.clone();

        let opacity = self.opacity_percent as f32 / 100.0;
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .opacity(opacity)
            .border_1()
            .border_color(border)
            .font_family(if cfg!(target_os = "linux") {
                "Noto Sans CJK SC"
            } else {
                ".SystemUIFont"
            })
            .child(
                div()
                    .h(px(46.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(app_name),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("fallback-theme-toggle")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(border)
                                    .cursor_pointer()
                                    .text_xs()
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            this.set_theme(next_theme, cx)
                                        },
                                    ))
                                    .child(theme_label),
                            )
                            .child(
                                div()
                                    .id("fallback-lang-toggle")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(border)
                                    .cursor_pointer()
                                    .text_xs()
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.set_locale(next_locale, window, cx)
                                        },
                                    ))
                                    .child(switch_label),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded_lg()
                            .border_1()
                            .border_color(border)
                            .bg(card_bg)
                            .text_xs()
                            .children(lines.into_iter().map(|line| div().child(line))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(notes_heading),
                    )
                    .child(if notes.is_empty() {
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(empty_notes)
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(notes.into_iter().map(|note| {
                                let title = if note.title.trim().is_empty() {
                                    untitled.clone()
                                } else {
                                    note.title.clone()
                                };
                                div()
                                    .px_2()
                                    .py_2()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(border)
                                    .bg(card_bg)
                                    .text_sm()
                                    .truncate()
                                    .child(title)
                            }))
                            .into_any_element()
                    })
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(todos_heading),
                    )
                    .child(if todos.is_empty() {
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(empty_todos)
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(todos.into_iter().map(|todo| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_2()
                                    .py_2()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(border)
                                    .bg(card_bg)
                                    .text_sm()
                                    .child(if todo.completed { "✓" } else { "○" })
                                    .child(
                                        div()
                                            .flex_1()
                                            .truncate()
                                            .when(todo.completed, |el| {
                                                el.text_color(muted).line_through()
                                            })
                                            .child(todo.title),
                                    )
                            }))
                            .into_any_element()
                    }),
            );
        // Keep the window parameter used on both build paths.
        let _ = (&mut root, window, primary);
        root.into_any_element()
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "gpui-component-ui")]
        {
            let _ = window;
            self.render_component(window, cx)
        }
        #[cfg(not(feature = "gpui-component-ui"))]
        {
            window.set_rem_size(px(font_rem_size(self.font_size)));
            self.render_fallback(window, cx)
        }
    }
}

fn normalize_theme_name(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "light" => Some("light"),
        "dark" => Some("dark"),
        _ => None,
    }
}

#[cfg(feature = "gpui-component-ui")]
fn apply_component_theme(theme: &str, cx: &mut gpui::App) {
    let mode = if theme == "dark" {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    #[cfg(target_os = "linux")]
    {
        Theme::update(cx, |theme| {
            theme.font_family = "Noto Sans CJK SC".into();
        });
    }
}

#[cfg(not(feature = "gpui-component-ui"))]
fn apply_component_theme(_theme: &str, _cx: &mut gpui::App) {}

#[cfg(feature = "gpui-component-ui")]
fn apply_component_font_size(font_size: u32, cx: &mut gpui::App) {
    let base = px(font_rem_size(font_size));
    let mono = px(font_size as f32);
    Theme::update(cx, |theme| {
        theme.font_size = base;
        theme.mono_font_size = mono;
        if cfg!(target_os = "linux") {
            theme.font_family = "Noto Sans CJK SC".into();
            theme.mono_font_family = "DejaVu Sans Mono".into();
        }
    });
}

#[cfg(not(feature = "gpui-component-ui"))]
fn apply_component_font_size(_font_size: u32, _cx: &mut gpui::App) {}

fn normalize_opacity(value: u32) -> u32 {
    let clamped = value.clamp(MIN_OPACITY_PERCENT, 100);
    let snapped = ((clamped + OPACITY_STEP_PERCENT / 2) / OPACITY_STEP_PERCENT)
        * OPACITY_STEP_PERCENT;
    snapped.clamp(MIN_OPACITY_PERCENT, 100)
}

fn parse_opacity_setting(raw: Option<&str>) -> u32 {
    raw.and_then(|value| value.trim().parse::<u32>().ok())
        .map(normalize_opacity)
        .unwrap_or(DEFAULT_OPACITY_PERCENT)
}

fn normalize_font_size(value: u32) -> u32 {
    FONT_SIZE_OPTIONS
        .iter()
        .copied()
        .min_by_key(|option| (*option as i32 - value as i32).abs())
        .unwrap_or(DEFAULT_FONT_SIZE)
}

fn parse_font_size_setting(raw: Option<&str>) -> u32 {
    raw.and_then(|value| value.trim().parse::<u32>().ok())
        .map(normalize_font_size)
        .unwrap_or(DEFAULT_FONT_SIZE)
}

fn parse_bool_setting(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|value| value.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "on" | "yes")
    )
}

fn font_rem_size(font_size: u32) -> f32 {
    (font_size + 2) as f32
}

fn layout_mode_for_width(width: f32) -> &'static str {
    if width >= WIDE_LAYOUT_MIN_WIDTH {
        "wide"
    } else {
        "stacked"
    }
}

fn debug_terminal_visible(enabled: bool, forced: bool) -> bool {
    enabled || forced
}

fn note_summary(body: &str, max_chars: usize) -> String {
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate(&collapsed, max_chars)
}

fn update_bounds_snapshot(view: &mut AppView, window: &Window) {
    let bounds = window.bounds();
    view.report.window.initial_bounds = Some([
        bounds.origin.x.as_f32() as f64,
        bounds.origin.y.as_f32() as f64,
        bounds.size.width.as_f32() as f64,
        bounds.size.height.as_f32() as f64,
    ]);
}

fn truncate(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        input.to_string()
    } else {
        let mut out: String = input.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// Snapshot of the current i18n state for the report.
pub fn i18n_report(i18n: &I18n) -> crate::report::I18nReport {
    let locale: Locale = i18n.locale();
    crate::report::I18nReport {
        locale: locale.code().to_string(),
        label: locale.label().to_string(),
        title: i18n.t("app.title"),
        subtitle: i18n.t("app.subtitle"),
        missing_keys: i18n.missing_keys(locale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_summary_collapses_whitespace_and_truncates() {
        assert_eq!(note_summary("  hello \n\n world\t!", 20), "hello world !");
        assert_eq!(note_summary("abcdefghij", 4), "abcd…");
        assert_eq!(note_summary("   ", 10), "");
    }

    #[test]
    fn opacity_and_font_settings_are_normalized_and_parsed() {
        assert_eq!(normalize_opacity(0), 60);
        assert_eq!(normalize_opacity(62), 60);
        assert_eq!(normalize_opacity(63), 65);
        assert_eq!(normalize_opacity(75), 75);
        assert_eq!(normalize_opacity(120), 100);
        assert_eq!(parse_opacity_setting(None), 100);
        assert_eq!(parse_opacity_setting(Some("70")), 70);
        assert_eq!(parse_opacity_setting(Some("bad")), 100);

        assert_eq!(normalize_font_size(11), 12);
        assert_eq!(normalize_font_size(15), 14);
        assert_eq!(normalize_font_size(17), 16);
        assert_eq!(normalize_font_size(30), 18);
        assert_eq!(parse_font_size_setting(None), 14);
        assert_eq!(parse_font_size_setting(Some("16")), 16);
        assert_eq!(parse_font_size_setting(Some("nope")), 14);
        assert_eq!(font_rem_size(14), 16.0);
        assert_eq!(font_rem_size(18), 20.0);
    }

    #[test]
    fn debug_terminal_visibility_and_responsive_layout() {
        assert!(!debug_terminal_visible(false, false));
        assert!(debug_terminal_visible(true, false));
        assert!(debug_terminal_visible(false, true));
        assert!(debug_terminal_visible(true, true));
        assert!(parse_bool_setting(Some("1")));
        assert!(parse_bool_setting(Some(" true ")));
        assert!(!parse_bool_setting(Some("0")));
        assert!(!parse_bool_setting(None));

        assert_eq!(layout_mode_for_width(380.0), "stacked");
        assert_eq!(layout_mode_for_width(WIDE_LAYOUT_MIN_WIDTH), "wide");
        assert_eq!(layout_mode_for_width(900.0), "wide");
    }
}
