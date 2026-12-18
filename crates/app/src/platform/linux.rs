//! Linux (X11) window chrome via x11rb + `raw-window-handle`.
//!
//! Wayland is handled separately by `WindowKind::LayerShell` (see docs); this
//! module intentionally targets X11 where EWMH `_NET_WM_STATE_ABOVE` and
//! `_MOTIF_WM_HINTS` are available.

use anyhow::{Context, Result, bail};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ClientMessageData, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask,
    PropMode, StackMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::ChromeInfo;

fn x11_window(window: &Window) -> Result<u32> {
    // `Window` has an inherent `window_handle()` returning GPUI's
    // `AnyWindowHandle`, so call the raw-window-handle trait method explicitly.
    let handle = HasWindowHandle::window_handle(window)
        .map_err(|err| anyhow::anyhow!("GPUI Window did not provide a raw window handle: {err}"))?;
    match handle.as_raw() {
        RawWindowHandle::Xcb(h) => Ok(h.window.get()),
        RawWindowHandle::Xlib(h) => Ok(h.window as u32),
        other => bail!("unsupported raw window handle on Linux: {other:?}"),
    }
}

fn connect() -> Result<(RustConnection, usize)> {
    RustConnection::connect(None).context("connecting to X11 display via x11rb")
}

fn intern(conn: &RustConnection, name: &str) -> Result<u32> {
    Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

fn set_borderless(conn: &RustConnection, xid: u32) -> Result<()> {
    let motif_hints = intern(conn, "_MOTIF_WM_HINTS")?;
    // flags = MWM_HINTS_DECORATIONS (1 << 1), functions = 0, decorations = 0.
    let hints: [u32; 5] = [1 << 1, 0, 0, 0, 0];
    conn.change_property32(
        PropMode::REPLACE,
        xid,
        motif_hints,
        motif_hints,
        &hints,
    )?
    .check()?;
    Ok(())
}

fn set_above(conn: &RustConnection, screen_num: usize, xid: u32, enabled: bool) -> Result<()> {
    let root = conn.setup().roots[screen_num].root;
    let net_wm_state = intern(conn, "_NET_WM_STATE")?;
    let above = intern(conn, "_NET_WM_STATE_ABOVE")?;
    // EWMH _NET_WM_STATE client message: action=1 (ADD) or 0 (REMOVE),
    // property 1=ABOVE, property 2=0, source indication=1 (normal app).
    let action = if enabled { 1u32 } else { 0u32 };
    let data = ClientMessageData::from([action, above, 0, 1, 0]);
    let event = ClientMessageEvent::new(32, xid, net_wm_state, data);
    // Only send the EWMH client message; the window manager is responsible
    // for updating _NET_WM_STATE, which lets us verify it actually accepted
    // the request instead of reading back a property we wrote ourselves.
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}

pub fn apply_borderless_and_topmost(window: &Window) -> Result<ChromeInfo> {
    let xid = x11_window(window)?;
    let (conn, screen_num) = connect()?;
    set_borderless(&conn, xid).context("setting _MOTIF_WM_HINTS for borderless window")?;
    set_above(&conn, screen_num, xid, true).context("requesting _NET_WM_STATE_ABOVE")?;
    conn.flush().ok();
    conn.sync().ok();
    Ok(ChromeInfo {
        platform: "linux-x11",
        raw_handle: Some(format!("x11:0x{xid:x}")),
        borderless_applied: true,
        always_on_top_applied: true,
    })
}

pub fn apply_borderless(window: &Window) -> Result<ChromeInfo> {
    let xid = x11_window(window)?;
    let (conn, _) = connect()?;
    set_borderless(&conn, xid).context("setting _MOTIF_WM_HINTS for borderless window")?;
    conn.flush().ok();
    conn.sync().ok();
    Ok(ChromeInfo {
        platform: "linux-x11",
        raw_handle: Some(format!("x11:0x{xid:x}")),
        borderless_applied: true,
        always_on_top_applied: false,
    })
}

/// Add or remove the EWMH `_NET_WM_STATE_ABOVE` hint at runtime.
pub fn set_topmost(window: &Window, enabled: bool) -> Result<()> {
    let xid = x11_window(window)?;
    let (conn, screen_num) = connect()?;
    set_above(&conn, screen_num, xid, enabled).with_context(|| {
        if enabled {
            "requesting _NET_WM_STATE_ABOVE".to_string()
        } else {
            "clearing _NET_WM_STATE_ABOVE".to_string()
        }
    })?;
    conn.flush().ok();
    conn.sync().ok();
    Ok(())
}

pub fn show_and_focus(window: &Window, pinned: bool) -> Result<()> {
    let xid = x11_window(window)?;
    let (conn, screen_num) = connect()?;
    let root = conn.setup().roots[screen_num].root;
    // Re-assert borderless chrome, keep/restore always-on-top only when the
    // user has pinned the window, raise it, then ask the WM to activate it.
    set_borderless(&conn, xid).context("re-applying _MOTIF_WM_HINTS")?;
    if pinned {
        set_above(&conn, screen_num, xid, true).context("re-applying _NET_WM_STATE_ABOVE")?;
    }
    // Restore the window if it was minimized before raising and activating it.
    conn.map_window(xid)?
        .check()
        .context("mapping X11 window")?;
    let aux = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
    conn.configure_window(xid, &aux)?
        .check()
        .context("raising X11 window")?;
    let net_active_window = intern(&conn, "_NET_ACTIVE_WINDOW")?;
    // EWMH: source indication=1 (application), timestamp=CurrentTime.
    let data = ClientMessageData::from([1u32, 0, 0, 0, 0]);
    let event = ClientMessageEvent::new(32, xid, net_active_window, data);
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()
    .context("sending _NET_ACTIVE_WINDOW")?;
    conn.flush().ok();
    conn.sync().ok();
    Ok(())
}

pub fn move_window(window: &Window, x: i32, y: i32) -> Result<()> {
    let xid = x11_window(window)?;
    let (conn, _) = connect()?;
    let aux = ConfigureWindowAux::new().x(x).y(y);
    conn.configure_window(xid, &aux)?
        .check()
        .with_context(|| format!("X11 ConfigureWindow failed for x={x}, y={y}"))?;
    conn.flush().ok();
    conn.sync().ok();
    Ok(())
}
