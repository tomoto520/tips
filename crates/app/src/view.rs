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
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
#[cfg(feature = "gpui-component-ui")]
use gpui::AppContext as _;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, FocusHandle, Image,
    ImageFormat, Length, FontWeight,
    ImageSource, InteractiveElement, IntoElement, KeyDownEvent, LineCap, MouseButton, MouseDownEvent,
    MouseMoveEvent, ObjectFit, ParentElement, Path, PathBuilder, PathStyle, Pixels, Render, ResizeEdge,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, StrokeOptions, Styled,
    StyledImage as _, Subscription, Task, Window, WindowAppearance, canvas, div, hsla, img,
    linear_color_stop, linear_gradient, point, px, rgb, rgba, relative, rems, size,
    transparent_black,
};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use tips_core::db::{Database, Note, Todo};
use tips_core::i18n::{I18n, Locale};
use tips_core::snap::{Rect, snap_rect};
use crate::v3;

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
    ActiveTheme as _, Icon, Sizable as _, Size, Theme, ThemeMode, ThemeStyled as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Escape, Input, InputEvent, InputState, Textarea, TextareaState},
    scroll::{ScrollableElement as _, ScrollbarAxis},
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    text::TextView,
};

const AUTOSAVE_DELAY_MS: u64 = 450;
const MIN_OPACITY_PERCENT: u32 = 0;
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
enum SliderKind {
    FontSize,
    Opacity,
}

impl SliderKind {
    fn key(self) -> &'static str {
        match self {
            SliderKind::FontSize => "font_size",
            SliderKind::Opacity => "opacity",
        }
    }
    fn range(self) -> (f32, f32, f32) {
        match self {
            SliderKind::FontSize => (13.0, 18.0, 1.0),
            SliderKind::Opacity => (0.0, 100.0, 5.0),
        }
    }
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
        "mark" => include_bytes!("../assets/icons/mark.svg"),
        "back" => include_bytes!("../assets/icons/back.svg"),
        "x" => include_bytes!("../assets/icons/x.svg"),
        "chevron" => include_bytes!("../assets/icons/chevron.svg"),
        "clock" => include_bytes!("../assets/icons/clock.svg"),
        "flag" => include_bytes!("../assets/icons/flag.svg"),
        "arrow-up" => include_bytes!("../assets/icons/arrow-up.svg"),
        "note" => include_bytes!("../assets/icons/note.svg"),
        "todo" => include_bytes!("../assets/icons/todo.svg"),
        "globe" => include_bytes!("../assets/icons/globe.svg"),
        "moon" => include_bytes!("../assets/icons/moon.svg"),
        "snap" => include_bytes!("../assets/icons/snap.svg"),
        "alert" => include_bytes!("../assets/icons/alert.svg"),
        "local" => include_bytes!("../assets/icons/local.svg"),
        "restore" => include_bytes!("../assets/icons/restore.svg"),
        "type" => include_bytes!("../assets/icons/type.svg"),
        "opacity" => include_bytes!("../assets/icons/opacity.svg"),
        "refresh" => include_bytes!("../assets/icons/refresh.svg"),
        "folder" => include_bytes!("../assets/icons/folder.svg"),
        "external" => include_bytes!("../assets/icons/external.svg"),
        "power" => include_bytes!("../assets/icons/power.svg"),
        "plug" => include_bytes!("../assets/icons/plug.svg"),
        "tray" => include_bytes!("../assets/icons/tray.svg"),
        "undo" => include_bytes!("../assets/icons/undo.svg"),
        "drag" => include_bytes!("../assets/icons/drag.svg"),
        "sparkle" => include_bytes!("../assets/icons/sparkle.svg"),
        _ => include_bytes!("../assets/icons/ellipsis.svg"),
    }
}

#[cfg(feature = "gpui-component-ui")]
fn action_icon(name: &str) -> Icon {
    Icon::default().data(action_icon_data(name))
}

/// Embedded P2 textures (radial glows / grain / sage highlight) generated from
/// the prototype's CSS gradients and feTurbulence noise tile.
#[cfg(feature = "gpui-component-ui")]
fn embedded_texture(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

#[cfg(feature = "gpui-component-ui")]
fn glow_source(dark: bool) -> ImageSource {
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    if dark {
        DARK.get_or_init(|| embedded_texture(include_bytes!("../assets/ui/glow-dark.png")))
            .clone()
            .into()
    } else {
        LIGHT
            .get_or_init(|| embedded_texture(include_bytes!("../assets/ui/glow-light.png")))
            .clone()
            .into()
    }
}

#[cfg(feature = "gpui-component-ui")]
fn sage_glow_source(dark: bool) -> ImageSource {
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    if dark {
        DARK.get_or_init(|| embedded_texture(include_bytes!("../assets/ui/sage-dark.png")))
            .clone()
            .into()
    } else {
        LIGHT
            .get_or_init(|| embedded_texture(include_bytes!("../assets/ui/sage-light.png")))
            .clone()
            .into()
    }
}

#[cfg(feature = "gpui-component-ui")]
fn grain_source(dark: bool) -> ImageSource {
    static LIGHT: OnceLock<Arc<Image>> = OnceLock::new();
    static DARK: OnceLock<Arc<Image>> = OnceLock::new();
    if dark {
        DARK.get_or_init(|| embedded_texture(include_bytes!("../assets/ui/grain-dark.png")))
            .clone()
            .into()
    } else {
        LIGHT
            .get_or_init(|| embedded_texture(include_bytes!("../assets/ui/grain-light.png")))
            .clone()
            .into()
    }
}

/// 170×170 grain tiles covering the window (`.app-window::after`:
/// `background-size: 170px 170px`). Clipped by the root's `overflow_hidden`.
#[cfg(feature = "gpui-component-ui")]
fn grain_layer() -> AnyElement {
    let tile = grain_source(v3::is_dark());
    let mut layer = div()
        .absolute()
        .top_0()
        .left_0()
        .w(px(1020.0))
        .h(px(1020.0))
        .flex()
        .flex_col();
    for _ in 0..6 {
        let mut row = div().flex().w_full().h(px(170.0)).flex_shrink_0();
        for _ in 0..6 {
            row = row.child(
                img(tile.clone())
                    .w(px(170.0))
                    .h(px(170.0))
                    .flex_shrink_0(),
            );
        }
        layer = layer.child(row);
    }
    layer.into_any_element()
}

/// Emulate CSS `letter-spacing` (GPUI 0.3.0 has no tracking API) by laying out
/// one glyph per flex item separated by `spacing` px.
#[cfg(feature = "gpui-component-ui")]
fn spaced_text(text: &str, spacing: f32) -> AnyElement {
    spaced_text_ex(text, spacing, None)
}

#[cfg(feature = "gpui-component-ui")]
fn spaced_text_ex(text: &str, spacing: f32, space_width: Option<f32>) -> AnyElement {
    let mut row = div().flex().items_center().gap(px(spacing));
    for ch in text.chars() {
        if ch == ' ' {
            if let Some(w) = space_width {
                row = row.child(div().w(px(w)));
                continue;
            }
        }
        row = row.child(div().child(ch.to_string()));
    }
    row.into_any_element()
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
    notes_tab_focus: FocusHandle,
    todos_tab_focus: FocusHandle,
    note_card_focus: HashMap<i64, FocusHandle>,
    action_bar_bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    settings_scroll: ScrollHandle,
    note_search_query: String,
    editor_open: bool,
    settings_return_tab: Tab,
    hotkey_edit_open: bool,
    editor_image_error: Option<String>,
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
        let opacity_raw = db.get_setting("opacity").ok().flatten();
        let opacity_percent = parse_visible_opacity_setting(opacity_raw.as_deref());
        if parse_opacity_setting(opacity_raw.as_deref()) == 0 {
            let _ = db.set_setting("opacity", &opacity_percent.to_string());
            log::info!("stored 0% window opacity reset to {opacity_percent}% on startup");
        }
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
            let title_placeholder = i18n.t("editor.title_placeholder");
            let search_placeholder = i18n.t("search.placeholder");
            let editor_placeholder = i18n.t("editor.body_placeholder");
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
                    .auto_grow(1, 400)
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
                            view.wake_and_focus(window, "hotkey", cx);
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
                            view.wake_and_focus(window, "tray show", cx);
                            changed = true;
                        } else if event.id == MENU_QUICK_NOTE_ID {
                            log::info!("tray menu: quick note");
                            view.wake_and_focus(window, "tray quick note", cx);
                            #[cfg(feature = "gpui-component-ui")]
                            view.open_quick_capture(QuickKind::Note, window, cx);
                            changed = true;
                        } else if event.id == MENU_QUICK_TODO_ID {
                            log::info!("tray menu: quick todo");
                            view.wake_and_focus(window, "tray quick todo", cx);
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
                            view.wake_and_focus(window, "tray settings", cx);
                            view.set_tab(Tab::Settings, cx);
                            changed = true;
                        } else if event.id == MENU_DEBUG_ID {
                            log::info!("tray menu: debug terminal");
                            view.wake_and_focus(window, "tray debug terminal", cx);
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
                        view.recover_hidden_opacity(window, "instance wake", cx);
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
            notes_tab_focus: cx.focus_handle().tab_stop(true),
            todos_tab_focus: cx.focus_handle().tab_stop(true),
            note_card_focus: HashMap::new(),
            action_bar_bounds: Rc::new(RefCell::new(HashMap::new())),
            settings_scroll: ScrollHandle::new(),
            note_search_query: String::new(),
            editor_open: false,
            settings_return_tab: Tab::Notes,
            hotkey_edit_open: false,
            editor_image_error: None,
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
            if tab != Tab::Settings {
                self.editor_open = false;
                cx.notify();
            }
            return;
        }
        #[cfg(feature = "gpui-component-ui")]
        self.flush_autosave(cx);
        if self.tab != Tab::Settings {
            self.settings_return_tab = self.tab;
        }
        if tab == Tab::Todos {
            self.editor_open = false;
        }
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
        let title = self.i18n.t("editor.title_placeholder");
        self.title_input
            .update(cx, |state, cx| state.set_placeholder(title, window, cx));
        let editor = self.i18n.t("editor.body_placeholder");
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
                self.scroll_settings_to(4, window);
                cx.notify();
            }
            (ActionCtx::Settings, "shortcut") => {
                self.scroll_settings_to(3, window);
                cx.notify();
            }
            (ActionCtx::Settings, "data") => {
                self.scroll_settings_to(6, window);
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
        let opacity_raw = self.db.get_setting("opacity").ok().flatten();
        let opacity = parse_visible_opacity_setting(opacity_raw.as_deref());
        if parse_opacity_setting(opacity_raw.as_deref()) == 0 {
            let _ = self.db.set_setting("opacity", &opacity.to_string());
        }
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

    fn recover_hidden_opacity(
        &mut self,
        _window: &mut Window,
        context: &str,
        cx: &mut Context<Self>,
    ) {
        if self.opacity_percent != 0 {
            return;
        }
        self.set_opacity_percent(DEFAULT_OPACITY_PERCENT, cx);
        #[cfg(feature = "gpui-component-ui")]
        self.opacity_slider.update(cx, |state, cx| {
            state.set_value(DEFAULT_OPACITY_PERCENT as f32, _window, cx);
        });
        log::info!("window opacity recovered from 0% via {context}");
    }

    fn wake_and_focus(&mut self, window: &mut Window, context: &str, cx: &mut Context<Self>) {
        self.recover_hidden_opacity(window, context, cx);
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
        log::info!("window drag started");
        if let Err(err) = platform::start_window_drag(window) {
            let message = format!("{err:#}");
            log::error!("window drag failed: {message}");
            self.report.errors.push(format!("drag: {message}"));
        }
        self.report.write(self.report_path.as_deref());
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
        log::info!("window resize started: edge={label}");
        if let Err(err) = platform::start_window_resize(window, edge) {
            let message = format!("{err:#}");
            log::error!("window resize failed: {message}");
            self.report.errors.push(format!("resize: {message}"));
        }
        self.report.write(self.report_path.as_deref());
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
    fn move_note_card_focus(
        &mut self,
        current_id: i64,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = self.note_search_query.clone();
        let ids: Vec<i64> = self
            .notes
            .iter()
            .filter(|note| note_matches_query(note, &query))
            .map(|note| note.id)
            .collect();
        let Some(pos) = ids.iter().position(|id| *id == current_id) else {
            return;
        };
        let target_pos = match key {
            "down" | "right" => (pos + 1).min(ids.len() - 1),
            "up" | "left" => pos.saturating_sub(1),
            "home" => 0,
            "end" => ids.len() - 1,
            _ => return,
        };
        if target_pos == pos {
            return;
        }
        let target_id = ids[target_pos];
        let Some(target_focus) = self.note_card_focus.get(&target_id).cloned() else {
            return;
        };
        self.select_note(target_id, window, cx);
        target_focus.focus(window, cx);
        cx.notify();
    }

    /// Open a note as the standalone editor page (v3 screen).
    #[cfg(feature = "gpui-component-ui")]
    fn open_note_editor(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_autosave(cx);
        self.selected_note_id = Some(id);
        self.load_selected_note_into_inputs(window, cx);
        self.note_mode = NoteMode::Edit;
        self.editor_open = true;
        self.editor_image_error = None;
        self.action_menu = None;
        self.action_menu_return_focus = None;
        self.report.ui.action_menu_open = None;
        self.tab = Tab::Notes;
        self.editor
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn close_note_editor(&mut self, cx: &mut Context<Self>) {
        self.flush_autosave(cx);
        self.editor_open = false;
        self.editor_image_error = None;
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn cycle_selected_note_tag(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected_note_id else {
            return;
        };
        let current = self
            .notes
            .iter()
            .find(|note| note.id == id)
            .map(v3::note_tag)
            .unwrap_or(v3::Tag::Plain);
        let next = current.cycle();
        let variant = if next == v3::Tag::Thought { "sage" } else { "default" };
        match self.db.update_note_meta(id, next.key(), variant) {
            Ok(_) => {
                if let Some(note) = self.notes.iter_mut().find(|note| note.id == id) {
                    note.tag = next.key().to_string();
                    note.variant = variant.to_string();
                }
                cx.notify();
            }
            Err(err) => self.record_error("update note tag", err, cx),
        }
    }

    #[cfg(feature = "gpui-component-ui")]
    fn clear_note_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.note_search_query.clear();
        self.note_search_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    #[cfg(feature = "gpui-component-ui")]
    fn remove_note_image(
        &mut self,
        image_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let body = self.editor.read(cx).value().to_string();
        let Some(new_body) = remove_markdown_image_at(&body, image_index) else {
            return;
        };
        self.editor
            .update(cx, |state, cx| state.set_value(new_body, window, cx));
        self.mark_dirty(cx);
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
                self.editor_open = true;
                self.editor_image_error = None;
                self.editor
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
                self.editor_open = false;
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
            let raw = self.todo_input.read(cx).value().trim().to_string();
            if raw.is_empty() {
                return;
            }
            let today = v3::today_local();
            let tomorrow = v3::tomorrow_local();
            let (title, due_at, priority) = v3::parse_quick_todo(&raw, &today, &tomorrow);
            let title = if title.trim().is_empty() { raw } else { title };
            match self
                .db
                .create_todo_with_meta(&title, due_at.as_deref(), priority, None)
            {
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
        let editor_page =
            self.tab == Tab::Notes && self.editor_open && self.selected_note_id.is_some();
        let settings_page = self.tab == Tab::Settings;
        let subpage = editor_page || settings_page;

        let content = if editor_page {
            self.render_note_editor(width, window, cx)
        } else if settings_page {
            self.render_settings(window, width, cx)
        } else if self.tab == Tab::Todos {
            self.render_todos(width, cx)
        } else {
            self.render_notes(width, window, cx)
        };
        let header = self.render_header(width, cx);
        let tabs = self.render_tabs(window, cx);
        let opacity = self.opacity_percent as f32 / 100.0;

        let mut root = div()
            .id("app-root")
            .track_focus(&self.root_focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(v3::bg())
            .text_color(v3::ink())
            .font_family(v3::ui_font())
            .text_size(px(13.5))
            .line_height(px(20.25))
            .opacity(opacity)
            .overflow_hidden()
            .child(
                img(glow_source(v3::is_dark()))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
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
                        this.term_input
                            .update(cx, |state, cx| state.focus(window, cx));
                    }
                }
            }))
            .child(header);

        if self.pinned {
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .left(px((width - 46.0) / 2.0))
                    .w(px(46.0))
                    .h(px(3.0))
                    .rounded_b(px(3.0))
                    .bg(v3::accent()),
            );
        }
        if subpage {
            root = root.child(content);
        } else {
            root = root
                .child(tabs)
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex()
                        .flex_col()
                        .child(content),
                );
        }

        root = root.child(grain_layer());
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
        let is_todo = ctx == ActionCtx::Todo;
        let is_format = ctx == ActionCtx::EditorFormat;
        let (btn_w, btn_h, icon_size, radius, gap) = if is_todo {
            (30., 30., 12., 9., 1.)
        } else if is_format {
            (30., 29., 15.5, 8., 2.)
        } else {
            (30., 30., 16., 9., 2.)
        };
        let mut bar = div()
            .id(SharedString::from(format!("ab-bar-{bar_key}")))
            .relative()
            .flex()
            .items_center()
            .gap(px(gap))
            .flex_shrink_0()
            .when(is_format, |el| el.flex_1().min_w(px(0.)))
            .child(probe);
        for def in visible {
            let active = self.action_active(ctx, def.id, todo_id);
            let icon_name = if ctx == ActionCtx::Header && def.id == "pin" && !self.pinned {
                "pin-off"
            } else {
                def.icon
            };
            let is_new_note = ctx == ActionCtx::Main && def.id == "new-note";
            let tint = if active || is_new_note {
                v3::accent_strong()
            } else {
                v3::ink_2()
            };
            let mut btn = div()
                .id(SharedString::from(format!("ab-{bar_key}-{}", def.id)))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .w(px(btn_w))
                .h(px(btn_h))
                .rounded(px(radius))
                .cursor_pointer()
                .text_color(tint)
                .when(active, |el| el.bg(v3::accent_soft()))
                .when(!active, |el| {
                    el.hover(move |s| {
                        if def.danger {
                            s.bg(v3::danger_soft()).text_color(v3::danger())
                        } else {
                            s.bg(v3::surface_2()).text_color(v3::ink())
                        }
                    })
                });
            if is_format && matches!(def.id, "bold" | "italic" | "heading") {
                let glyph = match def.id {
                    "bold" => "B",
                    "italic" => "I",
                    _ => "H",
                };
                btn = btn.child(
                    div()
                        .font_family(v3::serif_font())
                        .text_size(px(14.))
                        .line_height(px(14.))
                        .font_weight(FontWeight(700.))
                        .when(def.id == "italic", |el| el.italic())
                        .child(glyph),
                );
            } else {
                btn = btn.child(action_icon(icon_name).size(px(icon_size)));
            }
            let def_id = def.id;
            btn = btn.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.run_action(ctx, def_id, todo_id, window, cx);
            }));
            bar = bar.child(btn);
        }
        let menu_open = self
            .action_menu
            .is_some_and(|menu| menu.ctx == ctx && menu.todo_id == todo_id);
        if is_format {
            bar = bar.child(div().flex_1());
        }
        let more_key = bar_key.clone();
        let more_btn = div()
            .id(SharedString::from(format!("ab-more-{bar_key}")))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .w(px(btn_w))
            .h(px(btn_h))
            .rounded(px(radius))
            .cursor_pointer()
            .when(menu_open, |el| el.bg(v3::ink()).text_color(v3::bg()))
            .when(!menu_open && is_format, |el| {
                el.bg(transparent_black())
                    .border_1()
                    .border_dashed()
                    .border_color(v3::line_strong())
                    .text_color(v3::ink_2())
                    .hover(|s| s.bg(v3::surface_2()))
            })
            .when(!menu_open && !is_format, |el| {
                el.bg(v3::surface_2())
                    .text_color(v3::ink_2())
                    .hover(|s| s.bg(v3::surface_3()).text_color(v3::ink()))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this
                    .action_menu
                    .is_some_and(|menu| menu.ctx == ctx && menu.todo_id == todo_id)
                {
                    this.close_action_menu(window, cx);
                } else {
                    let fallback = Bounds::new(
                        point(px((width - 44.0).max(8.0)), px(52.0)),
                        size(px(30.0), px(30.0)),
                    );
                    this.open_action_menu(ctx, todo_id, &more_key, fallback, window, cx);
                }
            }))
            .child(action_icon("ellipsis").size(px(if is_todo { 12. } else { 16. })));
        bar = bar.child(more_btn);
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
        let action_bar = self.render_action_bar(ActionCtx::Header, None, width, cx);
        div()
            .h(px(42.0))
            .flex_shrink_0()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(10.0))
            .pr(px(8.0))
            .child(
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor(CursorStyle::OpenHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            this.begin_window_drag(window, cx);
                        }),
                    )
                    .child(
                        div()
                            .w(px(23.0))
                            .h(px(23.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.0))
                            .bg(v3::accent())
                            .text_color(v3::accent_ink())
                            .shadow(v3::shadow_brand())
                            .child(action_icon("mark").size(px(14.0))),
                    )
                    .child(
                        div()
                            .font_family(v3::brand_font())
                            .italic()
                            .font_weight(FontWeight(500.0))
                            .text_size(px(19.0))
                            .line_height(px(19.0))
                            .text_color(v3::ink())
                            .child("tips"),
                    ),
            )
            .child(action_bar)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let open_todos = self.todos.iter().filter(|todo| !todo.completed).count();
        let items: [(Tab, &'static str, &'static str, usize); 2] = [
            (Tab::Notes, "note", "tabs.notes", self.notes.len()),
            (Tab::Todos, "list-todo", "tabs.todos", open_todos),
        ];
        let mut track = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .mx(px(12.0))
            .h(px(34.0))
            .flex_shrink_0()
            .rounded(px(11.0))
            .bg(v3::surface_2())
            .border_1()
            .border_color(v3::line());
        for (tab, icon, label_key, count) in items {
            let active = if self.tab == Tab::Settings {
                false
            } else {
                self.tab == tab
            };
            let label = self.i18n.t(label_key);
            let tab_focus = match tab {
                Tab::Notes => self.notes_tab_focus.clone(),
                _ => self.todos_tab_focus.clone(),
            };
            let tab_handle = tab_focus.clone();
            let focus_ring = tab_focus.is_focused(window) && window.last_input_was_keyboard();
            let mut tab_el = div()
                .id(SharedString::from(format!("tab-{}", tab.as_str())))
                .track_focus(&tab_focus)
                .flex_1()
                .h(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .px(px(8.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .font_family(v3::ui_font())
                .text_size(px(11.5))
                .line_height(px(17.25))
                .font_weight(FontWeight(650.0))
                .text_color(if active { v3::ink() } else { v3::ink_2() })
                .when(active || focus_ring, |el| el.bg(v3::surface()))
                .when(!active && !focus_ring, |el| el.hover(|s| s.bg(v3::surface_3())))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    tab_handle.focus(window, cx);
                    this.set_tab(tab, cx);
                }))
                .child(
                    action_icon(icon)
                        .size(px(13.0))
                        .text_color(if active { v3::ink() } else { v3::ink_3() }),
                )
                .child(label)
                .child(
                    div()
                        .h(px(15.0))
                        .min_w(px(16.0))
                        .px(px(4.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(v3::mono_font())
                        .text_size(px(8.5))
                        .line_height(px(8.5))
                        .font_weight(FontWeight(600.0))
                        .bg(if active {
                            v3::accent_soft()
                        } else {
                            v3::surface_3()
                        })
                        .text_color(if active {
                            v3::accent_strong()
                        } else {
                            v3::ink_3()
                        })
                        .child(count.to_string()),
                );
            if active || focus_ring {
                let mut shadows = if active {
                    v3::shadow_raised()
                } else {
                    Vec::new()
                };
                if focus_ring {
                    shadows.extend(v3::ring_shadow(v3::accent(), 2.0));
                }
                tab_el = tab_el.shadow(shadows);
            }
            track = track.child(tab_el);
        }
        track.into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_notes(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let untitled = self.i18n.t("notes.untitled");
        let query = self.note_search_query.clone();
        let has_query = !query.trim().is_empty();
        let notes = self.notes.clone();
        let empty = notes.is_empty();
        let now = now_ms();
        let reading_font = reading_font_family(&self.font_family).to_string();
        let excerpt_size = if self.font_family == "default" {
            11.0
        } else {
            (self.font_size as f32 - 2.5).max(10.0)
        };
        let excerpt_lh = if self.font_family == "default" {
            15.62
        } else {
            excerpt_size * 1.62
        };
        let note_ids: Vec<i64> = self.notes.iter().map(|note| note.id).collect();
        for note_id in note_ids {
            if !self.note_card_focus.contains_key(&note_id) {
                let handle = cx.focus_handle().tab_stop(true);
                self.note_card_focus.insert(note_id, handle);
            }
        }

        let mut search = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(34.0))
            .flex_1()
            .min_w(px(0.0))
            .pl(px(9.0))
            .pr(px(7.0))
            .rounded(px(10.0))
            .bg(v3::surface())
            .border_1()
            .border_color(v3::line())
            .shadow(v3::shadow_small())
            .child(action_icon("search").size(px(14.0)).text_color(v3::ink_3()))
            .child(
                div().flex_1().min_w(px(0.0)).flex().items_center().child(
                    Input::new(&self.note_search_input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .h(px(24.0))
                        .px(px(0.0))
                        .py(px(0.0))
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(v3::ink()),
                ),
            );
        if has_query {
            let count = notes
                .iter()
                .filter(|note| note_matches_query(note, &query))
                .count()
                .to_string();
            search = search
                .child(
                    div()
                        .h(px(22.0))
                        .min_w(px(24.0))
                        .px(px(7.0))
                        .rounded(px(7.0))
                        .bg(v3::surface_2())
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(v3::mono_font())
                        .text_size(px(10.0))
                        .line_height(px(14.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(v3::ink_3())
                        .child(count),
                )
                .child(
                    div()
                        .id("note-search-clear")
                        .size(px(22.0))
                        .rounded(px(7.0))
                        .bg(v3::surface_2())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(v3::ink_2())
                        .hover(|s| s.bg(v3::surface_3()).text_color(v3::ink()))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.clear_note_search(window, cx)
                        }))
                        .child(action_icon("x").size(px(12.0))),
                );
        }

        let action_bar = self.render_action_bar(ActionCtx::Main, None, width, cx);
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .h(px(40.0))
            .flex_shrink_0()
            .pt(px(3.0))
            .pb(px(3.0))
            .px(px(2.0))
            .child(search)
            .child(action_bar);

        let visible_notes: Vec<Note> = notes
            .iter()
            .filter(|note| note_matches_query(note, &query))
            .cloned()
            .collect();

        let mut page = div()
            .flex()
            .flex_col()
            .w_full()
            .pt(px(2.0))
            .px(px(12.0))
            .pb(px(12.0))
            .child(head);

        if empty {
            let hint = self
                .i18n
                .tf("notes.empty_hint", &[("keys", &self.hotkey_binding)]);
            page = page.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .pt(px(70.0))
                    .pb(px(30.0))
                    .gap(px(10.0))
                    .child(
                        div()
                            .size(px(52.0))
                            .rounded(px(16.0))
                            .bg(v3::surface())
                            .border_1()
                            .border_color(v3::line())
                            .shadow(v3::shadow_card())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(v3::ink_3())
                            .child(action_icon("note").size(px(24.0))),
                    )
                    .child(
                        div()
                            .font_family(v3::serif_font())
                            .text_size(px(17.0))
                            .line_height(px(22.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(v3::ink())
                            .child(self.i18n.t("notes.empty_title")),
                    )
                    .child(
                        div()
                            .max_w(px(260.0))
                            .text_center()
                            .text_size(px(11.5))
                            .line_height(px(18.0))
                            .text_color(v3::ink_3())
                            .child(self.i18n.t("notes.empty_desc")),
                    )
                    .child(
                        div()
                            .id("notes-empty-action")
                            .cursor_pointer()
                            .h(px(30.0))
                            .px(px(12.0))
                            .rounded(px(9.0))
                            .bg(v3::accent())
                            .text_color(v3::accent_ink())
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .font_weight(FontWeight(650.0))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.new_note(window, cx)
                            }))
                            .child(self.i18n.t("notes.empty_action")),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .line_height(px(15.0))
                            .text_color(v3::ink_4())
                            .child(hint),
                    ),
            );
        } else if visible_notes.is_empty() {
            page = page.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(70.0))
                    .gap(px(8.0))
                    .child(
                        div()
                            .font_family(v3::serif_font())
                            .text_size(px(17.0))
                            .line_height(px(22.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(v3::ink())
                            .child(self.i18n.t("notes.no_result_title")),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .line_height(px(18.0))
                            .text_color(v3::ink_3())
                            .child(self.i18n.t("notes.no_result_desc")),
                    )
                    .child(
                        div()
                            .id("notes-reset-search")
                            .cursor_pointer()
                            .h(px(30.0))
                            .px(px(12.0))
                            .rounded(px(9.0))
                            .bg(v3::surface_2())
                            .border_1()
                            .border_color(v3::line())
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .font_weight(FontWeight(650.0))
                            .text_color(v3::ink_2())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.clear_note_search(window, cx)
                            }))
                            .child(self.i18n.t("notes.clear_search")),
                    ),
            );
        } else {
            let mut list = div().flex().flex_col().gap(px(8.0)).w_full();
            for note in &visible_notes {
                let tag = v3::note_tag(note);
                let (tag_bg, tag_fg) = tag.colors();
                let sage = v3::note_is_sage(note);
                let quote = v3::note_is_quote(note);
                let id = note.id;
                let title = if note.title.trim().is_empty() {
                    untitled.clone()
                } else {
                    note.title.clone()
                };
                let stripped_body = v3::strip_markdown(&note.body);
                let time_label = relative_time_label(&self.i18n, &note.updated_at, now);
                let image_count = count_markdown_images(&note.body);
                let task_count = count_markdown_tasks(&note.body);
                let thumbnail = first_image_path(&note.body, &self.data_dir);
                // `width` is the outer bounds (includes X11 shadow insets on Linux);
                // the inner window bounds exclude those insets and match the page width.
                let page_width = match window.inner_window_bounds() {
                    gpui::WindowBounds::Windowed(bounds)
                    | gpui::WindowBounds::Maximized(bounds)
                    | gpui::WindowBounds::Fullscreen(bounds) => bounds.size.width.as_f32(),
                };
                let text_width = (page_width - 24.0 - 22.0)
                    - if thumbnail.is_some() { 64.0 } else { 0.0 }
                    - 2.0;
                let summary = excerpt_to_two_lines(
                    &stripped_body,
                    &reading_font,
                    excerpt_size,
                    text_width.max(80.0),
                    window,
                );
                let tag_label = self.i18n.t(tag.label_key());
                let card_focus = self
                    .note_card_focus
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| cx.focus_handle().tab_stop(true));
                let focus_ring =
                    card_focus.is_focused(window) && window.last_input_was_keyboard();

                let mut card = div()
                    .id(SharedString::from(format!("note-card-{id}")))
                    .track_focus(&card_focus)
                    .relative()
                    .flex()
                    .flex_col()
                    .w_full()
                    .pt(px(10.0))
                    .px(px(10.0))
                    .pb(px(9.0))
                    .rounded(px(13.0))
                    .border_1()
                    .shadow(v3::shadow_card())
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_note_editor(id, window, cx);
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &KeyDownEvent, window, cx| {
                            let key = event.keystroke.key.as_str();
                            if matches!(key, "down" | "right" | "up" | "left" | "home" | "end") {
                                cx.stop_propagation();
                                this.move_note_card_focus(id, key, window, cx);
                            }
                        },
                    ));
                if sage {
                    card = card
                        .bg(if v3::is_dark() {
                            linear_gradient(
                                145.0,
                                linear_color_stop(rgb(0x262A23), 0.0),
                                linear_color_stop(rgb(0x22251F), 1.0),
                            )
                        } else {
                            linear_gradient(
                                145.0,
                                linear_color_stop(rgb(0xF3F3E7), 0.0),
                                linear_color_stop(rgb(0xE9EEE0), 1.0),
                            )
                        })
                        .border_color(if v3::is_dark() {
                            rgba(0x9BB0962E)
                        } else {
                            rgba(0x4E62482E)
                        })
                        .child(
                            img(sage_glow_source(v3::is_dark()))
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .object_fit(ObjectFit::Fill),
                        );
                } else {
                    card = card.bg(v3::surface()).border_color(v3::line());
                }
                if quote {
                    card = card.child(
                        div()
                            .absolute()
                            .top(px(-6.0))
                            .right(px(10.0))
                            .font_family(v3::serif_font())
                            .text_size(px(72.0))
                            .line_height(px(72.0))
                            .text_color(v3::sage())
                            .opacity(0.10)
                            .child("”"),
                    );
                }
                let mut text_col = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .relative()
                            .top(px(-3.0))
                            .font_family(v3::serif_font())
                            .text_size(px(if sage { 15.0 } else { 14.5 }))
                            .line_height(px(if sage { 19.2 } else { 18.27 }))
                            .font_weight(FontWeight(600.0))
                            .text_color(v3::ink())
                            .mb(px(2.0))
                            .truncate()
                            .child(title),
                    );
                if !summary.is_empty() {
                    text_col = text_col.child(
                        div()
                            .relative()
                            .top(px(-1.0))
                            .font_family(reading_font.clone())
                            .text_size(px(excerpt_size))
                            .line_height(px(excerpt_lh))
                            .text_color(v3::ink_2())
                            .line_clamp(2)
                            .child(summary),
                    );
                }
                let mut body_row = div()
                    .flex()
                    .items_start()
                    .gap(px(8.0))
                    .w_full()
                    .min_w(px(0.0))
                    .child(text_col);
                if let Some(path) = thumbnail {
                    body_row = body_row.child(
                        div()
                            .w(px(56.0))
                            .h(px(44.0))
                            .flex_shrink_0()
                            .rounded(px(8.0))
                            .overflow_hidden()
                            .border_1()
                            .border_color(v3::line())
                            .shadow(v3::shadow_thumb())
                            .child(img(path).object_fit(ObjectFit::Cover).w_full().h_full()),
                    );
                }
                card = card.child(body_row);

                let mut foot = div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(7.0))
                    .mt(px(5.0))
                    .pt(px(4.0))
                    .border_t_1()
                    .border_dashed()
                    .border_color(v3::line())
                    .child(
                        div()
                            .h(px(18.0))
                            .px(px(6.0))
                            .rounded(px(999.0))
                            .bg(tag_bg)
                            .text_color(tag_fg)
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .text_size(px(9.5))
                            .line_height(px(9.5))
                            .font_weight(FontWeight(600.0))
                            .child(div().size(px(4.0)).rounded(px(999.0)).bg(tag_fg))
                            .child(tag_label),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .line_height(px(15.0))
                            .font_weight(FontWeight(500.0))
                            .text_color(v3::ink_3())
                            .child(time_label),
                    );
                if image_count > 0 {
                    foot = foot.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .text_color(v3::ink_3())
                            .child(action_icon("image").size(px(11.0)))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .line_height(px(15.0))
                                    .font_weight(FontWeight(500.0))
                                    .child(image_count.to_string()),
                            ),
                    );
                }
                if task_count > 0 {
                    foot = foot.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .text_color(v3::ink_3())
                            .child(action_icon("list-checks").size(px(11.0)))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .line_height(px(15.0))
                                    .font_weight(FontWeight(500.0))
                                    .child(task_count.to_string()),
                            ),
                    );
                }
                card = card.child(foot);
                if focus_ring {
                    let mut shadows = v3::shadow_card();
                    shadows.extend(v3::ring_shadow(v3::accent(), 2.0));
                    card = card.border_color(v3::accent()).shadow(shadows);
                }
                list = list.child(card);
            }
            page = page.child(list);
        }

        div()
            .id("notes-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .overflow_y_scrollbar()
            .child(page)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_note_editor(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mode = self.note_mode;
        let reading_font = reading_font_family(&self.font_family);
        let body_size = if self.font_family == "default" {
            13.0
        } else {
            self.font_size as f32
        };
        let body_lh = body_size * 1.84;
        let now = now_ms();
        let selected = self
            .selected_note_id
            .and_then(|id| self.notes.iter().find(|note| note.id == id).cloned());
        let tag = selected.as_ref().map(v3::note_tag).unwrap_or(v3::Tag::Plain);
        let (tag_bg, tag_fg) = tag.colors();
        let tag_label = self.i18n.t(tag.label_key());
        let is_new = selected
            .as_ref()
            .is_some_and(|note| note.title.trim().is_empty() && note.body.trim().is_empty());
        let editor_label = self.i18n.t(if is_new {
            "editor.label.new"
        } else {
            "editor.label.edit"
        });
        let updated_at = selected
            .as_ref()
            .map(|note| note.updated_at.clone())
            .unwrap_or_default();
        let time_label = if updated_at.is_empty() {
            String::new()
        } else {
            relative_time_label(&self.i18n, &updated_at, now)
        };
        let body_now = self.editor.read(cx).value().to_string();
        let words = v3::word_count(&body_now).to_string();
        let words_text = self.i18n.tf("editor.words", &[("n", &words)]);
        let meta_lead = if time_label.is_empty() {
            None
        } else {
            Some(self.i18n.tf("editor.meta", &[("time", &time_label)]))
        };
        let save_status = if let Some(err) = &self.save_error {
            truncate(err, 28)
        } else if self.dirty {
            self.i18n.t("editor.saving")
        } else {
            self.i18n.t("editor.saved")
        };
        let status_color = if self.save_error.is_some() {
            v3::danger()
        } else if self.dirty {
            v3::amber()
        } else {
            v3::sage()
        };
        let status_dot = div().size(px(5.0)).rounded(px(999.0)).bg(status_color);
        let status_ring = if self.save_error.is_some() {
            v3::danger_soft()
        } else if self.dirty {
            v3::amber_soft()
        } else {
            v3::sage_soft()
        };
        let status = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .text_size(px(10.5))
            .line_height(px(15.75))
            .font_weight(FontWeight(500.0))
            .text_color(v3::ink_3())
            .child(status_dot.shadow(v3::ring_shadow(status_ring, 2.0)))
            .child(save_status);

        let back_button = div()
            .id("editor-back")
            .size(px(30.0))
            .rounded(px(9.0))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .text_color(v3::ink_2())
            .hover(|s| s.bg(v3::surface_2()).text_color(v3::ink()))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.close_note_editor(cx)
            }))
            .child(action_icon("back").size(px(16.0)));
        let actions = self.render_action_bar(ActionCtx::Editor, None, width, cx);
        let subhead = div()
            .h(px(46.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(5.0))
            .pt(px(2.0))
            .pl(px(8.0))
            .pr(px(10.0))
            .child(back_button)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .pl(px(2.0))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight(650.0))
                    .text_color(v3::ink())
                    .truncate()
                    .child(editor_label),
            )
            .child(actions);

        let tag_chip = div()
            .id("editor-tag-chip")
            .h(px(20.0))
            .px(px(7.0))
            .rounded(px(999.0))
            .bg(tag_bg)
            .text_color(tag_fg)
            .flex()
            .items_center()
            .gap(px(5.0))
            .text_size(px(10.5))
            .line_height(px(10.5))
            .font_weight(FontWeight(600.0))
            .cursor_pointer()
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.cycle_selected_note_tag(cx)
            }))
            .child(div().size(px(5.0)).rounded(px(999.0)).bg(tag_fg))
            .child(tag_label);

        let tag_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .h(px(20.0))
            .mb(px(9.0))
            .child(tag_chip)
            .child(status);

        let mut title_field = Input::new(&self.title_input);
        {
            let style = title_field.style();
            style.size.height = Some(Length::Definite(px(32.34).into()));
            style.padding.top = Some(px(0.0).into());
            style.padding.bottom = Some(px(0.0).into());
            style.padding.left = Some(px(0.0).into());
            style.padding.right = Some(px(0.0).into());
        }
        let title_field = title_field
            .appearance(false)
            .bordered(false)
            .w_full()
            .mt(px(-5.0))
            .font_family(v3::serif_font())
            .text_size(px(24.5))
            .line_height(px(32.34))
            .font_weight(FontWeight(600.0))
            .text_color(v3::ink());
        let title_input = div().w_full().h(px(32.34)).child(title_field);

        // Prototype `.editor-meta` is a flex row with three spans and `gap: 5px`
        // (lead "最近编辑 · 54 分钟前" / separator "·" / "84 字").
        let meta_row = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .mt(px(7.0))
            .text_size(px(10.5))
            .line_height(px(15.75))
            .text_color(v3::ink_3());
        let meta_row = if let Some(lead) = meta_lead {
            meta_row.child(lead).child("·").child(words_text)
        } else {
            meta_row.child(words_text)
        };

        let doc = div()
            .flex()
            .flex_col()
            .w_full()
            .pt(px(2.0))
            .px(px(2.0))
            .child(tag_row)
            .child(title_input)
            .child(meta_row);

        let toolbar_actions = self.render_action_bar(ActionCtx::EditorFormat, None, width, cx);
        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .w_full()
            .h(px(40.0))
            .p(px(4.0))
            .mt(px(12.0))
            .rounded(px(12.0))
            .bg(v3::surface())
            .border_1()
            .border_color(v3::line())
            .shadow(v3::shadow_toolbar())
            .child(toolbar_actions);

        let images = extract_markdown_images(&body_now);
        let mut workspace = div()
            .flex()
            .flex_col()
            .w_full()
            .mt(px(12.0))
            .min_w(px(0.0));
        match mode {
            NoteMode::Edit => {
                workspace = workspace.child(
                    div().w_full().min_h(px(240.0)).flex().flex_col().mt(px(-1.0)).child(
                        Textarea::new(&self.editor)
                            .appearance(false)
                            .bordered(false)
                            .with_size(Size::XSmall)
                            .w(px(364.0))
                            .ml(px(-4.0))
                            .px(px(0.0))
                            .py(px(0.0))
                            .font_family(reading_font)
                            .text_size(px(body_size))
                            .line_height(px(body_lh))
                            .text_color(v3::ink()),
                    ),
                );
            }
            NoteMode::Preview => {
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
                workspace = workspace.child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .font_family(reading_font)
                        .text_size(px(body_size))
                        .line_height(px(body_lh))
                        .text_color(v3::ink())
                        .child(
                            TextView::markdown("mvp-note-preview", body_now.clone())
                                .selectable(true)
                                .font_family(reading_font)
                                .image_source(resolver),
                        ),
                );
            }
        }

        if !images.is_empty() {
            let label = format!("{} · {}", self.i18n.t("editor.imageCount"), images.len());
            let mut tray = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(7.0))
                .w_full()
                .mt(px(13.0))
                .pt(px(10.0))
                .border_t_1()
                .border_dashed()
                .border_color(v3::line())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .mr(px(2.0))
                        .text_size(px(10.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight(700.0))
                        .text_color(v3::ink_3())
                        .child(action_icon("image").size(px(12.0)))
                        .child(spaced_text_ex(&label.to_uppercase(), 0.8, Some(2.27))),
                );
            for (idx, (_alt, src)) in images.iter().enumerate() {
                let Some(path) = resolve_local_image(src, &self.data_dir) else {
                    continue;
                };
                tray = tray.child(
                    div()
                        .relative()
                        .w(px(58.0))
                        .h(px(43.0))
                        .child(
                            img(path)
                                .object_fit(ObjectFit::Cover)
                                .w_full()
                                .h_full()
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(v3::line_strong())
                                .shadow(v3::shadow_attach_thumb()),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("editor-img-remove-{idx}")))
                                .absolute()
                                .top(px(-5.0))
                                .right(px(-5.0))
                                .size(px(17.0))
                                .rounded(px(999.0))
                                .bg(v3::ink())
                                .text_color(v3::bg())
                                .border(px(1.5))
                                .border_color(v3::surface())
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .shadow(v3::shadow_attach_remove())
                                .hover(|s| s.bg(v3::danger()).text_color(rgb(0xFFFFFF)))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.remove_note_image(idx, window, cx)
                                }))
                                .child(action_icon("x").size(px(8.0))),
                        ),
                );
            }
            workspace = workspace.child(tray);
        }

        if let Some(err) = self.editor_image_error.clone() {
            workspace = workspace.child(
                div()
                    .mt(px(6.0))
                    .text_size(px(10.0))
                    .line_height(px(15.0))
                    .text_color(v3::danger())
                    .child(truncate(&err, 100)),
            );
        }

        let footnote = div()
            .flex()
            .justify_center()
            .w_full()
            .mt(px(18.0))
            .font_family(v3::mono_font())
            .text_size(px(9.5))
            .line_height(px(14.25))
            .font_weight(FontWeight(600.0))
            .text_color(v3::ink_4())
            .child(spaced_text(&self.i18n.t("editor.footnote").to_uppercase(), 0.95));

        let scroll = div()
            .id("editor-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scrollbar()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .pt(px(2.0))
                    .px(px(12.0))
                    .pb(px(12.0))
                    .child(doc)
                    .child(toolbar)
                    .child(workspace)
                    .child(footnote),
            );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .child(subhead)
            .child(scroll)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_todos(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let heading = self.i18n.t("todos.heading");
        let todos = self.todos.clone();
        let today = v3::today_local();
        let tomorrow = v3::tomorrow_local();
        let today_items: Vec<&Todo> = todos
            .iter()
            .filter(|todo| match todo.due_at.as_deref() {
                None => true,
                Some(due) => v3::due_date(due) <= today.as_str(),
            })
            .collect();
        let total = today_items.len();
        let done = today_items.iter().filter(|todo| todo.completed).count();
        let remaining = total.saturating_sub(done);
        let progress = if total == 0 {
            0.0
        } else {
            done as f32 / total as f32
        };
        let percent = (progress * 100.0).round() as u32;
        let untitled = self.i18n.t("notes.untitled");

        let action_bar = self.render_action_bar(ActionCtx::Main, None, width, cx);
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .h(px(40.0))
            .flex_shrink_0()
            .pt(px(4.0))
            .pb(px(6.0))
            .px(px(2.0))
            .child(
                div()
                    .relative()
                    .top(px(-5.0))
                    .font_family(v3::serif_font())
                    .text_size(px(22.0))
                    .line_height(px(24.2))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink())
                    .child(heading),
            )
            .child(action_bar);

        let ring = div()
            .relative()
            .w(px(38.0))
            .h(px(38.0))
            .flex_shrink_0()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
                        let size = bounds.size.width.min(bounds.size.height).as_f32();
                        if size <= 0.0 {
                            return;
                        }
                        let r = size / 2.0 - 3.7;
                        if let Some(path) = ring_arc(bounds.center(), r, 0.0, std::f32::consts::TAU) {
                            window.paint_path(path, v3::surface_3());
                        }
                        if progress > 0.0 {
                            let sweep = progress.clamp(0.0, 1.0) * std::f32::consts::TAU;
                            if let Some(path) = ring_arc(bounds.center(), r, 0.0, sweep) {
                                window.paint_path(path, v3::accent());
                            }
                        }
                    },
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(v3::serif_font())
                    .text_size(px(12.5))
                    .line_height(px(12.5))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink())
                    .child(format!("{done}/{total}")),
            );

        let subtitle = if total == 0 {
            self.i18n.t("todos.progress.none")
        } else if done == total {
            self.i18n.t("todos.progress.all_done")
        } else {
            let remaining_text = remaining.to_string();
            self.i18n.tf("todos.progress.left", &[("n", &remaining_text)])
        };
        let progress_card = div()
            .flex()
            .items_center()
            .gap(px(11.0))
            .w_full()
            .h(px(60.0))
            .pt(px(10.0))
            .pb(px(10.0))
            .pl(px(11.0))
            .pr(px(12.0))
            .mb(px(10.0))
            .rounded(px(15.0))
            .bg(v3::surface())
            .border_1()
            .border_color(v3::line())
            .shadow(v3::shadow_card())
            .child(ring)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .text_size(px(12.5))
                            .line_height(px(16.25))
                            .font_weight(FontWeight(650.0))
                            .text_color(v3::ink())
                            .child(self.i18n.t("todos.progress.done"))
                            .child(
                                div()
                                    .ml(px(4.0))
                                    .font_family(v3::serif_font())
                                    .text_size(px(14.0))
                                    .line_height(px(17.5))
                                    .font_weight(FontWeight(600.0))
                                    .text_color(v3::accent_strong())
                                    .child(format!("{done}")),
                            )
                            .child(div().ml(px(3.0)).child(format!("/ {total}"))),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(10.5))
                            .line_height(px(14.7))
                            .text_color(v3::ink_3())
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .h(px(25.0))
                    .px(px(8.0))
                    .rounded(px(999.0))
                    .bg(v3::surface_2())
                    .border_1()
                    .border_color(v3::line())
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .text_size(px(10.5))
                    .line_height(px(15.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink_2())
                    .child(format!("{percent}%")),
            );

        let has_input = !self.todo_input.read(cx).value().trim().is_empty();
        let send_btn = div()
            .id("todo-add-send")
            .size(px(30.0))
            .rounded(px(9.0))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .bg(if has_input {
                v3::accent()
            } else {
                v3::surface_3()
            })
            .text_color(if has_input {
                v3::accent_ink()
            } else {
                v3::ink_4()
            })
            .when(has_input, |el| el.shadow(v3::shadow_small()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.add_todo_from_input(window, cx)
            }))
            .child(action_icon("arrow-up").size(px(15.0)));
        let quick_add = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .w_full()
            .h(px(44.0))
            .pl(px(9.0))
            .pr(px(6.0))
            .mb(px(14.0))
            .rounded(px(14.0))
            .bg(v3::surface())
            .border_1()
            .border_dashed()
            .border_color(v3::line_strong())
            .child(
                div()
                    .id("todo-add-plus")
                    .size(px(30.0))
                    .rounded(px(9.0))
                    .bg(v3::accent_soft())
                    .text_color(v3::accent_strong())
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.todo_input
                            .update(cx, |state, cx| state.focus(window, cx));
                    }))
                    .child(action_icon("plus").size(px(15.0))),
            )
            .child(
                div().flex_1().min_w(px(0.0)).flex().items_center().child(
                    Input::new(&self.todo_input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .h(px(24.0))
                        .px(px(0.0))
                        .py(px(0.0))
                        .text_size(px(12.5))
                        .line_height(px(18.75))
                        .text_color(v3::ink()),
                ),
            )
            .child(send_btn);

        let mut page = div()
            .flex()
            .flex_col()
            .w_full()
            .pt(px(2.0))
            .px(px(12.0))
            .pb(px(12.0))
            .child(head)
            .child(progress_card)
            .child(quick_add);

        if todos.is_empty() {
            page = page.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(60.0))
                    .gap(px(10.0))
                    .child(
                        div()
                            .size(px(52.0))
                            .rounded(px(16.0))
                            .bg(v3::surface())
                            .border_1()
                            .border_color(v3::line())
                            .shadow(v3::shadow_card())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(v3::ink_3())
                            .child(action_icon("todo").size(px(24.0))),
                    )
                    .child(
                        div()
                            .font_family(v3::serif_font())
                            .text_size(px(17.0))
                            .line_height(px(22.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(v3::ink())
                            .child(self.i18n.t("todos.empty_title")),
                    )
                    .child(
                        div()
                            .max_w(px(260.0))
                            .text_center()
                            .text_size(px(11.5))
                            .line_height(px(18.0))
                            .text_color(v3::ink_3())
                            .child(self.i18n.t("todos.empty_desc")),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .line_height(px(15.0))
                            .text_color(v3::ink_4())
                            .child(self.i18n.t("todos.empty_hint")),
                    ),
            );
        } else {
            let mut buckets: [(v3::TodoGroup, Vec<Todo>); 4] = [
                (v3::TodoGroup::Today, Vec::new()),
                (v3::TodoGroup::Tomorrow, Vec::new()),
                (v3::TodoGroup::Later, Vec::new()),
                (v3::TodoGroup::Done, Vec::new()),
            ];
            for todo in &todos {
                let group = v3::todo_group(todo, &today, &tomorrow);
                let idx = match group {
                    v3::TodoGroup::Today => 0,
                    v3::TodoGroup::Tomorrow => 1,
                    v3::TodoGroup::Later => 2,
                    v3::TodoGroup::Done => 3,
                };
                buckets[idx].1.push(todo.clone());
            }
            for (group, items) in buckets {
                if items.is_empty() {
                    continue;
                }
                let is_done_group = group == v3::TodoGroup::Done;
                let group_label = self.i18n.t(group.label_key());
                let count = items.len().to_string();
                let header = div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .h(px(21.8))
                    .px(px(2.0))
                    .pb(px(6.0))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .line_height(px(14.7))
                            .font_weight(FontWeight(700.0))
                            .text_color(v3::ink_3())
                            .child(spaced_text(&group_label.to_uppercase(), 1.155)),
                    )
                    .child(div().flex_1().h(px(1.0)).bg(v3::line()))
                    .child(
                        div()
                            .font_family(v3::mono_font())
                            .text_size(px(10.0))
                            .line_height(px(15.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(v3::ink_3())
                            .child(count),
                    )
                    .when(is_done_group, |el| {
                        el.child(action_icon("chevron").size(px(12.0)).text_color(v3::ink_3()))
                    });
                let mut list = div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .p(px(4.0))
                    .rounded(px(16.0));
                if is_done_group {
                    list = list.bg(transparent_black()).p(px(2.0));
                } else {
                    list = list
                        .bg(v3::surface())
                        .border_1()
                        .border_color(v3::line())
                        .shadow(v3::shadow_card());
                }
                for (index, todo) in items.iter().enumerate() {
                    let todo_id = todo.id;
                    let completed = todo.completed;
                    let now_urgent = v3::due_is_urgent(todo.due_at.as_deref(), &today) && !completed;
                    let source_title = todo
                        .source_note_id
                        .and_then(|src_id| {
                            self.notes
                                .iter()
                                .find(|note| note.id == src_id)
                                .map(|note| {
                                    if note.title.trim().is_empty() {
                                        untitled.clone()
                                    } else {
                                        note.title.clone()
                                    }
                                })
                        });
                    let source_id = todo.source_note_id;
                    let check_id = SharedString::from(format!("todo-check-{todo_id}"));
                    let check_box = div()
                        .id(check_id)
                        .size(px(20.0))
                        .mt(px(1.0))
                        .flex_shrink_0()
                        .rounded(px(999.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(completed, |el| {
                            el.bg(v3::sage())
                                .border(px(1.6))
                                .border_color(v3::sage())
                                .text_color(v3::surface())
                        })
                        .when(!completed, |el| {
                            el.bg(transparent_black())
                                .border(px(1.6))
                                .border_color(v3::ink_4())
                                .hover(|s| s.border_color(v3::accent()).bg(v3::accent_soft()))
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.toggle_todo(todo_id, !completed, cx)
                        }))
                        .when(completed, |el| el.child(action_icon("check").size(px(12.0))));

                    let title = div()
                        .font_family(v3::ui_font())
                        .text_size(px(13.0))
                        .line_height(px(19.76))
                        .font_weight(FontWeight(500.0))
                        .text_color(if completed { v3::ink_3() } else { v3::ink() })
                        .when(completed, |el| el.line_through())
                        .child(todo.title.clone());

                    let mut meta: Option<AnyElement> = None;
                    let mut chips = div().flex().items_center().flex_wrap().gap(px(7.0)).mt(px(5.0));
                    let mut has_meta = false;
                    if let Some(due) = todo.due_at.as_deref() {
                        let date = v3::due_date(due);
                        if date <= today.as_str() {
                            has_meta = true;
                            let time = v3::due_time(due).to_string();
                            chips = chips.child(
                                div()
                                    .h(px(19.0))
                                    .px(px(6.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(3.0))
                                    .text_size(px(10.0))
                                    .line_height(px(10.0))
                                    .font_weight(FontWeight(600.0))
                                    .when(now_urgent, |el| {
                                        el.bg(v3::accent_soft()).text_color(v3::accent_strong())
                                    })
                                    .when(!now_urgent, |el| {
                                        el.bg(v3::surface_2())
                                            .border_1()
                                            .border_color(v3::line())
                                            .text_color(v3::ink_3())
                                    })
                                    .child(action_icon("clock").size(px(10.5)))
                                    .child(time),
                            );
                        }
                    }
                    if todo.priority == "high" {
                        has_meta = true;
                        chips = chips.child(
                            div()
                                .h(px(19.0))
                                .px(px(6.0))
                                .rounded(px(6.0))
                                .bg(v3::danger_soft())
                                .text_color(v3::danger())
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .text_size(px(10.0))
                                .line_height(px(10.0))
                                .font_weight(FontWeight(600.0))
                                .child(action_icon("flag").size(px(10.5)))
                                .child(self.i18n.t("todos.flag.high")),
                        );
                    }
                    if completed {
                        has_meta = true;
                        chips = chips.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .text_size(px(10.0))
                                .line_height(px(15.0))
                                .text_color(v3::ink_3())
                                .child(self.i18n.t("todos.completed")),
                        );
                    }
                    if let Some(title_text) = source_title {
                        has_meta = true;
                        let mut chip = div()
                            .id(SharedString::from(format!("todo-source-{todo_id}")))
                            .h(px(19.0))
                            .px(px(6.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_dashed()
                            .border_color(v3::line_strong())
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .text_size(px(10.0))
                            .line_height(px(10.0))
                            .font_weight(FontWeight(600.0))
                            .text_color(v3::ink_2())
                            .child(action_icon("note").size(px(10.5)))
                            .child(
                                div()
                                    .max_w(px(112.0))
                                    .truncate()
                                    .child(title_text),
                            );
                        if let Some(src_id) = source_id {
                            chip = chip.cursor_pointer().on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    this.open_note_editor(src_id, window, cx)
                                },
                            ));
                        }
                        chips = chips.child(chip);
                    }
                    if has_meta {
                        meta = Some(chips.into_any_element());
                    }
                    let mut main_col = div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(title);
                    if let Some(meta) = meta {
                        main_col = main_col.child(meta);
                    }
                    let todo_actions =
                        self.render_action_bar(ActionCtx::Todo, Some(todo_id), width, cx);
                    let mut item = div()
                        .relative()
                        .flex()
                        .items_start()
                        .gap(px(9.0))
                        .w_full()
                        .pt(px(9.0))
                        .pb(px(9.0))
                        .pl(px(8.0))
                        .pr(px(6.0))
                        .rounded(px(12.0));
                    if index > 0 {
                        item = item.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(37.0))
                                .right(px(10.0))
                                .h(px(1.0))
                                .bg(v3::line()),
                        );
                    }
                    item = item.child(check_box).child(main_col).child(todo_actions);
                    list = list.child(item);
                }
                page = page.child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .mb(px(13.0))
                        .child(header)
                        .child(list),
                );
            }
        }

        div()
            .id("todos-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .overflow_y_scrollbar()
            .child(page)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_settings(
        &mut self,
        window: &mut Window,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let actions = self.render_action_bar(ActionCtx::Settings, None, width, cx);
        let back_button = div()
            .id("settings-back")
            .size(px(30.0))
            .rounded(px(9.0))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .text_color(v3::ink_2())
            .hover(|s| s.bg(v3::surface_2()).text_color(v3::ink()))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                let target = this.settings_return_tab;
                this.set_tab(target, cx)
            }))
            .child(action_icon("back").size(px(16.0)));
        let subhead = div()
            .h(px(46.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(5.0))
            .pt(px(2.0))
            .pl(px(8.0))
            .pr(px(10.0))
            .child(back_button)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .pl(px(2.0))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight(650.0))
                    .text_color(v3::ink())
                    .child(self.i18n.t("settings.heading")),
            )
            .child(actions)
            .child(
                div()
                    .h(px(22.0))
                    .px(px(8.0))
                    .mr(px(4.0))
                    .rounded(px(999.0))
                    .bg(v3::surface_2())
                    .border_1()
                    .border_color(v3::line())
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .font_family(v3::mono_font())
                    .text_size(px(9.5))
                    .line_height(px(14.25))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink_3())
                    .child("v0.1"),
            );

        // --- 1. Appearance: theme tiles ---
        let mut theme_grid = div().flex().items_start().gap(px(8.0)).w_full();
        let themes: [(&str, &str, &str); 3] = [
            ("light", "settings.theme.light", "sun"),
            ("dark", "settings.theme.dark", "moon"),
            ("system", "theme.system", "monitor"),
        ];
        for (theme_key, label_key, icon_name) in themes {
            let active = self.theme_name == theme_key;
            let label = self.i18n.t(label_key);
            let is_system_theme = theme_key == "system";
            let mut preview = div()
                .relative()
                .w_full()
                .h(px(54.0))
                .when(!is_system_theme, |el| {
                    el.rounded(px(9.0))
                        .border_1()
                        .border_color(rgba(0x281E0F1A))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                });
            let (bar_bg, bar_border, dot, dot_opacity, pill, body_bg, line1, line2, line1_grad) =
                match theme_key {
                    "light" => (
                        Some(rgb(0xFFFCF7)),
                        rgba(0x382C1C14),
                        rgb(0xC44A25),
                        0.85,
                        rgb(0xD8CFC0),
                        Some(rgb(0xF4EFE5)),
                        rgb(0xC44A25),
                        rgb(0x4A4338),
                        false,
                    ),
                    "dark" => (
                        Some(rgb(0x22231F)),
                        rgba(0xF6EEE012),
                        rgb(0xF07A52),
                        0.90,
                        rgb(0x4B4A43),
                        Some(rgb(0x191A18)),
                        rgb(0xF07A52),
                        rgb(0xD9D3C6),
                        false,
                    ),
                    _ => (
                        None,
                        rgba(0x382C1C14),
                        rgb(0xC44A25),
                        1.0,
                        rgb(0x777266),
                        None,
                        rgb(0xC44A25),
                        rgb(0x6D6659),
                        true,
                    ),
                };
            let mut bar = div()
                .w_full()
                .h(px(13.0))
                .flex_shrink_0()
                .px(px(6.0))
                .flex()
                .items_center()
                .gap(px(3.0))
                .border_b_1()
                .border_color(bar_border);
            bar = if theme_key == "system" {
                bar.bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgb(0xFFFCF7), 0.495),
                    linear_color_stop(rgb(0x22231F), 0.505),
                ))
            } else {
                bar.bg(bar_bg.unwrap_or(rgba(0x00000000)))
            };
            let mut body = div()
                .flex_1()
                .w_full()
                .py(px(6.0))
                .px(px(7.0))
                .flex()
                .flex_col()
                .gap(px(4.0));
            if let Some(bg) = body_bg {
                body = body.bg(bg);
            }
            let line1_el = if line1_grad {
                div()
                    .w(relative(0.62))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(linear_gradient(
                        90.0,
                        linear_color_stop(rgb(0xC44A25), 0.495),
                        linear_color_stop(rgb(0xF07A52), 0.505),
                    ))
            } else {
                div()
                    .w(relative(0.62))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(line1)
            };
            let bar = bar
                .child(div().size(px(3.5)).rounded(px(999.0)).bg(dot).opacity(dot_opacity))
                .child(div().size(px(3.5)).rounded(px(999.0)).bg(dot).opacity(dot_opacity))
                .child(div().flex_1())
                .child(div().w(px(12.0)).h(px(3.0)).rounded(px(1.5)).bg(pill));
            let body = body
                .child(line1_el)
                .child(
                    div()
                        .w(relative(0.86))
                        .h(px(3.0))
                        .rounded(px(1.5))
                        .bg(line2)
                        .opacity(0.65),
                )
                .child(
                    div()
                        .w(relative(0.44))
                        .h(px(3.0))
                        .rounded(px(1.5))
                        .bg(line2)
                        .opacity(0.65),
                );
            if is_system_theme {
                // Match prototype `.tp-system`: diagonal gradient over the
                // padding box (with aspect-corrected GPUI angle), children
                // rounded to the 9px preview corners, and the 1px border ring
                // sampling the repeated gradient edges (top=bottom row,
                // left=right column, bottom=top row, right=left column).
                let preview_w = ((width - 40.0) / 3.0 - 13.0).max(40.0);
                let preview_h = 54.0;
                let inner_w = preview_w - 2.0;
                let inner_h = preview_h - 2.0;
                let gradient_angle = v3::gpui_css_gradient_angle(135.0, preview_w, preview_h);
                let edge_light = rgb(0xF4EFE5);
                let edge_dark = rgb(0x191A18);
                let top_dark_x = ((2.0 + (inner_w - inner_h) * 0.5) / preview_w).clamp(0.0, 1.0) * preview_w;
                let bottom_dark_x =
                    ((1.0 + inner_w * 0.5 + inner_h * 0.5) / preview_w).clamp(0.0, 1.0) * preview_w;
                let strip_x = 9.0;
                let strip_w = (preview_w - strip_x * 2.0).max(1.0);
                let top_split = ((top_dark_x - strip_x) / strip_w).clamp(0.0, 1.0);
                let bottom_split = ((bottom_dark_x - strip_x) / strip_w).clamp(0.0, 1.0);
                let bar = bar.rounded_tl(px(8.0)).rounded_tr(px(8.0));
                preview = preview
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(preview_w))
                            .h(px(preview_h))
                            .rounded(px(9.0))
                            .bg(linear_gradient(
                                gradient_angle,
                                linear_color_stop(rgb(0xF4EFE5), 0.495),
                                linear_color_stop(rgb(0x191A18), 0.505),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(1.0))
                            .left(px(1.0))
                            .w(px(inner_w))
                            .h(px(inner_h))
                            .flex()
                            .flex_col()
                            .child(bar)
                            .child(body),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(strip_x))
                            .w(px(strip_w))
                            .h(px(1.0))
                            .bg(linear_gradient(
                                90.0,
                                linear_color_stop(edge_light, (top_split - 0.004).max(0.0)),
                                linear_color_stop(edge_dark, (top_split + 0.004).min(1.0)),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(preview_h - 1.0))
                            .left(px(strip_x))
                            .w(px(strip_w))
                            .h(px(1.0))
                            .bg(linear_gradient(
                                90.0,
                                linear_color_stop(edge_light, (bottom_split - 0.004).max(0.0)),
                                linear_color_stop(edge_dark, (bottom_split + 0.004).min(1.0)),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(7.0))
                            .left_0()
                            .w(px(1.0))
                            .h(px(39.0))
                            .bg(edge_dark),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(7.0))
                            .left(px(preview_w - 1.0))
                            .w(px(1.0))
                            .h(px(41.0))
                            .bg(edge_light),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(preview_w))
                            .h(px(preview_h))
                            .rounded(px(9.0))
                            .border_1()
                            .border_color(rgba(0x281E0F1A)),
                    );
            } else {
                preview = preview.child(bar).child(body);
            }
            let mut tile = div()
                .id(SharedString::from(format!("theme-tile-{theme_key}")))
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .h(px(85.5))
                .pt(px(5.0))
                .px(px(5.0))
                .pb(px(7.0))
                .rounded(px(13.0))
                .bg(v3::surface())
                .border(px(1.5))
                .border_color(if active {
                    v3::accent()
                } else {
                    v3::line()
                })
                .shadow(if active {
                    vec![gpui::BoxShadow::new(px(0.), px(0.), v3::accent_soft().into())
                        .blur_radius(px(0.))
                        .spread_radius(px(3.))]
                } else {
                    v3::shadow_small()
                })
                .cursor_pointer()
                .when(!active, |el| el.hover(|s| s.border_color(v3::line_strong())))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.set_theme(theme_key, cx)
                }))
                .child(preview)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(4.0))
                        .mt(px(6.0))
                        .h(px(10.5))
                        .text_size(px(10.5))
                        .line_height(px(10.5))
                        .font_weight(FontWeight(650.0))
                        .text_color(if active { v3::ink() } else { v3::ink_2() })
                        .child(
                            action_icon(icon_name)
                                .size(px(11.5))
                                .text_color(if active { v3::ink() } else { v3::ink_2() }),
                        )
                        .child(label),
                );
            if active {
                tile = tile.child(
                    div()
                        .absolute()
                        .top(px(-6.0))
                        .right(px(-6.0))
                        .size(px(17.0))
                        .rounded(px(999.0))
                        .bg(v3::accent())
                        .text_color(v3::accent_ink())
                        .border_2()
                        .border_color(v3::bg())
                        .flex()
                        .items_center()
                        .justify_center()
                        .shadow(v3::shadow_badge())
                        .child(action_icon("check").size(px(9.0))),
                );
            }
            theme_grid = theme_grid.child(tile);
        }
        let appearance_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.appearance")))
            .child(theme_grid);

        // --- 2. Language ---
        let locale = self.i18n.locale();
        let mut lang_seg = div()
            .flex()
            .items_center()
            .gap(px(1.0))
            .p(px(2.0))
            .rounded(px(9.0))
            .bg(v3::surface_2())
            .border_1()
            .border_color(v3::line())
            .flex_shrink_0();
        for (loc, label_key) in [
            (Locale::ZhCn, "settings.lang.zh"),
            (Locale::En, "settings.lang.en"),
        ] {
            let active = locale == loc;
            lang_seg = lang_seg.child(
                div()
                    .id(SharedString::from(format!("lang-seg-{}", loc.code())))
                    .h(px(25.0))
                    .px(px(9.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(10.5))
                    .line_height(px(15.75))
                    .font_weight(FontWeight(650.0))
                    .text_color(if active { v3::ink() } else { v3::ink_2() })
                    .when(active, |el| el.bg(v3::surface()).shadow(v3::shadow_raised()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.set_locale(loc, window, cx)
                    }))
                    .child(self.i18n.t(label_key)),
            );
        }
        let lang_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.language.group")))
            .child(v3_set_card(vec![v3_set_row(
                "globe",
                false,
                self.i18n.t("settings.language.title"),
                self.i18n.t("settings.language.desc"),
                lang_seg.into_any_element(),
                false,
            )]));

        // --- 3. Reading & opacity ---
        let font_family = self.font_family.clone();
        let mut font_seg = div()
            .flex()
            .items_center()
            .gap(px(1.0))
            .p(px(2.0))
            .w(px(116.0))
            .h(px(31.0))
            .rounded(px(9.0))
            .bg(v3::surface_2())
            .border_1()
            .border_color(v3::line())
            .flex_shrink_0();
        for (family, label_key) in [
            ("default", "settings.font.default"),
            ("serif", "settings.font.serif"),
            ("mono", "settings.font.mono"),
        ] {
            let active = font_family == family;
            font_seg = font_seg.child(
                div()
                    .id(SharedString::from(format!("font-seg-{family}")))
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(25.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(10.0))
                    .line_height(px(15.0))
                    .font_weight(FontWeight(650.0))
                    .text_color(if active { v3::ink() } else { v3::ink_2() })
                    .when(active, |el| el.bg(v3::surface()).shadow(v3::shadow_raised()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.set_font_family(family, cx)
                    }))
                    .child(self.i18n.t(label_key)),
            );
        }
        let font_size_slider = self.render_v3_slider(SliderKind::FontSize, self.font_size, cx);
        let font_size_value = div()
            .w(px(34.0))
            .text_right()
            .font_family(v3::mono_font())
            .text_size(px(9.5))
            .line_height(px(14.25))
            .font_weight(FontWeight(700.0))
            .text_color(v3::ink_2())
            .child(format!("{} px", self.font_size));
        let font_size_control = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .flex_shrink_0()
            .child(font_size_slider)
            .child(font_size_value)
            .into_any_element();

        let opacity_slider = self.render_v3_slider(SliderKind::Opacity, self.opacity_percent, cx);
        let opacity_value = div()
            .w(px(34.0))
            .text_right()
            .font_family(v3::mono_font())
            .text_size(px(9.5))
            .line_height(px(14.25))
            .font_weight(FontWeight(700.0))
            .text_color(v3::ink_2())
            .child(format!("{}%", self.opacity_percent));
        let opacity_control = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .flex_shrink_0()
            .child(opacity_slider)
            .child(opacity_value)
            .into_any_element();

        let preview_text = self.i18n.t("settings.preview.text");
        let preview_size = self.font_size as f32;
        let preview = div()
            .flex()
            .items_start()
            .gap(px(10.0))
            .w_full()
            .mt(px(2.0))
            .mb(px(4.0))
            .px(px(11.0))
            .py(px(9.0))
            .rounded(px(10.0))
            .bg(v3::surface_2())
            .border_1()
            .border_dashed()
            .border_color(v3::line())
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .font_family(reading_font_family(&self.font_family))
                    .text_size(px(preview_size))
                    .line_height(px(preview_size * 1.55))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink())
                    .child(preview_text),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .mt(px(7.0))
                    .font_family(v3::mono_font())
                    .text_size(px(8.5))
                    .line_height(px(8.5 * 1.55))
                    .text_color(v3::ink_3())
                    .child(self.i18n.t("settings.preview.tag")),
            );

        let reading_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.reading")))
            .child(v3_set_card(vec![
                v3_set_row(
                    "type",
                    false,
                    self.i18n.t("settings.font.family"),
                    self.i18n.t("settings.font.family.desc"),
                    font_seg.into_any_element(),
                    false,
                ),
                v3_set_row(
                    "note",
                    false,
                    self.i18n.t("settings.font.size"),
                    self.i18n.t("settings.font.size.desc"),
                    font_size_control,
                    true,
                ),
                v3_set_row(
                    "opacity",
                    false,
                    self.i18n.t("settings.opacity"),
                    self.i18n.t("settings.opacity.desc"),
                    opacity_control,
                    true,
                ),
                preview.into_any_element(),
            ]));

        // --- 4. Hotkey ---
        let mut kbd_row = div().flex().items_center().gap(px(3.0)).flex_shrink_0();
        let keys = v3::hotkey_keys(&self.hotkey_binding);
        for key in keys.iter() {
            kbd_row = kbd_row.child(
                div()
                    .h(px(22.0))
                    .min_w(px(21.0))
                    .px(px(5.0))
                    .rounded(px(6.0))
                    .bg(v3::key_bg())
                    .border_1()
                    .border_color(v3::key_line())
                    .shadow(v3::shadow_key())
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(v3::mono_font())
                    .text_size(px(9.5))
                    .line_height(px(9.5))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink_2())
                    .child(key.clone()),
            );
        }
        let hotkey_control = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .flex_shrink_0()
            .child(kbd_row)
            .child(
                div()
                    .id("hotkey-edit-toggle")
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(v3::line_strong())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .line_height(px(17.25))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink_2())
                    .hover(|s| s.bg(v3::surface_2()).text_color(v3::ink()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.hotkey_edit_open = !this.hotkey_edit_open;
                        cx.notify();
                    }))
                    .child(self.i18n.t("settings.hotkey.edit")),
            )
            .into_any_element();
        let mut hotkey_card_children = vec![v3_set_row(
            "keyboard",
            false,
            self.i18n.t("settings.hotkey.title"),
            self.i18n.t("settings.hotkey.desc"),
            hotkey_control,
            false,
        )];
        if self.hotkey_edit_open {
            let hint_text = if let Some(err) = &self.hotkey_error {
                self.i18n.tf("settings.hotkey.error", &[("error", err)])
            } else if self.hotkey_saved_notice {
                self.i18n.t("settings.hotkey.saved")
            } else {
                let binding = self.hotkey_binding.clone();
                self.i18n
                    .tf("settings.hotkey.hint", &[("binding", &binding)])
            };
            let hint_color = if self.hotkey_error.is_some() {
                v3::danger()
            } else if self.hotkey_saved_notice {
                v3::sage_ink()
            } else {
                v3::ink_3()
            };
            hotkey_card_children.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .w_full()
                    .pt(px(4.0))
                    .pb(px(11.0))
                    .border_t_1()
                    .border_color(v3::line())
                    .child(
                        Input::new(&self.hotkey_input)
                            .w_full()
                            .h(px(34.0))
                            .rounded(px(9.0))
                            .border_1()
                            .border_color(v3::line())
                            .bg(v3::surface())
                            .px(px(10.0))
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(v3::ink()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("hotkey-apply")
                                    .h(px(29.0))
                                    .px(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(v3::accent())
                                    .text_color(v3::accent_ink())
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .line_height(px(15.0))
                                    .font_weight(FontWeight(650.0))
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.apply_hotkey_from_input(window, cx)
                                    }))
                                    .child(self.i18n.t("settings.hotkey.apply")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_size(px(9.5))
                                    .line_height(px(14.0))
                                    .text_color(hint_color)
                                    .child(hint_text),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let hotkey_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.shortcut.group")))
            .child(v3_set_card(hotkey_card_children));

        // --- 5. Window ---
        let pin_switch = Self::v3_switch("switch-pin", self.pinned, cx, |this, window, cx| {
            let target = !this.pinned;
            this.set_pinned(target, window, cx);
        });
        let snap_switch = Self::v3_switch("switch-snap", self.snap_enabled, cx, |this, _w, cx| {
            let target = !this.snap_enabled;
            this.set_snap_enabled(target, cx);
        });
        let autostart_switch =
            Self::v3_switch("switch-autostart", self.autostart_enabled, cx, |this, _w, cx| {
                let target = !this.autostart_enabled;
                this.set_autostart(target, cx);
            });
        let window_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.window.group")))
            .child(v3_set_card(vec![
                v3_set_row(
                    "pin",
                    false,
                    self.i18n.t("settings.always_on_top"),
                    self.i18n.t("settings.always_on_top.desc"),
                    pin_switch,
                    false,
                ),
                v3_set_row(
                    "snap",
                    false,
                    self.i18n.t("settings.auto_snap"),
                    self.i18n.t("settings.auto_snap.desc"),
                    snap_switch,
                    true,
                ),
                v3_set_row(
                    "power",
                    false,
                    self.i18n.t("settings.autostart"),
                    self.i18n.t("settings.autostart.desc"),
                    autostart_switch,
                    true,
                ),
            ]));

        // --- 6. Developer ---
        let debug_switch =
            Self::v3_switch("switch-debug", self.debug_terminal_enabled, cx, |this, _w, cx| {
                let target = !this.debug_terminal_enabled;
                this.set_debug_terminal(target, cx);
            });
        let dev_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.dev")))
            .child(v3_set_card(vec![
                v3_set_row(
                    "code",
                    false,
                    self.i18n.t("settings.dev.title"),
                    self.i18n.t("settings.dev.desc"),
                    debug_switch,
                    false,
                ),
                v3_set_row(
                    "keyboard",
                    false,
                    self.i18n.t("settings.dev.open"),
                    self.i18n.t("settings.dev.open.desc"),
                    div()
                        .id("dev-open-terminal")
                        .h(px(30.0))
                        .px(px(10.0))
                        .rounded(px(9.0))
                        .border_1()
                        .border_color(v3::line_strong())
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .line_height(px(17.25))
                        .font_weight(FontWeight(600.0))
                        .text_color(v3::accent_strong())
                        .hover(|s| s.bg(v3::surface_2()))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.set_debug_terminal(true, cx);
                            this.term_input
                                .update(cx, |state, cx| state.focus(window, cx));
                        }))
                        .child(self.i18n.t("settings.dev.btn"))
                        .into_any_element(),
                    true,
                ),
            ]));

        // --- 7. Data ---
        let db_bytes = std::fs::metadata(self.data_dir.join("tips.db"))
            .map(|meta| meta.len())
            .unwrap_or(0);
        let kb = (db_bytes / 1024).max(1).to_string();
        let storage_text = self.i18n.tf("settings.data.storage", &[("kb", &kb)]);
        let data_actions = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(7.0))
            .w_full()
            .mt(px(11.0))
            .pt(px(10.0))
            .border_t_1()
            .border_dashed()
            .border_color(v3::line())
            .child(
                div()
                    .id("data-restore")
                    .h(px(29.0))
                    .px(px(9.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(v3::line_strong())
                    .bg(v3::surface_2())
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .text_size(px(10.5))
                    .line_height(px(15.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink())
                    .hover(|s| s.bg(v3::surface()).border_color(v3::accent()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.data_error = None;
                        this.restore_dialog_open = true;
                        cx.notify();
                    }))
                    .child(action_icon("restore").size(px(15.0)))
                    .child(self.i18n.t("settings.data.restore")),
            )
            .child(
                div()
                    .id("data-backup-now")
                    .h(px(29.0))
                    .px(px(9.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(v3::line_strong())
                    .bg(v3::surface())
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .text_size(px(10.5))
                    .line_height(px(15.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink_2())
                    .hover(|s| s.bg(v3::surface_2()).text_color(v3::ink()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.run_backup(cx)
                    }))
                    .child(action_icon("tray").size(px(15.0)))
                    .child(self.i18n.t("settings.data.backup_now")),
            )
            .child(
                div()
                    .id("data-export")
                    .h(px(29.0))
                    .px(px(9.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(v3::line_strong())
                    .bg(v3::surface())
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .text_size(px(10.5))
                    .line_height(px(15.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink_2())
                    .hover(|s| s.bg(v3::surface_2()).text_color(v3::ink()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.run_export(cx)
                    }))
                    .child(action_icon("export").size(px(15.0)))
                    .child(self.i18n.t("settings.export")),
            )
            .child(div().flex_1())
            .child(
                div()
                    .font_family(v3::mono_font())
                    .text_size(px(9.0))
                    .line_height(px(13.5))
                    .font_weight(FontWeight(600.0))
                    .text_color(v3::ink_3())
                    .child(storage_text),
            );
        let mut data_card = div()
            .flex()
            .flex_col()
            .w_full()
            .p(px(12.0))
            .rounded(px(16.0))
            .bg(v3::surface())
            .border_1()
            .border_color(v3::line())
            .shadow(v3::shadow_card())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(
                        div()
                            .size(px(28.0))
                            .rounded(px(9.0))
                            .bg(v3::sage_soft())
                            .border_1()
                            .border_color(rgba(0x00000000))
                            .text_color(v3::sage_ink())
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(action_icon("lock").size(px(15.0))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .line_height(px(16.875))
                                    .font_weight(FontWeight(650.0))
                                    .text_color(v3::ink())
                                    .child(self.i18n.t("settings.data.local.title")),
                            )
                            .child(
                                div()
                                    .mt(px(1.0))
                                    .text_size(px(10.5))
                                    .line_height(px(15.225))
                                    .text_color(v3::ink_3())
                                    .child(self.i18n.t("settings.data.local.desc")),
                            ),
                    ),
            )
            .child(data_actions);
        if let Some(notice) = self.data_notice.clone() {
            data_card = data_card.child(
                div()
                    .mt(px(7.0))
                    .text_size(px(10.0))
                    .line_height(px(15.0))
                    .text_color(v3::sage_ink())
                    .child(truncate(&notice, 120)),
            );
        }
        if let Some(err) = self.data_error.clone() {
            data_card = data_card.child(
                div()
                    .mt(px(7.0))
                    .text_size(px(10.0))
                    .line_height(px(15.0))
                    .text_color(v3::danger())
                    .child(truncate(&err, 120)),
            );
        }
        let data_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.data")))
            .child(data_card);

        // --- 8. Backup schedule ---
        let startup_switch = Self::v3_switch(
            "switch-backup-startup",
            self.backup_on_startup,
            cx,
            |this, _w, cx| {
                let target = !this.backup_on_startup;
                let daily = this.backup_daily;
                this.set_backup_schedule(target, daily, cx);
            },
        );
        let daily_switch =
            Self::v3_switch("switch-backup-daily", self.backup_daily, cx, |this, _w, cx| {
                let target = !this.backup_daily;
                let startup = this.backup_on_startup;
                this.set_backup_schedule(startup, target, cx);
            });
        let backup_section = div()
            .flex()
            .flex_col()
            .w_full()
            .mb(px(15.0))
            .child(v3_group_label(self.i18n.t("settings.backup.section")))
            .child(v3_set_card(vec![
                v3_set_row(
                    "tray",
                    false,
                    self.i18n.t("settings.backup.startup"),
                    String::new(),
                    startup_switch,
                    false,
                ),
                v3_set_row(
                    "clock",
                    false,
                    self.i18n.t("settings.backup.daily"),
                    String::new(),
                    daily_switch,
                    true,
                ),
            ]));

        let about = div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .mt(px(17.0))
            .mb(px(10.0))
            .px(px(3.0))
            .text_size(px(10.0))
            .line_height(px(15.0))
            .text_color(v3::ink_3())
            .child(self.i18n.t("settings.about"));

        let scroll = div()
            .id("settings-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .scrollbar(&self.settings_scroll, ScrollbarAxis::Vertical)
            .pt(px(2.0))
            .px(px(12.0))
            .pb(px(12.0))
            .child(appearance_section)
            .child(lang_section)
            .child(reading_section)
            .child(hotkey_section)
            .child(window_section)
            .child(dev_section)
            .child(data_section)
            .child(backup_section)
            .child(about);

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .child(subhead)
            .child(scroll)
            .into_any_element()
    }

    #[cfg(feature = "gpui-component-ui")]
    fn render_v3_slider(
        &mut self,
        kind: SliderKind,
        value: u32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (min, max, step) = kind.range();
        let frac = ((value as f32 - min) / (max - min)).clamp(0.0, 1.0);
        let bounds_key = format!("__slider_{}", kind.key());
        let press_key = bounds_key.clone();
        let move_key = bounds_key.clone();
        let probe_key = bounds_key.clone();
        let bounds_rc = self.action_bar_bounds.clone();
        let probe = canvas(
            move |bounds, _, _| bounds,
            move |_b, bounds: Bounds<Pixels>, _, _| {
                bounds_rc.borrow_mut().insert(probe_key.clone(), bounds);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let make_value = move |x: f32, bounds: Bounds<Pixels>| -> u32 {
            let f = ((x - bounds.origin.x.as_f32()) / bounds.size.width.as_f32()).clamp(0.0, 1.0);
            let raw = min + f * (max - min);
            let snapped = ((raw - min) / step).round() * step + min;
            snapped.round() as u32
        };
        let apply = move |this: &mut Self, value: u32, window: &mut Window, cx: &mut Context<Self>| {
            match kind {
                SliderKind::FontSize => this.set_font_size(value, window, cx),
                SliderKind::Opacity => this.set_opacity_percent(value, cx),
            }
        };
        div()
            .id(SharedString::from(format!("v3-slider-{}", kind.key())))
            .relative()
            .w(px(104.0))
            .h(px(20.0))
            .flex_shrink_0()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let bounds = this.action_bar_bounds.borrow().get(&press_key).copied();
                    if let Some(bounds) = bounds {
                        let v = make_value(event.position.x.as_f32(), bounds);
                        apply(this, v, window, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                if event.dragging() {
                    let bounds = this.action_bar_bounds.borrow().get(&move_key).copied();
                    if let Some(bounds) = bounds {
                        let v = make_value(event.position.x.as_f32(), bounds);
                        apply(this, v, window, cx);
                    }
                }
            }))
            .child(probe)
            .child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .left_0()
                    .right_0()
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(v3::track_dim()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .left_0()
                    .w(px(104.0 * frac))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(v3::accent()),
            )
            .child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left(px((104.0 - 16.0) * frac))
                    .size(px(16.0))
                    .rounded(px(999.0))
                    .bg(v3::surface())
                    .border_2()
                    .border_color(v3::accent())
                    .shadow(v3::shadow_thumb()),
            )
            .into_any_element()
    }

    fn v3_switch(
        id: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .relative()
            .w(px(38.0))
            .h(px(22.0))
            .flex_shrink_0()
            .rounded(px(999.0))
            .cursor_pointer()
            .bg(if on { v3::accent() } else { v3::surface_3() })
            .border_1()
            .border_color(if on {
                v3::accent()
            } else {
                v3::line_strong()
            })
            .child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left(px(if on { 18.0 } else { 2.0 }))
                    .size(px(16.0))
                    .rounded(px(999.0))
                    .bg(if on { v3::accent_ink() } else { v3::surface() })
                    .shadow(v3::shadow_switch_thumb()),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                on_click(this, window, cx)
            }))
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
                    out("usage: opacity <0-100>".to_string());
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

/// Truncate already-stripped text so it fits in at most two wrapped lines and
/// ends with `…`. GPUI's `line_clamp` clips without an ellipsis, so the text is
/// measured with the window text system and trimmed to fit.
fn excerpt_to_two_lines(
    text: &str,
    font_family: &str,
    font_size: f32,
    wrap_width: f32,
    window: &Window,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let ts = window.text_system();
    let font = gpui::Font {
        family: font_family.to_string().into(),
        ..Default::default()
    };
    let color = hsla(0., 0., 0., 1.);
    let line_count = |candidate: &str| -> usize {
        let run = gpui::TextRun {
            len: candidate.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        ts.shape_text(
            candidate.to_string().into(),
            px(font_size),
            &[run],
            Some(px(wrap_width)),
            None,
        )
        .map(|lines| {
            lines
                .iter()
                .map(|line| 1 + line.wrap_boundaries.len())
                .sum()
        })
        .unwrap_or(usize::MAX)
    };
    if line_count(text) <= 2 {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = 0usize;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut candidate: String = chars[..mid].iter().collect();
        let trimmed_len = candidate.trim_end().len();
        candidate.truncate(trimmed_len);
        candidate.push('…');
        if line_count(&candidate) <= 2 {
            best = mid;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..best].iter().collect();
    let trimmed_len = out.trim_end().len();
    out.truncate(trimmed_len);
    out.push('…');
    out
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
    let dark = theme == "dark";
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    v3::set_dark(dark);
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = v3::ui_font().into();
        theme.mono_font_family = v3::mono_font().into();
        theme.radius = px(10.);
        theme.radius_lg = px(13.);
        theme.colors.background = v3::bg().into();
        theme.colors.foreground = v3::ink().into();
        theme.colors.border = v3::line().into();
        theme.colors.input = v3::line().into();
        theme.colors.muted = v3::surface_2().into();
        theme.colors.muted_foreground = v3::ink_3().into();
        theme.colors.primary = v3::accent().into();
        theme.colors.primary_foreground = v3::accent_ink().into();
        theme.colors.primary_hover = v3::accent_strong().into();
        theme.colors.primary_active = v3::accent_strong().into();
        theme.colors.accent = v3::accent().into();
        theme.colors.accent_foreground = v3::accent_ink().into();
        theme.colors.danger = v3::danger().into();
        theme.colors.danger_foreground = v3::accent_ink().into();
        theme.colors.popover = v3::surface().into();
        theme.colors.popover_foreground = v3::ink().into();
        theme.colors.list = v3::surface().into();
        theme.colors.list_hover = v3::surface_2().into();
        theme.colors.list_active = v3::accent_soft().into();
        theme.colors.list_active_border = v3::accent().into();
        theme.colors.secondary = v3::surface_2().into();
        theme.colors.secondary_foreground = v3::ink().into();
        theme.colors.button = v3::surface_2().into();
        theme.colors.button_hover = v3::surface_3().into();
        theme.colors.button_foreground = v3::ink().into();
        theme.colors.ring = v3::accent().into();
        theme.colors.caret = v3::accent().into();
        theme.colors.scrollbar_thumb = v3::line_strong().into();
        theme.colors.scrollbar_thumb_hover = v3::ink_4().into();
    });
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

/// A persisted/restored 0% opacity would leave the window completely invisible
/// with no visible controls; reset it to the default on startup or restore.
fn parse_visible_opacity_setting(raw: Option<&str>) -> u32 {
    let parsed = parse_opacity_setting(raw);
    if parsed == 0 {
        DEFAULT_OPACITY_PERCENT
    } else {
        parsed
    }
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

#[cfg(feature = "gpui-component-ui")]
fn v3_group_label(text: String) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(15.0))
        .mx(px(3.0))
        .mb(px(7.0))
        .child(div().size(px(4.0)).rounded(px(999.0)).bg(v3::accent()).opacity(0.8))
        .child(
            div()
                .text_size(px(10.0))
                .line_height(px(15.0))
                .font_weight(FontWeight(700.0))
                .text_color(v3::ink_3())
                .child(spaced_text(&text.to_uppercase(), 1.3)),
        )
        .into_any_element()
}

#[cfg(feature = "gpui-component-ui")]
fn v3_set_card(children: Vec<AnyElement>) -> AnyElement {
    let mut card = div()
        .flex()
        .flex_col()
        .w_full()
        .py(px(2.0))
        .px(px(12.0))
        .rounded(px(16.0))
        .bg(v3::surface())
        .border_1()
        .border_color(v3::line())
        .shadow(v3::shadow_card());
    for child in children {
        card = card.child(child);
    }
    card.into_any_element()
}

#[cfg(feature = "gpui-component-ui")]
fn v3_set_row(
    icon: &str,
    sage_tone: bool,
    title: String,
    desc: String,
    control: AnyElement,
    divider: bool,
) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(9.0))
        .w_full()
        .py(px(11.0));
    if divider {
        row = row.border_t_1().border_color(v3::line());
    }
    let mut text_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .child(
            div()
                .text_size(px(12.5))
                .line_height(px(16.875))
                .font_weight(FontWeight(650.0))
                .text_color(v3::ink())
                .child(title),
        );
    if !desc.is_empty() {
        text_col = text_col.child(
            div()
                .mt(px(1.0))
                .text_size(px(10.5))
                .line_height(px(15.225))
                .text_color(v3::ink_3())
                .child(desc),
        );
    }
    row.child(
        div()
            .size(px(28.0))
            .rounded(px(9.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(if sage_tone {
                v3::sage_soft()
            } else {
                v3::surface_2()
            })
            .border_1()
            .border_color(if sage_tone {
                rgba(0x00000000)
            } else {
                v3::line()
            })
            .text_color(if sage_tone {
                v3::sage_ink()
            } else {
                v3::ink_2()
            })
            .child(action_icon(icon).size(px(15.0))),
    )
    .child(text_col)
    .child(control)
    .into_any_element()
}

fn ring_arc(center: gpui::Point<Pixels>, r: f32, start: f32, sweep: f32) -> Option<Path> {
    let mut builder = PathBuilder::stroke(px(3.4)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: 3.4,
        line_cap: LineCap::Round,
        ..Default::default()
    }));
    let point_at = |angle: f32| {
        point(
            center.x + px(r * angle.sin()),
            center.y - px(r * angle.cos()),
        )
    };
    builder.move_to(point_at(start));
    let mut remaining = sweep;
    let mut angle = start;
    while remaining > 0.0001 {
        let step = remaining.min(std::f32::consts::PI);
        let next = angle + step;
        builder.arc_to(point(px(r), px(r)), px(0.0), false, true, point_at(next));
        angle = next;
        remaining -= step;
    }
    builder.build().ok()
}

fn extract_markdown_images(body: &str) -> Vec<(String, String)> {
    let mut images = Vec::new();
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'!' && bytes[i + 1] == b'[' {
            let alt_start = i + 2;
            let Some(rel_alt_end) = body[alt_start..].find(']') else {
                break;
            };
            let alt_end = alt_start + rel_alt_end;
            if alt_end + 1 < bytes.len() && bytes[alt_end + 1] == b'(' {
                if let Some(rel_close) = body[alt_end + 2..].find(')') {
                    let src_start = alt_end + 2;
                    let src_end = src_start + rel_close;
                    images.push((body[alt_start..alt_end].to_string(), body[src_start..src_end].to_string()));
                    i = src_end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    images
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

fn remove_markdown_image_at(body: &str, index: usize) -> Option<String> {
    let mut seen = 0usize;
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'!' && bytes[i + 1] == b'[' {
            let start = i;
            let Some(rel_end) = body[i..].find(']') else {
                break;
            };
            let alt_end = i + rel_end;
            if alt_end + 1 < bytes.len() && bytes[alt_end + 1] == b'(' {
                if let Some(rel_close) = body[alt_end + 1..].find(')') {
                    let end = alt_end + 1 + rel_close + 1;
                    if seen == index {
                        let mut rest = String::new();
                        rest.push_str(&body[..start]);
                        rest.push_str(&body[end..]);
                        // Collapse the blank line left behind by a removed image line.
                        let cleaned = rest
                            .lines()
                            .filter(|line| !line.trim().is_empty() || true)
                            .collect::<Vec<_>>()
                            .join("\n");
                        return Some(cleaned);
                    }
                    seen += 1;
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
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
        assert_eq!(normalize_opacity(0), 0);
        assert_eq!(normalize_opacity(2), 0);
        assert_eq!(normalize_opacity(3), 5);
        assert_eq!(normalize_opacity(72), 70);
        assert_eq!(normalize_opacity(73), 75);
        assert_eq!(normalize_opacity(75), 75);
        assert_eq!(normalize_opacity(120), 100);
        assert_eq!(parse_opacity_setting(None), 100);
        assert_eq!(parse_opacity_setting(Some("0")), 0);
        assert_eq!(parse_opacity_setting(Some("70")), 70);
        assert_eq!(parse_opacity_setting(Some("bad")), 100);
        assert_eq!(parse_visible_opacity_setting(Some("0")), 100);
        assert_eq!(parse_visible_opacity_setting(Some("5")), 5);
        assert_eq!(parse_visible_opacity_setting(None), 100);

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
            tag: String::new(),
            variant: "default".to_string(),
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
