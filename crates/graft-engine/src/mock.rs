use crate::device::{BlockDevice, DeviceError, DeviceInfo};
use std::collections::BTreeMap;

const PAGE: u64 = 4096;
const MAX_FILL_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockFault {
    None,
    ShortWriteAfter(u64),
    FailAllWritesAfter(u64),
    DisconnectAfter(u64),
    ShortReadAfter(u64),
    ReadErrorAt(u64),
    BitFlipAt(u64),
}

#[derive(Debug)]
pub struct MockDevice {
    info: DeviceInfo,
    pages: BTreeMap<u64, Vec<u8>>,
    fault: MockFault,
    writes_performed: u64,
    reads_performed: u64,
    flushes: u64,
    bytes_written: u64,
}

impl MockDevice {
    pub fn new(name: &str, serial: &str, capacity_bytes: u64, sector_size: u32) -> MockDevice {
        MockDevice {
            info: DeviceInfo {
                name: name.to_string(),
                serial: serial.to_string(),
                capacity_bytes,
                sector_size,
                writable: true,
            },
            pages: BTreeMap::new(),
            fault: MockFault::None,
            writes_performed: 0,
            reads_performed: 0,
            flushes: 0,
            bytes_written: 0,
        }
    }

    pub fn read_only(mut self) -> MockDevice {
        self.info.writable = false;
        self
    }

    pub fn with_fault(mut self, fault: MockFault) -> MockDevice {
        self.fault = fault;
        self
    }

    pub fn fill(&mut self, seed: u8) {
        let capacity = self.info.capacity_bytes.min(MAX_FILL_BYTES);
        let mut offset = 0u64;
        while offset < capacity {
            let len = PAGE.min(capacity - offset);
            let mut page = vec![0u8; len as usize];
            for (index, byte) in page.iter_mut().enumerate() {
                *byte = seed.wrapping_add(((offset + index as u64) % 251) as u8);
            }
            self.pages.insert(offset / PAGE, page);
            offset += len;
        }
    }

    pub fn set_serial(&mut self, serial: &str) {
        self.info.serial = serial.to_string();
    }

    pub fn stats(&self) -> (u64, u64, u64, u64) {
        (
            self.writes_performed,
            self.reads_performed,
            self.flushes,
            self.bytes_written,
        )
    }

    pub fn resident_bytes(&self) -> u64 {
        self.pages.values().map(|page| page.len() as u64).sum()
    }

    pub fn peek(&self, offset: u64, len: usize) -> Vec<u8> {
        let mut buffer = vec![0u8; len];
        let mut cursor = 0u64;
        while (cursor as usize) < len {
            let absolute = offset + cursor;
            let page_index = absolute / PAGE;
            let within = (absolute % PAGE) as usize;
            let take = ((len - cursor as usize).min((PAGE as usize) - within)) as usize;
            if let Some(page) = self.pages.get(&page_index) {
                let end = (within + take).min(page.len());
                let available = end.saturating_sub(within);
                buffer[cursor as usize..cursor as usize + available]
                    .copy_from_slice(&page[within..end]);
            }
            cursor += take as u64;
        }
        buffer
    }

    pub fn corrupt(&mut self, offset: u64) {
        let page_index = offset / PAGE;
        let within = (offset % PAGE) as usize;
        let page = self
            .pages
            .entry(page_index)
            .or_insert_with(|| vec![0u8; PAGE as usize]);
        if within < page.len() {
            page[within] ^= 0x01;
        }
    }

    fn store(&mut self, offset: u64, data: &[u8]) {
        let mut cursor = 0usize;
        while cursor < data.len() {
            let absolute = offset + cursor as u64;
            let page_index = absolute / PAGE;
            let within = (absolute % PAGE) as usize;
            let take = (data.len() - cursor).min((PAGE as usize) - within);
            let page = self
                .pages
                .entry(page_index)
                .or_insert_with(|| vec![0u8; PAGE as usize]);
            if page.len() < within + take {
                page.resize(within + take, 0);
            }
            page[within..within + take].copy_from_slice(&data[cursor..cursor + take]);
            cursor += take;
        }
    }

    fn load(&self, offset: u64, buffer: &mut [u8]) {
        let mut cursor = 0usize;
        while cursor < buffer.len() {
            let absolute = offset + cursor as u64;
            let page_index = absolute / PAGE;
            let within = (absolute % PAGE) as usize;
            let take = (buffer.len() - cursor).min((PAGE as usize) - within);
            if let Some(page) = self.pages.get(&page_index) {
                let end = (within + take).min(page.len());
                let available = end.saturating_sub(within);
                buffer[cursor..cursor + available].copy_from_slice(&page[within..end]);
            }
            cursor += take;
        }
    }
}

impl BlockDevice for MockDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.check_alignment(offset, buffer.len() as u64)?;
        self.check_bounds(offset, buffer.len() as u64)?;
        if let MockFault::DisconnectAfter(limit) = self.fault {
            if self.bytes_written >= limit {
                return Err(DeviceError::Disconnected("mock device removed".to_string()));
            }
        }
        if let MockFault::ShortReadAfter(limit) = self.fault {
            if offset >= limit && buffer.len() > 512 {
                let partial = (buffer.len() / 2 / 512) * 512;
                self.load(offset, &mut buffer[..partial]);
                return Err(DeviceError::ShortRead {
                    wanted: buffer.len() as u64,
                    got: partial as u64,
                });
            }
        }
        if let MockFault::ReadErrorAt(point) = self.fault {
            if offset <= point && point < offset + buffer.len() as u64 {
                return Err(DeviceError::Io("mock read error".to_string()));
            }
        }
        self.load(offset, buffer);
        self.reads_performed += 1;
        Ok(())
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.check_alignment(offset, data.len() as u64)?;
        self.check_bounds(offset, data.len() as u64)?;
        if !self.info.writable {
            return Err(DeviceError::ReadOnly);
        }
        if let MockFault::DisconnectAfter(limit) = self.fault {
            if self.bytes_written >= limit {
                return Err(DeviceError::Disconnected("mock device removed".to_string()));
            }
        }
        if let MockFault::FailAllWritesAfter(limit) = self.fault {
            if offset >= limit {
                return Err(DeviceError::Io("mock write failure".to_string()));
            }
        }
        if let MockFault::ShortWriteAfter(limit) = self.fault {
            if offset >= limit && data.len() > 512 {
                let partial = (data.len() / 2 / 512) * 512;
                self.store(offset, &data[..partial]);
                self.bytes_written += partial as u64;
                self.writes_performed += 1;
                return Err(DeviceError::ShortWrite {
                    wanted: data.len() as u64,
                    wrote: partial as u64,
                });
            }
        }
        self.store(offset, data);
        if let MockFault::BitFlipAt(point) = self.fault {
            if point >= offset && point < offset + data.len() as u64 {
                self.corrupt(point);
            }
        }
        self.bytes_written += data.len() as u64;
        self.writes_performed += 1;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.flushes += 1;
        Ok(())
    }
}
