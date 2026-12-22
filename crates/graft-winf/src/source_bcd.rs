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
    let value = entry.value("device")?.trim();
    if let Some(letter) = device_drive_letter(value) {
        return Some(BootDevice::Letter(letter));
    }
    let rest = value.strip_prefix("partition=")?;
    let digits = rest.strip_prefix(HARDDISK_VOLUME_PREFIX)?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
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

pub fn has_regf_signature(bytes: &[u8]) -> bool {
    bytes.len() >= REGF_SIGNATURE.len() && &bytes[..REGF_SIGNATURE.len()] == REGF_SIGNATURE
}

#[cfg(windows)]
mod locate {
    use super::{
        bcdedit_bootmgr_arguments, has_regf_signature, parse_boot_manager_device, store_path,
        PROBE_BYTES,
    };
    use crate::enumerate::system_directory;
    use crate::error::WinError;
    use std::io::Read;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    const API: &str = "locate_source_bcd";
    const ERROR_BAD_FORMAT: u32 = 11;
    const ERROR_INVALID_DATA: u32 = 13;

    fn io_code(error: &std::io::Error) -> u32 {
        error
            .raw_os_error()
            .map_or(ERROR_INVALID_DATA, |code| code as u32)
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
        let mut file = std::fs::File::open(&path)
            .map_err(|error| WinError::new(API, io_code(&error), path.display().to_string()))?;
        let mut head = vec![0u8; PROBE_BYTES];
        let mut filled = 0;
        while filled < head.len() {
            let read = file
                .read(&mut head[filled..])
                .map_err(|error| WinError::new(API, io_code(&error), path.display().to_string()))?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        if !has_regf_signature(&head[..filled]) {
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
pub use locate::locate_source_bcd;
