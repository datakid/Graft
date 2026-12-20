use crate::error::WinError;

pub const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFF_FFFF;
pub const ERROR_FILE_NOT_FOUND: u32 = 2;
pub const ERROR_PATH_NOT_FOUND: u32 = 3;
pub const ERROR_SHARING_VIOLATION: u32 = 32;

pub const PAGE_FILE_NAMES: [&str; 2] = ["pagefile.sys", "swapfile.sys"];
pub const HIBERNATION_FILE_NAMES: [&str; 1] = ["hiberfil.sys"];

pub fn root_file_path(device_path: &str, name: &str) -> String {
    format!("{}\\{}", device_path.trim_end_matches('\\'), name)
}

pub fn check_probe(attributes: u32, last_error: u32, path: &str) -> Result<bool, WinError> {
    if attributes != INVALID_FILE_ATTRIBUTES {
        return Ok(true);
    }
    match last_error {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        ERROR_SHARING_VIOLATION => Ok(true),
        code => Err(WinError::new("GetFileAttributesW", code, path)),
    }
}

pub fn any_present<I>(probes: I) -> Result<bool, WinError>
where
    I: IntoIterator<Item = Result<bool, WinError>>,
{
    let mut found = false;
    for probe in probes {
        if probe? {
            found = true;
        }
    }
    Ok(found)
}
