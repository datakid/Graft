use crate::align::AlignError;
use graft_engine::DeviceError;
use std::fmt;

pub const ERROR_WRITE_PROTECT: u32 = 19;
pub const ERROR_DEV_NOT_EXIST: u32 = 55;
pub const ERROR_NO_SUCH_DEVICE: u32 = 433;
pub const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;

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
