//! System tray via `tray-icon` 0.28 with the `ksni` D-Bus backend.
//!
//! The ksni backend runs its D-Bus service on a worker thread and does not
//! require a GTK main loop, avoiding a conflict with GPUI's X11 event loop.
//! Menu items are kept alive on `TrayHandle` so labels and tooltip can be
//! refreshed in place when the UI language changes.

use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use tips_core::i18n::I18n;

pub const MENU_SHOW_ID: &str = "tips.show";
pub const MENU_NEW_NOTE_ID: &str = "tips.new_note";
pub const MENU_TODOS_ID: &str = "tips.todos";
pub const MENU_SETTINGS_ID: &str = "tips.settings";
pub const MENU_QUIT_ID: &str = "tips.quit";

pub struct TrayHandle {
    inner: TrayIcon,
    show: MenuItem,
    new_note: MenuItem,
    todos: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
}

impl TrayHandle {
    /// Refresh all menu labels and the tooltip for the given locale.
    pub fn refresh_labels(&mut self, i18n: &I18n) -> Result<(), String> {
        self.show.set_text(i18n.t("tray.menu.show"));
        self.new_note.set_text(i18n.t("tray.menu.new_note"));
        self.todos.set_text(i18n.t("tray.menu.todos"));
        self.settings.set_text(i18n.t("tray.menu.settings"));
        self.quit.set_text(i18n.t("tray.menu.quit"));
        self.inner
            .set_tooltip(Some(i18n.t("tray.tooltip")))
            .map_err(|err| format!("{err}"))?;
        Ok(())
    }

    /// Current labels in menu order (for reports and diagnostics).
    pub fn labels(&self) -> Vec<String> {
        vec![
            self.show.text(),
            self.new_note.text(),
            self.todos.text(),
            self.settings.text(),
            self.quit.text(),
        ]
    }
}

/// Create the tray icon. Any failure is returned as the raw backend error so
/// the M0 report can preserve it verbatim.
pub fn create_tray(i18n: &I18n) -> Result<TrayHandle, String> {
    let icon = build_icon().map_err(|err| format!("building tray icon: {err}"))?;

    let menu = Menu::new();
    let show = MenuItem::with_id(MENU_SHOW_ID, i18n.t("tray.menu.show"), true, None);
    let new_note = MenuItem::with_id(MENU_NEW_NOTE_ID, i18n.t("tray.menu.new_note"), true, None);
    let todos = MenuItem::with_id(MENU_TODOS_ID, i18n.t("tray.menu.todos"), true, None);
    let settings = MenuItem::with_id(MENU_SETTINGS_ID, i18n.t("tray.menu.settings"), true, None);
    let separator = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id(MENU_QUIT_ID, i18n.t("tray.menu.quit"), true, None);
    menu.append_items(&[&show, &new_note, &todos, &settings, &separator, &quit])
        .map_err(|err| format!("building tray menu: {err}"))?;

    let tray = TrayIconBuilder::new()
        .with_id("tips-m0")
        .with_tooltip(i18n.t("tray.tooltip"))
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .build()
        .map_err(|err| format!("{err}"))?;

    Ok(TrayHandle {
        inner: tray,
        show,
        new_note,
        todos,
        settings,
        quit,
    })
}

fn build_icon() -> Result<Icon, String> {
    let size = 32u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            // Rounded blue square with a white "T"-like center dot.
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let rounded = dx.abs().max(dy.abs()) <= 13.0
                && (dx.abs() + dy.abs() <= 26.0);
            if !rounded {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else if dx.abs() <= 1.5 && dy >= -7.0 && dy <= 7.0
                || dy.abs() <= 1.5 && dy.abs() <= 1.5 && dx >= -7.0 && dx <= 7.0
            {
                rgba.extend_from_slice(&[250, 250, 255, 255]);
            } else {
                rgba.extend_from_slice(&[37, 99, 235, 255]);
            }
        }
    }
    Icon::from_rgba(rgba, size, size).map_err(|err| format!("{err}"))
}
