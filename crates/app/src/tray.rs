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
pub const MENU_QUICK_NOTE_ID: &str = "tips.quick_note";
pub const MENU_QUICK_TODO_ID: &str = "tips.quick_todo";
pub const MENU_PIN_ID: &str = "tips.pin";
pub const MENU_SETTINGS_ID: &str = "tips.settings";
pub const MENU_DEBUG_ID: &str = "tips.debug_terminal";
pub const MENU_QUIT_ID: &str = "tips.quit";

pub struct TrayHandle {
    inner: TrayIcon,
    show: MenuItem,
    quick_note: MenuItem,
    quick_todo: MenuItem,
    pin: MenuItem,
    settings: MenuItem,
    debug: MenuItem,
    quit: MenuItem,
    pinned: bool,
}

impl TrayHandle {
    /// Refresh all menu labels and the tooltip for the given locale.
    pub fn refresh_labels(&mut self, i18n: &I18n) -> Result<(), String> {
        self.show.set_text(i18n.t("tray.menu.show"));
        self.quick_note.set_text(i18n.t("tray.menu.quick_note"));
        self.quick_todo.set_text(i18n.t("tray.menu.quick_todo"));
        self.pin.set_text(i18n.t(if self.pinned {
            "tray.menu.pin_off"
        } else {
            "tray.menu.pin_on"
        }));
        self.settings.set_text(i18n.t("tray.menu.settings"));
        self.debug.set_text(i18n.t("tray.menu.debug"));
        self.quit.set_text(i18n.t("tray.menu.quit"));
        self.inner
            .set_tooltip(Some(i18n.t("tray.tooltip")))
            .map_err(|err| format!("{err}"))?;
        Ok(())
    }

    /// Update the Pin/Unpin label after the window pin state changes.
    pub fn set_pinned_label(&mut self, i18n: &I18n, pinned: bool) {
        self.pinned = pinned;
        self.pin.set_text(i18n.t(if pinned {
            "tray.menu.pin_off"
        } else {
            "tray.menu.pin_on"
        }));
    }

    /// Current labels in menu order (for reports and diagnostics).
    pub fn labels(&self) -> Vec<String> {
        vec![
            self.show.text(),
            self.quick_note.text(),
            self.quick_todo.text(),
            self.pin.text(),
            self.settings.text(),
            self.debug.text(),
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
    let quick_note = MenuItem::with_id(
        MENU_QUICK_NOTE_ID,
        i18n.t("tray.menu.quick_note"),
        true,
        None,
    );
    let quick_todo = MenuItem::with_id(
        MENU_QUICK_TODO_ID,
        i18n.t("tray.menu.quick_todo"),
        true,
        None,
    );
    let pin = MenuItem::with_id(MENU_PIN_ID, i18n.t("tray.menu.pin_off"), true, None);
    let settings = MenuItem::with_id(MENU_SETTINGS_ID, i18n.t("tray.menu.settings"), true, None);
    let debug = MenuItem::with_id(MENU_DEBUG_ID, i18n.t("tray.menu.debug"), true, None);
    let separator = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id(MENU_QUIT_ID, i18n.t("tray.menu.quit"), true, None);
    menu.append_items(&[
        &show,
        &quick_note,
        &quick_todo,
        &pin,
        &settings,
        &debug,
        &separator,
        &quit,
    ])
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
        quick_note,
        quick_todo,
        pin,
        settings,
        debug,
        quit,
        pinned: true,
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
