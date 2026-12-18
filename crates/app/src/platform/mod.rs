//! Platform-specific window chrome (borderless + always-on-top) and window
//! movement via `raw-window-handle`.
//!
//! GPUI 0.3.0 exposes `HasWindowHandle` on `Window`; the OS calls needed for
//! borderless / topmost / programmatic placement are not part of GPUI's public
//! API, so they live here behind a small shared interface.

use anyhow::Result;
use gpui::{Bounds, Pixels, Window};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[derive(Debug, Clone)]
pub struct ChromeInfo {
    pub platform: &'static str,
    pub raw_handle: Option<String>,
    pub borderless_applied: bool,
    pub always_on_top_applied: bool,
}

pub fn apply_borderless_and_topmost(window: &Window) -> Result<ChromeInfo> {
    #[cfg(target_os = "linux")]
    {
        linux::apply_borderless_and_topmost(window)
    }
    #[cfg(target_os = "windows")]
    {
        windows::apply_borderless_and_topmost(window)
    }
    #[cfg(target_os = "macos")]
    {
        macos::apply_borderless_and_topmost(window)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = window;
        anyhow::bail!("unsupported platform")
    }
}

/// Request borderless chrome without touching stacking order (used for the
/// peer window that acts as a snapping target).
pub fn apply_borderless(window: &Window) -> Result<ChromeInfo> {
    #[cfg(target_os = "linux")]
    {
        linux::apply_borderless(window)
    }
    #[cfg(target_os = "windows")]
    {
        windows::apply_borderless(window)
    }
    #[cfg(target_os = "macos")]
    {
        macos::apply_borderless(window)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = window;
        anyhow::bail!("unsupported platform")
    }
}

/// Show, raise and focus the main window. When `pinned` is true the window
/// stays in the topmost band; otherwise topmost is cleared before activation.
pub fn show_and_focus(window: &Window, pinned: bool) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::show_and_focus(window, pinned)
    }
    #[cfg(target_os = "windows")]
    {
        windows::show_and_focus(window, pinned)
    }
    #[cfg(target_os = "macos")]
    {
        macos::show_and_focus(window, pinned)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (window, pinned);
        anyhow::bail!("unsupported platform")
    }
}

/// Toggle always-on-top at runtime (tray / settings / header pin / terminal).
pub fn set_always_on_top(window: &Window, enabled: bool) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::set_topmost(window, enabled)
    }
    #[cfg(target_os = "windows")]
    {
        windows::set_topmost(window, enabled)
    }
    #[cfg(target_os = "macos")]
    {
        macos::set_topmost(window, enabled)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (window, enabled);
        anyhow::bail!("unsupported platform")
    }
}

/// Move a window to `bounds.origin` (logical pixels). Size is left unchanged.
pub fn move_window(window: &Window, bounds: Bounds<Pixels>) -> Result<()> {
    let scale = window.scale_factor();
    let x = (bounds.origin.x.as_f32() * scale).round() as i32;
    let y = (bounds.origin.y.as_f32() * scale).round() as i32;
    #[cfg(target_os = "linux")]
    {
        linux::move_window(window, x, y)
    }
    #[cfg(target_os = "windows")]
    {
        windows::move_window(window, x, y)
    }
    #[cfg(target_os = "macos")]
    {
        macos::move_window(window, bounds)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (window, x, y);
        anyhow::bail!("unsupported platform")
    }
}
