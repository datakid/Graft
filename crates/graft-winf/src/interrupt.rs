use crate::error::WinError;
use crate::ffi::last_error;
use crate::volume::restore_owed_automount;
use graft_engine::device::CancelToken;
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::Win32::Foundation::{BOOL, FALSE, TRUE};
use windows_sys::Win32::System::Console::{
    SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_CLOSE_EVENT, CTRL_C_EVENT, CTRL_LOGOFF_EVENT,
    CTRL_SHUTDOWN_EVENT,
};

const UNWIND_TIME: Duration = Duration::from_secs(4);

static TOKEN: OnceLock<CancelToken> = OnceLock::new();

unsafe extern "system" fn handle(event: u32) -> BOOL {
    let Some(token) = TOKEN.get() else {
        return FALSE;
    };
    match event {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => token.cancel(),
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
            token.cancel();
            restore_owed_automount();
            std::thread::sleep(UNWIND_TIME);
        }
        _ => return FALSE,
    }
    TRUE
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
    Ok(token)
}
