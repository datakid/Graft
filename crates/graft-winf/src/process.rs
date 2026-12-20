use crate::error::WinError;
use crate::ffi::last_error;
use crate::handle::Handle;
use crate::liveness::{boot_id_from, exit_code_means_alive, open_failure_means_alive};
use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, FILETIME};
use windows_sys::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

pub fn process_is_alive(pid: u32) -> Result<bool, WinError> {
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return open_failure_means_alive(last_error(), pid);
    }
    let handle = unsafe { Handle::from_raw("OpenProcess", raw) }?;
    let mut exit_code = 0u32;
    let done = unsafe { GetExitCodeProcess(handle.raw(), &mut exit_code) };
    if done == 0 {
        return Err(WinError::new(
            "GetExitCodeProcess",
            last_error(),
            format!("process {pid}"),
        ));
    }
    Ok(exit_code_means_alive(exit_code))
}

pub fn boot_id() -> Result<String, WinError> {
    let uptime_ms = unsafe { GetTickCount64() };
    let mut time = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    let now = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    boot_id_from(now, uptime_ms).ok_or_else(|| {
        WinError::new(
            "GetTickCount64",
            ERROR_INVALID_DATA,
            "uptime is longer than the system time allows",
        )
    })
}
