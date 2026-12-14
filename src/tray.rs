use crate::win::wide;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, GetCursorPos,
    LoadIconW, MF_STRING, PostMessageW, RegisterClassW, SetForegroundWindow, TrackPopupMenu,
    IDI_APPLICATION, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_CONTEXTMENU,
    WM_DESTROY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WNDCLASSW,
};

const TRAY_MESSAGE: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const MENU_PAIR50: usize = 101;
const MENU_PAIR65: usize = 102;
const MENU_STACK: usize = 103;
const MENU_BIND: usize = 104;
const MENU_HELP: usize = 105;
const MENU_QUIT: usize = 106;

static HANDLER: OnceLock<Box<dyn Fn(Action) + Send + Sync>> = OnceLock::new();
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Pair50,
    Pair65,
    PairStack,
    ToggleBind,
    Help,
    Quit,
}

fn dispatch(action: Action) {
    if let Some(handler) = HANDLER.get() {
        handler(action);
    }
}

fn set_wide(dst: &mut [u16], text: &str) {
    let max = dst.len().saturating_sub(1);
    let units: Vec<u16> = text.encode_utf16().take(max).collect();
    dst[..units.len()].copy_from_slice(&units);
    dst[units.len()] = 0;
}

fn icon_data(hwnd: isize) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ID;
    data
}

pub fn install(handler: Box<dyn Fn(Action) + Send + Sync>) -> bool {
    let _ = HANDLER.set(handler);

    let class = wide("duosnap_tray_window");
    let title = wide("duosnap");
    let icon = unsafe { LoadIconW(0, IDI_APPLICATION) };

    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.hIcon = icon;
        wc.lpszClassName = class.as_ptr();
        if RegisterClassW(&wc) == 0 {
            return false;
        }

        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            instance,
            std::ptr::null(),
        );
        if hwnd == 0 {
            return false;
        }
        TRAY_HWND.store(hwnd, Ordering::SeqCst);

        let mut data = icon_data(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_INFO;
        data.uCallbackMessage = TRAY_MESSAGE;
        data.hIcon = icon;
        set_wide(&mut data.szTip, "duosnap - Ctrl+Alt+1/2 snap, 5 pair, 8 bind");
        set_wide(&mut data.szInfoTitle, "duosnap is running");
        set_wide(
            &mut data.szInfo,
            "Ctrl+Alt+1 then 2 on two apps snap and bind them. Right-click this icon for more.",
        );
        data.dwInfoFlags = NIIF_INFO;
        Shell_NotifyIconW(NIM_ADD, &data) != 0
    }
}

pub fn remove() {
    let hwnd = TRAY_HWND.swap(0, Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let data = icon_data(hwnd);
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }
}

fn show_menu(hwnd: isize) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu == 0 {
            return;
        }
        append(menu, MENU_PAIR50, "Pair 50/50");
        append(menu, MENU_PAIR65, "Pair 65/35");
        append(menu, MENU_STACK, "Pair stacked");
        append(menu, MENU_BIND, "Bind / unbind");
        append(menu, MENU_HELP, "Keys...");
        append(menu, MENU_QUIT, "Quit");

        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, 0, 0, 0);
        DestroyMenu(menu);
    }
}

fn append(menu: isize, id: usize, label: &str) {
    let text = wide(label);
    unsafe {
        AppendMenuW(menu, MF_STRING, id, text.as_ptr());
    }
}

unsafe extern "system" fn window_proc(
    hwnd: isize,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        TRAY_MESSAGE => {
            match lparam as u32 {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                WM_LBUTTONDBLCLK => dispatch(Action::Help),
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            match (wparam & 0xFFFF) as usize {
                MENU_PAIR50 => dispatch(Action::Pair50),
                MENU_PAIR65 => dispatch(Action::Pair65),
                MENU_STACK => dispatch(Action::PairStack),
                MENU_BIND => dispatch(Action::ToggleBind),
                MENU_HELP => dispatch(Action::Help),
                MENU_QUIT => dispatch(Action::Quit),
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            remove();
            windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}
