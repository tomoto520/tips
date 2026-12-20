//! Windows window chrome via Win32 APIs (requires real-machine verification).

use anyhow::{Result, bail};
use gpui::{ResizeEdge, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SW_RESTORE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_BORDER, WS_CAPTION, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

use super::{ChromeInfo, nc_lparam, resize_hit_test_code};

fn hwnd(window: &Window) -> Result<isize> {
    let handle = HasWindowHandle::window_handle(window)
        .map_err(|err| anyhow::anyhow!("GPUI Window did not provide a raw window handle: {err}"))?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as isize),
        other => bail!("unsupported raw window handle on Windows: {other:?}"),
    }
}

pub fn apply_borderless(window: &Window) -> Result<ChromeInfo> {
    let hwnd = hwnd(window)?;
    unsafe {
        let style = GetWindowLongPtrW(hwnd as _, GWL_STYLE);
        let borderless_style = (style
            & !((WS_CAPTION
                | WS_THICKFRAME
                | WS_BORDER
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX) as isize))
            | WS_POPUP as isize;
        SetWindowLongPtrW(hwnd as _, GWL_STYLE, borderless_style);
        SetWindowPos(
            hwnd as _,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        );
    }
    Ok(ChromeInfo {
        platform: "windows",
        raw_handle: Some(format!("hwnd:0x{hwnd:x}")),
        borderless_applied: true,
        always_on_top_applied: false,
    })
}

pub fn apply_borderless_and_topmost(window: &Window) -> Result<ChromeInfo> {
    let mut info = apply_borderless(window)?;
    let hwnd = hwnd(window)?;
    unsafe {
        let ok = SetWindowPos(
            hwnd as _,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if ok == 0 {
            bail!("SetWindowPos(HWND_TOPMOST) failed");
        }
    }
    info.always_on_top_applied = true;
    Ok(info)
}

/// Toggle the topmost z-order band at runtime.
pub fn set_topmost(window: &Window, enabled: bool) -> Result<()> {
    let hwnd = hwnd(window)?;
    unsafe {
        let insert_after = if enabled {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let ok = SetWindowPos(
            hwnd as _,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if ok == 0 {
            bail!("SetWindowPos topmost toggle failed");
        }
    }
    Ok(())
}

pub fn show_and_focus(window: &Window, pinned: bool) -> Result<()> {
    let hwnd = hwnd(window)?;
    unsafe {
        ShowWindow(hwnd as _, SW_RESTORE);
        let insert_after = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let ok = SetWindowPos(
            hwnd as _,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        if ok == 0 {
            bail!("SetWindowPos failed while waking window");
        }
        SetForegroundWindow(hwnd as _);
    }
    Ok(())
}

/// Start a native window move loop from a custom titlebar drag area.
///
/// GPUI's `PlatformWindow::start_window_move` is a no-op on Windows; mirror
/// the standard Win32 recipe: release the client mouse capture, then send
/// `WM_NCLBUTTONDOWN` with `HTCAPTION` so `DefWindowProcW` runs the OS move
/// loop (including snap, multi-monitor and DPI transitions). `GetCursorPos`
/// returns physical screen pixels, which is exactly the coordinate space
/// `WM_NCLBUTTONDOWN` expects, so no logical->physical scaling is applied.
pub fn start_window_drag(window: &Window) -> Result<()> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, HTCAPTION, SendMessageW, WM_NCLBUTTONDOWN,
    };

    let hwnd = hwnd(window)?;
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 {
            bail!("GetCursorPos failed before window drag");
        }
        let _ = ReleaseCapture();
        SendMessageW(
            hwnd as _,
            WM_NCLBUTTONDOWN,
            HTCAPTION as usize,
            nc_lparam(pt.x, pt.y),
        );
    }
    Ok(())
}

/// Start a native 8-direction window resize loop from a custom edge handle.
///
/// GPUI's `PlatformWindow::start_window_resize` is a no-op on Windows; mirror
/// the drag recipe and send `WM_NCLBUTTONDOWN` with the matching `HT*` code so
/// `DefWindowProcW` runs the OS resize loop (with minimum-size and DPI
/// constraints applied by the window manager).
pub fn start_window_resize(window: &Window, edge: ResizeEdge) -> Result<()> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, SendMessageW, WM_NCLBUTTONDOWN,
    };

    let hwnd = hwnd(window)?;
    let hit_test = resize_hit_test_code(edge);
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 {
            bail!("GetCursorPos failed before window resize");
        }
        let _ = ReleaseCapture();
        SendMessageW(
            hwnd as _,
            WM_NCLBUTTONDOWN,
            hit_test as usize,
            nc_lparam(pt.x, pt.y),
        );
    }
    Ok(())
}

pub fn move_window(window: &Window, x: i32, y: i32) -> Result<()> {
    let hwnd = hwnd(window)?;
    unsafe {
        let ok = SetWindowPos(
            hwnd as _,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
        );
        if ok == 0 {
            bail!("SetWindowPos move failed for x={x}, y={y}");
        }
    }
    Ok(())
}
