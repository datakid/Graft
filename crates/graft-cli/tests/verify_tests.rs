use graft_cli::{execute, parse, Machine, Options};
use graft_core::facts::PartitionKind;
use graft_core::layout::LayoutPlan;
use graft_engine::device::{BlockDevice, CancelToken, DeviceError, DeviceInfo};
use graft_engine::mock::MockDevice;
use graft_engine::recheck::recheck;
use graft_engine::Progress;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

static ONE_MIGRATION: Mutex<()> = Mutex::new(());

const SERIAL: &str = "DST-SYNTH-001";

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|item| item.to_string()).collect()
}

fn scratch(tag: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("graft-cli-verify-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

const FAT_SECTOR: usize = 512;
const FAT_DATA_START: usize = 1024;

fn fat_cluster_offset(cluster: u32) -> usize {
    FAT_DATA_START + (cluster as usize - 2) * FAT_SECTOR
}

fn fat_dir_entry(
    image: &mut [u8],
    cluster: u32,
    slot: usize,
    name: &[u8; 11],
    attributes: u8,
    first: u32,
    size: u32,
) {
    let base = fat_cluster_offset(cluster) + slot * 32;
    image[base..base + 11].copy_from_slice(name);
    image[base + 11] = attributes;
    image[base + 20..base + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    image[base + 26..base + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
    image[base + 28..base + 32].copy_from_slice(&size.to_le_bytes());
}

fn fat_entry(image: &mut [u8], cluster: u32, value: u32) {
    let offset = FAT_SECTOR + cluster as usize * 4;
    image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn fat_short_checksum(name: &[u8; 11]) -> u8 {
    let mut sum = 0u8;
    for byte in name {
        sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(*byte);
    }
    sum
}

fn fat_long_name_entry(image: &mut [u8], cluster: u32, slot: usize, text: &str, short: &[u8; 11]) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut padded = [0xFFFFu16; 13];
    padded[..units.len()].copy_from_slice(&units);
    padded[units.len()] = 0;
    let base = fat_cluster_offset(cluster) + slot * 32;
    image[base] = 0x41;
    image[base + 11] = 0x0F;
    image[base + 13] = fat_short_checksum(short);
    let positions: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
    for (unit, position) in padded.iter().zip(positions) {
        image[base + position..base + position + 2].copy_from_slice(&unit.to_le_bytes());
    }
}

fn fat32_esp_image(loader_name: &[u8; 11]) -> Vec<u8> {
    let mut image = vec![0u8; FAT_DATA_START + 16 * FAT_SECTOR];
    image[0] = 0xEB;
    image[1] = 0x58;
    image[2] = 0x90;
    image[11..13].copy_from_slice(&512u16.to_le_bytes());
    image[13] = 1;
    image[14..16].copy_from_slice(&1u16.to_le_bytes());
    image[16] = 1;
    image[21] = 0xF8;
    image[24..26].copy_from_slice(&32u16.to_le_bytes());
    image[26..28].copy_from_slice(&64u16.to_le_bytes());
    image[32..36].copy_from_slice(&(1u32 + 1 + 16).to_le_bytes());
    image[36..40].copy_from_slice(&1u32.to_le_bytes());
    image[44..48].copy_from_slice(&2u32.to_le_bytes());
    image[510] = 0x55;
    image[511] = 0xAA;
    fat_entry(&mut image, 0, 0x0FFF_FFF8);
    fat_entry(&mut image, 1, 0x0FFF_FFFF);
    for cluster in 2..7u32 {
        fat_entry(&mut image, cluster, 0x0FFF_FFFF);
    }
    fat_dir_entry(&mut image, 2, 0, b"EFI        ", 0x10, 3, 0);
    fat_long_name_entry(&mut image, 3, 0, "Microsoft", b"MICROS~1   ");
    fat_dir_entry(&mut image, 3, 1, b"MICROS~1   ", 0x10, 4, 0);
    fat_dir_entry(&mut image, 4, 0, b"BOOT       ", 0x10, 5, 0);
    fat_dir_entry(&mut image, 5, 0, loader_name, 0x20, 6, 1234);
    image
}

fn run_options(evidence: &Path) -> Options {
    parse(&args(&[
        "run",
        "--seed",
        "verify",
        "--confirm-serial",
        SERIAL,
        "--confirm-destroy",
        "ERASE DST-SYNTH-001",
        "--accept-warnings",
        SERIAL,
        "--evidence",
        evidence.to_str().unwrap(),
    ]))
    .unwrap()
}

struct Migrated {
    directory: PathBuf,
    run: PathBuf,
    plan: LayoutPlan,
    destination: MockDevice,
    _memory: MutexGuard<'static, ()>,
}

impl Migrated {
    fn verify(&mut self) -> i32 {
        let record = graft_cli::load_run_record(&self.run).unwrap();
        graft_cli::verify_destination(&record, &mut self.destination)
    }

    fn start_of(&self, kind: PartitionKind) -> u64 {
        self.plan
            .partitions
            .iter()
            .find(|partition| partition.kind == kind)
            .unwrap()
            .first_lba
            * u64::from(self.plan.sector_size)
    }
}

impl Drop for Migrated {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn migrated(tag: &str, esp: Option<&[u8]>) -> Migrated {
    let memory = ONE_MIGRATION.lock().unwrap_or_else(PoisonError::into_inner);
    let directory = scratch(tag);
    let options = run_options(&directory);
    let mut source_facts = graft_cli::source_for(&options);
    source_facts.disk.volumes[0].mount_point = Some("Q:\\".to_string());
    let destination_facts = graft_cli::destination_for(&options);
    let checked = graft_cli::preflight(&options, &source_facts, &destination_facts).unwrap();
    let plan = checked.plan.clone();
    let sector = plan.sector_size;
    let mut source = MockDevice::new(
        "source",
        &source_facts.disk.serial,
        (plan.source_last_used_lba + 1) * u64::from(sector),
        sector,
    );
    let mut destination = MockDevice::new(
        "destination",
        &destination_facts.serial,
        plan.destination_sectors * u64::from(sector),
        sector,
    );
    source.fill(0x9A);
    if let Some(image) = esp {
        let first = plan
            .partitions
            .iter()
            .find(|partition| partition.kind == PartitionKind::Esp)
            .unwrap()
            .source_first_lba;
        source.write_at(first * u64::from(sector), image).unwrap();
    }
    let mut machine = Machine {
        source_facts,
        destination_facts,
        source: &mut source,
        destination: &mut destination,
    };
    let done = graft_cli::transfer(
        &options,
        &checked,
        &mut machine,
        &CancelToken::new(),
        &Progress::default(),
        None,
    )
    .unwrap();
    let run = done.store.root().to_path_buf();
    graft_cli::end_run(
        done.outcome,
        Some(&done.store),
        &machine.source_facts.disk,
        &machine.destination_facts,
        machine.source_facts.windows_build,
    );
    Migrated {
        directory,
        run,
        plan,
        destination,
        _memory: memory,
    }
}

fn booting() -> Vec<u8> {
    fat32_esp_image(b"BOOTMGFWEFI")
}

#[test]
fn u_cli_verify_of_a_run_is_partly_checked_and_writes_nothing() {
    let mut state = migrated("holds", Some(&booting()));
    let before = state.destination.stats();
    assert_eq!(state.verify(), graft_cli::EXIT_ABORTED);
    let after = state.destination.stats();
    assert_eq!((after.0, after.3), (before.0, before.3));
}

#[test]
fn u_cli_verify_never_passes_a_changed_windows_partition() {
    let mut state = migrated("windows", Some(&booting()));
    let windows = state.start_of(PartitionKind::Windows);
    state.destination.corrupt(windows + 100);
    assert_eq!(state.verify(), graft_cli::EXIT_ABORTED);
}

#[test]
fn u_cli_verify_fails_when_a_partition_changed_after_the_run() {
    let mut state = migrated("content", Some(&booting()));
    let recovery = state.start_of(PartitionKind::WinRe);
    state.destination.corrupt(recovery + 100);
    assert_eq!(state.verify(), graft_cli::EXIT_FAIL);
}

#[test]
fn u_cli_verify_fails_when_the_partition_table_changed() {
    let mut state = migrated("table", Some(&booting()));
    state.destination.corrupt(1024 + 40);
    assert_eq!(state.verify(), graft_cli::EXIT_FAIL);
}

#[test]
fn u_cli_verify_fails_when_the_manifest_leaves_a_segment_unverified() {
    let mut state = migrated("manifest", Some(&booting()));
    let path = state.run.join("manifest.tsv");
    let text = std::fs::read_to_string(&path).unwrap();
    let shorter: Vec<&str> = text.lines().skip(1).collect();
    std::fs::write(&path, format!("{}\n", shorter.join("\n"))).unwrap();
    assert_eq!(state.verify(), graft_cli::EXIT_FAIL);
}

#[test]
fn u_cli_verify_fails_without_a_boot_loader() {
    let mut state = migrated("loader", Some(&fat32_esp_image(b"OTHER   BIN")));
    assert_eq!(state.verify(), graft_cli::EXIT_FAIL);
}

#[test]
fn u_cli_verify_cannot_be_made_on_an_unreadable_esp_or_another_disk() {
    let mut state = migrated("unreadable", None);
    assert_eq!(state.verify(), graft_cli::EXIT_ABORTED);
    let mut other = MockDevice::new("destination", "OTHER-SERIAL", 2 * 1024 * 1024 * 1024, 512);
    let record = graft_cli::load_run_record(&state.run).unwrap();
    assert_eq!(
        graft_cli::verify_destination(&record, &mut other),
        graft_cli::EXIT_ABORTED
    );
    assert_eq!(other.stats().0, 0);
}

#[test]
fn u_cli_verify_command_does_not_repeat_the_recorded_verdict() {
    let directory = scratch("command");
    std::fs::write(directory.join("verdict.txt"), "PASS\n").unwrap();
    let evidence = directory.to_str().unwrap();
    let verify = parse(&args(&["verify", "--evidence", evidence])).unwrap();
    assert_eq!(execute(&verify), graft_cli::EXIT_ABORTED);
    let report = parse(&args(&["report", "--evidence", evidence])).unwrap();
    assert_eq!(execute(&report), graft_cli::EXIT_PASS);
    let bare = parse(&args(&["verify"])).unwrap();
    assert_eq!(execute(&bare), graft_cli::EXIT_USAGE);
    let _ = std::fs::remove_dir_all(&directory);
}

struct Reporting<'a> {
    inner: &'a mut MockDevice,
    info: DeviceInfo,
}

impl BlockDevice for Reporting<'_> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.inner.flush()
    }
}

#[test]
fn u_cli_verify_reads_only_a_disk_of_the_planned_size() {
    let mut state = migrated("size", Some(&booting()));
    let record = graft_cli::load_run_record(&state.run).unwrap();
    let needed = record.plan.destination_sectors * u64::from(record.plan.sector_size);
    let real = state.destination.info().clone();
    for (capacity, sector_size, reads) in [
        (needed - u64::from(real.sector_size), 512, false),
        (needed, 4096, false),
        (needed + (1 << 30), 512, true),
    ] {
        let mut info = real.clone();
        info.capacity_bytes = capacity;
        info.sector_size = sector_size;
        let before = state.destination.stats();
        let mut disk = Reporting {
            inner: &mut state.destination,
            info,
        };
        assert_eq!(
            graft_cli::verify_destination(&record, &mut disk),
            graft_cli::EXIT_ABORTED,
            "{capacity} {sector_size}"
        );
        let read = state.destination.stats() != before;
        assert_eq!(read, reads, "{capacity} {sector_size}");
    }
}

#[test]
fn u_cli_verify_names_the_part_that_differs() {
    let mut state = migrated("names", Some(&booting()));
    let record = graft_cli::load_run_record(&state.run).unwrap();
    let recovery = state.start_of(PartitionKind::WinRe);
    let index = record
        .plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::WinRe)
        .unwrap()
        .source_index;
    state.destination.corrupt(recovery + 100);
    state.destination.corrupt(1024 + 40);
    let checks = recheck(
        &mut state.destination,
        &record.plan,
        &record.manifest,
        graft_engine::CHUNK_BYTES,
    );
    assert_eq!(checks[0].detail, "differs from plan.json: primary entries");
    assert_eq!(
        checks[3].detail,
        format!(
            "partition {index} ({}) differs at {recovery}",
            PartitionKind::WinRe.as_str()
        )
    );
}
