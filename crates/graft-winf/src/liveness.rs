use crate::error::WinError;

pub const STILL_ACTIVE: u32 = 259;
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const SYSTEM_PROCESS_ID: u32 = 4;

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

pub fn filetime_u64(low: u32, high: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

pub fn format_boot_id(creation: u64) -> String {
    format!("{creation:x}")
}
