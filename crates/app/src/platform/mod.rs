//! Platform-specific window chrome (borderless + always-on-top) and window
//! movement via `raw-window-handle`.
//!
//! GPUI 0.3.0 exposes `HasWindowHandle` on `Window`; the OS calls needed for
//! borderless / topmost / programmatic placement are not part of GPUI's public
//! API, so they live here behind a small shared interface.

use anyhow::Result;
use gpui::{Bounds, Pixels, ResizeEdge, Window};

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

/// Begin an interactive window move from a custom drag region.
///
/// GPUI 0.3.0's `Window::start_window_move()` is implemented for X11/Wayland
/// and macOS, but `gpui_platform_windows` inherits the trait's empty default
/// implementation (a no-op). Windows therefore goes through Win32
/// `ReleaseCapture` + `WM_NCLBUTTONDOWN`/`HTCAPTION` directly.
pub fn start_window_drag(window: &Window) -> Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        window.start_window_move();
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        windows::start_window_drag(window)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = window;
        anyhow::bail!("unsupported platform")
    }
}

/// Begin an interactive window resize from a custom edge/corner handle.
///
/// GPUI 0.3.0 implements `start_window_resize` for X11/Wayland and macOS, but
/// `gpui_platform_windows` inherits the trait's empty default implementation
/// (a no-op). Windows therefore goes through Win32
/// `ReleaseCapture` + `WM_NCLBUTTONDOWN` with the matching `HT*` hit-test code.
pub fn start_window_resize(window: &Window, edge: ResizeEdge) -> Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        window.start_window_resize(edge);
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        windows::start_window_resize(window, edge)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = (window, edge);
        anyhow::bail!("unsupported platform")
    }
}

/// Map a GPUI resize edge to the Win32 `HT*` hit-test code expected by
/// `WM_NCLBUTTONDOWN`. Values match `winuser.h`:
/// HTLEFT=10, HTRIGHT=11, HTTOP=12, HTTOPLEFT=13, HTTOPRIGHT=14,
/// HTBOTTOM=15, HTBOTTOMLEFT=16, HTBOTTOMRIGHT=17.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn resize_hit_test_code(edge: ResizeEdge) -> i32 {
    match edge {
        ResizeEdge::Left => 10,
        ResizeEdge::Right => 11,
        ResizeEdge::Top => 12,
        ResizeEdge::TopLeft => 13,
        ResizeEdge::TopRight => 14,
        ResizeEdge::Bottom => 15,
        ResizeEdge::BottomLeft => 16,
        ResizeEdge::BottomRight => 17,
    }
}

/// Pack physical screen coordinates into the LPARAM expected by
/// `WM_NCLBUTTONDOWN` / `WM_NCHITTEST` (low word = x, high word = y).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn nc_lparam(x: i32, y: i32) -> isize {
    (((y as u16 as usize) << 16) | (x as u16 as usize)) as isize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nc_lparam_packs_physical_screen_coordinates() {
        assert_eq!(nc_lparam(100, 200), (200 << 16) | 100);
        // Negative multi-monitor coordinates keep their low 16-bit two's complement.
        let packed = nc_lparam(-10, -20) as usize;
        assert_eq!(packed & 0xffff, 0xfff6);
        assert_eq!((packed >> 16) & 0xffff, 0xffec);
    }

    #[test]
    fn resize_hit_test_codes_cover_all_eight_directions() {
        let cases = [
            (ResizeEdge::Left, 10),
            (ResizeEdge::Right, 11),
            (ResizeEdge::Top, 12),
            (ResizeEdge::TopLeft, 13),
            (ResizeEdge::TopRight, 14),
            (ResizeEdge::Bottom, 15),
            (ResizeEdge::BottomLeft, 16),
            (ResizeEdge::BottomRight, 17),
        ];
        let mut seen = std::collections::BTreeSet::new();
        for (edge, expected) in cases {
            assert_eq!(resize_hit_test_code(edge), expected, "edge={edge:?}");
            assert!(seen.insert(expected), "duplicate HT code {expected}");
        }
        assert_eq!(seen.len(), 8);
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
