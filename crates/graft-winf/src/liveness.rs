use crate::error::WinError;

pub const STILL_ACTIVE: u32 = 259;
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const FILETIME_PER_MILLISECOND: u64 = 10_000;
pub const FILETIME_PER_MINUTE: u64 = 600_000_000;

pub fn open_failure_means_alive(code: u32, pid: u32) -> Result<bool, WinError> {
    match code {
        ERROR_ACCESS_DENIED => Ok(true),
        ERROR_INVALID_PARAMETER => Ok(false),
        other => Err(WinError::new(
            "OpenProcess",
            other,
            format!("process {pid}"),
        )),
    }
}

pub fn exit_code_means_alive(exit_code: u32) -> bool {
    exit_code == STILL_ACTIVE
}

pub fn boot_id_from(now_filetime: u64, uptime_ms: u64) -> Option<String> {
    let uptime = uptime_ms.checked_mul(FILETIME_PER_MILLISECOND)?;
    let boot = now_filetime.checked_sub(uptime)?;
    let rounded = boot.checked_add(FILETIME_PER_MINUTE / 2)? / FILETIME_PER_MINUTE;
    Some(format!("{rounded:x}"))
}
