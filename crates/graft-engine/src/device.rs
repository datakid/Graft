use graft_core::error::GraftError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceError {
    Unaligned {
        offset: u64,
        len: u64,
        alignment: u32,
    },
    OutOfRange {
        offset: u64,
        len: u64,
        capacity: u64,
    },
    ShortWrite {
        wanted: u64,
        wrote: u64,
    },
    ShortRead {
        wanted: u64,
        got: u64,
    },
    ReadOnly,
    Disconnected(String),
    Io(String),
    Cancelled,
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceError::Unaligned {
                offset,
                len,
                alignment,
            } => {
                write!(
                    f,
                    "unaligned access offset {offset} len {len} alignment {alignment}"
                )
            }
            DeviceError::OutOfRange {
                offset,
                len,
                capacity,
            } => {
                write!(
                    f,
                    "access beyond device: offset {offset} len {len} capacity {capacity}"
                )
            }
            DeviceError::ShortWrite { wanted, wrote } => {
                write!(f, "short write {wrote} of {wanted}")
            }
            DeviceError::ShortRead { wanted, got } => write!(f, "short read {got} of {wanted}"),
            DeviceError::ReadOnly => write!(f, "device is read-only"),
            DeviceError::Disconnected(d) => write!(f, "device disconnected: {d}"),
            DeviceError::Io(d) => write!(f, "device io error: {d}"),
            DeviceError::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for DeviceError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub serial: String,
    pub capacity_bytes: u64,
    pub sector_size: u32,
    pub writable: bool,
}

pub trait BlockDevice {
    fn info(&self) -> &DeviceInfo;

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError>;

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError>;

    fn flush(&mut self) -> Result<(), DeviceError>;

    fn prepare(&mut self) -> Result<(), GraftError> {
        Ok(())
    }

    fn sector_size(&self) -> u32 {
        self.info().sector_size
    }

    fn capacity(&self) -> u64 {
        self.info().capacity_bytes
    }

    fn check_alignment(&self, offset: u64, len: u64) -> Result<(), DeviceError> {
        let alignment = self.sector_size() as u64;
        if alignment == 0 {
            return Err(DeviceError::Io(
                "device reports zero sector size".to_string(),
            ));
        }
        if offset % alignment != 0 || len % alignment != 0 {
            return Err(DeviceError::Unaligned {
                offset,
                len,
                alignment: alignment as u32,
            });
        }
        Ok(())
    }

    fn check_bounds(&self, offset: u64, len: u64) -> Result<(), DeviceError> {
        let capacity = self.capacity();
        let end = offset.checked_add(len).ok_or(DeviceError::OutOfRange {
            offset,
            len,
            capacity,
        })?;
        if end > capacity {
            return Err(DeviceError::OutOfRange {
                offset,
                len,
                capacity,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> CancelToken {
        CancelToken {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), DeviceError> {
        if self.is_cancelled() {
            Err(DeviceError::Cancelled)
        } else {
            Ok(())
        }
    }
}
