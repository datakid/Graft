use crate::error::WinError;
use crate::ffi::last_error;
use crate::handle::Handle;
use crate::liveness::{
    exit_code_means_alive, filetime_u64, format_boot_id, open_failure_means_alive,
    SYSTEM_PROCESS_ID,
};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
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

pub fn system_process_creation_time() -> Result<u64, WinError> {
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, SYSTEM_PROCESS_ID) };
    if raw.is_null() {
        return Err(WinError::new(
            "OpenProcess",
            last_error(),
            "system process (pid 4)",
        ));
    }
    let handle = unsafe { Handle::from_raw("OpenProcess", raw) }?;
    let empty = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut creation, mut exit, mut kernel, mut user) = (empty, empty, empty, empty);
    let done = unsafe {
        GetProcessTimes(
            handle.raw(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if done == 0 {
        return Err(WinError::new(
            "GetProcessTimes",
            last_error(),
            "system process (pid 4)",
        ));
    }
    Ok(filetime_u64(
        creation.dwLowDateTime,
        creation.dwHighDateTime,
    ))
}

pub fn boot_id() -> Result<String, WinError> {
    system_process_creation_time().map(format_boot_id)
}
