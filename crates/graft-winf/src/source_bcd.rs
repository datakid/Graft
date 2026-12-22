use crate::bcd::{device_drive_letter, parse_enum_all};

pub const STORE_RELATIVE_PATH: &str = r"EFI\Microsoft\Boot\BCD";
pub const REGF_SIGNATURE: &[u8; 4] = b"regf";
pub const PROBE_BYTES: usize = 4096;

const HARDDISK_VOLUME_PREFIX: &str = r"\Device\HarddiskVolume";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootDevice {
    Letter(char),
    HarddiskVolume(u32),
}

pub fn parse_boot_manager_device(text: &str) -> Option<BootDevice> {
    let entries = parse_enum_all(text);
    let entry = entries
        .iter()
        .find(|entry| entry.value("device").is_some())?;
    let value = entry.value("device")?;
    if let Some(letter) = device_drive_letter(value) {
        return Some(BootDevice::Letter(letter));
    }
    let rest = value.strip_prefix("partition=")?;
    let digits = rest.strip_prefix(HARDDISK_VOLUME_PREFIX)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().map(BootDevice::HarddiskVolume)
}

pub fn store_path(device: BootDevice) -> String {
    match device {
        BootDevice::Letter(letter) => format!("{letter}:\\{STORE_RELATIVE_PATH}"),
        BootDevice::HarddiskVolume(number) => {
            format!(r"\\?\GLOBALROOT{HARDDISK_VOLUME_PREFIX}{number}\{STORE_RELATIVE_PATH}")
        }
    }
}

pub fn bcdedit_bootmgr_arguments() -> Vec<String> {
    vec![
        "/enum".to_string(),
        "{bootmgr}".to_string(),
        "/v".to_string(),
    ]
}

pub fn split_store_path(path: &str) -> Option<(String, &str)> {
    let (device, relative) = match path.strip_prefix(r"\\?\GLOBALROOT") {
        Some(rest) => {
            let rest = rest.strip_prefix(HARDDISK_VOLUME_PREFIX)?;
            let (number, relative) = rest.split_once('\\')?;
            if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            (
                format!(r"\\?\GLOBALROOT{HARDDISK_VOLUME_PREFIX}{number}"),
                relative,
            )
        }
        None => {
            let (letter, relative) = path.split_once(r":\")?;
            if letter.len() != 1 || !letter.bytes().all(|byte| byte.is_ascii_alphabetic()) {
                return None;
            }
            (format!(r"\\.\{letter}:"), relative)
        }
    };
    (!relative.is_empty()).then_some((device, relative))
}

pub fn has_regf_signature(bytes: &[u8]) -> bool {
    bytes.starts_with(REGF_SIGNATURE)
}

#[cfg(windows)]
mod locate {
    use super::{
        bcdedit_bootmgr_arguments, has_regf_signature, parse_boot_manager_device, split_store_path,
        store_path,
    };
    use crate::enumerate::system_directory;
    use crate::error::WinError;
    use crate::volume_file::{read_fat32_file, BlockSource};
    use std::io::{Error, ErrorKind};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

    const API: &str = "locate_source_bcd";
    const ERROR_BAD_FORMAT: u32 = 11;
    const ERROR_INVALID_DATA: u32 = 13;

    fn io_code(error: &Error) -> u32 {
        error
            .raw_os_error()
            .map_or(ERROR_INVALID_DATA, |code| code as u32)
    }

    pub fn read_source_bcd(path: &Path) -> std::io::Result<Vec<u8>> {
        let held = match std::fs::read(path) {
            Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => error,
            other => return other,
        };
        let Some((device, relative)) = path.to_str().and_then(split_store_path) else {
            return Err(held);
        };
        let volume = std::fs::File::open(device)?;
        read_fat32_file(&mut BlockSource::new(volume), relative)
            .map_err(|error| Error::new(ErrorKind::InvalidData, error.to_string()))
    }

    pub fn locate_source_bcd() -> Result<PathBuf, WinError> {
        let directory = system_directory()?;
        let output = Command::new(format!("{directory}\\bcdedit.exe"))
            .args(bcdedit_bootmgr_arguments())
            .current_dir(&directory)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| WinError::new(API, io_code(&error), "cannot run bcdedit"))?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() {
            return Err(WinError::new(
                API,
                output
                    .status
                    .code()
                    .map_or(ERROR_INVALID_DATA, |code| code as u32),
                format!(
                    "bcdedit {{bootmgr}} failed: {}",
                    text.lines().map(str::trim).collect::<Vec<_>>().join(" | ")
                ),
            ));
        }
        let device = parse_boot_manager_device(&text).ok_or_else(|| {
            WinError::new(
                API,
                ERROR_BAD_FORMAT,
                "bcdedit {bootmgr} printed no device the store can be reached on",
            )
        })?;
        let path = PathBuf::from(store_path(device));
        let bytes = read_source_bcd(&path).map_err(|error| {
            WinError::new(API, io_code(&error), format!("{}: {error}", path.display()))
        })?;
        if !has_regf_signature(&bytes) {
            return Err(WinError::new(
                API,
                ERROR_BAD_FORMAT,
                format!("{} does not start with regf", path.display()),
            ));
        }
        Ok(path)
    }
}

#[cfg(windows)]
pub use locate::{locate_source_bcd, read_source_bcd};
