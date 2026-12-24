use gpui::Window;

#[cfg(windows)]
pub fn hwnd_from_window(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
pub fn hwnd_from_window(_window: &Window) -> Option<isize> {
    None
}

/// Turns the GPUI window into a non-activating tool window that stays out of
/// the taskbar and Alt+Tab, and pins it to the top.
#[cfg(windows)]
pub fn configure_bar_window(window: &Window) -> Option<isize> {
    use std::ffi::c_void;

    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };

    let hwnd = hwnd_from_window(window)?;
    unsafe {
        let hwnd = hwnd as *mut c_void;
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = ((current as u32) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST)
            & !WS_EX_APPWINDOW;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style as isize);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
        );
    }
    Some(hwnd)
}

#[cfg(not(windows))]
pub fn configure_bar_window(_window: &Window) -> Option<isize> {
    None
}

/// Places the bar above the taskbar at the bottom-right corner of its monitor's
/// work area. Logical sizes are scaled by the window's DPI scale factor.
#[cfg(windows)]
pub fn position_bar_window(
    hwnd: isize,
    logical_width: f32,
    logical_height: f32,
    scale: f32,
    transparent_inset: f32,
    margin_right: f32,
    margin_bottom: f32,
) {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SetWindowPos,
    };

    unsafe {
        let hwnd = hwnd as *mut c_void;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let work: RECT = info.rcWork;
        let width = (logical_width * scale).round() as i32;
        let height = (logical_height * scale).round() as i32;
        let inset = (transparent_inset * scale).round() as i32;
        let right_margin = (margin_right * scale).round() as i32;
        let bottom_margin = (margin_bottom * scale).round() as i32;
        let mut x = work.right - width + inset - right_margin;
        let mut y = work.bottom - height + inset - bottom_margin;
        if x < work.left {
            x = work.left;
        }
        if y < work.top {
            y = work.top;
        }
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

#[cfg(not(windows))]
pub fn position_bar_window(
    _hwnd: isize,
    _logical_width: f32,
    _logical_height: f32,
    _scale: f32,
    _transparent_inset: f32,
    _margin_right: f32,
    _margin_bottom: f32,
) {
}
