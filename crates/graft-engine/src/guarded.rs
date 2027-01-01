use crate::device::{BlockDevice, DeviceError};
use crate::retry::RetryLog;
use graft_core::error::GraftError;
use graft_core::layout::LayoutPlan;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteRecord {
    pub offset: u64,
    pub len: u64,
}

pub fn check_destroy_confirmation(typed: &str, serial: &str) -> Result<(), GraftError> {
    if typed == format!("ERASE {serial}") {
        Ok(())
    } else {
        Err(GraftError::Refused(vec![
            "second confirmation is not `ERASE <destination serial>`".to_string(),
        ]))
    }
}

#[derive(Debug, Clone)]
pub struct GuardedWriter {
    allowed: Vec<(u64, u64)>,
    sector_size: u32,
    expected_serial: String,
    source_serial: String,
    writes: Vec<WriteRecord>,
    bytes_written: u64,
    write_attempts: u64,
    destructive_armed: bool,
    pub(crate) retries: RetryLog,
}

impl GuardedWriter {
    pub fn new(plan: &LayoutPlan, expected_serial: &str, source_serial: &str) -> GuardedWriter {
        GuardedWriter {
            allowed: plan.writable_ranges(),
            sector_size: plan.sector_size,
            expected_serial: expected_serial.to_string(),
            source_serial: source_serial.to_string(),
            writes: Vec::new(),
            bytes_written: 0,
            write_attempts: 0,
            destructive_armed: false,
            retries: RetryLog::default(),
        }
    }

    pub fn arm(&mut self, typed_serial: &str) -> Result<(), GraftError> {
        if typed_serial.trim().is_empty() {
            return Err(GraftError::Refused(vec![
                "typed serial is empty".to_string()
            ]));
        }
        if !typed_serial
            .trim()
            .eq_ignore_ascii_case(&self.expected_serial)
        {
            return Err(GraftError::Refused(vec![format!(
                "typed serial `{}` does not match destination `{}`",
                typed_serial.trim(),
                self.expected_serial
            )]));
        }
        self.destructive_armed = true;
        Ok(())
    }

    pub fn is_armed(&self) -> bool {
        self.destructive_armed
    }

    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }

    pub fn write_attempted(&self) -> bool {
        self.write_attempts > 0
    }

    pub fn writes(&self) -> &[WriteRecord] {
        &self.writes
    }

    pub fn allowed_ranges(&self) -> &[(u64, u64)] {
        &self.allowed
    }

    pub fn verify_destination<D: BlockDevice>(&self, device: &D) -> Result<(), GraftError> {
        let info = device.info();
        if !info.serial.eq_ignore_ascii_case(&self.expected_serial) {
            return Err(GraftError::DestinationChanged {
                expected: self.expected_serial.clone(),
                found: info.serial.clone(),
            });
        }
        if device.sector_size() != self.sector_size {
            return Err(GraftError::SectorSizeMismatch {
                source: self.sector_size,
                destination: device.sector_size(),
            });
        }
        Ok(())
    }

    fn validate(&self, offset: u64, len: u64) -> Result<(), GraftError> {
        if !self.destructive_armed {
            return Err(GraftError::Refused(vec!["writer not armed".to_string()]));
        }
        if self
            .expected_serial
            .eq_ignore_ascii_case(&self.source_serial)
        {
            return Err(GraftError::Refused(vec![
                "R01 destination resolves to source disk".to_string(),
            ]));
        }
        if len == 0 {
            return Err(GraftError::Io("zero length write".to_string()));
        }
        let alignment = self.sector_size as u64;
        if offset % alignment != 0 || len % alignment != 0 {
            return Err(GraftError::Unaligned {
                requested: offset,
                alignment: self.sector_size,
            });
        }
        let end = offset
            .checked_add(len)
            .ok_or(GraftError::OutOfPlan { offset, len })?;
        let inside = self.allowed.iter().any(|(allowed_start, allowed_len)| {
            offset >= *allowed_start && end <= allowed_start.saturating_add(*allowed_len)
        });
        if !inside {
            return Err(GraftError::OutOfPlan { offset, len });
        }
        Ok(())
    }

    pub fn write<D: BlockDevice>(
        &mut self,
        device: &mut D,
        offset: u64,
        data: &[u8],
    ) -> Result<(), GraftError> {
        self.validate(offset, data.len() as u64)?;
        self.write_attempts += 1;
        self.retries
            .run("destination write", offset, data.len() as u64, || {
                device.write_at(offset, data)
            })
            .map_err(map_device_error)?;
        self.writes.push(WriteRecord {
            offset,
            len: data.len() as u64,
        });
        self.bytes_written = self.bytes_written.saturating_add(data.len() as u64);
        Ok(())
    }

    pub fn flush<D: BlockDevice>(&mut self, device: &mut D) -> Result<(), GraftError> {
        device.flush().map_err(map_device_error)
    }

    pub fn read<D: BlockDevice>(
        &mut self,
        device: &mut D,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<(), GraftError> {
        let alignment = self.sector_size as u64;
        if offset % alignment != 0 || (buffer.len() as u64) % alignment != 0 {
            return Err(GraftError::Unaligned {
                requested: offset,
                alignment: self.sector_size,
            });
        }
        let len = buffer.len() as u64;
        self.retries
            .run("destination read", offset, len, || {
                device.read_at(offset, buffer)
            })
            .map_err(map_device_error)
    }
}

fn map_device_error(error: DeviceError) -> GraftError {
    match error {
        DeviceError::Cancelled => GraftError::Aborted("cancelled".to_string()),
        DeviceError::Disconnected(detail) => {
            GraftError::Aborted(format!("device disconnected: {detail}"))
        }
        DeviceError::ShortRead { wanted, got } => GraftError::ShortRead { wanted, got },
        DeviceError::ShortWrite { wanted, wrote } => GraftError::ShortWrite { wanted, wrote },
        DeviceError::Unaligned {
            offset,
            len,
            alignment,
        } => GraftError::Unaligned {
            requested: offset.max(len),
            alignment,
        },
        DeviceError::ReadOnly => GraftError::Io("device is read-only".to_string()),
        DeviceError::OutOfRange {
            offset,
            len,
            capacity,
        } => GraftError::OutOfPlan {
            offset,
            len: len.max(capacity),
        },
        other => GraftError::Io(other.to_string()),
    }
}
