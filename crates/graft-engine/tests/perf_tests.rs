#![cfg(all(target_os = "linux", not(debug_assertions)))]

use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::build_plan;
use graft_core::verdict::Verdict;
use graft_engine::device::{BlockDevice, DeviceError, DeviceInfo};
use graft_engine::evidence::Evidence;
use graft_engine::run;
use graft_engine::runner::RunConfig;
use std::collections::BTreeMap;

const SEED: [u8; 32] = [0x35u8; 32];
const PAGE: u64 = 4096;
const SECTOR: u64 = 512;
const WINDOWS_BYTES: u64 = 120_000_000_000;
const MEMORY_LIMIT_KIB: u64 = 512 * 1024;

struct SparseDevice {
    info: DeviceInfo,
    pages: BTreeMap<u64, Vec<u8>>,
    bytes_written: u64,
}

impl SparseDevice {
    fn new(name: &str, serial: &str, capacity_bytes: u64) -> SparseDevice {
        SparseDevice {
            info: DeviceInfo {
                name: name.to_string(),
                serial: serial.to_string(),
                capacity_bytes,
                sector_size: SECTOR as u32,
                writable: true,
            },
            pages: BTreeMap::new(),
            bytes_written: 0,
        }
    }
}

fn pieces(offset: u64, len: usize) -> impl Iterator<Item = (u64, usize, usize, usize)> {
    let mut cursor = 0usize;
    std::iter::from_fn(move || {
        if cursor >= len {
            return None;
        }
        let absolute = offset + cursor as u64;
        let within = (absolute % PAGE) as usize;
        let take = (len - cursor).min(PAGE as usize - within);
        let piece = (absolute / PAGE, within, cursor, take);
        cursor += take;
        Some(piece)
    })
}

impl BlockDevice for SparseDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        buffer.fill(0);
        for (page, within, at, take) in pieces(offset, buffer.len()) {
            if let Some(stored) = self.pages.get(&page) {
                buffer[at..at + take].copy_from_slice(&stored[within..within + take]);
            }
        }
        Ok(())
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        for (page, within, at, take) in pieces(offset, data.len()) {
            let part = &data[at..at + take];
            if part.iter().all(|byte| *byte == 0) && !self.pages.contains_key(&page) {
                continue;
            }
            let stored = self
                .pages
                .entry(page)
                .or_insert_with(|| vec![0u8; PAGE as usize]);
            stored[within..within + take].copy_from_slice(part);
        }
        self.bytes_written += data.len() as u64;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }
}

fn disk(index: u32, serial: &str, capacity_bytes: u64) -> DiskFacts {
    DiskFacts {
        index,
        model: "Perf disk".to_string(),
        serial: serial.to_string(),
        bus: BusType::Nvme,
        capacity_bytes,
        sector_size: SECTOR as u32,
        partition_style: PartitionStyle::Gpt,
        removable: false,
        read_only: false,
        dynamic: false,
        storage_spaces: false,
        system_flag: index == 0,
        boot_flag: index == 0,
        smart_flagged: false,
        volumes: Vec::new(),
    }
}

fn source_facts() -> SourceFacts {
    let sizes = [
        (PartitionKind::Esp, ESP_TYPE, "FAT32", 100 << 20),
        (PartitionKind::Msr, MSR_TYPE, "", 16 << 20),
        (
            PartitionKind::Windows,
            BASIC_DATA_TYPE,
            "NTFS",
            WINDOWS_BYTES,
        ),
        (PartitionKind::WinRe, WINRE_TYPE, "NTFS", 512 << 20),
    ];
    let mut next = 2048u64;
    let partitions = sizes
        .into_iter()
        .zip(1u32..)
        .map(|((kind, type_guid, fs, bytes), index)| {
            let sectors = bytes.div_ceil(SECTOR).next_multiple_of(2048);
            let first_lba = next;
            next += sectors;
            SourcePartition {
                index,
                kind,
                type_guid,
                unique_guid: Guid::derive(&SEED, index),
                first_lba,
                last_lba: next - 1,
                attributes: 0,
                name: format!("p{index}"),
                fs: fs.to_string(),
                used_bytes: 0,
            }
        })
        .collect();
    SourceFacts {
        disk: disk(0, "PERF-SRC", 128_035_676_160),
        windows_build: 22631,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions,
        multi_disk: false,
        windows_partition_index: 3,
        virtual_machine: false,
    }
}

fn peak_resident_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[test]
fn m_perf_01_a_120_gb_run_stays_under_512_mib() {
    let facts = source_facts();
    let destination_facts = disk(1, "PERF-DST", 256_060_514_304);
    let plan = build_plan(&facts, &destination_facts, &SEED).unwrap();
    assert!(plan.total_copy_bytes() >= WINDOWS_BYTES);
    let mut source = SparseDevice::new("source", "PERF-SRC", 128_035_676_160);
    let mut destination = SparseDevice::new("destination", "PERF-DST", 256_060_514_304);
    let root = std::env::temp_dir().join(format!("graft-perf-{}", std::process::id()));
    let store = Evidence::create_new(&root, "perf").unwrap();
    let config = RunConfig {
        run_id: store.run_id().to_string(),
        typed_serial: "PERF-DST".to_string(),
        confirm_destroy: "ERASE PERF-DST".to_string(),
        evidence_dir: Some(root.clone()),
        ..RunConfig::default()
    };
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config,
        None,
        Some(&store),
        None,
    )
    .unwrap();
    let peak = peak_resident_kib();
    std::fs::remove_dir_all(&root).unwrap();
    println!("peak resident {peak} KiB");
    assert_eq!(report.verdict, Verdict::Incomplete);
    assert!(destination.bytes_written >= plan.total_copy_bytes());
    assert!(peak < MEMORY_LIMIT_KIB, "peak resident {peak} KiB");
}
