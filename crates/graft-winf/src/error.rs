use crate::align::AlignError;
use crate::parse::BUS_FILE_BACKED_VIRTUAL;
use graft_engine::DeviceError;
use std::fmt;

pub const ERROR_WRITE_PROTECT: u32 = 19;
pub const ERROR_DEV_NOT_EXIST: u32 = 55;
pub const ERROR_NO_SUCH_DEVICE: u32 = 433;
pub const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
pub const ERROR_NOT_ALL_ASSIGNED: u32 = 1300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WinError {
    api: &'static str,
    code: u32,
    context: String,
}

impl WinError {
    pub fn new(api: &'static str, code: u32, context: impl Into<String>) -> WinError {
        WinError {
            api,
            code,
            context: context.into(),
        }
    }

    pub fn on(mut self, device: &str) -> WinError {
        self.context = if self.context.is_empty() {
            device.to_string()
        } else {
            format!("{device}: {}", self.context)
        };
        self
    }

    pub fn api(&self) -> &'static str {
        self.api
    }

    pub fn code(&self) -> u32 {
        self.code
    }

    pub fn context(&self) -> &str {
        &self.context
    }
}

impl fmt::Display for WinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed with Win32 error {}", self.api, self.code)?;
        if !self.context.is_empty() {
            write!(f, ": {}", self.context)?;
        }
        Ok(())
    }
}

impl std::error::Error for WinError {}

impl From<WinError> for DeviceError {
    fn from(error: WinError) -> DeviceError {
        match error.code {
            ERROR_WRITE_PROTECT => DeviceError::ReadOnly,
            ERROR_DEV_NOT_EXIST | ERROR_NO_SUCH_DEVICE | ERROR_DEVICE_NOT_CONNECTED => {
                DeviceError::Disconnected(error.to_string())
            }
            _ => DeviceError::Io(error.to_string()),
        }
    }
}

impl From<AlignError> for DeviceError {
    fn from(error: AlignError) -> DeviceError {
        DeviceError::Io(error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivilegeError {
    NotElevated,
    PrivilegeNotHeld { privilege: &'static str },
    Call(WinError),
}

impl PrivilegeError {
    pub fn require_elevated(elevated: bool) -> Result<(), PrivilegeError> {
        if elevated {
            Ok(())
        } else {
            Err(PrivilegeError::NotElevated)
        }
    }

    pub fn check_adjust_status(
        last_error: u32,
        privilege: &'static str,
    ) -> Result<(), PrivilegeError> {
        match last_error {
            0 => Ok(()),
            ERROR_NOT_ALL_ASSIGNED => Err(PrivilegeError::PrivilegeNotHeld { privilege }),
            code => Err(PrivilegeError::Call(WinError::new(
                "AdjustTokenPrivileges",
                code,
                privilege,
            ))),
        }
    }
}

impl fmt::Display for PrivilegeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PrivilegeError::NotElevated => write!(f, "process is not elevated"),
            PrivilegeError::PrivilegeNotHeld { privilege } => {
                write!(f, "privilege {privilege} is not held by the process token")
            }
            PrivilegeError::Call(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for PrivilegeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PrivilegeError::Call(error) => Some(error),
            _ => None,
        }
    }
}

impl From<WinError> for PrivilegeError {
    fn from(error: WinError) -> PrivilegeError {
        PrivilegeError::Call(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    Win(WinError),
    EmptySerial,
    SerialMismatch { expected: String, actual: String },
    NotFileBackedVirtual { bus: u32 },
    CapacityMismatch { expected: u64, actual: u64 },
}

pub fn check_vhd(bus: u32, capacity_bytes: u64, expected_bytes: u64) -> Result<(), OpenError> {
    if bus != BUS_FILE_BACKED_VIRTUAL {
        return Err(OpenError::NotFileBackedVirtual { bus });
    }
    if expected_bytes == 0 || capacity_bytes != expected_bytes {
        return Err(OpenError::CapacityMismatch {
            expected: expected_bytes,
            actual: capacity_bytes,
        });
    }
    Ok(())
}

pub fn check_serial(expected: &str, actual: &str) -> Result<(), OpenError> {
    let expected = expected.trim();
    let actual = actual.trim();
    if expected.is_empty() || actual.is_empty() {
        return Err(OpenError::EmptySerial);
    }
    if expected != actual {
        return Err(OpenError::SerialMismatch {
            expected: expected.to_string(),
            actual: actual.to_string(),
        });
    }
    Ok(())
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::Win(error) => write!(f, "{error}"),
            OpenError::EmptySerial => write!(f, "a disk without a serial cannot be identified"),
            OpenError::SerialMismatch { expected, actual } => {
                write!(
                    f,
                    "serial mismatch: expected {expected}, disk reports {actual}"
                )
            }
            OpenError::NotFileBackedVirtual { bus } => {
                write!(f, "disk bus type {bus} is not a file backed virtual disk")
            }
            OpenError::CapacityMismatch { expected, actual } => {
                write!(
                    f,
                    "capacity mismatch: expected {expected} bytes, disk reports {actual}"
                )
            }
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            OpenError::Win(error) => Some(error),
            _ => None,
        }
    }
}

impl From<WinError> for OpenError {
    fn from(error: WinError) -> OpenError {
        OpenError::Win(error)
    }
}
