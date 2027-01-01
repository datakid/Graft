use crate::error::WinError;
use crate::ffi::last_error;
use crate::volume::restore_owed_automount;
use graft_engine::device::CancelToken;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::Win32::Foundation::{BOOL, FALSE, HWND, LPARAM, LRESULT, TRUE, WPARAM};
use windows_sys::Win32::System::Console::{
    SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_CLOSE_EVENT, CTRL_C_EVENT, CTRL_LOGOFF_EVENT,
    CTRL_SHUTDOWN_EVENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, MSG,
    WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
};

const UNWIND_TIME: Duration = Duration::from_secs(4);

static TOKEN: OnceLock<CancelToken> = OnceLock::new();
static WINDOW: OnceLock<Option<isize>> = OnceLock::new();

const WINDOW_CLASS: &str = "GraftSessionEnd";

fn stop_and_wait() {
    if let Some(token) = TOKEN.get() {
        token.cancel();
        restore_owed_automount();
        std::thread::sleep(UNWIND_TIME);
    }
}

unsafe extern "system" fn handle(event: u32) -> BOOL {
    let Some(token) = TOKEN.get() else {
        return FALSE;
    };
    match event {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => token.cancel(),
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => stop_and_wait(),
        _ => return FALSE,
    }
    TRUE
}

unsafe extern "system" fn session_end(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_QUERYENDSESSION => TRUE as LRESULT,
        WM_ENDSESSION => {
            if wparam != 0 {
                stop_and_wait();
            }
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

fn watch(ready: Sender<Option<isize>>) {
    let name: Vec<u16> = WINDOW_CLASS.encode_utf16().chain([0]).collect();
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let mut class: WNDCLASSW = unsafe { std::mem::zeroed() };
    class.lpfnWndProc = Some(session_end);
    class.hInstance = instance;
    class.lpszClassName = name.as_ptr();
    let window = if unsafe { RegisterClassW(&class) } == 0 {
        std::ptr::null_mut()
    } else {
        unsafe {
            CreateWindowExW(
                0,
                name.as_ptr(),
                name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        }
    };
    let made = (!window.is_null()).then_some(window as isize);
    let _ = ready.send(made);
    if made.is_none() {
        return;
    }
    let mut message: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe { DispatchMessageW(&message) };
    }
}

pub fn session_end_window() -> Option<isize> {
    *WINDOW.get_or_init(|| {
        let (ready, made) = channel();
        std::thread::spawn(move || watch(ready));
        made.recv().ok().flatten()
    })
}

pub fn cancel_on_interrupt() -> Result<CancelToken, WinError> {
    let token = TOKEN.get_or_init(CancelToken::new).clone();
    if unsafe { SetConsoleCtrlHandler(Some(handle), TRUE) } == 0 {
        return Err(WinError::new(
            "SetConsoleCtrlHandler",
            last_error(),
            "interrupt handler",
        ));
    }
    if session_end_window().is_none() {
        return Err(WinError::new(
            "CreateWindowExW",
            last_error(),
            "shutdown watcher",
        ));
    }
    Ok(token)
}
