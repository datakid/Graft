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
    pub devices: Vec<S>,
}

pub trait SnapshotProvider {
    type Device: BlockDevice;

    fn create(&mut self, timeout: Duration) -> Result<SnapshotSet<Self::Device>, SnapshotError>;

    fn release(&mut self, id: &str) -> Result<(), SnapshotError>;
}

struct SnapshotVolume<D> {
    start: u64,
    end: u64,
    device: D,
}

pub struct SnapshotBackedSource<'a, P: SnapshotProvider, R: BlockDevice> {
    provider: &'a mut P,
    raw: &'a mut R,
    volumes: Vec<SnapshotVolume<P::Device>>,
    snapshot_id: String,
    info: DeviceInfo,
    released: bool,
    pending: Option<Pending<'a>>,
}

struct Pending<'a> {
    extents: Vec<(u64, u64)>,
    timeout: Duration,
    after: Box<dyn FnMut() -> Result<(), GraftError> + 'a>,
}

fn refusal(message: String) -> GraftError {
    GraftError::Refused(vec![message])
}

fn check_extents(extents: &[(u64, u64)], capacity: u64) -> Result<(), GraftError> {
    if extents.is_empty() {
        return Err(refusal("no volume extent to snapshot".to_string()));
    }
    for &(start, len) in extents {
        start
            .checked_add(len)
            .filter(|end| len > 0 && *end <= capacity)
            .ok_or_else(|| {
                refusal(format!(
                    "volume extent {start}+{len} lies outside the source disk"
                ))
            })?;
    }
    let mut ordered = extents.to_vec();
    ordered.sort_unstable();
    for pair in ordered.windows(2) {
        let (first, second) = (pair[0], pair[1]);
        if first.0 + first.1 > second.0 {
            return Err(refusal(format!(
                "volume extents {}+{} and {}+{} overlap",
                first.0, first.1, second.0, second.1
            )));
        }
    }
    Ok(())
}

fn attach_volumes<D: BlockDevice>(
    extents: &[(u64, u64)],
    devices: Vec<D>,
) -> Result<Vec<SnapshotVolume<D>>, GraftError> {
    if devices.len() != extents.len() {
        return Err(refusal(format!(
            "snapshot set holds {} devices for {} volume extents",
            devices.len(),
            extents.len()
        )));
    }
    let mut volumes = Vec::with_capacity(extents.len());
    for (&(start, len), device) in extents.iter().zip(devices) {
        if device.capacity() < len {
            return Err(refusal(format!(
                "snapshot device holds {} bytes, volume extent {start}+{len} needs {len}",
                device.capacity()
            )));
        }
        volumes.push(SnapshotVolume {
            start,
            end: start + len,
            device,
        });
    }
    volumes.sort_by_key(|volume| volume.start);
    Ok(volumes)
}

impl<'a, P: SnapshotProvider, R: BlockDevice> SnapshotBackedSource<'a, P, R> {
    pub fn open(
        provider: &'a mut P,
        raw: &'a mut R,
        extents: &[(u64, u64)],
        timeout: Duration,
    ) -> Result<SnapshotBackedSource<'a, P, R>, GraftError> {
        let mut source = Self::deferred(provider, raw, extents, timeout, Box::new(|| Ok(())))?;
        source.take()?;
        Ok(source)
    }

    pub fn deferred(
        provider: &'a mut P,
        raw: &'a mut R,
        extents: &[(u64, u64)],
        timeout: Duration,
        after: Box<dyn FnMut() -> Result<(), GraftError> + 'a>,
    ) -> Result<SnapshotBackedSource<'a, P, R>, GraftError> {
        check_extents(extents, raw.capacity())?;
        let mut info = raw.info().clone();
        info.writable = false;
        Ok(SnapshotBackedSource {
            provider,
            raw,
            volumes: Vec::new(),
            snapshot_id: String::new(),
            info,
            released: true,
            pending: Some(Pending {
                extents: extents.to_vec(),
                timeout,
                after,
            }),
        })
    }

    fn take(&mut self) -> Result<(), GraftError> {
        let Some(mut pending) = self.pending.take() else {
            return Ok(());
        };
        let set = self.provider.create(pending.timeout)?;
        self.snapshot_id = set.id;
        self.released = false;
        self.volumes = attach_volumes(&pending.extents, set.devices)?;
        (pending.after)()
    }

    pub fn snapshot_id(&self) -> &str {
        &self.snapshot_id
    }

    pub fn release(mut self) -> Result<(), GraftError> {
        if !self.released {
            self.released = true;
            self.provider.release(&self.snapshot_id)?;
        }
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
        if self.released {
            return Err(DeviceError::Io("no snapshot has been taken".to_string()));
        }
        let len = buffer.len() as u64;
        let end = offset.checked_add(len).ok_or(DeviceError::OutOfRange {
            offset,
            len,
            capacity: self.raw.capacity(),
        })?;
        let mut cursor = offset;
        while cursor < end {
            let next = self.volumes.iter_mut().find(|volume| cursor < volume.end);
            let (volume, segment_end) = match next {
                Some(volume) if cursor >= volume.start => {
                    let segment_end = end.min(volume.end);
                    (Some(volume), segment_end)
                }
                Some(volume) => (None, end.min(volume.start)),
                None => (None, end),
            };
            let slice = &mut buffer[(cursor - offset) as usize..(segment_end - offset) as usize];
            match volume {
                Some(volume) => volume.device.read_at(cursor - volume.start, slice)?,
                None => self.raw.read_at(cursor, slice)?,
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

    fn prepare(&mut self) -> Result<(), GraftError> {
        self.take()
    }
}
