use crate::device::{BlockDevice, DeviceError, DeviceInfo};
use graft_core::error::GraftError;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotError {
    CreateFailed(String),
    Timeout(Duration),
    WriterFailed { writer: String, message: String },
    ReleaseFailed(String),
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SnapshotError::CreateFailed(message) => {
                write!(f, "VSS snapshot creation failed: {message}")
            }
            SnapshotError::Timeout(timeout) => write!(
                f,
                "VSS snapshot creation exceeded timeout of {} s",
                timeout.as_secs()
            ),
            SnapshotError::WriterFailed { writer, message } => {
                write!(f, "VSS writer {writer} failed: {message}")
            }
            SnapshotError::ReleaseFailed(message) => {
                write!(f, "VSS snapshot release failed: {message}")
            }
        }
    }
}

impl std::error::Error for SnapshotError {}

impl From<SnapshotError> for GraftError {
    fn from(error: SnapshotError) -> GraftError {
        GraftError::Refused(vec![error.to_string()])
    }
}

pub struct SnapshotSet<S> {
    pub id: String,
    pub device: S,
}

pub trait SnapshotProvider {
    type Device: BlockDevice;

    fn create(&mut self, timeout: Duration) -> Result<SnapshotSet<Self::Device>, SnapshotError>;

    fn release(&mut self, id: &str) -> Result<(), SnapshotError>;
}

pub struct SnapshotBackedSource<'a, P: SnapshotProvider, R: BlockDevice> {
    provider: &'a mut P,
    raw: &'a mut R,
    snapshot: P::Device,
    snapshot_id: String,
    info: DeviceInfo,
    extent_start: u64,
    extent_end: u64,
    released: bool,
}

impl<'a, P: SnapshotProvider, R: BlockDevice> SnapshotBackedSource<'a, P, R> {
    pub fn open(
        provider: &'a mut P,
        raw: &'a mut R,
        extent_start: u64,
        extent_len: u64,
        timeout: Duration,
    ) -> Result<SnapshotBackedSource<'a, P, R>, GraftError> {
        let extent_end = extent_start
            .checked_add(extent_len)
            .filter(|end| extent_len > 0 && *end <= raw.capacity())
            .ok_or_else(|| {
                GraftError::Refused(vec![format!(
                    "Windows extent {extent_start}+{extent_len} lies outside the source disk"
                )])
            })?;
        let set = provider.create(timeout)?;
        if set.device.capacity() < extent_len {
            let message = format!(
                "snapshot device holds {} bytes, Windows extent needs {extent_len}",
                set.device.capacity()
            );
            let _ = provider.release(&set.id);
            return Err(GraftError::Refused(vec![message]));
        }
        let mut info = raw.info().clone();
        info.writable = false;
        Ok(SnapshotBackedSource {
            provider,
            raw,
            snapshot: set.device,
            snapshot_id: set.id,
            info,
            extent_start,
            extent_end,
            released: false,
        })
    }

    pub fn snapshot_id(&self) -> &str {
        &self.snapshot_id
    }

    pub fn release(mut self) -> Result<(), GraftError> {
        self.released = true;
        self.provider.release(&self.snapshot_id)?;
        Ok(())
    }
}

impl<P: SnapshotProvider, R: BlockDevice> Drop for SnapshotBackedSource<'_, P, R> {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            let _ = self.provider.release(&self.snapshot_id);
        }
    }
}

impl<P: SnapshotProvider, R: BlockDevice> BlockDevice for SnapshotBackedSource<'_, P, R> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        let len = buffer.len() as u64;
        let end = offset.checked_add(len).ok_or(DeviceError::OutOfRange {
            offset,
            len,
            capacity: self.raw.capacity(),
        })?;
        let mut cursor = offset;
        while cursor < end {
            let (from_snapshot, segment_end) = if cursor < self.extent_start {
                (false, end.min(self.extent_start))
            } else if cursor < self.extent_end {
                (true, end.min(self.extent_end))
            } else {
                (false, end)
            };
            let slice = &mut buffer[(cursor - offset) as usize..(segment_end - offset) as usize];
            if from_snapshot {
                self.snapshot.read_at(cursor - self.extent_start, slice)?;
            } else {
                self.raw.read_at(cursor, slice)?;
            }
            cursor = segment_end;
        }
        Ok(())
    }

    fn write_at(&mut self, _offset: u64, _data: &[u8]) -> Result<(), DeviceError> {
        Err(DeviceError::ReadOnly)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }
}
