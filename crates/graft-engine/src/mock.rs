use crate::boot::{BootError, BootReadBack, BootWriter};
use crate::device::{BlockDevice, DeviceError, DeviceInfo};
use crate::snapshot::{SnapshotError, SnapshotProvider, SnapshotSet};
use graft_core::facts::PartitionKind;
use graft_core::guid::Guid;
use graft_core::layout::LayoutPlan;
use std::collections::BTreeMap;
use std::time::Duration;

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
            let take = (len - cursor as usize).min((PAGE as usize) - within);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockBootStore {
    Readable,
    Unreadable,
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MockFallbackLoader {
    Matching,
    Missing,
    Different,
}

#[derive(Debug)]
pub struct MockBootWriter {
    store: MockBootStore,
    files_installed: bool,
    loader_installed: bool,
    fallback: MockFallbackLoader,
    creates_entry: bool,
    entries: Vec<(Guid, Guid)>,
    entry_target: Option<(Guid, Guid)>,
    source_bcd: Vec<u8>,
    source_bcd_baseline: Vec<u8>,
}

impl MockBootWriter {
    pub fn new() -> MockBootWriter {
        MockBootWriter {
            store: MockBootStore::Readable,
            files_installed: false,
            loader_installed: true,
            fallback: MockFallbackLoader::Matching,
            creates_entry: true,
            entries: Vec::new(),
            entry_target: None,
            source_bcd: b"source-bcd".to_vec(),
            source_bcd_baseline: b"source-bcd".to_vec(),
        }
    }

    pub fn with_store(mut self, store: MockBootStore) -> MockBootWriter {
        self.store = store;
        self
    }

    pub fn without_loader(mut self) -> MockBootWriter {
        self.loader_installed = false;
        self
    }

    pub fn without_bcd_entry(mut self) -> MockBootWriter {
        self.creates_entry = false;
        self
    }

    pub fn with_missing_fallback_loader(mut self) -> MockBootWriter {
        self.fallback = MockFallbackLoader::Missing;
        self
    }

    pub fn with_different_fallback_loader(mut self) -> MockBootWriter {
        self.fallback = MockFallbackLoader::Different;
        self
    }

    pub fn with_entry_target(mut self, disk: Guid, partition: Guid) -> MockBootWriter {
        self.entry_target = Some((disk, partition));
        self
    }

    pub fn tamper_source_bcd(&mut self) {
        self.source_bcd.push(0x01);
    }

    pub fn windows_entry_count(&self) -> usize {
        self.entries.len()
    }
}

impl Default for MockBootWriter {
    fn default() -> MockBootWriter {
        MockBootWriter::new()
    }
}

impl BootWriter for MockBootWriter {
    fn install_boot_files(&mut self, plan: &LayoutPlan) -> Result<(), BootError> {
        let has_esp = plan
            .partitions
            .iter()
            .any(|partition| partition.kind == PartitionKind::Esp);
        if !has_esp {
            return Err(BootError::Install("plan has no ESP".to_string()));
        }
        let windows = plan
            .partitions
            .iter()
            .find(|partition| partition.kind == PartitionKind::Windows)
            .ok_or_else(|| BootError::Install("plan has no Windows partition".to_string()))?;
        self.files_installed = true;
        if self.creates_entry {
            let target = self
                .entry_target
                .unwrap_or((plan.disk_guid, windows.new_unique_guid));
            self.entries.push(target);
        }
        Ok(())
    }

    fn ensure_fallback_loader(&mut self, _plan: &LayoutPlan) -> Result<(), BootError> {
        if !self.files_installed {
            return Err(BootError::Install("boot files not installed".to_string()));
        }
        match self.fallback {
            MockFallbackLoader::Matching => {}
            MockFallbackLoader::Missing => self.fallback = MockFallbackLoader::Matching,
            MockFallbackLoader::Different => {
                return Err(BootError::Install(
                    "bootx64.efi differs from bootmgfw.efi, not overwritten".to_string(),
                ));
            }
        }
        Ok(())
    }

    fn read_back(&mut self) -> Result<BootReadBack, BootError> {
        match self.store {
            MockBootStore::Missing => Err(BootError::StoreMissing(
                "destination BCD store absent".to_string(),
            )),
            MockBootStore::Unreadable => Err(BootError::StoreUnreadable(
                "destination BCD store access denied".to_string(),
            )),
            MockBootStore::Readable => {
                if self.files_installed
                    && self.loader_installed
                    && self.fallback == MockFallbackLoader::Different
                {
                    return Err(BootError::StoreUnreadable(
                        "bootx64.efi differs from bootmgfw.efi".to_string(),
                    ));
                }
                let (disk, partition) = self
                    .entries
                    .first()
                    .copied()
                    .unwrap_or((Guid::ZERO, Guid::ZERO));
                Ok(BootReadBack {
                    windows_entry_count: self.entries.len(),
                    device_disk_guid: disk,
                    device_partition_guid: partition,
                    osdevice_disk_guid: disk,
                    osdevice_partition_guid: partition,
                    loader_present: self.files_installed
                        && self.loader_installed
                        && self.fallback == MockFallbackLoader::Matching,
                    source_bcd_digest_unchanged: self.source_bcd == self.source_bcd_baseline,
                })
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockSnapshotFault {
    None,
    CreateFails(String),
    WriterFails(String),
    CreationDelay(Duration),
}

#[derive(Debug)]
pub struct MockSnapshotProvider {
    fault: MockSnapshotFault,
    device_fault: MockFault,
    volumes: Vec<(u64, u8)>,
    sector_size: u32,
    created: u64,
    live: Vec<String>,
    release_calls: u64,
}

impl MockSnapshotProvider {
    pub fn new(extent_len: u64, sector_size: u32, fill: u8) -> MockSnapshotProvider {
        MockSnapshotProvider {
            fault: MockSnapshotFault::None,
            device_fault: MockFault::None,
            volumes: vec![(extent_len, fill)],
            sector_size,
            created: 0,
            live: Vec::new(),
            release_calls: 0,
        }
    }

    pub fn with_volume(mut self, extent_len: u64, fill: u8) -> MockSnapshotProvider {
        self.volumes.push((extent_len, fill));
        self
    }

    pub fn with_fault(mut self, fault: MockSnapshotFault) -> MockSnapshotProvider {
        self.fault = fault;
        self
    }

    pub fn with_device_fault(mut self, fault: MockFault) -> MockSnapshotProvider {
        self.device_fault = fault;
        self
    }

    pub fn created_count(&self) -> u64 {
        self.created
    }

    pub fn live_count(&self) -> usize {
        self.live.len()
    }

    pub fn release_calls(&self) -> u64 {
        self.release_calls
    }
}

impl SnapshotProvider for MockSnapshotProvider {
    type Device = MockDevice;

    fn create(&mut self, timeout: Duration) -> Result<SnapshotSet<MockDevice>, SnapshotError> {
        match &self.fault {
            MockSnapshotFault::None => {}
            MockSnapshotFault::CreateFails(message) => {
                return Err(SnapshotError::CreateFailed(message.clone()));
            }
            MockSnapshotFault::WriterFails(writer) => {
                return Err(SnapshotError::WriterFailed {
                    writer: writer.clone(),
                    message: "writer reported a failed state".to_string(),
                });
            }
            MockSnapshotFault::CreationDelay(delay) => {
                if *delay > timeout {
                    return Err(SnapshotError::Timeout(timeout));
                }
            }
        }
        self.created += 1;
        let id = format!("snapshot-{}", self.created);
        let devices = self
            .volumes
            .iter()
            .map(|&(extent_len, fill)| {
                let mut device = MockDevice::new("snapshot", &id, extent_len, self.sector_size)
                    .with_fault(self.device_fault);
                device.fill(fill);
                device
            })
            .collect();
        self.live.push(id.clone());
        Ok(SnapshotSet { id, devices })
    }

    fn release(&mut self, id: &str) -> Result<(), SnapshotError> {
        self.release_calls += 1;
        match self.live.iter().position(|live| live == id) {
            Some(position) => {
                self.live.remove(position);
                Ok(())
            }
            None => Err(SnapshotError::ReleaseFailed(format!(
                "snapshot {id} is not live"
            ))),
        }
    }
}
