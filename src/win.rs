use crate::layout::Rect;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, RECT};
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetMessageW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, MessageBoxW, MSG,
    PostQuitMessage, SetWindowPos, ShowWindow, GWL_EXSTYLE, MB_ICONINFORMATION, MB_OK,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE, WM_HOTKEY, WS_EX_TOOLWINDOW,
};

const EXTENDED_FRAME_BOUNDS: u32 = 9;
const PER_MONITOR_AWARE_V2: isize = -4;
const MIN_SANE_BORDER: i32 = 64;

pub const HOTKEY_MODIFIERS: u32 = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn dpi_aware() {
    unsafe {
        SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2);
    }
}

pub fn single_instance() -> bool {
    let name = wide("Local\\duosnap-singleton");
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle == 0 {
            return true;
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

pub fn process_id() -> u32 {
    unsafe { GetCurrentProcessId() }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() }
}

pub fn is_window(h: isize) -> bool {
    h != 0 && unsafe { IsWindow(h) != 0 }
}

pub fn is_candidate(h: isize) -> bool {
    if !is_window(h) {
        return false;
    }
    unsafe {
        if IsWindowVisible(h) == 0 {
            return false;
        }
        if GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if style & WS_EX_TOOLWINDOW != 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == process_id() {
            return false;
        }
    }
    true
}

fn raw_rect(h: isize) -> Option<Rect> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 {
            return None;
        }
        Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
    }
}

fn visible_rect(h: isize) -> Option<Rect> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        let ok = DwmGetWindowAttribute(
            h,
            EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        );
        if ok != 0 || r.right <= r.left || r.bottom <= r.top {
            return raw_rect(h);
        }
        Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
    }
}

pub fn window_rect(h: isize) -> Option<Rect> {
    visible_rect(h)
}

fn frame_border(h: isize) -> (i32, i32, i32, i32) {
    let raw = match raw_rect(h) {
        Some(r) => r,
        None => return (0, 0, 0, 0),
    };
    let visible = match visible_rect(h) {
        Some(r) => r,
        None => return (0, 0, 0, 0),
    };
    let left = visible.x - raw.x;
    let top = visible.y - raw.y;
    let right = raw.right() - visible.right();
    let bottom = raw.bottom() - visible.bottom();
    let sane = [left, top, right, bottom]
        .iter()
        .all(|d| d.abs() <= MIN_SANE_BORDER);
    if sane {
        (left, top, right, bottom)
    } else {
        (0, 0, 0, 0)
    }
}

pub fn place(h: isize, target: Rect) {
    if !is_window(h) {
        return;
    }
    let (left, top, right, bottom) = frame_border(h);
    unsafe {
        if IsIconic(h) != 0 || IsZoomed(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetWindowPos(
            h,
            0,
            target.x - left,
            target.y - top,
            target.w + left + right,
            target.h + top + bottom,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn work_area(h: isize) -> Option<Rect> {
    unsafe {
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if monitor == 0 {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        if r.right <= r.left || r.bottom <= r.top {
            return None;
        }
        Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
    }
}

pub fn register_hotkey(id: i32, vk: u32) -> bool {
    unsafe { RegisterHotKey(0, id, HOTKEY_MODIFIERS, vk) != 0 }
}

pub fn message_loop(mut on_hotkey: impl FnMut(i32)) {
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let result = unsafe { GetMessageW(&mut msg, 0, 0, 0) };
        if result <= 0 {
            break;
        }
        if msg.message == WM_HOTKEY {
            on_hotkey(msg.wParam as i32);
        }
    }
}

pub fn quit() {
    unsafe {
        PostQuitMessage(0);
    }
}

pub fn info(title: &str, body: &str) {
    let t = wide(title);
    let b = wide(body);
    unsafe {
        MessageBoxW(0, b.as_ptr(), t.as_ptr(), MB_OK | MB_ICONINFORMATION);
    }
}
