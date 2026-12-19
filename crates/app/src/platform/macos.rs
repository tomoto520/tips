//! macOS window chrome via AppKit (requires real-machine verification).

use anyhow::{Result, bail};
use gpui::{Bounds, Pixels, Window};
use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_foundation::NSPoint;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::ChromeInfo;

// NSWindowLevel values (AppKit).
const NSNORMAL_WINDOW_LEVEL: i64 = 0;
const NSFLOATING_WINDOW_LEVEL: i64 = 3;

fn ns_window(window: &Window) -> Result<*mut AnyObject> {
    let handle = HasWindowHandle::window_handle(window)
        .map_err(|err| anyhow::anyhow!("GPUI Window did not provide a raw window handle: {err}"))?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(h) => {
            let ns_view = h.ns_view.as_ptr() as *mut AnyObject;
            let ns_window: *mut AnyObject = unsafe { msg_send![ns_view, window] };
            if ns_window.is_null() {
                bail!("NSView has no NSWindow yet");
            }
            Ok(ns_window)
        }
        other => bail!("unsupported raw window handle on macOS: {other:?}"),
    }
}

fn apply(window: &Window, floating: bool) -> Result<ChromeInfo> {
    let ns_window = ns_window(window)?;
    unsafe {
        // Borderless: clear titled/closable/miniaturizable/resizable.
        // NSWindowStyleMask: titled=1, closable=2, miniaturizable=4, resizable=8.
        let style: u64 = msg_send![ns_window, styleMask];
        let borderless = style & !(1 | 2 | 4 | 8);
        let _: () = msg_send![ns_window, setStyleMask: borderless];
        let _: () = msg_send![ns_window, setHasShadow: false];
        let level = if floating {
            NSFLOATING_WINDOW_LEVEL
        } else {
            NSNORMAL_WINDOW_LEVEL
        };
        let _: () = msg_send![ns_window, setLevel: level];
    }
    Ok(ChromeInfo {
        platform: "macos",
        raw_handle: Some(format!("nswindow:{ns_window:p}")),
        borderless_applied: true,
        always_on_top_applied: floating,
    })
}

pub fn apply_borderless(window: &Window) -> Result<ChromeInfo> {
    apply(window, false)
}

pub fn apply_borderless_and_topmost(window: &Window) -> Result<ChromeInfo> {
    apply(window, true)
}

/// Toggle the floating window level at runtime.
pub fn set_topmost(window: &Window, enabled: bool) -> Result<()> {
    let ns_window = ns_window(window)?;
    let level = if enabled {
        NSFLOATING_WINDOW_LEVEL
    } else {
        NSNORMAL_WINDOW_LEVEL
    };
    unsafe {
        let _: () = msg_send![ns_window, setLevel: level];
    }
    Ok(())
}

pub fn show_and_focus(window: &Window, pinned: bool) -> Result<()> {
    let ns_window = ns_window(window)?;
    unsafe {
        let nil = std::ptr::null_mut::<AnyObject>();
        let _: () = msg_send![ns_window, makeKeyAndOrderFront: nil];
        let _: () = msg_send![ns_window, orderFrontRegardless];
        let level = if pinned {
            NSFLOATING_WINDOW_LEVEL
        } else {
            NSNORMAL_WINDOW_LEVEL
        };
        let _: () = msg_send![ns_window, setLevel: level];
    }
    Ok(())
}

pub fn move_window(window: &Window, bounds: Bounds<Pixels>) -> Result<()> {
    let ns_window = ns_window(window)?;
    let scale = window.scale_factor();
    // NSWindow origin is bottom-left in screen coordinates; AppKit level
    // conversions need on-device validation. We set the frame origin directly
    // for the prototype and document the coordinate-system caveat.
    let x = bounds.origin.x.as_f32() as f64 * scale as f64;
    let y = bounds.origin.y.as_f32() as f64 * scale as f64;
    unsafe {
        let _: () = msg_send![ns_window, setFrameOrigin: NSPoint::new(x, y)];
    }
    Ok(())
}
