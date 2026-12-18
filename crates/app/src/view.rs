//! Main borderless, always-on-top window view (MVP: notes, todos, settings).

#![cfg_attr(
    not(feature = "gpui-component-ui"),
    allow(dead_code, unused_imports, unused_mut, unused_variables)
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
#[cfg(feature = "gpui-component-ui")]
use gpui::AppContext as _;
use gpui::{
    AnyElement, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, FocusHandle, FontWeight,
    ImageSource, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement, Pixels, Render, WindowAppearance,
    ResizeEdge, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _,
    Subscription,
    Task, Window, canvas, div, hsla, img, point, px, relative, rems, size,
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
    MENU_DEBUG_ID, MENU_PIN_ID, MENU_QUICK_NOTE_ID, MENU_QUICK_TODO_ID, MENU_QUIT_ID,
    MENU_SETTINGS_ID, MENU_SHOW_ID, TrayHandle,
};

#[cfg(feature = "gpui-component-ui")]
use gpui_component::{
    ActiveTheme as _, Icon, Theme, ThemeMode, ThemeStyled as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Escape, Input, InputEvent, InputState, Textarea, TextareaState},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    text::TextView,
};

const AUTOSAVE_DELAY_MS: u64 = 450;
const MIN_OPACITY_PERCENT: u32 = 70;
const DEFAULT_OPACITY_PERCENT: u32 = 100;
const OPACITY_STEP_PERCENT: u32 = 5;
const DEFAULT_FONT_SIZE: u32 = 14;
const FONT_SIZE_OPTIONS: [u32; 4] = [13, 14, 16, 18];
const WIDE_LAYOUT_MIN_WIDTH: f32 = 640.0;
const MIN_WINDOW_WIDTH: f64 = 360.0;
const MIN_WINDOW_HEIGHT: f64 = 480.0;
const DEBUG_TERMINAL_LINES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Notes,
    Todos,
    Settings,
}

impl Tab {
    fn as_str(self) -> &'static str {
        match self {
            Tab::Notes => "notes",
            Tab::Todos => "todos",
            Tab::Settings => "settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickKind {
    Note,
    Todo,
}

impl QuickKind {
    fn as_str(self) -> &'static str {
        match self {
            QuickKind::Note => "note",
            QuickKind::Todo => "todo",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteMode {
    Edit,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActionCtx {
    Header,
    Main,
    Editor,
    EditorFormat,
    Todo,
    Settings,
}

impl ActionCtx {
    const ALL: [ActionCtx; 6] = [
        ActionCtx::Header,
        ActionCtx::Main,
        ActionCtx::Editor,
        ActionCtx::EditorFormat,
        ActionCtx::Todo,
        ActionCtx::Settings,
    ];

    fn key(self) -> &'static str {
        match self {
            ActionCtx::Header => "header",
            ActionCtx::Main => "main",
            ActionCtx::Editor => "editor",
            ActionCtx::EditorFormat => "editorFormat",
            ActionCtx::Todo => "todo",
            ActionCtx::Settings => "settings",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            ActionCtx::Header => "ab.ctx.header",
            ActionCtx::Main => "ab.ctx.main",
            ActionCtx::Editor => "ab.ctx.editor",
            ActionCtx::EditorFormat => "ab.ctx.editorFormat",
            ActionCtx::Todo => "ab.ctx.todo",
            ActionCtx::Settings => "ab.ctx.settings",
        }
    }

    fn actions(self) -> &'static [ActionDef] {
        match self {
            ActionCtx::Header => HEADER_ACTIONS,
            ActionCtx::Main => MAIN_ACTIONS,
            ActionCtx::Editor => EDITOR_ACTIONS,
            ActionCtx::EditorFormat => FORMAT_ACTIONS,
            ActionCtx::Todo => TODO_ACTIONS,
            ActionCtx::Settings => SETTINGS_ACTIONS,
        }
    }

    fn default_pinned(self) -> &'static [&'static str] {
        match self {
            ActionCtx::Header => &["pin", "settings", "minimize"],
            ActionCtx::Main => &["new-note", "new-todo", "quick", "search"],
            ActionCtx::Editor => &["edit", "preview", "delete"],
            ActionCtx::EditorFormat => &["bold", "list", "image"],
            ActionCtx::Todo => &["copy", "delete"],
            ActionCtx::Settings => &["appearance", "shortcut", "data"],
        }
    }
}

struct ActionDef {
    id: &'static str,
    icon: &'static str,
    name_key: &'static str,
    desc_key: &'static str,
    danger: bool,
}

const HEADER_ACTIONS: &[ActionDef] = &[
    ActionDef { id: "pin", icon: "pin", name_key: "ab.name.pin", desc_key: "ab.desc.pin", danger: false },
    ActionDef { id: "settings", icon: "settings", name_key: "ab.name.settings", desc_key: "ab.desc.settings", danger: false },
    ActionDef { id: "minimize", icon: "minus", name_key: "ab.name.minimize", desc_key: "ab.desc.minimize", danger: false },
    ActionDef { id: "quick", icon: "sparkles", name_key: "ab.name.quick", desc_key: "ab.desc.quick", danger: false },
];
const MAIN_ACTIONS: &[ActionDef] = &[
    ActionDef { id: "new-note", icon: "plus", name_key: "ab.name.new_note", desc_key: "ab.desc.new_note", danger: false },
    ActionDef { id: "new-todo", icon: "list-todo", name_key: "ab.name.new_todo", desc_key: "ab.desc.new_todo", danger: false },
    ActionDef { id: "quick", icon: "sparkles", name_key: "ab.name.quick", desc_key: "ab.desc.quick", danger: false },
    ActionDef { id: "search", icon: "search", name_key: "ab.name.search", desc_key: "ab.desc.search", danger: false },
];
const EDITOR_ACTIONS: &[ActionDef] = &[
    ActionDef { id: "edit", icon: "square-pen", name_key: "ab.name.edit", desc_key: "ab.desc.edit", danger: false },
    ActionDef { id: "preview", icon: "eye", name_key: "ab.name.preview", desc_key: "ab.desc.preview", danger: false },
    ActionDef { id: "image", icon: "image", name_key: "ab.name.image", desc_key: "ab.desc.image", danger: false },
    ActionDef { id: "delete", icon: "trash", name_key: "ab.name.delete_note", desc_key: "ab.desc.delete_note", danger: true },
];
const FORMAT_ACTIONS: &[ActionDef] = &[
    ActionDef { id: "heading", icon: "heading-2", name_key: "ab.name.heading", desc_key: "ab.desc.heading", danger: false },
    ActionDef { id: "bold", icon: "bold", name_key: "ab.name.bold", desc_key: "ab.desc.bold", danger: false },
    ActionDef { id: "italic", icon: "italic", name_key: "ab.name.italic", desc_key: "ab.desc.italic", danger: false },
    ActionDef { id: "list", icon: "list", name_key: "ab.name.list", desc_key: "ab.desc.list", danger: false },
    ActionDef { id: "task", icon: "list-checks", name_key: "ab.name.task", desc_key: "ab.desc.task", danger: false },
    ActionDef { id: "quote", icon: "quote", name_key: "ab.name.quote", desc_key: "ab.desc.quote", danger: false },
    ActionDef { id: "code", icon: "code", name_key: "ab.name.code", desc_key: "ab.desc.code", danger: false },
    ActionDef { id: "link", icon: "link", name_key: "ab.name.link", desc_key: "ab.desc.link", danger: false },
    ActionDef { id: "image", icon: "image", name_key: "ab.name.image", desc_key: "ab.desc.image", danger: false },
];
const TODO_ACTIONS: &[ActionDef] = &[
    ActionDef { id: "toggle", icon: "check", name_key: "ab.name.toggle_todo", desc_key: "ab.desc.toggle_todo", danger: false },
    ActionDef { id: "copy", icon: "copy", name_key: "ab.name.copy_todo", desc_key: "ab.desc.copy_todo", danger: false },
    ActionDef { id: "delete", icon: "trash", name_key: "ab.name.delete_todo", desc_key: "ab.desc.delete_todo", danger: true },
];
const SETTINGS_ACTIONS: &[ActionDef] = &[
    ActionDef { id: "appearance", icon: "sun", name_key: "ab.name.appearance", desc_key: "ab.desc.appearance", danger: false },
    ActionDef { id: "shortcut", icon: "keyboard", name_key: "ab.name.shortcut", desc_key: "ab.desc.shortcut", danger: false },
    ActionDef { id: "window", icon: "monitor", name_key: "ab.name.window", desc_key: "ab.desc.window", danger: false },
    ActionDef { id: "data", icon: "lock", name_key: "ab.name.data", desc_key: "ab.desc.data", danger: false },
    ActionDef { id: "backup", icon: "upload", name_key: "ab.name.backup", desc_key: "ab.desc.backup", danger: false },
    ActionDef { id: "export", icon: "download", name_key: "ab.name.export", desc_key: "ab.desc.export", danger: false },
];

#[derive(Debug, Clone, Copy)]
struct ActionMenuState {
    ctx: ActionCtx,
    todo_id: Option<i64>,
    anchor: Bounds<Pixels>,
}

fn action_def(ctx: ActionCtx, id: &str) -> Option<&'static ActionDef> {
    ctx.actions().iter().find(|def| def.id == id)
}

fn action_capacity(width: f32) -> u32 {
    if width <= WIDE_LAYOUT_MIN_WIDTH {
        2
    } else {
        3
    }
}

fn default_pinned_actions() -> BTreeMap<String, Vec<String>> {
    let mut map = BTreeMap::new();
    for ctx in ActionCtx::ALL {
        map.insert(
            ctx.key().to_string(),
            ctx.default_pinned().iter().map(|id| id.to_string()).collect(),
        );
    }
    map
}

fn normalize_pinned_actions(raw: Option<&str>) -> BTreeMap<String, Vec<String>> {
    let mut map = default_pinned_actions();
    let Some(raw) = raw else {
        return map;
    };
    let Ok(parsed) = serde_json::from_str::<BTreeMap<String, Vec<String>>>(raw) else {
        return map;
    };
    for (key, ids) in parsed {
        let Some(ctx) = ActionCtx::ALL.iter().copied().find(|ctx| ctx.key() == key) else {
            continue;
        };
        let mut clean = Vec::new();
        for id in ids {
            if action_def(ctx, &id).is_some() && !clean.contains(&id) {
                clean.push(id);
            }
        }
        map.insert(key, clean);
    }
    map
}

fn action_icon_data(name: &str) -> &'static [u8] {
    match name {
        "pin" => include_bytes!("../assets/icons/pin.svg") as &'static [u8],
        "pin-off" => include_bytes!("../assets/icons/pin-off.svg"),
        "settings" => include_bytes!("../assets/icons/settings.svg"),
        "minus" => include_bytes!("../assets/icons/minus.svg"),
        "sparkles" => include_bytes!("../assets/icons/sparkles.svg"),
        "plus" => include_bytes!("../assets/icons/plus.svg"),
        "list-todo" => include_bytes!("../assets/icons/list-todo.svg"),
        "search" => include_bytes!("../assets/icons/search.svg"),
        "square-pen" => include_bytes!("../assets/icons/square-pen.svg"),
        "eye" => include_bytes!("../assets/icons/eye.svg"),
        "image" => include_bytes!("../assets/icons/image.svg"),
        "trash" => include_bytes!("../assets/icons/trash.svg"),
        "heading-2" => include_bytes!("../assets/icons/heading-2.svg"),
        "bold" => include_bytes!("../assets/icons/bold.svg"),
        "italic" => include_bytes!("../assets/icons/italic.svg"),
        "list" => include_bytes!("../assets/icons/list.svg"),
        "list-checks" => include_bytes!("../assets/icons/list-checks.svg"),
        "quote" => include_bytes!("../assets/icons/quote.svg"),
        "code" => include_bytes!("../assets/icons/code.svg"),
        "link" => include_bytes!("../assets/icons/link.svg"),
        "check" => include_bytes!("../assets/icons/check.svg"),
        "copy" => include_bytes!("../assets/icons/copy.svg"),
        "sun" => include_bytes!("../assets/icons/sun.svg"),
        "keyboard" => include_bytes!("../assets/icons/keyboard.svg"),
        "monitor" => include_bytes!("../assets/icons/monitor.svg"),
        "lock" => include_bytes!("../assets/icons/lock.svg"),
        "upload" => include_bytes!("../assets/icons/upload.svg"),
        "download" => include_bytes!("../assets/icons/download.svg"),
        "ellipsis" => include_bytes!("../assets/icons/ellipsis.svg"),
        _ => include_bytes!("../assets/icons/ellipsis.svg"),
    }
}

#[cfg(feature = "gpui-component-ui")]
fn action_icon(name: &str) -> Icon {
    Icon::default().data(action_icon_data(name))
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
    restore_dialog_open: bool,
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
    font_family: String,
    pinned: bool,
    snap_enabled: bool,
    resolved_theme: String,
    pinned_actions: BTreeMap<String, Vec<String>>,
    action_menu: Option<ActionMenuState>,
    action_menu_return_focus: Option<FocusHandle>,
    root_focus: FocusHandle,
    action_bar_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    settings_scroll: ScrollHandle,
    note_search_query: String,
    #[cfg(feature = "gpui-component-ui")]
    opacity_slider: gpui::Entity<SliderState>,
    #[cfg(feature = "gpui-component-ui")]
    title_input: gpui::Entity<InputState>,
    #[cfg(feature = "gpui-component-ui")]
    note_search_input: gpui::Entity<InputState>,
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
    quick_open: bool,
    quick_kind: QuickKind,
    quick_draft_note: String,
    quick_draft_todo: String,
    #[cfg(feature = "gpui-component-ui")]
    quick_note_input: gpui::Entity<TextareaState>,
    #[cfg(feature = "gpui-component-ui")]
    quick_todo_input: gpui::Entity<InputState>,
    #[cfg(feature = "gpui-component-ui")]
    term_input: gpui::Entity<InputState>,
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
        let pinned = db
            .get_setting("pinned")
            .ok()
            .flatten()
            .map(|raw| parse_bool_setting(Some(&raw)))
            .unwrap_or(true);
        let snap_enabled = db
            .get_setting("snap_enabled")
            .ok()
            .flatten()
            .map(|raw| parse_bool_setting(Some(&raw)))
            .unwrap_or(true);
        // Apply borderless + always-on-top chrome through raw-window-handle.
        let chrome_result = if pinned {
            platform::apply_borderless_and_topmost(window)
        } else {
            platform::apply_borderless(window)
        };
        match chrome_result {
            Ok(info) => {
                report.window.platform = info.platform.to_string();
                report.window.raw_handle = info.raw_handle.clone();
                report.window.borderless_requested = true;
                report.window.borderless_applied = info.borderless_applied;
                report.window.always_on_top_requested = pinned;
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
        let font_family = parse_font_family_setting(
            db.get_setting("font_family").ok().flatten().as_deref(),
        );
        let pinned_actions = normalize_pinned_actions(
            db.get_setting("pinned_actions").ok().flatten().as_deref(),
        );
        window.set_rem_size(px(font_rem_size(font_size)));
        #[cfg(feature = "gpui-component-ui")]
        apply_component_font_size(font_size, cx);
        let resolved_theme = resolve_theme_name(&initial_theme, cx);
        let initial_theme_owned = initial_theme.clone();
        #[cfg(feature = "gpui-component-ui")]
        apply_component_theme(resolved_theme, cx);
        report.ui.opacity_percent = opacity_percent;
        report.ui.font_size = font_size;
        report.ui.font_rem_size = font_rem_size(font_size) as u32;
        report.ui.font_family = font_family.to_string();
        report.ui.pinned = pinned;
        report.ui.snap_enabled = snap_enabled;
        report.ui.resolved_theme = resolved_theme.to_string();
        report.ui.quick_capture_kind = "note".to_string();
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
        report.ui.action_bar_capacity =
            action_capacity(window.bounds().size.width.as_f32());
        report.ui.pinned_actions = pinned_actions.clone();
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
        report.ui.visible_note_count = notes.len() as u32;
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
        let (
            title_input,
            note_search_input,
            editor,
            todo_input,
            hotkey_input,
            image_path_input,
            image_alt_input,
            quick_note_input,
            quick_todo_input,
            term_input,
        ) = {
            let title_placeholder = i18n.t("notes.title_placeholder");
            let search_placeholder = i18n.t("search.placeholder");
            let editor_placeholder = i18n.t("notes.editor_placeholder");
            let todo_placeholder = i18n.t("todos.placeholder");
            let hotkey_placeholder = i18n.t("settings.hotkey.placeholder");
            let image_path_placeholder = i18n.t("image.path_placeholder");
            let image_alt_placeholder = i18n.t("image.alt_placeholder");
            let quick_note_placeholder = i18n.t("quick.placeholder.note");
            let quick_todo_placeholder = i18n.t("quick.placeholder.todo");
            let term_placeholder = i18n.t("debug_terminal.placeholder");
            let title_input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(title_placeholder)
                    .default_value(initial_title)
            });
            let note_search_input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(search_placeholder)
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
            let quick_note_input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(quick_note_placeholder)
                    .submit_on_enter(true)
            });
            let quick_todo_input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(quick_todo_placeholder)
            });
            let term_input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(term_placeholder)
            });
            (
                title_input,
                note_search_input,
                editor,
                todo_input,
                hotkey_input,
                image_path_input,
                image_alt_input,
                quick_note_input,
                quick_todo_input,
                term_input,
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
                &note_search_input,
                window,
                |this, _input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.on_search_changed(window, cx);
                    }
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
            subscriptions.push(cx.subscribe_in(
                &quick_note_input,
                window,
                |this, _input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.quick_draft_note =
                            this.quick_note_input.read(cx).value().to_string();
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        if !*shift {
                            this.save_quick_note(window, cx);
                        }
                    }
                    _ => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &quick_todo_input,
                window,
                |this, _input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.quick_draft_todo =
                            this.quick_todo_input.read(cx).value().to_string();
                    }
                    InputEvent::PressEnter { .. } => this.save_quick_todo(window, cx),
                    _ => {}
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &term_input,
                window,
                |this, _input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.run_terminal_input(window, cx);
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
                            #[cfg(feature = "gpui-component-ui")]
                            view.toggle_quick_capture(window, cx);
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
                        } else if event.id == MENU_QUICK_NOTE_ID {
                            log::info!("tray menu: quick note");
                            view.wake_and_focus(window, "tray quick note");
                            #[cfg(feature = "gpui-component-ui")]
                            view.open_quick_capture(QuickKind::Note, window, cx);
                            changed = true;
                        } else if event.id == MENU_QUICK_TODO_ID {
                            log::info!("tray menu: quick todo");
                            view.wake_and_focus(window, "tray quick todo");
                            #[cfg(feature = "gpui-component-ui")]
                            view.open_quick_capture(QuickKind::Todo, window, cx);
                            changed = true;
                        } else if event.id == MENU_PIN_ID {
                            let target = !view.pinned;
                            log::info!("tray menu: pin -> {target}");
                            view.set_pinned(target, window, cx);
                            changed = true;
                        } else if event.id == MENU_SETTINGS_ID {
                            log::info!("tray menu: settings");
                            view.wake_and_focus(window, "tray settings");
                            view.set_tab(Tab::Settings, cx);
                            changed = true;
                        } else if event.id == MENU_DEBUG_ID {
                            log::info!("tray menu: debug terminal");
                            view.wake_and_focus(window, "tray debug terminal");
                            view.set_debug_terminal(true, cx);
                            #[cfg(feature = "gpui-component-ui")]
                            view.term_input
                                .update(cx, |state, cx| state.focus(window, cx));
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
                        match platform::show_and_focus(window, view.pinned) {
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
            restore_dialog_open: false,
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
            font_family: font_family.to_string(),
            pinned,
            snap_enabled,
            resolved_theme: resolve_theme_name(&initial_theme_owned, cx).to_string(),
            pinned_actions,
            action_menu: None,
            action_menu_return_focus: None,
            root_focus: cx.focus_handle(),
            action_bar_bounds: Rc::new(RefCell::new(HashMap::new())),
            settings_scroll: ScrollHandle::new(),
            note_search_query: String::new(),
            #[cfg(feature = "gpui-component-ui")]
            opacity_slider,
            #[cfg(feature = "gpui-component-ui")]
            title_input,
            #[cfg(feature = "gpui-component-ui")]
            note_search_input,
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
            quick_open: false,
            quick_kind: QuickKind::Note,
            quick_draft_note: String::new(),
            quick_draft_todo: String::new(),
            #[cfg(feature = "gpui-component-ui")]
            quick_note_input,
            #[cfg(feature = "gpui-component-ui")]
            quick_todo_input,
            #[cfg(feature = "gpui-component-ui")]
            term_input,
            _subscriptions: subscriptions,
            _tasks: tasks,
        }
    }

    fn reapply_chrome(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.chrome_retries += 1;
        let result = if self.pinned {
            platform::apply_borderless_and_topmost(window)
        } else {
            platform::apply_borderless(window)
        };
        match result {
            Ok(info) => {
                self.report.window.platform = info.platform.to_string();
                self.report.window.raw_handle = info.raw_handle;
                self.report.window.borderless_applied = info.borderless_applied;
                self.report.window.always_on_top_requested = self.pinned;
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
        if !self.snap_enabled {
            return;
        }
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
        self.action_menu = None;
        self.action_menu_return_focus = None;
        self.report.ui.action_menu_open = None;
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
        let quick_note = self.i18n.t("quick.placeholder.note");
        self.quick_note_input
            .update(cx, |state, cx| state.set_placeholder(quick_note, window, cx));
        let quick_todo = self.i18n.t("quick.placeholder.todo");
        self.quick_todo_input
            .update(cx, |state, cx| state.set_placeholder(quick_todo, window, cx));
        let term = self.i18n.t("debug_terminal.placeholder");
        self.term_input
            .update(cx, |state, cx| state.set_placeholder(term, window, cx));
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
        let resolved = resolve_theme_name(theme, cx);
        self.resolved_theme = resolved.to_string();
        apply_component_theme(resolved, cx);
        apply_component_font_size(self.font_size, cx);
        self.report.theme = theme.to_string();
        self.report.ui.resolved_theme = resolved.to_string();
        self.report.write(self.report_path.as_deref());
        log::info!("theme switched to {theme} (resolved: {resolved})");
        cx.notify();
    }

    fn set_font_family(&mut self, family: &str, cx: &mut Context<Self>) {
        let Some(family) = normalize_font_family(family) else {
            return;
        };
        if self.font_family == family {
            return;
        }
        self.font_family = family.to_string();
        if let Err(err) = self.db.set_setting("font_family", family) {
            self.record_error("save font family", err, cx);
        }
        self.report.ui.font_family = family.to_string();
        self.report.write(self.report_path.as_deref());
        log::info!("reading font family set to {family}");
        cx.notify();
    }

    fn set_pinned(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.pinned == enabled {
            return;
        }
        self.pinned = enabled;
        if let Err(err) = self.db.set_setting("pinned", if enabled { "1" } else { "0" }) {
            self.record_error("save pin state", err, cx);
        }
        match platform::set_always_on_top(window, enabled) {
            Ok(()) => {
                self.report.window.always_on_top_requested = enabled;
                self.report.window.always_on_top_applied = enabled;
                self.report.window.chrome_error = None;
            }
            Err(err) => {
                let message = format!("{err:#}");
                log::error!("pin toggle failed: {message}");
                self.report.errors.push(format!("pin toggle: {message}"));
            }
        }
        if let Some(tray) = self.tray.as_mut() {
            tray.set_pinned_label(&self.i18n, enabled);
            self.report.tray.menu_items = tray.labels();
        }
        self.report.ui.pinned = enabled;
        log::info!("window pin set to {enabled}");
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn set_snap_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.snap_enabled == enabled {
            return;
        }
        self.snap_enabled = enabled;
        if let Err(err) = self.db.set_setting("snap_enabled", if enabled { "1" } else { "0" }) {
            self.record_error("save snap setting", err, cx);
        }
        self.report.ui.snap_enabled = enabled;
        self.report.write(self.report_path.as_deref());
        log::info!("auto snap set to {enabled}");
        cx.notify();
    }

    // --- Pinnable action bars ----------------------------------------------

    fn pinned_ids(&self, ctx: ActionCtx) -> Vec<String> {
        self.pinned_actions
            .get(ctx.key())
            .cloned()
            .unwrap_or_else(|| {
                ctx.default_pinned()
                    .iter()
                    .map(|id| id.to_string())
                    .collect()
            })
    }

    fn is_action_pinned(&self, ctx: ActionCtx, id: &str) -> bool {
        self.pinned_ids(ctx).iter().any(|item| item == id)
    }

    fn toggle_action_pin(&mut self, ctx: ActionCtx, id: &str, cx: &mut Context<Self>) {
        if action_def(ctx, id).is_none() {
            return;
        }
        let mut list = self.pinned_ids(ctx);
        let pinned = if let Some(pos) = list.iter().position(|item| item == id) {
            list.remove(pos);
            false
        } else {
            list.insert(0, id.to_string());
            true
        };
        self.pinned_actions.insert(ctx.key().to_string(), list);
        match serde_json::to_string(&self.pinned_actions) {
            Ok(raw) => {
                if let Err(err) = self.db.set_setting("pinned_actions", &raw) {
                    self.record_error("save pinned actions", err, cx);
                }
            }
            Err(err) => log::error!("serialize pinned actions failed: {err}"),
        }
        self.report.ui.pinned_actions = self.pinned_actions.clone();
        self.report.write(self.report_path.as_deref());
        log::info!("action pin toggled: ctx={} id={id} pinned={pinned}", ctx.key());
        cx.notify();
    }

    fn open_action_menu(
        &mut self,
        ctx: ActionCtx,
        todo_id: Option<i64>,
        bar_key: &str,
        fallback: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = self
            .action_bar_bounds
            .borrow()
            .get(bar_key)
            .copied()
            .unwrap_or(fallback);
        self.action_menu = Some(ActionMenuState {
            ctx,
            todo_id,
            anchor,
        });
        // Move keyboard focus to the root so Escape reaches the root handler
        // even when an input/textarea owned focus when the menu opened.
        self.action_menu_return_focus = window.focused(cx);
        window.focus(&self.root_focus, cx);
        self.report.ui.action_menu_open = Some(ctx.key().to_string());
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn close_action_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.action_menu.take().is_some() {
            if let Some(handle) = self.action_menu_return_focus.take() {
                window.focus(&handle, cx);
            }
            self.report.ui.action_menu_open = None;
            self.report.write(self.report_path.as_deref());
            cx.notify();
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn on_search_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "gpui-component-ui")]
        {
            self.note_search_query = self
                .note_search_input
                .read(cx)
                .value()
                .trim()
                .to_string();
        }
        let query = self.note_search_query.clone();
        let visible = self
            .notes
            .iter()
            .filter(|note| note_matches_query(note, &query))
            .count() as u32;
        self.report.ui.note_search_query = query.clone();
        self.report.ui.visible_note_count = visible;
        self.report.write(self.report_path.as_deref());
        let selected_matches = self
            .selected_note_id
            .and_then(|id| self.notes.iter().find(|note| note.id == id))
            .is_some_and(|note| note_matches_query(note, &query));
        if !selected_matches
            && let Some(first) = self
                .notes
                .iter()
                .find(|note| note_matches_query(note, &query))
                .map(|note| note.id)
        {
            self.select_note(first, window, cx);
        }
        cx.notify();
    }

    fn minimize_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.minimize_window();
        self.report.ui.minimize_events += 1;
        self.report.write(self.report_path.as_deref());
        log::info!("window minimized from header action");
        cx.notify();
    }

    fn copy_todo_text(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(todo) = self.todos.iter().find(|todo| todo.id == id) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(todo.title.clone()));
        log::info!("todo copied to clipboard: id={id}");
    }

    #[cfg(feature = "gpui-component-ui")]
    fn apply_markdown_format(
        &mut self,
        kind: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.editor.read(cx).value().to_string();
        let selection = self.editor.read(cx).selected_range();
        let (next, range) = markdown_format(kind, &current, selection);
        self.editor.update(cx, |state, cx| {
            state.replace_all(next, window, cx);
            state.set_selected_range(range, cx);
            state.focus(window, cx);
        });
        self.report.ui.format_actions += 1;
        self.report.ui.last_format_action = Some(kind.to_string());
        self.report.write(self.report_path.as_deref());
        log::info!("markdown format applied: {kind}");
        cx.notify();
    }

    fn scroll_settings_to(&self, card_index: usize, window: &mut Window) {
        // The scrollbar layer adds a leading child, so cards start at index 1.
        let first = self.settings_scroll.bounds_for_item(1);
        let target = self.settings_scroll.bounds_for_item(card_index + 1);
        if let (Some(first), Some(target)) = (first, target) {
            let mut offset = self.settings_scroll.offset();
            offset.y = if card_index == 0 {
                px(0.)
            } else {
                first.top() - target.top()
            };
            self.settings_scroll.set_offset(offset);
            let handle = self.settings_scroll.clone();
            window.on_next_frame(move |_, _| {
                handle.set_offset(offset);
            });
            window.refresh();
        } else {
            self.settings_scroll.scroll_to_top_of_item(card_index + 1);
        }
    }

    fn action_active(&self, ctx: ActionCtx, id: &str, _todo_id: Option<i64>) -> bool {
        match (ctx, id) {
            (ActionCtx::Header, "pin") => self.pinned,
            (ActionCtx::Header, "settings") => self.tab == Tab::Settings,
            (ActionCtx::Editor, "edit") => self.note_mode == NoteMode::Edit,
            (ActionCtx::Editor, "preview") => self.note_mode == NoteMode::Preview,
            (ActionCtx::Editor, "image") | (ActionCtx::EditorFormat, "image") => {
                self.image_dialog_open
            }
            _ => false,
        }
    }

    fn action_tooltip(&self, ctx: ActionCtx, id: &str) -> String {
        if ctx == ActionCtx::Header && id == "pin" {
            return self.i18n.t(if self.pinned {
                "notes.pin_action.tooltip.pinned"
            } else {
                "notes.pin_action.tooltip.unpinned"
            });
        }
        action_def(ctx, id)
            .map(|def| self.i18n.t(def.name_key))
            .unwrap_or_else(|| id.to_string())
    }

    #[cfg(feature = "gpui-component-ui")]
    fn run_action(
        &mut self,
        ctx: ActionCtx,
        id: &str,
        todo_id: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_action_menu(window, cx);
        log::info!("action run: ctx={} id={id}", ctx.key());
        match (ctx, id) {
            (ActionCtx::Header, "pin") => {
                let target = !self.pinned;
                self.set_pinned(target, window, cx);
            }
            (ActionCtx::Header, "settings") => self.set_tab(Tab::Settings, cx),
            (ActionCtx::Header, "minimize") => self.minimize_window(window, cx),
            (ActionCtx::Header, "quick") => {
                self.open_quick_capture(QuickKind::Note, window, cx);
            }
            (ActionCtx::Main, "new-note") => {
                self.set_tab(Tab::Notes, cx);
                self.new_note(window, cx);
            }
            (ActionCtx::Main, "new-todo") => {
                self.set_tab(Tab::Todos, cx);
                self.todo_input
                    .update(cx, |state, cx| state.focus(window, cx));
                cx.notify();
            }
            (ActionCtx::Main, "quick") => {
                self.open_quick_capture(QuickKind::Note, window, cx);
            }
            (ActionCtx::Main, "search") => {
                self.set_tab(Tab::Notes, cx);
                self.note_search_input
                    .update(cx, |state, cx| state.focus(window, cx));
                cx.notify();
            }
            (ActionCtx::Editor, "edit") => {
                self.note_mode = NoteMode::Edit;
                cx.notify();
            }
            (ActionCtx::Editor, "preview") => {
                self.note_mode = NoteMode::Preview;
                cx.notify();
            }
            (ActionCtx::Editor, "image") => {
                self.note_mode = NoteMode::Edit;
                self.start_image_picker(window, cx);
            }
            (ActionCtx::Editor, "delete") => self.delete_selected_note(window, cx),
            (ActionCtx::EditorFormat, "image") => {
                self.note_mode = NoteMode::Edit;
                self.start_image_picker(window, cx);
            }
            (ActionCtx::EditorFormat, kind) => {
                self.apply_markdown_format(kind, window, cx);
            }
            (ActionCtx::Todo, "toggle") => {
                if let Some(id) = todo_id {
                    let completed = self
                        .todos
                        .iter()
                        .find(|todo| todo.id == id)
                        .is_some_and(|todo| todo.completed);
                    self.toggle_todo(id, !completed, cx);
                }
            }
            (ActionCtx::Todo, "copy") => {
                if let Some(id) = todo_id {
                    self.copy_todo_text(id, cx);
                }
            }
            (ActionCtx::Todo, "delete") => {
                if let Some(id) = todo_id {
                    self.delete_todo(id, cx);
                }
            }
            (ActionCtx::Settings, "appearance") => {
                self.scroll_settings_to(0, window);
                cx.notify();
            }
            (ActionCtx::Settings, "window") => {
                self.scroll_settings_to(1, window);
                cx.notify();
            }
            (ActionCtx::Settings, "shortcut") => {
                self.scroll_settings_to(2, window);
                cx.notify();
            }
            (ActionCtx::Settings, "data") => {
                self.scroll_settings_to(3, window);
                cx.notify();
            }
            (ActionCtx::Settings, "backup") => {
                self.data_error = None;
                self.restore_dialog_open = true;
                cx.notify();
            }
            (ActionCtx::Settings, "export") => self.run_export(cx),
            _ => {}
        }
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
        let font_family = parse_font_family_setting(
            self.db.get_setting("font_family").ok().flatten().as_deref(),
        );
        let pinned = self
            .db
            .get_setting("pinned")
            .ok()
            .flatten()
            .map(|raw| parse_bool_setting(Some(&raw)))
            .unwrap_or(true);
        let snap_enabled = self
            .db
            .get_setting("snap_enabled")
            .ok()
            .flatten()
            .map(|raw| parse_bool_setting(Some(&raw)))
            .unwrap_or(true);
        let schedule = backup::read_schedule(&self.db);
        let pinned_actions = normalize_pinned_actions(
            self.db.get_setting("pinned_actions").ok().flatten().as_deref(),
        );
        self.opacity_percent = opacity;
        self.font_size = font_size;
        self.font_family = font_family.to_string();
        self.debug_terminal_enabled = debug_terminal;
        self.pinned = pinned;
        self.snap_enabled = snap_enabled;
        self.pinned_actions = pinned_actions;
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
        let _ = platform::set_always_on_top(window, pinned);
        let resolved = resolve_theme_name(&self.theme_name, cx);
        self.resolved_theme = resolved.to_string();
        self.report.window.always_on_top_requested = pinned;
        self.report.window.always_on_top_applied = pinned;
        self.report.backup.on_startup = schedule.on_startup;
        self.report.backup.daily = schedule.daily;
        self.report.ui.opacity_percent = opacity;
        self.report.ui.font_size = font_size;
        self.report.ui.font_rem_size = font_rem_size(font_size) as u32;
        self.report.ui.font_family = font_family.to_string();
        self.report.ui.pinned = pinned;
        self.report.ui.snap_enabled = snap_enabled;
        self.report.ui.resolved_theme = resolved.to_string();
        self.report.ui.debug_terminal_enabled = debug_terminal;
        self.report.ui.debug_terminal_visible = self.debug_terminal_visible();
        self.report.ui.pinned_actions = self.pinned_actions.clone();
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    fn wake_and_focus(&mut self, window: &mut Window, context: &str) {
        window.activate_window();
        if let Err(err) = platform::show_and_focus(window, self.pinned) {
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

    fn reset_window_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let w = 390.0_f32;
        let h = 680.0_f32;
        window.resize(size(px(w), px(h)));
        let target = Bounds::new(
            point(px(self.requested_origin.0 as f32), px(self.requested_origin.1 as f32)),
            size(px(w), px(h)),
        );
        match platform::move_window(window, target) {
            Ok(()) => {
                self.snapping = true;
                self.last_snap_target = Some(self.requested_origin);
                self.last_snap_at = Some(Instant::now());
                log::info!("window bounds reset to 390x680 at requested origin");
            }
            Err(err) => {
                let message = format!("{err:#}");
                log::error!("reset window bounds failed: {message}");
                self.report.errors.push(format!("reset bounds: {message}"));
            }
        }
        self.report.write(self.report_path.as_deref());
        let _ = cx;
    }

    fn begin_window_resize(
        &mut self,
        edge: ResizeEdge,
        label: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.report.ui.resize_events += 1;
        self.report.ui.last_resize_edge = Some(label.to_string());
        self.report.write(self.report_path.as_deref());
        log::info!("window resize started: edge={label}");
        window.start_window_resize(edge);
        cx.notify();
        true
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
    fn toggle_quick_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_open {
            self.close_quick_capture(window, cx);
        } else {
            self.open_quick_capture(QuickKind::Note, window, cx);
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn open_quick_capture(
        &mut self,
        kind: QuickKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush_autosave(cx);
        self.quick_open = true;
        self.report.ui.quick_capture_open = true;
        self.switch_quick_kind(kind, window, cx);
    }

    #[cfg(feature = "gpui-component-ui")]
    fn switch_quick_kind(
        &mut self,
        kind: QuickKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Persist the visible draft before switching between Note/Todo tabs.
        if self.quick_kind == QuickKind::Note {
            self.quick_draft_note = self.quick_note_input.read(cx).value().to_string();
        } else {
            self.quick_draft_todo = self.quick_todo_input.read(cx).value().to_string();
        }
        self.quick_kind = kind;
        self.report.ui.quick_capture_open = true;
        self.report.ui.quick_capture_kind = kind.as_str().to_string();
        self.report.write(self.report_path.as_deref());
        match kind {
            QuickKind::Note => {
                let draft = self.quick_draft_note.clone();
                self.quick_note_input.update(cx, |state, cx| {
                    state.set_value(draft, window, cx);
                    state.focus(window, cx);
                });
            }
            QuickKind::Todo => {
                let draft = self.quick_draft_todo.clone();
                self.quick_todo_input.update(cx, |state, cx| {
                    state.set_value(draft, window, cx);
                    state.focus(window, cx);
                });
            }
        }
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn close_quick_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.quick_open {
            return;
        }
        self.quick_draft_note = self.quick_note_input.read(cx).value().to_string();
        self.quick_draft_todo = self.quick_todo_input.read(cx).value().to_string();
        self.quick_open = false;
        self.report.ui.quick_capture_open = false;
        self.report.write(self.report_path.as_deref());
        self.focus_after_quick(window, cx);
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn focus_after_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Notes => self.focus_editor_or_title(window, cx),
            Tab::Todos => {
                self.todo_input
                    .update(cx, |state, cx| state.focus(window, cx));
            }
            Tab::Settings => {}
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn save_quick_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.quick_note_input.read(cx).value().to_string();
        let text = raw.trim().to_string();
        if text.is_empty() {
            self.quick_note_input
                .update(cx, |state, cx| state.focus(window, cx));
            return;
        }
        let mut lines = text.lines();
        let first = lines.next().unwrap_or("").trim();
        let cleaned = first
            .trim_start_matches(|c: char| {
                matches!(c, '#' | '>' | '-' | '*' | '+') || c.is_whitespace()
            })
            .trim();
        let title = if cleaned.is_empty() {
            self.i18n.t("notes.untitled")
        } else {
            truncate(cleaned, 80)
        };
        let body = lines.collect::<Vec<_>>().join("\n").trim().to_string();
        match self.db.create_note(&title, &body, false) {
            Ok(id) => {
                self.quick_draft_note.clear();
                self.quick_note_input
                    .update(cx, |state, cx| state.set_value("", window, cx));
                self.quick_open = false;
                self.report.ui.quick_capture_open = false;
                self.reload_notes(cx);
                if self.tab == Tab::Notes {
                    self.selected_note_id = Some(id);
                    self.load_selected_note_into_inputs(window, cx);
                    self.note_mode = NoteMode::Edit;
                }
                self.report.write(self.report_path.as_deref());
                self.focus_after_quick(window, cx);
                log::info!("quick note created: id={id}");
                cx.notify();
            }
            Err(err) => self.record_error("quick note", err, cx),
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn save_quick_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.quick_todo_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.quick_todo_input
                .update(cx, |state, cx| state.focus(window, cx));
            return;
        }
        match self.db.create_todo(&title) {
            Ok(id) => {
                self.quick_draft_todo.clear();
                self.quick_todo_input
                    .update(cx, |state, cx| state.set_value("", window, cx));
                self.quick_open = false;
                self.report.ui.quick_capture_open = false;
                self.reload_todos(cx);
                self.report.write(self.report_path.as_deref());
                self.focus_after_quick(window, cx);
                log::info!("quick todo created: id={id}");
                cx.notify();
            }
            Err(err) => self.record_error("quick todo", err, cx),
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_restore_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_foreground = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let title = self.i18n.t("settings.restore");
        let desc = self.i18n.t("settings.restore.confirm");
        let cancel_label = self.i18n.t("image.cancel");
        let confirm_label = self.i18n.t("settings.restore.confirm_btn");
        let error = self.data_error.clone();

        let mut card = div()
            .relative()
            .occlude()
            .w_full()
            .max_w(px(400.))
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
                    .line_height(rems(1.45))
                    .child(desc),
            );
        if let Some(err) = error {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(danger)
                    .line_height(rems(1.4))
                    .child(err),
            );
        }
        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("restore-cancel")
                        .label(cancel_label)
                        .ghost()
                        .compact()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.restore_dialog_open = false;
                            this.data_error = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("restore-confirm")
                        .label(confirm_label)
                        .primary()
                        .compact()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.run_restore(window, cx)
                        })),
                ),
        );

        div()
            .id("restore-dialog-overlay")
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
            .on_action(cx.listener(|this, _: &Escape, _window, cx| {
                this.restore_dialog_open = false;
                this.data_error = None;
                cx.notify();
            }))
            .child(
                div()
                    .id("restore-dialog-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.restore_dialog_open = false;
                        this.data_error = None;
                        cx.notify();
                    })),
            )
            .child(card)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_quick_capture(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let muted_foreground = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let title = self.i18n.t("quick.title");
        let note_label = self.i18n.t("quick.tab.note");
        let todo_label = self.i18n.t("quick.tab.todo");
        let cancel_label = self.i18n.t("quick.cancel");
        let save_label = self.i18n.t("quick.save");
        let hint = self.i18n.t("quick.hint");
        let note_active = self.quick_kind == QuickKind::Note;
        let reading_font = reading_font_family(&self.font_family);

        let mut card = div()
            .relative()
            .occlude()
            .w_full()
            .max_w(px(440.))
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
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("quick-tab-note")
                                    .label(note_label)
                                    .compact()
                                    .when(note_active, |b| b.primary())
                                    .when(!note_active, |b| b.ghost())
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.switch_quick_kind(
                                                QuickKind::Note,
                                                window,
                                                cx,
                                            )
                                        },
                                    )),
                            )
                            .child(
                                Button::new("quick-tab-todo")
                                    .label(todo_label)
                                    .compact()
                                    .when(!note_active, |b| b.primary())
                                    .when(note_active, |b| b.ghost())
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.switch_quick_kind(
                                                QuickKind::Todo,
                                                window,
                                                cx,
                                            )
                                        },
                                    )),
                            ),
                    ),
            );

        if self.quick_kind == QuickKind::Note {
            card = card.child(
                Textarea::new(&self.quick_note_input)
                    .w_full()
                    .h(px(156.))
                    .font_family(reading_font),
            );
        } else {
            card = card.child(Input::new(&self.quick_todo_input).w_full());
        }
        if let Some(err) = self.save_error.clone() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(danger)
                    .child(truncate(&err, 120)),
            );
        }
        card = card
            .child(
                div()
                    .text_xs()
                    .text_color(muted_foreground)
                    .line_height(rems(1.35))
                    .child(hint),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("quick-cancel")
                            .label(cancel_label)
                            .ghost()
                            .compact()
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, window, cx| {
                                    this.close_quick_capture(window, cx)
                                },
                            )),
                    )
                    .child(
                        Button::new("quick-save")
                            .label(save_label)
                            .primary()
                            .compact()
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, window, cx| {
                                    if this.quick_kind == QuickKind::Note {
                                        this.save_quick_note(window, cx);
                                    } else {
                                        this.save_quick_todo(window, cx);
                                    }
                                },
                            )),
                    ),
            );

        div()
            .id("quick-capture-overlay")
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
                this.close_quick_capture(window, cx);
            }))
            .child(
                div()
                    .id("quick-capture-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_quick_capture(window, cx);
                    })),
            )
            .child(card)
            .into_any_element()
    }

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
                self.restore_dialog_open = false;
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
        let capacity = action_capacity(width);
        if self.report.ui.layout_mode != layout_mode
            || self.report.ui.action_bar_capacity != capacity
        {
            self.report.ui.layout_mode = layout_mode.to_string();
            self.report.ui.action_bar_capacity = capacity;
            self.report.write(self.report_path.as_deref());
        }

        let content = match self.tab {
            Tab::Notes => self.render_notes(width, window, cx),
            Tab::Todos => self.render_todos(width, cx),
            Tab::Settings => self.render_settings(window, width, cx),
        };

        let opacity = self.opacity_percent as f32 / 100.0;
        let font_family = if cfg!(target_os = "linux") {
            "Noto Sans CJK SC"
        } else {
            ".SystemUIFont"
        };
        let mut root = div()
            .id("app-root")
            .track_focus(&self.root_focus)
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
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if key == "escape" && this.action_menu.is_some() {
                    this.close_action_menu(window, cx);
                    return;
                }
                if event.keystroke.modifiers.control
                    && matches!(key, "`" | "grave" | "backquote")
                {
                    if this.debug_terminal_visible() && !this.debug_terminal_forced {
                        this.set_debug_terminal(false, cx);
                    } else {
                        this.set_debug_terminal(true, cx);
                        #[cfg(feature = "gpui-component-ui")]
                        this.term_input
                            .update(cx, |state, cx| state.focus(window, cx));
                    }
                }
            }))
            .child(self.render_header(width, cx))
            .child(self.render_tabs(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .px_3()
                    .pt_2()
                    .pb_3()
                    .child(content),
            );

        if self.debug_terminal_visible() {
            root = root.child(self.render_debug_terminal(window, cx));
        }
        root = root.child(self.render_resize_handles(cx));
        if self.action_menu.is_some() {
            root = root.child(self.render_action_menu(window, cx));
        }
        if self.image_dialog_open {
            root = root.child(self.render_image_dialog(cx));
        }
        if self.restore_dialog_open {
            root = root.child(self.render_restore_dialog(cx));
        }
        if self.quick_open {
            root = root.child(self.render_quick_capture(cx));
        }
        root.into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_action_bar(
        &mut self,
        ctx: ActionCtx,
        todo_id: Option<i64>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted;
        let muted_foreground = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let danger = cx.theme().danger;
        let capacity = action_capacity(width) as usize;
        let pinned = self.pinned_ids(ctx);
        let visible: Vec<&'static ActionDef> = pinned
            .iter()
            .filter_map(|id| action_def(ctx, id))
            .take(capacity)
            .collect();
        let bar_key = match todo_id {
            Some(id) => format!("{}:{id}", ctx.key()),
            None => ctx.key().to_string(),
        };
        let bounds_rc = self.action_bar_bounds.clone();
        let probe_key = bar_key.clone();
        let probe = canvas(
            move |bounds, _, _| bounds,
            move |_paint_bounds, bounds: Bounds<Pixels>, _, _| {
                bounds_rc.borrow_mut().insert(probe_key.clone(), bounds);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let mut bar = div()
            .id(SharedString::from(format!("ab-bar-{bar_key}")))
            .relative()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .child(probe);
        for def in visible {
            let active = self.action_active(ctx, def.id, todo_id);
            let tooltip = self.action_tooltip(ctx, def.id);
            let icon_name = if ctx == ActionCtx::Header && def.id == "pin" && !self.pinned {
                "pin-off"
            } else {
                def.icon
            };
            let mut button = Button::new(SharedString::from(format!(
                "ab-{bar_key}-{}",
                def.id
            )))
            .icon(action_icon(icon_name))
            .tooltip(tooltip.clone())
            .accessibility_label(tooltip)
            .compact();
            if ctx == ActionCtx::Header && def.id == "pin" {
                if self.pinned {
                    button = button.primary();
                } else {
                    button = button
                        .ghost()
                        .border_1()
                        .border_dashed()
                        .border_color(border);
                }
            } else if active {
                button = button.secondary();
            } else {
                button = button.ghost();
                if def.danger {
                    button = button.text_color(danger);
                }
            }
            let def_id = def.id;
            button = button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.run_action(ctx, def_id, todo_id, window, cx);
            }));
            bar = bar.child(button);
        }
        let menu_open = self
            .action_menu
            .is_some_and(|menu| menu.ctx == ctx && menu.todo_id == todo_id);
        let more_tip = self.i18n.t("ab.more_tip");
        let more_label = self.i18n.t("ab.more");
        let mut more = Button::new(SharedString::from(format!("ab-more-{bar_key}")))
            .icon(action_icon("ellipsis"))
            .tooltip(more_tip)
            .accessibility_label(more_label)
            .compact();
        more = if menu_open {
            more.secondary()
        } else {
            more.ghost().bg(muted)
        };
        let fallback = Bounds::new(
            point(px((width - 44.0).max(8.0)), px(52.0)),
            size(px(32.0), px(32.0)),
        );
        let open_key = bar_key;
        more = more.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if this
                .action_menu
                .is_some_and(|menu| menu.ctx == ctx && menu.todo_id == todo_id)
            {
                this.close_action_menu(window, cx);
            } else {
                this.open_action_menu(ctx, todo_id, &open_key, fallback, window, cx);
            }
        }));
        bar = bar.child(more);
        let _ = muted_foreground;
        bar.into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_action_menu(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(menu) = self.action_menu else {
            return div().into_any_element();
        };
        let popover = cx.theme().popover;
        let foreground = cx.theme().foreground;
        let muted = cx.theme().muted;
        let muted_foreground = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let danger = cx.theme().danger;
        let viewport = window.bounds().size;
        let vw = viewport.width.as_f32();
        let vh = viewport.height.as_f32();
        let menu_w = 300.0_f32.min((vw - 16.0).max(200.0));
        let actions = menu.ctx.actions();
        let row_h = 58.0_f32;
        let head_h = 34.0_f32;
        let foot_h = 44.0_f32;
        let max_list_h = (vh - 16.0 - head_h - foot_h).max(120.0);
        let est_list_h = (actions.len() as f32 * row_h).min(max_list_h);
        let est_menu_h = head_h + est_list_h + foot_h + 1.0;
        let anchor = menu.anchor;
        let anchor_right = anchor.origin.x.as_f32() + anchor.size.width.as_f32();
        let left = (anchor_right - menu_w).clamp(8.0, (vw - menu_w - 8.0).max(8.0));
        let mut top = anchor.origin.y.as_f32() + anchor.size.height.as_f32() + 6.0;
        if top + est_menu_h > vh - 8.0 {
            top = (anchor.origin.y.as_f32() - est_menu_h - 6.0).max(8.0);
        }
        top = top.min((vh - 8.0 - est_menu_h).max(8.0));

        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!(
                        "{} · {}",
                        self.i18n.t("ab.menu_title"),
                        self.i18n.t(menu.ctx.label_key())
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted_foreground)
                    .truncate()
                    .child(self.i18n.t("ab.menu_hint")),
            );

        let mut list = div()
            .id("ab-menu-list")
            .flex()
            .flex_col()
            .overflow_y_scrollbar()
            .max_h(px(max_list_h))
            .py_1();
        for def in actions {
            let pinned_on = self.is_action_pinned(menu.ctx, def.id);
            let active = self.action_active(menu.ctx, def.id, menu.todo_id);
            let name = self.i18n.t(def.name_key);
            let desc = self.i18n.t(def.desc_key);
            let pin_tip = if pinned_on {
                self.i18n.tf("ab.pin_off_named", &[("name", &name)])
            } else {
                self.i18n.tf("ab.pin_on_named", &[("name", &name)])
            };
            let pin_icon_name = if pinned_on { "pin" } else { "pin-off" };
            let icon_color = if def.danger {
                danger
            } else if active {
                foreground
            } else {
                muted_foreground
            };
            let row_suffix = menu.todo_id.unwrap_or(0);
            let row_id = SharedString::from(format!(
                "ab-row-{}-{}-{row_suffix}",
                menu.ctx.key(),
                def.id
            ));
            let row = div()
                .id(row_id)
                .flex()
                .items_center()
                .gap_2()
                .mx_1()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .when(active, |el| el.bg(muted))
                .hover(move |style| style.bg(muted))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.run_action(menu.ctx, def.id, menu.todo_id, window, cx);
                }))
                .child(
                    div()
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .rounded_md()
                        .bg(muted)
                        .text_color(icon_color)
                        .child(
                            Icon::default()
                                .data(action_icon_data(def.icon))
                                .size(px(15.)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .line_height(rems(1.25))
                                .when(def.danger, |el| el.text_color(danger))
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .line_height(rems(1.3))
                                .line_clamp(2)
                                .child(desc),
                        ),
                )
                .child({
                    let mut pin_button = Button::new(SharedString::from(format!(
                        "ab-pin-{}-{}-{row_suffix}",
                        menu.ctx.key(),
                        def.id
                    )))
                    .icon(action_icon(pin_icon_name))
                    .tooltip(pin_tip.clone())
                    .accessibility_label(pin_tip)
                    .compact();
                    pin_button = if pinned_on {
                        pin_button.secondary()
                    } else {
                        pin_button
                            .ghost()
                            .border_1()
                            .border_dashed()
                            .border_color(border)
                    };
                    pin_button.on_click(cx.listener(move |this, _, _window, cx| {
                        cx.stop_propagation();
                        this.toggle_action_pin(menu.ctx, def.id, cx);
                    }))
                });
            list = list.child(row);
        }

        let pinned_count = self.pinned_ids(menu.ctx).len().to_string();
        let capacity = action_capacity(vw).to_string();
        let foot = div()
            .px_3()
            .py(px(6.))
            .flex_shrink_0()
            .border_t_1()
            .border_color(border)
            .text_xs()
            .line_height(rems(1.3))
            .text_color(muted_foreground)
            .child(self.i18n.tf(
                "ab.menu_footer",
                &[("p", &pinned_count), ("n", &capacity)],
            ));

        let card = div()
            .id("ab-menu")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(menu_w))
            .max_h(px((vh - 16.0).max(120.0)))
            .occlude()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_lg()
            .border_1()
            .border_color(border)
            .bg(popover)
            .text_color(foreground)
            .shadow_lg()
            .child(head)
            .child(list)
            .child(foot);

        div()
            .id("ab-menu-layer")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                div()
                    .id("ab-menu-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_action_menu(window, cx);
                    })),
            )
            .child(card)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_header(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let primary = cx.theme().primary;
        let primary_foreground = cx.theme().primary_foreground;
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
                    .flex_shrink_0()
                    .child(self.render_action_bar(ActionCtx::Header, None, width, cx))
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
        let muted_foreground = cx.theme().muted_foreground;
        let meta_icon = cx.theme().muted_foreground;
        let background = cx.theme().background;
        let border = cx.theme().border;
        let list_hover = cx.theme().list_hover;
        let list_active = cx.theme().list_active;
        let list_active_border = cx.theme().list_active_border;
        let wide = width >= WIDE_LAYOUT_MIN_WIDTH;

        let count_label = self
            .i18n
            .tf("notes.count", &[("count", &self.notes.len().to_string())]);
        let heading = self.i18n.t("notes.heading");
        let untitled = self.i18n.t("notes.untitled");
        let empty_label = self.i18n.t("notes.empty");
        let search_empty_label = self.i18n.t("search.empty");
        let selected = self.selected_note_id;
        let notes = self.notes.clone();
        let empty = notes.is_empty();
        let query = self.note_search_query.clone();
        let reading_font = reading_font_family(&self.font_family);
        let now = now_ms();

        let top = div()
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
                            .line_height(rems(1.2))
                            .truncate()
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_foreground)
                            .line_height(rems(1.2))
                            .child(count_label),
                    ),
            )
            .child(self.render_action_bar(ActionCtx::Main, None, width, cx));

        let mut page = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(top);

        if !empty {
            page = page.child(
                div()
                    .flex_shrink_0()
                    .child(
                        Input::new(&self.note_search_input)
                            .h(px(34.))
                            .w_full(),
                    ),
            );
        }

        let visible_notes: Vec<Note> = notes
            .into_iter()
            .filter(|note| note_matches_query(note, &query))
            .collect();
        let no_matches = !empty && visible_notes.is_empty();

        let mut list = div()
            .id("mvp-notes-list")
            .flex()
            .flex_col()
            .gap(px(8.))
            .min_h(px(0.))
            .overflow_y_scrollbar()
            .when(wide, |el| {
                el.w(px(224.))
                    .h_full()
                    .flex_shrink_0()
                    .pr_1()
            })
            .when(!wide, |el| {
                el.w_full()
                    .h(relative(0.40))
                    .min_h(px(128.))
                    .max_h(px(260.))
                    .flex_shrink_0()
            });
        for note in &visible_notes {
            let is_selected = selected == Some(note.id);
            let title = if note.title.trim().is_empty() {
                untitled.clone()
            } else {
                note.title.clone()
            };
            let summary = note_summary(&note.body, 60);
            let id = note.id;
            let image_count = count_markdown_images(&note.body);
            let task_count = count_markdown_tasks(&note.body);
            let thumbnail = first_image_path(&note.body, &self.data_dir);
            let time_label = relative_time_label(&self.i18n, &note.updated_at, now);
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
            let mut body_col = div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_sm()
                        .line_height(rems(1.2))
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .truncate()
                        .child(title),
                );
            if !summary.is_empty() {
                body_col = body_col.child(
                    div()
                        .text_xs()
                        .line_height(rems(1.3))
                        .text_color(muted_foreground)
                        .line_clamp(2)
                        .child(summary),
                );
            }
            let mut main_row = div().flex().items_start().gap_2().w_full().min_w(px(0.)).child(body_col);
            if let Some(path) = thumbnail {
                main_row = main_row.child(
                    div()
                        .size(px(40.))
                        .flex_shrink_0()
                        .rounded_md()
                        .overflow_hidden()
                        .border_1()
                        .border_color(border)
                        .child(
                            img(ImageSource::from(path))
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        ),
                );
            }
            let mut meta = div()
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .line_height(rems(1.1))
                .text_color(muted_foreground)
                .child(div().child(time_label));
            if image_count > 0 {
                meta = meta.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .child(
                            Icon::default()
                                .data(action_icon_data("image"))
                                .size(px(12.))
                                .text_color(meta_icon),
                        )
                        .child(image_count.to_string()),
                );
            }
            if task_count > 0 {
                meta = meta.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .child(
                            Icon::default()
                                .data(action_icon_data("list-checks"))
                                .size(px(12.))
                                .text_color(meta_icon),
                        )
                        .child(task_count.to_string()),
                );
            }
            let card = div()
                .id(SharedString::from(format!("mvp-note-card-{id}")))
                .track_focus(&focus_handle)
                .tab_index(0)
                .tab_stop(true)
                .flex()
                .flex_col()
                .gap(px(6.))
                .w_full()
                .flex_shrink_0()
                .px(px(12.))
                .py(px(10.))
                .rounded_md()
                .border_1()
                .cursor_pointer()
                .bg(if is_selected { list_active } else { background })
                .border_color(if is_selected { list_active_border } else { border })
                .font_family(reading_font)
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
                .child(main_row)
                .child(meta);
            list = list.child(card);
        }

        let editor_area = if self.selected_note_id.is_some() && !no_matches {
            self.render_note_editor(width, cx)
        } else {
            let label = if no_matches {
                search_empty_label
            } else {
                empty_label
            };
            div()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .line_height(rems(1.4))
                        .text_color(muted_foreground)
                        .child(label),
                )
                .into_any_element()
        };

        if empty || no_matches {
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
    fn render_note_editor(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let danger = cx.theme().danger;
        let muted_foreground = cx.theme().muted_foreground;
        let reading_font = reading_font_family(&self.font_family);
        let mode = self.note_mode;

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
            );

        let toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_shrink_0()
            .child(self.render_action_bar(ActionCtx::Editor, None, width, cx))
            .child(
                div()
                    .text_xs()
                    .text_color(status_color)
                    .line_height(rems(1.2))
                    .truncate()
                    .child(save_status),
            );

        let format_bar = if mode == NoteMode::Edit {
            div()
                .flex()
                .items_center()
                .justify_end()
                .flex_shrink_0()
                .child(self.render_action_bar(
                    ActionCtx::EditorFormat,
                    None,
                    width,
                    cx,
                ))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let body = match mode {
            NoteMode::Edit => div()
                .flex_1()
                .min_h(px(0.))
                .min_w(px(0.))
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    Textarea::new(&self.editor)
                        .w_full()
                        .h_full()
                        .font_family(reading_font),
                )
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
                    .font_family(reading_font)
                    .child(
                        TextView::markdown("mvp-note-preview", markdown)
                            .selectable(true)
                            .font_family(reading_font)
                            .image_source(resolver),
                    )
                    .into_any_element()
            }
        };

        let mut stack = div()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(title_row)
            .child(toolbar);
        if mode == NoteMode::Edit {
            stack = stack.child(format_bar);
        }
        stack.child(body).into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_todos(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let background = cx.theme().background;
        let border = cx.theme().border;
        let foreground = cx.theme().foreground;
        let muted_foreground = cx.theme().muted_foreground;

        let heading = self.i18n.t("todos.heading");
        let add_label = self.i18n.t("todos.add");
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
                            .line_height(rems(1.2))
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_foreground)
                            .line_height(rems(1.2))
                            .child(count_label),
                    ),
            )
            .child(self.render_action_bar(ActionCtx::Main, None, width, cx));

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
            .gap(px(8.))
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
                    .px(px(10.))
                    .py(px(8.))
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(background)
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
                    .child(self.render_action_bar(
                        ActionCtx::Todo,
                        Some(id),
                        width,
                        cx,
                    )),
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
    fn render_settings(
        &mut self,
        _window: &mut Window,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        let font_family = self.font_family.clone();
        let opacity_percent = self.opacity_percent;
        let debug_enabled = self.debug_terminal_enabled;
        let debug_forced = self.debug_terminal_forced;
        let pinned = self.pinned;
        let snap_enabled = self.snap_enabled;
        let font_family_label = self.i18n.t("settings.font_family");
        let font_default_label = self.i18n.t("settings.font.default");
        let font_serif_label = self.i18n.t("settings.font.serif");
        let font_mono_label = self.i18n.t("settings.font.mono");
        let font_family_hint = self.i18n.t("settings.font_family.hint");
        let pinned_label = self.i18n.t("settings.pinned");
        let pinned_hint = self.i18n.t("settings.pinned.hint");
        let snap_label = self.i18n.t("settings.snap");
        let snap_hint = self.i18n.t("settings.snap.hint");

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
        let dark_active = theme_name == "dark";
        let system_active = theme_name == "system";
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
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(row_label(theme_label))
            .child(
                div()
                    .flex()
                    .flex_wrap()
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
                            .when(dark_active, |button| button.primary())
                            .when(!dark_active, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.set_theme("dark", cx)
                            })),
                    )
                    .child(
                        Button::new("settings-theme-system")
                            .label(self.i18n.t("theme.system"))
                            .compact()
                            .when(system_active, |button| button.primary())
                            .when(!system_active, |button| button.ghost())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.set_theme("system", cx)
                            })),
                    ),
            );

        let mut font_row = div().flex().flex_wrap().items_center().gap_1();
        for option in FONT_SIZE_OPTIONS {
            let name = match option {
                13 => self.i18n.t("settings.font.small"),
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
        let mut family_row = div().flex().flex_wrap().items_center().gap_1();
        for (family, label) in [
            ("default", font_default_label),
            ("serif", font_serif_label),
            ("mono", font_mono_label),
        ] {
            let active = font_family == family;
            family_row = family_row.child(
                Button::new(SharedString::from(format!("settings-family-{family}")))
                    .label(label)
                    .compact()
                    .when(active, |button| button.primary())
                    .when(!active, |button| button.ghost())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.set_font_family(family, cx)
                    })),
            );
        }
        let font_family_block = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(row_label(font_family_label))
            .child(family_row)
            .child(row_label(font_family_hint));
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
                            .child("70%"),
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
            .child(font_family_block)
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
        }
        general_card = general_card
            .child(
                Checkbox::new("settings-pinned")
                    .checked(pinned)
                    .label(pinned_label)
                    .on_click(cx.listener(|this, checked: &bool, window, cx| {
                        this.set_pinned(*checked, window, cx)
                    })),
            )
            .child(row_label(pinned_hint))
            .child(
                Checkbox::new("settings-snap")
                    .checked(snap_enabled)
                    .label(snap_label)
                    .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                        this.set_snap_enabled(*checked, cx)
                    })),
            )
            .child(row_label(snap_hint));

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
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.data_error = None;
                                this.restore_dialog_open = true;
                                cx.notify();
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

        let top = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_shrink_0()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(rems(1.2))
                    .child(self.i18n.t("settings.heading")),
            )
            .child(self.render_action_bar(ActionCtx::Settings, None, width, cx));

        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(top)
            .child(
                div()
                    .id("mvp-settings-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.settings_scroll)
                    .scrollbar(&self.settings_scroll, ScrollbarAxis::Vertical)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(appearance_card)
                    .child(general_card)
                    .child(hotkey_card)
                    .child(data_card),
            )
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn run_terminal_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.term_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            self.term_input
                .update(cx, |state, cx| state.focus(window, cx));
            return;
        }
        self.term_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.run_terminal_command(&raw, window, cx);
        self.term_input
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn run_terminal_command(
        &mut self,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return;
        }
        debug_terminal::push_line(format!("$ {trimmed}"));
        self.report.ui.terminal_commands += 1;
        let (cmd, rest) = trimmed
            .split_once(char::is_whitespace)
            .map(|(c, r)| (c, r.trim()))
            .unwrap_or((trimmed, ""));
        let cmd = cmd.to_ascii_lowercase();
        let args: Vec<&str> = rest.split_whitespace().collect();
        let out = |line: String| debug_terminal::push_line(line);

        match cmd.as_str() {
            "help" | "?" => {
                for line in self.i18n.t("debug_terminal.help").lines() {
                    out(line.to_string());
                }
            }
            "clear" => {
                debug_terminal::clear_lines();
                out(self.i18n.t("debug_terminal.cleared"));
            }
            "close" | "exit" => {
                self.set_debug_terminal(false, cx);
            }
            "status" => {
                let bounds = window.bounds();
                let w = bounds.size.width.as_f32().round() as u32;
                let h = bounds.size.height.as_f32().round() as u32;
                out(format!(
                    "theme={} ({}) lang={} font={} {}px opacity={}% pin={} snap={}",
                    self.theme_name,
                    self.resolved_theme,
                    self.i18n.locale().code(),
                    self.font_family,
                    self.font_size,
                    self.opacity_percent,
                    self.pinned,
                    self.snap_enabled
                ));
                out(format!(
                    "window={}x{} layout={} notes={} todos={} tabs={}",
                    w,
                    h,
                    layout_mode_for_width(bounds.size.width.as_f32()),
                    self.notes.len(),
                    self.todos.len(),
                    self.tab.as_str()
                ));
            }
            "notes" => {
                if self.notes.is_empty() {
                    out(self.i18n.t("debug_terminal.notes_empty"));
                } else {
                    out(format!("Notes ({})", self.notes.len()));
                    for note in self.notes.iter().take(5) {
                        let title = if note.title.trim().is_empty() {
                            self.i18n.t("notes.untitled")
                        } else {
                            truncate(&note.title, 48)
                        };
                        out(format!("{} {}", if note.pinned { "★" } else { "•" }, title));
                    }
                }
            }
            "todos" => {
                if self.todos.is_empty() {
                    out(self.i18n.t("debug_terminal.todos_empty"));
                } else {
                    let done = self.todos.iter().filter(|t| t.completed).count();
                    out(format!("Todos ({}/{})", done, self.todos.len()));
                    for todo in self.todos.iter().take(5) {
                        out(format!(
                            "{} {}",
                            if todo.completed { "✓" } else { "○" },
                            truncate(&todo.title, 48)
                        ));
                    }
                }
            }
            "theme" => {
                let value = args.first().copied().unwrap_or("");
                if value.is_empty() {
                    out(format!("theme: {}", self.theme_name));
                } else if let Some(valid) = normalize_theme_name(value) {
                    self.set_theme(valid, cx);
                    out(self.i18n.tf("debug_terminal.theme", &[("v", valid)]));
                } else {
                    out("usage: theme <light|dark|system>".to_string());
                }
            }
            "lang" | "language" => {
                let value = args.first().copied().unwrap_or("").to_ascii_lowercase();
                let locale = match value.as_str() {
                    "zh" | "zh-cn" | "cn" | "chinese" => Some(Locale::ZhCn),
                    "en" | "en-us" | "english" => Some(Locale::En),
                    _ => None,
                };
                if let Some(locale) = locale {
                    self.set_locale(locale, window, cx);
                    out(self.i18n.tf(
                        "debug_terminal.lang",
                        &[("v", locale.code())],
                    ));
                } else {
                    out("usage: lang <zh|en>".to_string());
                }
            }
            "font" => {
                let value = args.first().copied().unwrap_or("");
                if value.is_empty() {
                    out(format!("font={} {}px", self.font_family, self.font_size));
                } else if let Some(family) = normalize_font_family(value) {
                    self.set_font_family(family, cx);
                    out(format!("font={} {}px", self.font_family, self.font_size));
                } else if let Ok(size) = value.parse::<u32>() {
                    self.set_font_size(size, window, cx);
                    out(format!("font={} {}px", self.font_family, self.font_size));
                } else {
                    out("usage: font <default|serif|mono|13-18>".to_string());
                }
            }
            "fontsize" | "size-font" => {
                if let Some(size) = args.first().and_then(|v| v.parse::<u32>().ok()) {
                    self.set_font_size(size, window, cx);
                    out(format!("font={} {}px", self.font_family, self.font_size));
                } else {
                    out("usage: fontsize <13-18>".to_string());
                }
            }
            "opacity" => {
                if let Some(value) = args.first().and_then(|v| v.parse::<u32>().ok()) {
                    self.set_opacity_percent(value, cx);
                    let applied = self.opacity_percent;
                    self.opacity_slider.update(cx, |state, cx| {
                        state.set_value(applied as f32, window, cx);
                    });
                    out(self.i18n.tf(
                        "debug_terminal.opacity",
                        &[("v", &applied.to_string())],
                    ));
                } else {
                    out("usage: opacity <70-100>".to_string());
                }
            }
            "pin" => {
                let target = match args.first().copied() {
                    Some("on") | Some("1") | Some("true") => true,
                    Some("off") | Some("0") | Some("false") => false,
                    None => !self.pinned,
                    _ => {
                        out("usage: pin [on|off]".to_string());
                        self.report.write(self.report_path.as_deref());
                        return;
                    }
                };
                self.set_pinned(target, window, cx);
                out(self.i18n.tf(
                    "debug_terminal.pin",
                    &[("v", if self.pinned { "on" } else { "off" })],
                ));
            }
            "snap" => {
                let value = args.first().copied().unwrap_or("");
                match value {
                    "on" => {
                        self.set_snap_enabled(true, cx);
                        out(self.i18n.tf("debug_terminal.snap", &[("v", "on")]));
                    }
                    "off" => {
                        self.set_snap_enabled(false, cx);
                        out(self.i18n.tf("debug_terminal.snap", &[("v", "off")]));
                    }
                    "left" | "right" | "top" | "bottom" | "ghost" => {
                        match self.snap_window_to(value, window, cx) {
                            Ok((w, h)) => {
                                out(self.i18n.tf(
                                    "debug_terminal.snap",
                                    &[("v", &format!("{value} ({w}x{h})"))],
                                ));
                            }
                            Err(err) => out(format!("snap failed: {err}")),
                        }
                    }
                    "" => {
                        out(self.i18n.tf(
                            "debug_terminal.snap",
                            &[("v", if self.snap_enabled { "on" } else { "off" })],
                        ));
                    }
                    other => {
                        out(format!(
                            "unknown snap target '{other}' (left|right|top|bottom|ghost|on|off)"
                        ));
                    }
                }
            }
            "size" => {
                if let Some((w, h)) = args.first().and_then(|v| parse_size_arg(v)) {
                    let w = w.clamp(MIN_WINDOW_WIDTH as u32, 3840);
                    let h = h.clamp(MIN_WINDOW_HEIGHT as u32, 2160);
                    window.resize(size(px(w as f32), px(h as f32)));
                    out(self.i18n.tf(
                        "debug_terminal.size",
                        &[("w", &w.to_string()), ("h", &h.to_string())],
                    ));
                } else {
                    out("usage: size <width>x<height>".to_string());
                }
            }
            "backup" => {
                self.run_backup(cx);
                if let Some(notice) = self.data_notice.clone() {
                    out(notice);
                }
                if let Some(err) = self.data_error.clone() {
                    out(format!("backup failed: {err}"));
                }
            }
            "export" => {
                self.run_export(cx);
                if let Some(notice) = self.data_notice.clone() {
                    out(notice);
                }
                if let Some(err) = self.data_error.clone() {
                    out(format!("export failed: {err}"));
                }
            }
            "quick" => {
                let kind = match args.first().copied() {
                    Some("todo") => QuickKind::Todo,
                    _ => QuickKind::Note,
                };
                self.open_quick_capture(kind, window, cx);
            }
            "tray" => {
                if let Some(tray) = self.tray.as_ref() {
                    out(tray.labels().join(" | "));
                } else {
                    out("tray: disabled".to_string());
                }
            }
            _ => {
                out(self
                    .i18n
                    .tf("debug_terminal.unknown", &[("cmd", trimmed)]));
            }
        }
        self.report.write(self.report_path.as_deref());
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn snap_window_to(
        &mut self,
        edge: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(u32, u32), String> {
        let Some(display) = window.display(cx) else {
            return Err("no display".to_string());
        };
        let display_bounds = display.bounds();
        let sx = display_bounds.origin.x.as_f32() as f64;
        let sy = display_bounds.origin.y.as_f32() as f64;
        let sw = display_bounds.size.width.as_f32() as f64;
        let sh = display_bounds.size.height.as_f32() as f64;
        let half_w = (sw / 2.0).max(MIN_WINDOW_WIDTH).min(sw);
        let half_h = (sh / 2.0).max(MIN_WINDOW_HEIGHT).min(sh);
        let current = window.bounds().size;
        let (x, y, w, h) = match edge {
            "left" => (sx, sy, half_w, sh),
            "right" => (sx + sw - half_w, sy, half_w, sh),
            "top" => (sx, sy, sw, half_h),
            "bottom" => (sx, sy + sh - half_h, sw, half_h),
            "ghost" => (
                self.requested_origin.0,
                self.requested_origin.1,
                current.width.as_f32() as f64,
                current.height.as_f32() as f64,
            ),
            _ => return Err(format!("unsupported edge '{edge}'")),
        };
        window.resize(size(px(w as f32), px(h as f32)));
        let target = Bounds::new(
            point(px(x as f32), px(y as f32)),
            size(px(w as f32), px(h as f32)),
        );
        platform::move_window(window, target).map_err(|err| format!("{err:#}"))?;
        self.snapping = true;
        self.last_snap_target = Some((x, y));
        self.last_snap_at = Some(Instant::now());
        log::info!("terminal snap: {edge} -> {x},{y} {w}x{h}");
        Ok((w.round() as u32, h.round() as u32))
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_debug_terminal(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let title = self.i18n.t("debug_terminal.title");
        let empty = self.i18n.t("debug_terminal.empty");
        let clear_label = self.i18n.t("debug_terminal.clear");
        let close_label = self.i18n.t("debug_terminal.close");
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
                    .min_w(px(0.))
                    .line_height(rems(1.35))
                    .child(line),
            );
        }

        let chip_text = term_muted;
        let chip_hover = gpui::rgb(0x1f2937);
        let help_btn = div()
            .id("debug-term-chip-help")
            .cursor_pointer()
            .px_1()
            .py(px(2.))
            .rounded(px(4.))
            .text_xs()
            .text_color(chip_text)
            .hover(move |style| style.bg(chip_hover).text_color(term_fg))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.run_terminal_command("help", window, cx);
            }))
            .child("help");
        let status_btn = div()
            .id("debug-term-chip-status")
            .cursor_pointer()
            .px_1()
            .py(px(2.))
            .rounded(px(4.))
            .text_xs()
            .text_color(chip_text)
            .hover(move |style| style.bg(chip_hover).text_color(term_fg))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.run_terminal_command("status", window, cx);
            }))
            .child("status");
        let clear_btn = div()
            .id("debug-term-chip-clear")
            .cursor_pointer()
            .px_1()
            .py(px(2.))
            .rounded(px(4.))
            .text_xs()
            .text_color(chip_text)
            .hover(move |style| style.bg(chip_hover).text_color(term_fg))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.run_terminal_command("clear", window, cx);
            }))
            .child(clear_label);
        let close_btn = div()
            .id("debug-term-chip-close")
            .cursor_pointer()
            .px_1()
            .py(px(2.))
            .rounded(px(4.))
            .text_xs()
            .text_color(chip_text)
            .hover(move |style| style.bg(chip_hover).text_color(term_fg))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.set_debug_terminal(false, cx);
            }))
            .child(close_label);

        // Clicking anywhere in the panel focuses the command input.
        let input_row = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(term_border)
            .child(
                div()
                    .text_sm()
                    .text_color(term_muted)
                    .font_family("DejaVu Sans Mono")
                    .child("›"),
            )
            .child(
                div().flex_1().min_w(px(0.)).child(
                    Input::new(&self.term_input)
                        .w_full()
                        .font_family("DejaVu Sans Mono"),
                ),
            );

        div()
            .id("debug-terminal")
            .flex_shrink_0()
            .h(px(224.))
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
                    .gap_2()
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
                            .truncate()
                            .child(format!("● {title}")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(help_btn)
                            .child(status_btn)
                            .child(clear_btn)
                            .child(close_btn),
                    ),
            )
            .child(log_col)
            .child(input_row)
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
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if event.click_count >= 2 {
                        this.reset_window_bounds(window, cx);
                    } else {
                        this.begin_window_resize(edge, label, window, cx);
                    }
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
        "system" => Some("system"),
        _ => None,
    }
}

fn resolve_theme_name(theme: &str, cx: &gpui::App) -> &'static str {
    if theme == "system" {
        match cx.window_appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => "dark",
            _ => "light",
        }
    } else if theme == "dark" {
        "dark"
    } else {
        "light"
    }
}

fn parse_size_arg(value: &str) -> Option<(u32, u32)> {
    let (w, h) = value
        .split_once(['x', 'X', '×'])
        .or_else(|| value.split_once(','))?;
    let w = w.trim().parse::<u32>().ok()?;
    let h = h.trim().parse::<u32>().ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    Some((w, h))
}

fn normalize_font_family(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "default" => Some("default"),
        "serif" => Some("serif"),
        "mono" => Some("mono"),
        _ => None,
    }
}

fn parse_font_family_setting(raw: Option<&str>) -> &'static str {
    raw.and_then(normalize_font_family).unwrap_or("default")
}

fn reading_font_family(family: &str) -> &'static str {
    match family {
        "serif" => {
            if cfg!(target_os = "linux") {
                "Noto Serif CJK SC"
            } else if cfg!(target_os = "macos") {
                "Georgia"
            } else {
                "Georgia"
            }
        }
        "mono" => {
            if cfg!(target_os = "linux") {
                "DejaVu Sans Mono"
            } else if cfg!(target_os = "macos") {
                "Menlo"
            } else {
                "Consolas"
            }
        }
        _ => {
            if cfg!(target_os = "linux") {
                "Noto Sans CJK SC"
            } else {
                ".SystemUIFont"
            }
        }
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

fn note_matches_query(note: &Note, query: &str) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }
    let needle = query.to_lowercase();
    note.title.to_lowercase().contains(&needle) || note.body.to_lowercase().contains(&needle)
}

fn strip_line_prefixes<'a>(mut text: &'a str, prefixes: &[&str]) -> &'a str {
    loop {
        if let Some(prefix) = prefixes.iter().find(|prefix| text.starts_with(**prefix)) {
            text = &text[prefix.len()..];
        } else {
            return text;
        }
    }
}

fn markdown_format(kind: &str, text: &str, selection: Range<usize>) -> (String, Range<usize>) {
    let len = text.len();
    let start = selection.start.min(len);
    let end = selection.end.min(len).max(start);
    let selected = &text[start..end];
    match kind {
        "heading" | "list" | "task" | "quote" => {
            let line_start = text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let line_end = text[start..]
                .find('\n')
                .map(|i| start + i)
                .unwrap_or(len);
            let line = &text[line_start..line_end];
            let indent_len = line.len() - line.trim_start().len();
            let (indent, rest) = line.split_at(indent_len);
            let (new_rest, delta) = match kind {
                "heading" => {
                    if let Some(stripped) = rest.strip_prefix("## ") {
                        (stripped.to_string(), -3isize)
                    } else {
                        let stripped = strip_line_prefixes(
                            rest,
                            &["###### ", "##### ", "#### ", "### ", "## ", "# "],
                        );
                        let removed = rest.len() - stripped.len();
                        (format!("## {stripped}"), 3 - removed as isize)
                    }
                }
                "list" => {
                    if let Some(stripped) = rest.strip_prefix("- ")
                        && !stripped.starts_with('[')
                    {
                        (stripped.to_string(), -2)
                    } else if let Some(stripped) = rest
                        .strip_prefix("* ")
                        .or_else(|| rest.strip_prefix("+ "))
                    {
                        (format!("- {stripped}"), 0)
                    } else {
                        let stripped = strip_line_prefixes(
                            rest,
                            &["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ ", "> "],
                        );
                        let removed = rest.len() - stripped.len();
                        (format!("- {stripped}"), 2 - removed as isize)
                    }
                }
                "task" => {
                    if let Some(stripped) = rest
                        .strip_prefix("- [ ] ")
                        .or_else(|| rest.strip_prefix("- [x] "))
                        .or_else(|| rest.strip_prefix("- [X] "))
                    {
                        (stripped.to_string(), -6)
                    } else {
                        let stripped = strip_line_prefixes(rest, &["- ", "* ", "+ ", "> "]);
                        let removed = rest.len() - stripped.len();
                        (format!("- [ ] {stripped}"), 6 - removed as isize)
                    }
                }
                _ => {
                    if let Some(stripped) = rest.strip_prefix("> ") {
                        (stripped.to_string(), -2)
                    } else {
                        let stripped = strip_line_prefixes(
                            rest,
                            &["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "],
                        );
                        let removed = rest.len() - stripped.len();
                        (format!("> {stripped}"), 2 - removed as isize)
                    }
                }
            };
            let new_line = format!("{indent}{new_rest}");
            let line_max = line_start + new_line.len();
            let mut out = String::with_capacity(len + 8);
            out.push_str(&text[..line_start]);
            out.push_str(&new_line);
            out.push_str(&text[line_end..]);
            let shift = |pos: usize| -> usize {
                if pos >= line_start {
                    (pos as isize + delta).clamp(line_start as isize, line_max as isize) as usize
                } else {
                    pos
                }
            };
            let new_start = shift(start);
            let new_end = shift(end).max(new_start);
            (out, new_start..new_end)
        }
        "bold" | "italic" | "code" | "link" => {
            let (open, close, placeholder) = match kind {
                "bold" => ("**", "**", "bold"),
                "italic" => ("*", "*", "italic"),
                "code" => ("`", "`", "code"),
                _ => ("[", "](url)", "text"),
            };
            let mut out = String::with_capacity(len + 16);
            out.push_str(&text[..start]);
            let new_selection;
            if start == end {
                let insert = format!("{open}{placeholder}{close}");
                out.push_str(&insert);
                let placeholder_start = start + open.len();
                new_selection = placeholder_start..placeholder_start + placeholder.len();
            } else {
                let wrapped = selected.len() >= open.len() + close.len()
                    && selected.starts_with(open)
                    && selected.ends_with(close);
                if wrapped && kind != "link" {
                    let inner = &selected[open.len()..selected.len() - close.len()];
                    out.push_str(inner);
                    new_selection = start..start + inner.len();
                } else {
                    out.push_str(open);
                    out.push_str(selected);
                    out.push_str(close);
                    new_selection =
                        (start + open.len())..(start + open.len() + selected.len());
                }
            }
            out.push_str(&text[end..]);
            (out, new_selection)
        }
        _ => (text.to_string(), selection),
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn parse_iso_ms(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.len() < 19 {
        return None;
    }
    let year: i64 = raw.get(0..4)?.parse().ok()?;
    let month: i64 = raw.get(5..7)?.parse().ok()?;
    let day: i64 = raw.get(8..10)?.parse().ok()?;
    let hour: i64 = raw.get(11..13)?.parse().ok()?;
    let minute: i64 = raw.get(14..16)?.parse().ok()?;
    let second: i64 = raw.get(17..19)?.parse().ok()?;
    let millis: u64 = if raw.as_bytes().get(19) == Some(&b'.') {
        let digits: String = raw[20..].chars().take_while(|c| c.is_ascii_digit()).collect();
        let mut ms: String = digits.chars().take(3).collect();
        while ms.len() < 3 {
            ms.push('0');
        }
        ms.parse().unwrap_or(0)
    } else {
        0
    };
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3_600 + minute * 60 + second;
    if secs < 0 {
        return None;
    }
    Some(secs as u64 * 1000 + millis)
}

fn relative_time_label(i18n: &I18n, updated_at: &str, now_ms: u64) -> String {
    let Some(updated_ms) = parse_iso_ms(updated_at) else {
        return i18n.t("time.just_now");
    };
    let secs = now_ms.saturating_sub(updated_ms) / 1000;
    if secs < 60 {
        i18n.t("time.just_now")
    } else if secs < 3_600 {
        let n = (secs / 60).to_string();
        i18n.tf("time.minutes_ago", &[("n", &n)])
    } else if secs < 86_400 {
        let n = (secs / 3_600).to_string();
        i18n.tf("time.hours_ago", &[("n", &n)])
    } else if secs < 172_800 {
        i18n.t("time.yesterday")
    } else {
        let n = (secs / 86_400).to_string();
        i18n.tf("time.days_ago", &[("n", &n)])
    }
}

fn resolve_local_image(url: &str, data_dir: &std::path::Path) -> Option<PathBuf> {
    let url = url.trim().trim_matches(|c| c == '<' || c == '>');
    if url.is_empty()
        || url.starts_with("http://")
        || url.starts_with("https://")
        || url.starts_with("data:")
    {
        return None;
    }
    let path = PathBuf::from(url);
    let resolved = if path.is_absolute() {
        path
    } else {
        data_dir.join(path)
    };
    resolved.is_file().then_some(resolved)
}

fn first_image_path(body: &str, data_dir: &std::path::Path) -> Option<PathBuf> {
    let mut rest = body;
    while let Some(pos) = rest.find("![") {
        let after = &rest[pos + 2..];
        let Some(close_bracket) = after.find(']') else {
            break;
        };
        let after_bracket = &after[close_bracket + 1..];
        if let Some(stripped) = after_bracket.strip_prefix('(') {
            let Some(close_paren) = stripped.find(')') else {
                rest = &after_bracket[1..];
                continue;
            };
            let raw = stripped[..close_paren].trim();
            let url = raw.split_whitespace().next().unwrap_or(raw);
            if let Some(path) = resolve_local_image(url, data_dir) {
                return Some(path);
            }
            rest = &stripped[close_paren + 1..];
            continue;
        }
        rest = &after[close_bracket..];
    }
    if let Some(pos) = body.find("<img") {
        let after = &body[pos..];
        if let Some(src_pos) = after.find("src=") {
            let value = &after[src_pos + 4..];
            let quote = value.chars().next()?;
            if quote == '"' || quote == '\'' {
                let inner = &value[1..];
                if let Some(end) = inner.find(quote)
                    && let Some(path) = resolve_local_image(&inner[..end], data_dir)
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn count_markdown_images(body: &str) -> usize {
    body.matches("![").count()
}

fn count_markdown_tasks(body: &str) -> usize {
    body.lines()
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with("- [ ] ") || line.starts_with("- [x] ") || line.starts_with("- [X] ")
        })
        .count()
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
        assert_eq!(normalize_opacity(0), 70);
        assert_eq!(normalize_opacity(72), 70);
        assert_eq!(normalize_opacity(73), 75);
        assert_eq!(normalize_opacity(75), 75);
        assert_eq!(normalize_opacity(120), 100);
        assert_eq!(parse_opacity_setting(None), 100);
        assert_eq!(parse_opacity_setting(Some("70")), 70);
        assert_eq!(parse_opacity_setting(Some("bad")), 100);

        assert_eq!(normalize_font_size(11), 13);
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
    fn prototype_aligned_theme_font_and_terminal_parsers() {
        assert_eq!(normalize_theme_name("system"), Some("system"));
        assert_eq!(normalize_theme_name("DARK"), Some("dark"));
        assert_eq!(normalize_theme_name("sepia"), None);
        assert_eq!(normalize_font_family("serif"), Some("serif"));
        assert_eq!(normalize_font_family("MONO"), Some("mono"));
        assert_eq!(normalize_font_family("comic"), None);
        assert_eq!(parse_font_family_setting(None), "default");
        assert_eq!(parse_font_family_setting(Some("serif")), "serif");
        assert_eq!(parse_font_family_setting(Some("nope")), "default");
        assert!(!reading_font_family("serif").is_empty());
        assert!(!reading_font_family("mono").is_empty());
        assert_eq!(parse_size_arg("720x880"), Some((720, 880)));
        assert_eq!(parse_size_arg("390×680"), Some((390, 680)));
        assert_eq!(parse_size_arg("390,680"), Some((390, 680)));
        assert_eq!(parse_size_arg("0x680"), None);
        assert_eq!(parse_size_arg("oops"), None);
        assert_eq!(Tab::Notes.as_str(), "notes");
        assert_eq!(QuickKind::Todo.as_str(), "todo");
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

    #[test]
    fn action_bar_capacity_and_pinned_defaults() {
        assert_eq!(action_capacity(360.0), 2);
        assert_eq!(action_capacity(640.0), 2);
        assert_eq!(action_capacity(641.0), 3);
        assert_eq!(action_capacity(1440.0), 3);

        let defaults = normalize_pinned_actions(None);
        assert_eq!(defaults["header"], vec!["pin", "settings", "minimize"]);
        assert_eq!(defaults["main"], vec!["new-note", "new-todo", "quick", "search"]);
        assert_eq!(defaults["editor"], vec!["edit", "preview", "delete"]);
        assert_eq!(defaults["editorFormat"], vec!["bold", "list", "image"]);
        assert_eq!(defaults["todo"], vec!["copy", "delete"]);
        assert_eq!(defaults["settings"], vec!["appearance", "shortcut", "data"]);

        let custom = normalize_pinned_actions(Some(
            r#"{"header":["quick","bogus","quick"],"main":[]}"#,
        ));
        assert_eq!(custom["header"], vec!["quick"]);
        assert!(custom["main"].is_empty());
        assert_eq!(custom["settings"], defaults["settings"]);
        assert_eq!(normalize_pinned_actions(Some("not json")), defaults);
    }

    #[test]
    fn markdown_format_wraps_and_toggles() {
        let (out, sel) = markdown_format("bold", "hello", 0..0);
        assert_eq!(out, "**bold**hello");
        assert_eq!(sel, 2..6);
        let (out, sel) = markdown_format("bold", "hello", 0..5);
        assert_eq!(out, "**hello**");
        assert_eq!(sel, 2..7);
        let (out, sel) = markdown_format("bold", "**hello**", 0..9);
        assert_eq!(out, "hello");
        assert_eq!(sel, 0..5);

        let (out, _) = markdown_format("italic", "hi", 0..2);
        assert_eq!(out, "*hi*");
        let (out, _) = markdown_format("code", "x", 0..1);
        assert_eq!(out, "`x`");
        let (out, sel) = markdown_format("link", "docs", 0..4);
        assert_eq!(out, "[docs](url)");
        assert_eq!(sel, 1..5);

        let (out, _) = markdown_format("heading", "title", 2..2);
        assert_eq!(out, "## title");
        let (out, _) = markdown_format("heading", "## title", 4..4);
        assert_eq!(out, "title");
        let (out, _) = markdown_format("list", "item", 0..0);
        assert_eq!(out, "- item");
        let (out, _) = markdown_format("list", "- item", 3..3);
        assert_eq!(out, "item");
        let (out, _) = markdown_format("task", "- item", 0..0);
        assert_eq!(out, "- [ ] item");
        let (out, _) = markdown_format("task", "- [ ] item", 0..0);
        assert_eq!(out, "item");
        let (out, _) = markdown_format("quote", "note", 0..0);
        assert_eq!(out, "> note");
        let (out, _) = markdown_format("quote", "> note", 0..0);
        assert_eq!(out, "note");
    }

    #[test]
    fn relative_time_and_note_query_helpers() {
        let i18n = I18n::new(Locale::ZhCn);
        let base = parse_iso_ms("2026-12-18T00:00:00Z").expect("iso timestamp");
        assert_eq!(parse_iso_ms("2026-12-18T00:00:00.250Z"), Some(base + 250));
        assert_eq!(relative_time_label(&i18n, "2026-12-18T00:00:00Z", base + 20_000), "刚刚");
        assert_eq!(
            relative_time_label(&i18n, "2026-12-18T00:00:00Z", base + 5 * 60_000),
            "5 分钟前"
        );
        assert_eq!(
            relative_time_label(&i18n, "2026-12-18T00:00:00Z", base + 2 * 3_600_000),
            "2 小时前"
        );
        assert_eq!(
            relative_time_label(&i18n, "2026-12-18T00:00:00Z", base + 30 * 3_600_000),
            "昨天"
        );
        assert_eq!(
            relative_time_label(&i18n, "2026-12-18T00:00:00Z", base + 3 * 86_400_000),
            "3 天前"
        );
        assert_eq!(relative_time_label(&i18n, "bogus", base), "刚刚");

        let note = Note {
            id: 1,
            title: "SQLite FTS".to_string(),
            body: "![shot](images/a.png)\n- [ ] task one\n- [x] done".to_string(),
            pinned: false,
            updated_at: String::new(),
        };
        assert!(note_matches_query(&note, "sqlite"));
        assert!(note_matches_query(&note, "task one"));
        assert!(note_matches_query(&note, "  "));
        assert!(!note_matches_query(&note, "missing"));
        assert_eq!(count_markdown_images(&note.body), 1);
        assert_eq!(count_markdown_tasks(&note.body), 2);
        assert_eq!(first_image_path(&note.body, std::path::Path::new("/nonexistent")), None);
    }
}
