use graft_core::error::GraftError;
use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::{build_plan, LayoutPlan, PlanError};
use graft_core::verdict::{BootCheck, RunOutcome, Verdict};
use graft_engine::boot::{boot_checks_from_read_back, BootError, BootWriter};
use graft_engine::device::{BlockDevice, DeviceError, DeviceInfo};
use graft_engine::guarded::GuardedWriter;
use graft_engine::mock::{
    MockBootStore, MockBootWriter, MockDevice, MockFault, MockSnapshotFault, MockSnapshotProvider,
};
use graft_engine::run;
use graft_engine::runner::{
    check_boot_configuration, classify_resume, compare_table, environment_text,
    read_partition_table, write_backup_table, write_primary_table, RunConfig, RunReport,
};
use graft_engine::snapshot::SnapshotBackedSource;
use graft_engine::verify::DigestAccumulator;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

const SEED: [u8; 32] = [0x77u8; 32];

fn source_disk() -> DiskFacts {
    DiskFacts {
        index: 0,
        model: "Source NVMe".to_string(),
        serial: "SRC0001".to_string(),
        bus: BusType::Nvme,
        capacity_bytes: 64 * 1024 * 1024,
        sector_size: 512,
        partition_style: PartitionStyle::Gpt,
        removable: false,
        read_only: false,
        dynamic: false,
        storage_spaces: false,
        system_flag: true,
        boot_flag: true,
        smart_flagged: false,
        volumes: Vec::new(),
    }
}

fn destination_disk() -> DiskFacts {
    DiskFacts {
        index: 1,
        model: "Destination NVMe".to_string(),
        serial: "DST0001".to_string(),
        bus: BusType::Nvme,
        capacity_bytes: 128 * 1024 * 1024,
        sector_size: 512,
        partition_style: PartitionStyle::Unknown,
        removable: false,
        read_only: false,
        dynamic: false,
        storage_spaces: false,
        system_flag: false,
        boot_flag: false,
        smart_flagged: false,
        volumes: Vec::new(),
    }
}

fn source_facts() -> SourceFacts {
    let partition = |index: u32, kind: PartitionKind, first_lba: u64, last_lba: u64, name: &str| {
        SourcePartition {
            index,
            kind,
            type_guid: match kind {
                PartitionKind::Esp => ESP_TYPE,
                PartitionKind::Msr => MSR_TYPE,
                PartitionKind::WinRe => WINRE_TYPE,
                _ => BASIC_DATA_TYPE,
            },
            unique_guid: Guid::derive(&SEED, index),
            first_lba,
            last_lba,
            attributes: 0,
            name: name.to_string(),
            fs: if kind == PartitionKind::Esp {
                "FAT32".to_string()
            } else {
                "NTFS".to_string()
            },
            used_bytes: 0,
        }
    };
    SourceFacts {
        disk: source_disk(),
        windows_build: 22631,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions: vec![
            partition(0, PartitionKind::Esp, 2048, 4095, "EFI System Partition"),
            partition(
                1,
                PartitionKind::Msr,
                4096,
                8191,
                "Microsoft reserved partition",
            ),
            partition(
                2,
                PartitionKind::Windows,
                8192,
                120_000,
                "Basic data partition",
            ),
            partition(3, PartitionKind::WinRe, 120_001, 130_000, "Recovery"),
        ],
        multi_disk: false,
        windows_partition_index: 2,
        virtual_machine: false,
    }
}

fn devices() -> (MockDevice, MockDevice, graft_core::layout::LayoutPlan) {
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x41);
    let destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512);
    (source, destination, plan)
}

fn io_message(result: Result<RunReport, GraftError>) -> String {
    match result {
        Err(GraftError::Io(message)) => message,
        other => panic!(
            "expected GraftError::Io, got {:?}",
            other.map(|report| report.verdict)
        ),
    }
}

fn write_partition_table(
    writer: &mut GuardedWriter,
    device: &mut MockDevice,
    plan: &LayoutPlan,
) -> Result<(), GraftError> {
    write_primary_table(writer, device, plan)?;
    write_backup_table(writer, device, plan)
}

fn config() -> RunConfig {
    RunConfig {
        run_id: "test".to_string(),
        typed_serial: "DST0001".to_string(),
        confirm_destroy: "ERASE DST0001".to_string(),
        chunk_bytes: 1024 * 1024,
        seed: SEED,
        evidence_dir: None,
        failpoint: None,
        windows_build: 22631,
        destination_model: "Destination NVMe".to_string(),
        source_model: source_disk().model,
        progress: graft_engine::Progress::default(),
        clock: graft_engine::runner::monotonic_millis,
    }
}

#[test]
fn t_copy_01_source_digests_match_independent_hash() {
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.outcome.mismatches.len(), 0, "unexpected mismatches");
    assert!(report.outcome.segments_total > 0);
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let mut buffer = vec![0u8; 4096];
    source
        .read_at(windows.source_first_lba * 512, &mut buffer)
        .unwrap();
    let mut accumulator = DigestAccumulator::new();
    accumulator.update(&buffer);
    let (independent, _bytes) = accumulator.finish();
    let mut copied = vec![0u8; 4096];
    destination
        .read_at(windows.first_lba * 512, &mut copied)
        .unwrap();
    assert_eq!(independent, graft_core::manifest::digest_bytes(&copied));
}

#[test]
fn t_copy_02_segments_cover_partition_exactly() {
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let mut covered = 0usize;
    for target in &plan.partitions {
        let segments = plan.segments_for(target, 1024 * 1024);
        assert_eq!(segments.is_empty(), target.copy_bytes == 0);
        covered += segments.len();
        let mut expected_offset = 0u64;
        for (offset, len) in &segments {
            assert_eq!(*offset, expected_offset);
            assert!(*len > 0);
            assert_eq!(len % 512, 0);
            expected_offset += len;
        }
        assert_eq!(expected_offset, target.copy_bytes);
    }
    assert!(covered >= plan.partitions.len() - 1);
}

#[test]
fn t_copy_03_unaligned_chunk_rejected() {
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.chunk_bytes = 513;
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        None,
        None,
    );
    let message = io_message(result);
    assert!(message.contains("unaligned access"), "got {message}");
}

#[test]
fn t_copy_04_short_write_detected() {
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::ShortWriteAfter(20_000_000));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x22);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    );
    assert!(
        matches!(result, Err(GraftError::ShortWrite { wanted, wrote }) if wrote < wanted),
        "got {:?}",
        result.map(|report| report.verdict)
    );
}

#[test]
fn t_copy_05_write_failure_aborts() {
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::FailAllWritesAfter(3 * 1024 * 1024));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x33);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    );
    let message = io_message(result);
    assert!(message.contains("mock write failure"), "got {message}");
}

#[test]
fn t_copy_06_cancel_before_start() {
    let (mut source, mut destination, plan) = devices();
    let token = graft_engine::device::CancelToken::new();
    token.cancel();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        Some(&token),
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Aborted);
    assert_eq!(
        destination.stats().0,
        0,
        "no writes may occur after cancellation"
    );
}

#[test]
fn t_copy_07_memory_chunk_bound() {
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let chunk = 1024 * 1024;
    let mut nonempty = 0usize;
    for target in &plan.partitions {
        let segments = plan.segments_for(target, chunk);
        assert_eq!(segments.is_empty(), target.copy_bytes == 0);
        nonempty += usize::from(!segments.is_empty());
        let mut total = 0u64;
        for (_, len) in &segments {
            assert!(*len > 0 && *len <= chunk);
            total += len;
        }
        assert_eq!(total, target.copy_bytes);
        let full = segments.iter().filter(|(_, len)| *len == chunk).count() as u64;
        assert_eq!(full, target.copy_bytes / chunk);
    }
    assert!(nonempty >= 1);
}

#[test]
fn t_copy_08_zero_length_partition_rejected_before_copy() {
    let mut facts = source_facts();
    facts.partitions[3].last_lba = facts.partitions[3].first_lba - 1;
    assert_eq!(
        build_plan(&facts, &destination_disk(), &SEED).err(),
        Some(PlanError::EmptyPartition { index: 3 })
    );
}

#[test]
fn t_verify_01_single_bit_corruption_detected() {
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let flipped = windows.first_lba * 512 + 2048;
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::BitFlipAt(flipped));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x41);
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Fail);
    assert_eq!(report.outcome.mismatches.len(), 1);
    let mismatch = &report.outcome.mismatches[0];
    assert_eq!(mismatch.partition, windows.source_index);
}

#[test]
fn t_verify_02_corruption_after_write_is_caught() {
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::BitFlipAt(40 * 512 * 1024));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x55);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Fail);
    assert!(!report.outcome.mismatches.is_empty());
    let first = &report.outcome.mismatches[0];
    assert_ne!(first.source_digest, first.destination_digest);
}

#[test]
fn t_verify_03_mismatch_has_offset_and_digests() {
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::BitFlipAt(62 * 1024 * 1024 + 512));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x66);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Fail);
    let first = report.outcome.mismatches.first().unwrap();
    assert_eq!(first.source_digest.len(), 64);
    assert_eq!(first.destination_digest.len(), 64);
    assert!(first.len > 0);
}

#[test]
fn t_verify_04_table_crc_checked_on_destination() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let table = read_partition_table(&mut destination, plan.sector_size).unwrap();
    assert_eq!(
        table.entries.iter().filter(|e| e.is_used()).count(),
        plan.partitions.len()
    );
    let stored = table.header.entries_crc;
    destination.corrupt(1024);
    let mut raw = vec![0u8; 128 * 128];
    destination.read_at(1024, &mut raw).unwrap();
    let computed = graft_core::crc32::crc32(&raw);
    assert_ne!(stored, computed);
    assert_eq!(
        read_partition_table(&mut destination, plan.sector_size),
        Err(GraftError::EntriesCrc { stored, computed })
    );
    let mut header_sector = vec![0u8; 512];
    destination.read_at(512, &mut header_sector).unwrap();
    assert!(graft_core::gpt::GptHeader::parse(&header_sector).is_ok());
    let _ = source;
}

#[test]
fn t_verify_05_table_equality_field_by_field() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let table = read_partition_table(&mut destination, plan.sector_size).unwrap();
    assert_eq!(compare_table(&plan, &table), Ok(()));
    let mut tampered = table.clone();
    tampered.entries[0].attributes ^= 1;
    assert_eq!(
        compare_table(&plan, &tampered),
        Err(GraftError::DestinationTableMismatch(
            "partition 0 attributes".to_string()
        ))
    );
    let mut fewer = table.clone();
    fewer.entries[2] = graft_core::gpt::GptEntry::unused();
    assert_eq!(
        compare_table(&plan, &fewer),
        Err(GraftError::DestinationTableMismatch(
            "expected 4 partitions, found 3".to_string()
        ))
    );
    let _ = source;
}

#[test]
fn t_verify_06_no_downgrade_to_warning() {
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::BitFlipAt(30 * 512 * 1024));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x77);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict.exit_code(), 1);
    assert!(!report.verdict.is_success());
}

#[test]
fn t_verify_07_read_error_is_not_success() {
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::ReadErrorAt(50 * 1024 * 1024));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x11);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    );
    let message = io_message(result);
    assert!(message.contains("mock read error"), "got {message}");
}

#[test]
fn u_write_typed_confirmation_required() {
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.typed_serial = String::new();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert_eq!(destination.stats().0, 0);
}

#[test]
fn u_write_wrong_serial_rejected() {
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.typed_serial = "WRONG".to_string();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert_eq!(destination.stats().0, 0);
}

#[test]
fn u_write_serial_change_refuses_run() {
    let (mut source, mut destination, plan) = devices();
    destination.set_serial("SWAPPED");
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert_eq!(destination.stats().0, 0);
}

#[test]
fn u_write_guarded_writer_rejects_unarmed() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    let result = writer.write(&mut destination, 0, &[0u8; 512]);
    assert_eq!(
        result,
        Err(GraftError::Refused(vec!["writer not armed".to_string()]))
    );
    assert_eq!(destination.stats().0, 0);
    let _ = source;
}

#[test]
fn u_write_out_of_plan_rejected() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    let gap = plan.partitions.last().unwrap().last_lba * 512 + 512 * 4096;
    let result = writer.write(&mut destination, gap, &vec![0u8; 512]);
    assert_eq!(
        result,
        Err(GraftError::OutOfPlan {
            offset: gap,
            len: 512
        }),
        "unallocated destination area must be refused"
    );
    assert_eq!(destination.stats().0, 0);
    let _ = source;
}

#[test]
fn u_write_source_serial_equals_destination_refused() {
    let plan = build_plan(&source_facts(), &destination_disk(), &SEED).unwrap();
    let mut destination = MockDevice::new("destination", "SRC0001", 128 * 1024 * 1024, 512);
    let mut writer = GuardedWriter::new(&plan, "SRC0001", "SRC0001");
    writer.arm("SRC0001").unwrap();
    let result = writer.write(&mut destination, 0, &[0u8; 512]);
    assert_eq!(
        result,
        Err(GraftError::Refused(vec![
            "R01 destination resolves to source disk".to_string()
        ])),
        "R01 must block writes at the writer"
    );
    assert_eq!(destination.stats().0, 0);
}

#[test]
fn u_write_unaligned_write_refused() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    let result = writer.write(&mut destination, 0, &[0u8; 100]);
    assert_eq!(
        result,
        Err(GraftError::Unaligned {
            requested: 0,
            alignment: 512
        })
    );
    assert_eq!(destination.stats().0, 0);
    let _ = source;
}

#[test]
fn u_write_source_untouched() {
    let (mut source, mut destination, plan) = devices();
    let before_writes = source.stats().0;
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let mut before = vec![0u8; 4096];
    source
        .read_at(windows.source_first_lba * 512, &mut before)
        .unwrap();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        source.stats().0,
        before_writes,
        "source must never be written"
    );
    let mut after = vec![0u8; 4096];
    source
        .read_at(windows.source_first_lba * 512, &mut after)
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn u_write_write_order_documented() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let offsets: Vec<u64> = writer.writes().iter().map(|record| record.offset).collect();
    assert_eq!(offsets[0], 0, "protective MBR first");
    assert_eq!(offsets[1], 512, "primary header second");
    assert_eq!(offsets[2], 1024, "entry array third");
    let last = offsets[offsets.len() - 1];
    assert_eq!(
        last,
        (plan.destination_sectors - 1) * 512,
        "backup header last"
    );
    let _ = source;
}

#[test]
fn u_write_backup_gpt_relationship() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let mut table = read_partition_table(&mut destination, plan.sector_size).unwrap();
    assert_eq!(table.header.current_lba, 1);
    assert_eq!(table.header.backup_lba, plan.destination_sectors - 1);
    assert_eq!(
        table.verify_backup_relationship(plan.destination_sectors),
        Ok(())
    );
    let expected = plan.destination_sectors - 1;
    table.header.backup_lba = expected - 1;
    assert_eq!(
        table.verify_backup_relationship(plan.destination_sectors),
        Err(GraftError::BackupMismatch {
            expected,
            found: expected - 1
        })
    );
    table.header.backup_lba = expected;
    table.header.current_lba = 2;
    assert_eq!(
        table.verify_backup_relationship(plan.destination_sectors),
        Err(GraftError::BackupMismatch {
            expected: 1,
            found: expected
        })
    );
    let _ = source;
}

#[test]
fn u_write_stale_table_beyond_plan_erased() {
    let (source, mut destination, plan) = devices();
    destination.fill(0x5A);
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let table = read_partition_table(&mut destination, plan.sector_size).unwrap();
    let used = table.entries.iter().filter(|entry| entry.is_used()).count();
    assert_eq!(used, plan.partitions.len());
    for (slot, entry) in table.entries.iter().enumerate() {
        assert_eq!(entry.is_used(), slot < plan.partitions.len());
    }
    let _ = source;
}

#[test]
fn u_boot_missing_boot_loader_is_not_claimed() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let checks = check_boot_configuration(&mut destination, &plan).unwrap();
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0].0, graft_core::verdict::BootCheck::Unverified);
    assert!(
        checks[0].1.starts_with("ESP unreadable:"),
        "{}",
        checks[0].1
    );
    assert_eq!(checks[1].0, graft_core::verdict::BootCheck::Unverified);
    assert!(checks[1].1.starts_with("BCD store is not parsed"));
    let _ = source;
}

#[test]
fn u_boot_unverifiable_boot_means_not_pass() {
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Incomplete);
    assert_ne!(report.verdict, Verdict::Pass);
    assert_eq!(report.verdict.exit_code(), 3);
}

#[test]
fn t_evid_01_evidence_files_written() {
    let directory = std::env::temp_dir().join(format!("graft-evidence-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let store = graft_engine::evidence::Evidence::create(&directory, "run-1").unwrap();
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    for name in [
        "plan.txt",
        "plan.json",
        "environment.txt",
        "journal.tsv",
        "manifest.tsv",
        "verdict.txt",
        "log.txt",
    ] {
        assert!(store.exists(name), "missing {name}");
    }
    let verdict = store.read("verdict.txt").unwrap();
    assert!(verdict.contains(report.verdict.as_str()));
    assert!(store.read("environment.txt").unwrap().contains("DST0001"));
    assert!(!verdict.contains("C:\\"));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_evid_02_verdict_tokens_are_exact() {
    assert_eq!(graft_engine::evidence::verdict_token(Verdict::Pass), "PASS");
    assert_eq!(graft_engine::evidence::verdict_token(Verdict::Fail), "FAIL");
    assert_eq!(
        graft_engine::evidence::verdict_token(Verdict::Aborted),
        "ABORTED"
    );
    assert_eq!(
        graft_engine::evidence::verdict_token(Verdict::Refused),
        "REFUSED"
    );
    assert_eq!(
        graft_engine::evidence::verdict_token(Verdict::Incomplete),
        "INCOMPLETE"
    );
}

#[test]
fn t_evid_03_required_files_constant_matches_writer() {
    let directory = std::env::temp_dir().join(format!("graft-evidence2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let store = graft_engine::evidence::Evidence::create(&directory, "run-2").unwrap();
    let (mut source, mut destination, plan) = devices();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    for name in graft_engine::evidence::REQUIRED_FILES {
        assert!(
            store.exists(name),
            "REQUIRED_FILES lists {name} but it was not written"
        );
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_res_journal_records_every_phase() {
    use graft_core::journal::Event;
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    let sequence: Vec<(&str, Event)> = report
        .journal
        .entries()
        .iter()
        .filter(|entry| matches!(entry.event, Event::Enter | Event::Exit))
        .map(|entry| (entry.phase.as_str(), entry.event))
        .collect();
    let mut expected = Vec::new();
    for phase in [
        "Preflight",
        "Plan",
        "Confirm",
        "Snapshot",
        "LockDestination",
        "PartitionTable",
        "Copy",
        "Flush",
        "Verify",
        "BootConfig",
        "Report",
    ] {
        expected.push((phase, Event::Enter));
        expected.push((phase, Event::Exit));
    }
    assert_eq!(sequence, expected);
}

#[test]
fn u_res_destroyed_event_present() {
    use graft_core::journal::{Event, Phase};
    use graft_engine::runner::Boundary;
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert!(report.journal.state().unwrap().destroyed);
    let entries = report.journal.entries();
    let marker = entries
        .iter()
        .position(|entry| entry.event == Event::DestinationDestroyed)
        .unwrap();
    assert_eq!(entries[marker].phase, Phase::LockDestination);
    assert_eq!(entries[marker].detail, "serial=DST0001");
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry.event == Event::DestinationDestroyed)
            .count(),
        1
    );

    let (before, untouched, _plan, _error, first) =
        interrupted_at("destroyed-before", Phase::LockDestination, Boundary::Enter);
    assert!(!before.state().unwrap().destroyed);
    assert_eq!(untouched.stats().0, 0);

    let (marked, still_untouched, _plan, _error, second) =
        interrupted_at("destroyed-after", Phase::PartitionTable, Boundary::Enter);
    assert!(marked.state().unwrap().destroyed);
    assert_eq!(still_untouched.stats().0, 0);
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&second);
}

#[test]
fn u_res_resume_requires_resumable_phase() {
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    let mut journal = graft_core::journal::Journal::new();
    for phase in graft_core::journal::Phase::ORDERED
        .iter()
        .take_while(|p| **p != graft_core::journal::Phase::PartitionTable)
    {
        journal.append(*phase, graft_core::journal::Event::Enter, "");
        journal.append(*phase, graft_core::journal::Event::Exit, "");
    }
    journal.append(
        graft_core::journal::Phase::PartitionTable,
        graft_core::journal::Event::Enter,
        "",
    );
    let result = classify_resume(&journal, "DST0001", "DST0001");
    assert_eq!(
        result,
        Err(GraftError::Aborted(
            "phase PartitionTable is not resumable; a full re-run is required".to_string()
        ))
    );
    let _ = report;
}

#[test]
fn u_res_resume_allowed_from_copy() {
    let mut journal = graft_core::journal::Journal::new();
    for phase in graft_core::journal::Phase::ORDERED
        .iter()
        .take_while(|p| **p != graft_core::journal::Phase::Copy)
    {
        journal.append(*phase, graft_core::journal::Event::Enter, "");
        journal.append(*phase, graft_core::journal::Event::Exit, "");
    }
    journal.append(
        graft_core::journal::Phase::Copy,
        graft_core::journal::Event::Enter,
        "",
    );
    let phase = classify_resume(&journal, "DST0001", "DST0001").unwrap();
    assert_eq!(phase, graft_core::journal::Phase::Copy);
}

#[test]
fn u_res_resume_after_completion_refused() {
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    let mut journal = graft_core::journal::Journal::new();
    for phase in graft_core::journal::Phase::ORDERED {
        journal.append(phase, graft_core::journal::Event::Enter, "");
        journal.append(phase, graft_core::journal::Event::Exit, "");
    }
    let result = classify_resume(&journal, "DST0001", "DST0001");
    assert_eq!(
        result,
        Err(GraftError::Aborted(
            "run already recorded as complete".to_string()
        ))
    );
    let _ = report;
}

#[test]
fn u_res_manifest_marks_verified_segments() {
    let directory = evidence_directory("manifest");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-m").unwrap();
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    assert!(report.outcome.segments_total > 0);
    assert_eq!(
        report.outcome.segments_verified,
        report.outcome.segments_total
    );
    let manifest =
        graft_core::manifest::Manifest::parse(&store.read("manifest.tsv").unwrap()).unwrap();
    assert_eq!(
        manifest.records().len() as u64,
        report.outcome.segments_total
    );
    assert!(manifest.records().iter().all(|record| record.verified));
    assert!(manifest
        .records()
        .iter()
        .all(|record| record.digest.len() == 64));
    let copied: u64 = manifest.records().iter().map(|record| record.len).sum();
    assert_eq!(copied, plan.total_copy_bytes());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_env_environment_text_contains_serials() {
    let text = environment_text(&source_disk(), &destination_disk(), 22631);
    assert!(text.contains("SRC0001"));
    assert!(text.contains("DST0001"));
    assert!(text.contains("22631"));
    assert!(!text.contains("C:\\"));
}

#[test]
fn u_device_alignment_check() {
    let device = MockDevice::new("x", "S", 4096, 512);
    assert_eq!(device.check_alignment(0, 512), Ok(()));
    assert_eq!(
        device.check_alignment(1, 512),
        Err(DeviceError::Unaligned {
            offset: 1,
            len: 512,
            alignment: 512
        })
    );
    assert_eq!(
        device.check_alignment(0, 100),
        Err(DeviceError::Unaligned {
            offset: 0,
            len: 100,
            alignment: 512
        })
    );
    assert_eq!(device.check_alignment(512, 1024), Ok(()));
}

#[test]
fn u_device_bounds_check() {
    let device = MockDevice::new("x", "S", 4096, 512);
    assert_eq!(device.check_bounds(0, 4096), Ok(()));
    assert_eq!(
        device.check_bounds(0, 4608),
        Err(DeviceError::OutOfRange {
            offset: 0,
            len: 4608,
            capacity: 4096
        })
    );
    assert_eq!(
        device.check_bounds(4096, 512),
        Err(DeviceError::OutOfRange {
            offset: 4096,
            len: 512,
            capacity: 4096
        })
    );
    assert_eq!(
        device.check_bounds(u64::MAX, 512),
        Err(DeviceError::OutOfRange {
            offset: u64::MAX,
            len: 512,
            capacity: 4096
        })
    );
}

#[test]
fn u_device_read_only_refuses_write() {
    let mut device = MockDevice::new("x", "S", 4096, 512).read_only();
    assert_eq!(device.write_at(0, &[0u8; 512]), Err(DeviceError::ReadOnly));
}

#[test]
fn u_device_disconnect_mid_write() {
    let mut device =
        MockDevice::new("x", "S", 64 * 1024, 512).with_fault(MockFault::DisconnectAfter(4096));
    device.write_at(0, &vec![0u8; 8192]).unwrap();
    let result = device.write_at(8192, &vec![0u8; 512]);
    assert_eq!(
        result,
        Err(DeviceError::Disconnected("mock device removed".to_string()))
    );
    let info: &DeviceInfo = device.info();
    assert_eq!(info.sector_size, 512);
}

#[test]
fn u_device_flush_counted() {
    let mut device = MockDevice::new("x", "S", 4096, 512);
    device.flush().unwrap();
    device.flush().unwrap();
    assert_eq!(device.stats().2, 2);
}

fn windows_guid(plan: &LayoutPlan) -> Guid {
    plan.partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .unwrap()
        .new_unique_guid
}

fn configured_writer(writer: MockBootWriter, plan: &LayoutPlan, entries: usize) -> MockBootWriter {
    if entries == 0 {
        let mut writer = writer.without_bcd_entry();
        writer.install_boot_files(plan).unwrap();
        return writer;
    }
    let mut writer = writer;
    for _ in 0..entries {
        writer.install_boot_files(plan).unwrap();
    }
    writer
}

fn check_kinds(checks: &[(BootCheck, String)]) -> Vec<BootCheck> {
    checks.iter().map(|(check, _)| *check).collect()
}

fn verdict_of(checks: Vec<(BootCheck, String)>) -> Verdict {
    RunOutcome {
        segments_total: 1,
        segments_verified: 1,
        boot_checks: checks,
        ..RunOutcome::default()
    }
    .verdict()
}

fn verdict_through_run(mut writer: MockBootWriter) -> Verdict {
    run_with_boot(Some(&mut writer), &config()).unwrap().verdict
}

#[test]
fn m_boot_01_boot_entry() {
    let (_source, _destination, plan) = devices();
    let mut writer = MockBootWriter::new();
    assert_eq!(
        writer.ensure_fallback_loader(&plan),
        Err(BootError::Install("boot files not installed".to_string()))
    );
    assert_eq!(writer.windows_entry_count(), 0);
    writer.install_boot_files(&plan).unwrap();
    writer.ensure_fallback_loader(&plan).unwrap();
    assert_eq!(writer.windows_entry_count(), 1);
    let read_back = writer.read_back().unwrap();
    assert_eq!(read_back.windows_entry_count, 1);
    assert_eq!(read_back.device_disk_guid, plan.disk_guid);
    assert_eq!(read_back.device_partition_guid, windows_guid(&plan));
    for writer in [
        MockBootWriter::new(),
        MockBootWriter::new().with_missing_fallback_loader(),
    ] {
        assert_eq!(verdict_through_run(writer), Verdict::Pass);
    }
}

#[test]
fn m_boot_02_boot_loader_present() {
    let (_source, _destination, plan) = devices();
    let mut present = configured_writer(MockBootWriter::new(), &plan, 1);
    let checks = boot_checks_from_read_back(&plan, present.read_back());
    assert!(check_kinds(&checks).contains(&BootCheck::BootLoaderPresent));
    let mut absent = configured_writer(MockBootWriter::new().without_loader(), &plan, 1);
    let checks = boot_checks_from_read_back(&plan, absent.read_back());
    assert!(!check_kinds(&checks).contains(&BootCheck::BootLoaderPresent));
    assert!(checks.contains(&(
        BootCheck::Failed,
        "bootmgfw.efi absent from destination ESP".to_string()
    )));
    assert_eq!(verdict_of(checks), Verdict::Fail);
    for writer in [
        MockBootWriter::new().without_loader(),
        MockBootWriter::new().with_different_fallback_loader(),
    ] {
        assert_eq!(verdict_through_run(writer), Verdict::Fail);
    }
}

#[test]
fn u_boot_fallback_loader_is_repaired_when_missing() {
    let (_source, _destination, plan) = devices();
    let mut writer = MockBootWriter::new().with_missing_fallback_loader();
    writer.install_boot_files(&plan).unwrap();
    let before = boot_checks_from_read_back(&plan, writer.read_back());
    assert!(!check_kinds(&before).contains(&BootCheck::BootLoaderPresent));
    assert_eq!(verdict_of(before), Verdict::Fail);
    writer.ensure_fallback_loader(&plan).unwrap();
    let after = boot_checks_from_read_back(&plan, writer.read_back());
    assert_eq!(
        check_kinds(&after),
        vec![
            BootCheck::BootLoaderPresent,
            BootCheck::BcdReferencesDestination
        ]
    );
    assert_eq!(verdict_of(after), Verdict::Pass);
    assert_eq!(
        MockBootWriter::new()
            .with_missing_fallback_loader()
            .ensure_fallback_loader(&plan),
        Err(BootError::Install("boot files not installed".to_string()))
    );
}

#[test]
fn u_boot_fallback_loader_mismatch_is_not_pass() {
    let (_source, _destination, plan) = devices();
    let mut writer = MockBootWriter::new().with_different_fallback_loader();
    writer.install_boot_files(&plan).unwrap();
    assert_eq!(
        writer.ensure_fallback_loader(&plan),
        Err(BootError::Install(
            "bootx64.efi differs from bootmgfw.efi, not overwritten".to_string()
        ))
    );
    assert_eq!(writer.windows_entry_count(), 1);
    let checks = boot_checks_from_read_back(&plan, writer.read_back());
    assert_eq!(
        checks,
        vec![(
            BootCheck::Unverified,
            "boot store unreadable: bootx64.efi differs from bootmgfw.efi".to_string()
        )]
    );
    assert_eq!(verdict_of(checks), Verdict::Incomplete);
}

#[test]
fn u_boot_install_creates_the_entry_and_fallback_creates_none() {
    let (_source, _destination, plan) = devices();
    let mut writer = MockBootWriter::new();
    assert_eq!(writer.windows_entry_count(), 0);
    writer.install_boot_files(&plan).unwrap();
    assert_eq!(writer.windows_entry_count(), 1);
    writer.ensure_fallback_loader(&plan).unwrap();
    writer.ensure_fallback_loader(&plan).unwrap();
    assert_eq!(writer.windows_entry_count(), 1);
    writer.install_boot_files(&plan).unwrap();
    assert_eq!(writer.windows_entry_count(), 2);

    let mut repaired = MockBootWriter::new().with_missing_fallback_loader();
    repaired.install_boot_files(&plan).unwrap();
    repaired.ensure_fallback_loader(&plan).unwrap();
    assert_eq!(repaired.windows_entry_count(), 1);

    let mut refused = MockBootWriter::new().with_different_fallback_loader();
    refused.install_boot_files(&plan).unwrap();
    assert!(refused.ensure_fallback_loader(&plan).is_err());
    assert_eq!(refused.windows_entry_count(), 1);

    let mut bare = MockBootWriter::new().without_bcd_entry();
    bare.install_boot_files(&plan).unwrap();
    bare.ensure_fallback_loader(&plan).unwrap();
    assert_eq!(bare.windows_entry_count(), 0);

    let mut windowless = plan.clone();
    windowless
        .partitions
        .retain(|partition| partition.kind != PartitionKind::Windows);
    assert_eq!(
        MockBootWriter::new().install_boot_files(&windowless),
        Err(BootError::Install(
            "plan has no Windows partition".to_string()
        ))
    );
}

#[test]
fn m_boot_03_bcd_content() {
    let (_source, _destination, plan) = devices();
    let mut exact = configured_writer(MockBootWriter::new(), &plan, 1);
    let checks = boot_checks_from_read_back(&plan, exact.read_back());
    assert_eq!(
        check_kinds(&checks),
        vec![
            BootCheck::BootLoaderPresent,
            BootCheck::BcdReferencesDestination
        ]
    );
    assert_eq!(verdict_of(checks), Verdict::Pass);

    let other_disk = Guid::derive(&SEED, 900);
    let other_partition = Guid::derive(&SEED, 901);
    let cases = [
        (
            configured_writer(
                MockBootWriter::new().with_entry_target(other_disk, windows_guid(&plan)),
                &plan,
                1,
            ),
            "is not destination disk",
        ),
        (
            configured_writer(
                MockBootWriter::new().with_entry_target(plan.disk_guid, other_partition),
                &plan,
                1,
            ),
            "is not destination partition",
        ),
        (
            configured_writer(MockBootWriter::new(), &plan, 2),
            "expected exactly 1 Windows entry, found 2",
        ),
        (
            configured_writer(MockBootWriter::new(), &plan, 0),
            "expected exactly 1 Windows entry, found 0",
        ),
    ];
    for (mut writer, reason) in cases {
        let checks = boot_checks_from_read_back(&plan, writer.read_back());
        assert_eq!(
            check_kinds(&checks),
            vec![BootCheck::BootLoaderPresent, BootCheck::Failed],
            "{reason}"
        );
        assert!(checks[1].1.contains(reason), "{}", checks[1].1);
        assert_eq!(verdict_of(checks), Verdict::Fail);
    }
    let elsewhere = MockBootWriter::new().with_entry_target(Guid::ZERO, Guid::ZERO);
    for writer in [MockBootWriter::new().without_bcd_entry(), elsewhere] {
        assert_eq!(verdict_through_run(writer), Verdict::Fail);
    }
}

#[test]
fn m_boot_04_source_bcd_untouched() {
    let (_source, _destination, plan) = devices();
    let mut untouched = configured_writer(MockBootWriter::new(), &plan, 1);
    let checks = boot_checks_from_read_back(&plan, untouched.read_back());
    assert!(!check_kinds(&checks).contains(&BootCheck::Failed));
    let mut tampered = configured_writer(MockBootWriter::new(), &plan, 1);
    tampered.tamper_source_bcd();
    let checks = boot_checks_from_read_back(&plan, tampered.read_back());
    assert_eq!(
        check_kinds(&checks),
        vec![
            BootCheck::BootLoaderPresent,
            BootCheck::BcdReferencesDestination,
            BootCheck::Failed
        ]
    );
    assert_eq!(checks[2].1, "source BCD digest changed");
    assert_eq!(verdict_of(checks), Verdict::Fail);
    let mut changed = MockBootWriter::new();
    changed.tamper_source_bcd();
    assert_eq!(verdict_through_run(changed), Verdict::Fail);
}

#[test]
fn m_boot_05_unverifiable_means_not_pass() {
    let (_source, _destination, plan) = devices();
    let mut unreadable = configured_writer(
        MockBootWriter::new().with_store(MockBootStore::Unreadable),
        &plan,
        1,
    );
    let checks = boot_checks_from_read_back(&plan, unreadable.read_back());
    assert_eq!(check_kinds(&checks), vec![BootCheck::Unverified]);
    assert_eq!(
        checks[0].1,
        "boot store unreadable: destination BCD store access denied"
    );
    let verdict = verdict_of(checks);
    assert_eq!(verdict, Verdict::Incomplete);
    assert_eq!(verdict.exit_code(), 3);

    let mut missing = configured_writer(
        MockBootWriter::new().with_store(MockBootStore::Missing),
        &plan,
        1,
    );
    let checks = boot_checks_from_read_back(&plan, missing.read_back());
    assert_eq!(check_kinds(&checks), vec![BootCheck::Failed]);
    assert_eq!(verdict_of(checks), Verdict::Fail);
    for (store, verdict) in [
        (MockBootStore::Unreadable, Verdict::Incomplete),
        (MockBootStore::Missing, Verdict::Fail),
    ] {
        assert_eq!(
            verdict_through_run(MockBootWriter::new().with_store(store)),
            verdict
        );
    }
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

fn esp_extent(plan: &LayoutPlan) -> u64 {
    plan.partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Esp)
        .unwrap()
        .first_lba
        * plan.sector_size as u64
}

fn destination_with_esp(image: &[u8]) -> (MockDevice, LayoutPlan) {
    let (_source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    writer
        .write(&mut destination, esp_extent(&plan), image)
        .unwrap();
    (destination, plan)
}

#[test]
fn u_esp_real_fat32_tree_gives_loader_present_and_bcd_unverified() {
    let (mut destination, plan) = destination_with_esp(&fat32_esp_image(b"BOOTMGFWEFI"));
    let checks = check_boot_configuration(&mut destination, &plan).unwrap();
    assert_eq!(checks.len(), 2);
    assert_eq!(
        checks[0],
        (
            BootCheck::BootLoaderPresent,
            "bootmgfw.efi 1234 bytes at cluster 6".to_string()
        )
    );
    assert_eq!(checks[1].0, BootCheck::Unverified);
    assert!(checks[1].1.starts_with("BCD store is not parsed"));
}

#[test]
fn u_esp_fat32_tree_without_loader_fails() {
    let (mut destination, plan) = destination_with_esp(&fat32_esp_image(b"OTHER   BIN"));
    let checks = check_boot_configuration(&mut destination, &plan).unwrap();
    assert_eq!(
        checks[0],
        (
            BootCheck::Failed,
            "bootmgfw.efi not found on destination ESP".to_string()
        )
    );
    assert!(!check_kinds(&checks).contains(&BootCheck::BootLoaderPresent));
}

#[test]
fn u_esp_corrupt_fat32_boot_sector_is_unverified_not_present() {
    let mut image = fat32_esp_image(b"BOOTMGFWEFI");
    image[510] = 0x00;
    let (mut destination, plan) = destination_with_esp(&image);
    let checks = check_boot_configuration(&mut destination, &plan).unwrap();
    assert_eq!(checks[0].0, BootCheck::Unverified);
    assert!(checks[0].1.starts_with("ESP unreadable:"));
    assert!(!check_kinds(&checks).contains(&BootCheck::BootLoaderPresent));
}

#[test]
fn u_esp_run_copies_real_fat32_esp_and_reports_loader_present() {
    let (mut source, mut destination, plan) = devices();
    source
        .write_at(esp_extent(&plan), &fat32_esp_image(b"BOOTMGFWEFI"))
        .unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    let kinds = check_kinds(&report.outcome.boot_checks);
    assert!(kinds.contains(&BootCheck::BootLoaderPresent));
    assert!(kinds.contains(&BootCheck::Unverified));
    assert!(!kinds.contains(&BootCheck::Failed));
    assert_eq!(report.verdict, Verdict::Incomplete);
    assert_eq!(report.verdict.exit_code(), 3);
}

fn disk_with_volume(mut disk: DiskFacts, mount: &str) -> DiskFacts {
    disk.volumes.push(graft_core::facts::VolumeFacts {
        guid_path: format!(
            "\\\\?\\Volume{{11111111-2222-3333-4444-{:012}}}\\",
            mount.len() * 1000 + mount.as_bytes()[0] as usize
        ),
        mount_point: Some(mount.to_string()),
        label: "Data".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        disk_index: disk.index,
        offset_bytes: 1024 * 1024,
        len_bytes: 32 * 1024 * 1024,
    });
    disk
}

fn evidence_directory(tag: &str) -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!("graft-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

fn files_under(directory: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(directory).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn t_evid_04_environment_has_serial_model_capacity_sector() {
    let directory = evidence_directory("evid04");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-4").unwrap();
    let (mut source, mut destination, plan) = devices();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    graft_engine::runner::write_full_environment(
        &store,
        &source_disk(),
        &destination_disk(),
        22631,
        report.verdict,
    )
    .unwrap();
    let text = store.read("environment.txt").unwrap();
    let lines: Vec<&str> = text.lines().collect();
    for expected in [
        "source_serial SRC0001",
        "source_model Source NVMe",
        "source_capacity 67108864",
        "source_sector 512",
        "destination_serial DST0001",
        "destination_model Destination NVMe",
        "destination_capacity 134217728",
        "destination_sector 512",
    ] {
        assert!(lines.contains(&expected), "missing {expected} in {text}");
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_evid_05_report_contains_no_user_file_names() {
    let directory = evidence_directory("evid05");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-5").unwrap();
    let (mut source, mut destination, plan) = devices();
    let mut image = fat32_esp_image(b"BOOTMGFWEFI");
    fat_long_name_entry(&mut image, 2, 1, "Unlocked.txt", b"UNLOCK~1TXT");
    fat_dir_entry(&mut image, 2, 2, b"UNLOCK~1TXT", 0x20, 9, 4);
    source.write_at(esp_extent(&plan), &image).unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    graft_engine::runner::write_full_environment(
        &store,
        &source_disk(),
        &destination_disk(),
        22631,
        report.verdict,
    )
    .unwrap();
    let files = files_under(&directory);
    assert!(files.len() >= 7);
    let mut combined = report.outcome.render_text();
    for path in &files {
        combined.push_str(&std::fs::read_to_string(path).unwrap());
    }
    let lowered = combined.to_ascii_lowercase();
    assert!(!lowered.contains("unlocked"));
    assert!(!lowered.contains("unlock~1"));
    assert!(lowered.contains("bootmgfw.efi"));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_evid_06_evidence_on_target_disk_refused_with_zero_writes() {
    let source = disk_with_volume(source_disk(), "C:\\");
    let destination = disk_with_volume(destination_disk(), "E:\\");
    let (mut source_device, mut destination_device, _plan) = devices();
    for refused_path in [
        "E:\\evidence",
        "e:/Evidence/run-1",
        "\\\\?\\E:\\evidence",
        "\\\\?\\Volume{11111111-2222-3333-4444-000000003069}\\evidence",
    ] {
        let error = graft_engine::evidence::refuse_evidence_on_target(
            std::path::Path::new(refused_path),
            &source,
            &destination,
        )
        .unwrap_err();
        match error {
            GraftError::Refused(reasons) => {
                assert_eq!(reasons.len(), 1);
                assert!(reasons[0].starts_with("R17 "), "{reasons:?}");
                assert!(reasons[0].contains("destination disk"), "{reasons:?}");
            }
            other => panic!("expected Refused for {refused_path}, got {other:?}"),
        }
    }
    let source_error = graft_engine::evidence::refuse_evidence_on_target(
        std::path::Path::new("C:\\evidence"),
        &source,
        &destination,
    )
    .unwrap_err();
    assert!(source_error.to_string().contains("source disk"));
    for allowed in ["F:\\evidence", "E:\\", "EE:\\evidence", "E:evidence-dir"] {
        let result = graft_engine::evidence::refuse_evidence_on_target(
            std::path::Path::new(allowed),
            &source,
            &destination,
        );
        if allowed == "E:\\" {
            assert!(result.is_err());
        } else {
            assert!(result.is_ok(), "{allowed} must not be flagged");
        }
    }
    assert_eq!(source_device.stats().0, 0);
    assert_eq!(destination_device.stats().0, 0);
    assert_eq!(destination_device.stats().3, 0);
    let _ = (&mut source_device, &mut destination_device);
}

#[test]
fn t_evid_07_unwritable_evidence_refuses_before_any_destination_write() {
    let directory = evidence_directory("evid07");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-7").unwrap();
    std::fs::remove_dir_all(store.root()).unwrap();
    std::fs::write(store.root(), b"not a directory").unwrap();
    let (mut source, mut destination, plan) = devices();
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    );
    match result {
        Err(GraftError::Io(message)) => {
            assert!(message.starts_with("evidence not writable"), "{message}")
        }
        other => panic!(
            "expected evidence not writable, got {:?}",
            other.map(|report| report.verdict)
        ),
    }
    assert_eq!(destination.stats().0, 0);
    assert_eq!(destination.stats().3, 0);
    assert_eq!(source.stats().0, 0);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_evid_08_concurrent_runs_keep_separate_bundles() {
    let directory = evidence_directory("evid08");
    let mut handles = Vec::new();
    for name in ["run-a", "run-b"] {
        let root = directory.clone();
        handles.push(std::thread::spawn(move || {
            let store = graft_engine::evidence::Evidence::create(&root, name).unwrap();
            let (mut source, mut destination, plan) = devices();
            let mut settings = config();
            settings.run_id = name.to_string();
            let report = run(
                &plan,
                &mut source,
                &mut destination,
                &settings,
                None,
                Some(&store),
                None,
            )
            .unwrap();
            (name, report.journal.render(), report.verdict)
        }));
    }
    let results: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect();
    let first = files_under(&directory.join("run-a"));
    let second = files_under(&directory.join("run-b"));
    assert_eq!(first.len(), 7);
    assert_eq!(second.len(), 7);
    for (name, journal, verdict) in &results {
        let on_disk = std::fs::read_to_string(directory.join(name).join("journal.tsv")).unwrap();
        assert_eq!(&on_disk, journal);
        let token = std::fs::read_to_string(directory.join(name).join("verdict.txt")).unwrap();
        assert!(token.starts_with(verdict.as_str()));
    }
    let mut seen = std::collections::BTreeSet::new();
    for path in first.iter().chain(second.iter()) {
        assert!(seen.insert(path.clone()), "shared file {}", path.display());
    }
    let _ = std::fs::remove_dir_all(&directory);
}

const RAW_FILL: u8 = 0x41;
const SNAPSHOT_FILL: u8 = 0x53;

fn windows_extent() -> (u64, u64) {
    let facts = source_facts();
    let windows = facts
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .unwrap();
    (windows.first_lba * 512, windows.sector_len() * 512)
}

fn snapshot_provider() -> MockSnapshotProvider {
    let (_, length) = windows_extent();
    MockSnapshotProvider::new(length, 512, SNAPSHOT_FILL).with_volume(SECOND_EXTENT.1, SECOND_FILL)
}

const SECOND_EXTENT: (u64, u64) = (64 * 1024, 128 * 1024);
const SECOND_FILL: u8 = 0x3C;

fn two_extents() -> [(u64, u64); 2] {
    [windows_extent(), SECOND_EXTENT]
}

fn open_source<'a>(
    provider: &'a mut MockSnapshotProvider,
    raw: &'a mut MockDevice,
) -> Result<SnapshotBackedSource<'a, MockSnapshotProvider, MockDevice>, GraftError> {
    SnapshotBackedSource::open(provider, raw, &two_extents(), Duration::from_secs(30))
}

fn refused(message: &str) -> GraftError {
    GraftError::Refused(vec![message.to_string()])
}

#[test]
fn m_snap_02_snapshot_failure_is_fatal() {
    let (mut raw, destination, _plan) = devices();
    let mut provider = snapshot_provider().with_fault(MockSnapshotFault::CreateFails(
        "VSS service is not running".to_string(),
    ));
    let result = open_source(&mut provider, &mut raw);
    assert_eq!(
        result.err(),
        Some(refused(
            "VSS snapshot creation failed: VSS service is not running"
        ))
    );
    assert_eq!(raw.stats().1, 0, "no live read after a snapshot failure");
    assert_eq!(destination.stats().0, 0);
    assert_eq!(provider.created_count(), 0);
    assert_eq!(provider.live_count(), 0);
}

#[test]
fn m_snap_03_snapshot_timeout() {
    let (mut raw, _destination, _plan) = devices();
    let mut provider =
        snapshot_provider().with_fault(MockSnapshotFault::CreationDelay(Duration::from_secs(5)));
    let result = SnapshotBackedSource::open(
        &mut provider,
        &mut raw,
        &two_extents(),
        Duration::from_secs(1),
    );
    assert_eq!(
        result.err(),
        Some(refused("VSS snapshot creation exceeded timeout of 1 s"))
    );
    assert_eq!(raw.stats().1, 0, "no live read after a snapshot timeout");
    assert_eq!(provider.live_count(), 0);

    let mut within =
        snapshot_provider().with_fault(MockSnapshotFault::CreationDelay(Duration::from_secs(1)));
    let opened = SnapshotBackedSource::open(
        &mut within,
        &mut raw,
        &two_extents(),
        Duration::from_secs(1),
    );
    assert!(opened.is_ok());
}

#[test]
fn m_snap_04_snapshot_release_on_every_path() {
    let (mut raw, _destination, plan) = devices();

    let mut provider = snapshot_provider();
    {
        let mut source = open_source(&mut provider, &mut raw).unwrap();
        let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512);
        let report = run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            None,
            None,
            None,
        )
        .unwrap();
        assert_ne!(report.verdict, Verdict::Pass);
        source.release().unwrap();
    }
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));

    let mut provider = snapshot_provider();
    {
        let source = open_source(&mut provider, &mut raw).unwrap();
        assert_eq!(source.snapshot_id(), "snapshot-1");
    }
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));

    let mut provider = snapshot_provider();
    {
        let mut source = open_source(&mut provider, &mut raw).unwrap();
        let mut failing = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
            .with_fault(MockFault::FailAllWritesAfter(3 * 1024 * 1024));
        let result = run(
            &plan,
            &mut source,
            &mut failing,
            &config(),
            None,
            None,
            None,
        );
        assert!(result.is_err());
    }
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));

    let mut provider = snapshot_provider();
    {
        let mut source = open_source(&mut provider, &mut raw).unwrap();
        let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512);
        let token = graft_engine::device::CancelToken::new();
        token.cancel();
        let report = run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            Some(&token),
            None,
            None,
        )
        .unwrap();
        assert_eq!(report.verdict, Verdict::Aborted);
    }
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));

    let mut provider = snapshot_provider();
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let _source = open_source(&mut provider, &mut raw).unwrap();
        panic!("induced panic while the snapshot is live");
    }));
    assert!(outcome.is_err());
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));
}

#[test]
fn m_snap_05_writer_failure() {
    let (mut raw, _destination, _plan) = devices();
    let mut provider =
        snapshot_provider().with_fault(MockSnapshotFault::WriterFails("NTFS Writer".to_string()));
    let result = open_source(&mut provider, &mut raw);
    assert_eq!(
        result.err(),
        Some(refused(
            "VSS writer NTFS Writer failed: writer reported a failed state"
        ))
    );
    assert_eq!(raw.stats().1, 0, "no live read after a writer failure");
    assert_eq!(provider.live_count(), 0);
}

fn probe(offset: u64, length: usize) -> (Vec<u8>, u64) {
    let (mut raw, _destination, _plan) = devices();
    let mut provider = snapshot_provider();
    let mut buffer = vec![0u8; length];
    {
        let mut source = open_source(&mut provider, &mut raw).unwrap();
        source.read_at(offset, &mut buffer).unwrap();
    }
    (buffer, raw.stats().1)
}

fn expected_raw(offset: u64, length: usize) -> Vec<u8> {
    let mut reference = MockDevice::new("reference", "REF0001", 64 * 1024 * 1024, 512);
    reference.fill(RAW_FILL);
    let mut buffer = vec![0u8; length];
    reference.read_at(offset, &mut buffer).unwrap();
    buffer
}

fn expected_snapshot(offset: u64, length: usize) -> Vec<u8> {
    let (_, extent) = windows_extent();
    let mut reference = MockDevice::new("reference", "REF0002", extent, 512);
    reference.fill(SNAPSHOT_FILL);
    let mut buffer = vec![0u8; length];
    reference.read_at(offset, &mut buffer).unwrap();
    buffer
}

#[test]
fn u_snap_reads_route_by_extent() {
    let (start, length) = windows_extent();
    assert_ne!(expected_raw(start, 512), expected_snapshot(0, 512));
    assert_ne!(expected_raw(start - 512, 512), expected_snapshot(0, 512));

    let (inside, raw_reads) = probe(start, 512);
    assert_eq!(inside, expected_snapshot(0, 512));
    assert_eq!(raw_reads, 0);

    let (last_inside, raw_reads) = probe(start + length - 512, 512);
    assert_eq!(last_inside, expected_snapshot(length - 512, 512));
    assert_eq!(raw_reads, 0);

    let (before, raw_reads) = probe(start - 512, 512);
    assert_eq!(before, expected_raw(start - 512, 512));
    assert_eq!(raw_reads, 1);

    let (after, raw_reads) = probe(start + length, 512);
    assert_eq!(after, expected_raw(start + length, 512));
    assert_eq!(raw_reads, 1);

    let (straddle, raw_reads) = probe(start - 512, 1024);
    assert_eq!(straddle[..512], expected_raw(start - 512, 512)[..]);
    assert_eq!(straddle[512..], expected_snapshot(0, 512)[..]);
    assert_eq!(raw_reads, 1);

    let (straddle_end, raw_reads) = probe(start + length - 512, 1024);
    assert_eq!(
        straddle_end[..512],
        expected_snapshot(length - 512, 512)[..]
    );
    assert_eq!(straddle_end[512..], expected_raw(start + length, 512)[..]);
    assert_eq!(raw_reads, 1);
}

#[test]
fn u_snap_snapshot_read_error_never_falls_back() {
    let (start, _length) = windows_extent();
    let (mut raw, _destination, _plan) = devices();
    let mut provider = snapshot_provider().with_device_fault(MockFault::ReadErrorAt(0));
    let mut buffer = vec![0u8; 512];
    {
        let mut source = open_source(&mut provider, &mut raw).unwrap();
        let result = source.read_at(start, &mut buffer);
        assert_eq!(result, Err(DeviceError::Io("mock read error".to_string())));
    }
    assert_eq!(raw.stats().1, 0);
    assert_eq!(buffer, vec![0u8; 512]);
}

#[test]
fn u_snap_source_is_read_only() {
    let (mut raw, _destination, _plan) = devices();
    let mut provider = snapshot_provider();
    let mut source = open_source(&mut provider, &mut raw).unwrap();
    assert_eq!(source.write_at(0, &[0u8; 512]), Err(DeviceError::ReadOnly));
    assert!(!source.info().writable);
    assert_eq!(source.info().serial, "SRC0001");
    assert_eq!(source.info().capacity_bytes, 64 * 1024 * 1024);
}

#[test]
fn u_snap_extent_outside_disk_refused_before_create() {
    let (mut raw, _destination, _plan) = devices();
    let mut provider = snapshot_provider();
    let result = SnapshotBackedSource::open(
        &mut provider,
        &mut raw,
        &[SECOND_EXTENT, (60 * 1024 * 1024, 10 * 1024 * 1024)],
        Duration::from_secs(30),
    );
    assert_eq!(
        result.err(),
        Some(refused(
            "volume extent 62914560+10485760 lies outside the source disk"
        ))
    );
    assert_eq!(provider.created_count(), 0);
}

#[test]
fn u_snap_undersized_snapshot_device_released_and_refused() {
    let (mut raw, _destination, _plan) = devices();
    let (start, length) = windows_extent();
    let mut provider = MockSnapshotProvider::new(length - 512, 512, SNAPSHOT_FILL);
    let result = SnapshotBackedSource::open(
        &mut provider,
        &mut raw,
        &[(start, length)],
        Duration::from_secs(30),
    );
    let message = format!(
        "snapshot device holds {} bytes, volume extent {start}+{length} needs {length}",
        length - 512
    );
    assert_eq!(result.err(), Some(refused(&message)));
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));
}

struct ProbeDevice {
    inner: MockDevice,
    journal_path: std::path::PathBuf,
    seen: Vec<String>,
}

impl BlockDevice for ProbeDevice {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.seen
            .push(std::fs::read_to_string(&self.journal_path).unwrap_or_default());
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.inner.flush()
    }
}

fn last_entry(text: &str) -> graft_core::journal::JournalEntry {
    graft_core::journal::JournalEntry::decode(text.lines().last().expect("journal is empty"))
        .unwrap()
}

#[test]
fn t_res_01_journal_ordered_and_persisted_around_every_write() {
    use graft_core::journal::{Event, Phase};
    let directory = evidence_directory("res01");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-r1").unwrap();
    let (mut source, destination, plan) = devices();
    let mut probe = ProbeDevice {
        inner: destination,
        journal_path: store.root().join("journal.tsv"),
        seen: Vec::new(),
    };
    let report = run(
        &plan,
        &mut source,
        &mut probe,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    assert!(probe.seen.len() > 2);
    let mut phases_with_writes = std::collections::BTreeSet::new();
    let mut previous: Option<Phase> = None;
    for text in &probe.seen {
        let entry = last_entry(text);
        assert!(
            matches!(
                entry.event,
                Event::Enter | Event::Note | Event::DestinationDestroyed
            ),
            "write happened with {} {} as the last persisted record",
            entry.phase.as_str(),
            entry.event.as_str()
        );
        assert!(text.lines().any(|line| {
            graft_core::journal::JournalEntry::decode(line)
                .map(|record| record.event == Event::DestinationDestroyed)
                .unwrap_or(false)
        }));
        if let Some(earlier) = previous {
            assert!(entry.phase >= earlier);
        }
        previous = Some(entry.phase);
        phases_with_writes.insert(entry.phase);
    }
    assert_eq!(
        phases_with_writes.into_iter().collect::<Vec<_>>(),
        vec![Phase::PartitionTable, Phase::Copy, Phase::Flush]
    );
    let first = last_entry(&probe.seen[0]);
    assert_eq!(
        (first.phase, first.event),
        (Phase::PartitionTable, Event::Enter)
    );
    let persisted = std::fs::read_to_string(store.root().join("journal.tsv")).unwrap();
    assert_eq!(persisted, report.journal.render());
    let closing = last_entry(&persisted);
    assert_eq!((closing.phase, closing.event), (Phase::Report, Event::Exit));
    let _ = std::fs::remove_dir_all(&directory);
}

fn interrupted_at(
    tag: &str,
    phase: graft_core::journal::Phase,
    boundary: graft_engine::runner::Boundary,
) -> (
    graft_core::journal::Journal,
    MockDevice,
    LayoutPlan,
    GraftError,
    std::path::PathBuf,
) {
    let directory = evidence_directory(tag);
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.failpoint = Some(graft_engine::runner::Failpoint { phase, boundary });
    let error = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        Some(&store),
        None,
    )
    .map(|report| report.verdict)
    .unwrap_err();
    let text = std::fs::read_to_string(store.root().join("journal.tsv")).unwrap();
    let journal = graft_core::journal::Journal::parse(&text).unwrap();
    (journal, destination, plan, error, directory)
}

const MIB: u64 = 1024 * 1024;

struct Stopped {
    earlier: graft_engine::EarlierRun,
    destination: MockDevice,
    plan: LayoutPlan,
    directory: std::path::PathBuf,
}

fn earlier_in(run_directory: &std::path::Path) -> Result<graft_engine::EarlierRun, GraftError> {
    let path = run_directory.join("journal.tsv");
    let journal =
        graft_core::journal::Journal::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    graft_engine::runner::load_earlier_run(&path, journal)
}

fn stopped_at(
    tag: &str,
    phase: graft_core::journal::Phase,
    boundary: graft_engine::runner::Boundary,
) -> Stopped {
    let (_journal, destination, plan, _error, directory) = interrupted_at(tag, phase, boundary);
    Stopped {
        earlier: earlier_in(&directory.join("run-x")).unwrap(),
        destination,
        plan,
        directory,
    }
}

fn resume_in<S: BlockDevice, D: BlockDevice>(
    earlier: &graft_engine::EarlierRun,
    source: &mut S,
    destination: &mut D,
    directory: &std::path::Path,
    name: &str,
    settings: &RunConfig,
) -> (
    Result<RunReport, GraftError>,
    graft_engine::evidence::Evidence,
) {
    let store = graft_engine::evidence::Evidence::create(directory, name).unwrap();
    let facts = source_facts();
    let request = graft_engine::Resume {
        earlier,
        source_partitions: &facts.partitions,
        source_serial: "SRC0001",
        source_model: &source_disk().model,
    };
    let result = graft_engine::resume(
        request,
        source,
        destination,
        settings,
        None,
        Some(&store),
        None,
    );
    (result, store)
}

fn dense_source() -> MockDevice {
    let (mut source, _destination, _plan) = devices();
    for block in 0..64u64 {
        let data: Vec<u8> = (0..MIB)
            .map(|index| ((block * MIB + index) % 241) as u8 | 1)
            .collect();
        source.write_at(block * MIB, &data).unwrap();
    }
    source
}

fn image<D: BlockDevice>(device: &mut D, plan: &LayoutPlan) -> Vec<String> {
    plan.writable_ranges()
        .into_iter()
        .map(|(offset, len)| {
            let mut buffer = vec![0u8; len as usize];
            device.read_at(offset, &mut buffer).unwrap();
            graft_core::manifest::digest_bytes(&buffer)
        })
        .collect()
}

fn copy_segments(plan: &LayoutPlan) -> Vec<(u32, u64, u64)> {
    plan.partitions
        .iter()
        .flat_map(|target| {
            plan.segments_for(target, MIB)
                .into_iter()
                .map(move |(offset, len)| {
                    (target.source_index, target.first_lba * 512 + offset, len)
                })
        })
        .collect()
}

fn segment_writes(recorder: &Recorder, plan: &LayoutPlan) -> Vec<(u64, u64)> {
    let segments = copy_segments(plan);
    recorder
        .writes()
        .into_iter()
        .filter(|(at, _)| segments.iter().any(|(_, offset, _)| offset == at))
        .collect()
}

fn uninterrupted() -> (Verdict, Vec<String>) {
    let (_source, mut destination, plan) = devices();
    let mut source = dense_source();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert!(report.outcome.mismatches.is_empty());
    (report.verdict, image(&mut destination, &plan))
}

fn resume_refused(
    stopped: &mut Stopped,
    earlier: &graft_engine::EarlierRun,
    settings: &RunConfig,
) -> GraftError {
    let mut source = dense_source();
    let before = stopped.destination.stats();
    let _ = std::fs::remove_dir_all(stopped.directory.join("run-refused"));
    let (result, store) = resume_in(
        earlier,
        &mut source,
        &mut stopped.destination,
        &stopped.directory,
        "run-refused",
        settings,
    );
    let error = result.map(|report| report.verdict).unwrap_err();
    let after = stopped.destination.stats();
    assert_eq!((after.0, after.3), (before.0, before.3), "{error}");
    let verdict = store.read("verdict.txt").unwrap();
    assert!(verdict.starts_with("REFUSED\n"), "{verdict}");
    assert!(verdict.contains(&error.to_string()), "{verdict}");
    error
}

#[test]
fn t_res_03_resume_refused_on_serial_change() {
    use graft_core::journal::Phase;
    use graft_engine::runner::Boundary;
    let mut stopped = stopped_at("res03", Phase::Copy, Boundary::Enter);
    let earlier = stopped.earlier.clone();
    stopped.destination.set_serial("OTHER");
    let mut settings = config();
    settings.typed_serial = "OTHER".to_string();
    settings.confirm_destroy = "ERASE OTHER".to_string();
    assert_eq!(
        resume_refused(&mut stopped, &earlier, &settings),
        GraftError::DestinationChanged {
            expected: "DST0001 134217728 bytes 512 sector model Destination NVMe".to_string(),
            found: "OTHER 134217728 bytes 512 sector model Destination NVMe".to_string()
        }
    );
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_res_03_resume_refused_on_a_model_or_size_change() {
    use graft_core::journal::Phase;
    use graft_engine::runner::Boundary;
    let mut stopped = stopped_at("res03-model", Phase::Copy, Boundary::Enter);
    let earlier = stopped.earlier.clone();
    let mut settings = config();
    settings.destination_model = "Destination NVMe 2".to_string();
    assert_eq!(
        resume_refused(&mut stopped, &earlier, &settings),
        GraftError::DestinationChanged {
            expected: "DST0001 134217728 bytes 512 sector model Destination NVMe".to_string(),
            found: "DST0001 134217728 bytes 512 sector model Destination NVMe 2".to_string()
        }
    );
    stopped.destination = MockDevice::new("bigger", "DST0001", 256 * MIB, 512);
    assert!(matches!(
        resume_refused(&mut stopped, &earlier, &config()),
        GraftError::DestinationChanged { .. }
    ));
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_res_identity_keeps_a_model_with_spaces_as_the_last_field() {
    use graft_core::journal::{Journal, Phase};
    use graft_engine::runner::{recorded_identity, Boundary};
    let stopped = stopped_at("res-model", Phase::Copy, Boundary::Enter);
    assert_eq!(
        recorded_identity(&stopped.earlier.journal),
        Some((
            "DST0001".to_string(),
            128 * MIB,
            512,
            "Destination NVMe".to_string()
        ))
    );
    assert!(stopped
        .earlier
        .journal
        .render()
        .contains("sector=512 model=Destination NVMe\n"));
    assert_eq!(recorded_identity(&Journal::new()), None);
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn t_res_05_resume_rereads_and_refuses_corrupt_partition_table() {
    use graft_core::journal::Phase;
    use graft_engine::runner::Boundary;
    let mut stopped = stopped_at("res05", Phase::PartitionTable, Boundary::Exit);
    let earlier = stopped.earlier.clone();
    stopped.destination.corrupt(1024);
    let error = resume_refused(&mut stopped, &earlier, &config());
    assert!(
        matches!(error, GraftError::DestinationTableMismatch(_)),
        "{error:?}"
    );
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn t_res_05_resume_refuses_valid_table_that_differs_from_plan() {
    use graft_core::journal::Phase;
    use graft_engine::runner::Boundary;
    let mut stopped = stopped_at("res05b", Phase::PartitionTable, Boundary::Exit);
    let earlier = stopped.earlier.clone();
    let mut other = stopped.plan.clone();
    other.partitions[1].new_unique_guid = Guid::from_canonical([0x42; 16]);
    let mut writer = GuardedWriter::new(&other, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut stopped.destination, &other).unwrap();
    assert_eq!(
        resume_refused(&mut stopped, &earlier, &config()),
        GraftError::DestinationTableMismatch("partition 1 unique GUID".to_string())
    );
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_res_06_resume_refuses_an_inconsistent_journal() {
    use graft_core::journal::{Event, Journal, Phase};
    use graft_engine::runner::Boundary;
    let mut stopped = stopped_at("res06", Phase::Copy, Boundary::Enter);
    let mut earlier = stopped.earlier.clone();
    let mut journal = Journal::new();
    journal.append(Phase::Preflight, Event::Exit, "");
    earlier.journal = journal;
    let error = resume_refused(&mut stopped, &earlier, &config());
    assert!(matches!(error, GraftError::JournalCorrupt(_)), "{error:?}");
    let mut unidentified = Journal::new();
    for entry in stopped.earlier.journal.entries() {
        if !entry.detail.starts_with("identity ") {
            unidentified.append(entry.phase, entry.event, entry.detail.clone());
        }
    }
    earlier.journal = unidentified;
    assert_eq!(
        resume_refused(&mut stopped, &earlier, &config()),
        GraftError::JournalCorrupt("no destination identity recorded".to_string())
    );
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_res_resume_refuses_a_source_whose_partitions_differ() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{resume_check, Boundary};
    let mut stopped = stopped_at("res-source", Phase::Copy, Boundary::Enter);
    let facts = source_facts();
    let mut shorter = facts.partitions.clone();
    shorter[2].last_lba -= 1;
    let mut moved = facts.partitions.clone();
    moved[2].first_lba += 1;
    let mut renumbered = facts.partitions.clone();
    renumbered[3].index = 9;
    let mut fewer = facts.partitions.clone();
    fewer.pop();
    let before = stopped.destination.stats();
    for partitions in [shorter, moved, renumbered, fewer] {
        let request = graft_engine::Resume {
            earlier: &stopped.earlier,
            source_partitions: &partitions,
            source_serial: "SRC0001",
            source_model: &source_disk().model,
        };
        assert_eq!(
            resume_check(request, &mut stopped.destination, "Destination NVMe", MIB),
            Err(GraftError::Refused(vec![
                "source partition bounds differ from the frozen plan".to_string()
            ]))
        );
    }
    assert_eq!(stopped.destination.stats(), before);
    let mut reordered = facts.partitions.clone();
    reordered.reverse();
    let request = graft_engine::Resume {
        earlier: &stopped.earlier,
        source_partitions: &reordered,
        source_serial: "SRC0001",
        source_model: &source_disk().model,
    };
    assert_eq!(
        resume_check(request, &mut stopped.destination, "Destination NVMe", MIB),
        Ok(Phase::Copy)
    );
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_res_resume_refuses_a_record_that_matches_no_segment() {
    use graft_core::journal::Phase;
    use graft_core::manifest::SegmentRecord;
    use graft_engine::runner::Boundary;
    let mut stopped = stopped_at("res-record", Phase::Copy, Boundary::Enter);
    let (partition, offset, len) = copy_segments(&stopped.plan)[0];
    let good = SegmentRecord {
        partition,
        offset,
        len,
        digest: "0".repeat(64),
        verified: true,
    };
    let bad = [
        SegmentRecord {
            partition: partition + 1,
            ..good.clone()
        },
        SegmentRecord {
            offset: offset + 512,
            ..good.clone()
        },
        SegmentRecord {
            len: len - 512,
            ..good.clone()
        },
    ];
    for record in bad {
        let mut earlier = stopped.earlier.clone();
        earlier.manifest.record(good.clone());
        earlier.manifest.record(record.clone());
        assert_eq!(
            resume_refused(&mut stopped, &earlier, &config()),
            GraftError::ManifestCorrupt(format!(
                "record for partition {} at {} length {} matches no segment of the plan",
                record.partition, record.offset, record.len
            ))
        );
    }
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_res_an_earlier_run_is_loaded_strictly() {
    use graft_core::journal::Phase;
    use graft_engine::runner::Boundary;
    let stopped = stopped_at("res-load", Phase::Copy, Boundary::Enter);
    let run_directory = stopped.directory.join("run-x");
    let manifest = run_directory.join("manifest.tsv");
    let digest = "a".repeat(64);
    std::fs::write(
        &manifest,
        format!("0\t1048576\t1048576\t{digest}\tu\n0\t20"),
    )
    .unwrap();
    assert_eq!(
        earlier_in(&run_directory).unwrap().manifest.records().len(),
        1
    );
    std::fs::write(&manifest, "not a record\n").unwrap();
    assert!(matches!(
        earlier_in(&run_directory),
        Err(GraftError::ManifestCorrupt(_))
    ));
    std::fs::remove_file(&manifest).unwrap();
    assert!(earlier_in(&run_directory)
        .unwrap()
        .manifest
        .records()
        .is_empty());
    std::fs::create_dir(&manifest).unwrap();
    assert!(matches!(
        earlier_in(&run_directory),
        Err(GraftError::ManifestCorrupt(_))
    ));
    let later = stopped_at("res-load-verify", Phase::Verify, Boundary::Enter);
    let later_run = later.directory.join("run-x");
    std::fs::remove_file(later_run.join("manifest.tsv")).unwrap();
    assert!(matches!(
        earlier_in(&later_run),
        Err(GraftError::ManifestCorrupt(_))
    ));
    let plan = later_run.join("plan.json");
    std::fs::write(&plan, "{}").unwrap();
    assert!(matches!(
        earlier_in(&later_run),
        Err(GraftError::PlanCorrupt(_))
    ));
    std::fs::remove_file(&plan).unwrap();
    assert!(matches!(
        earlier_in(&later_run),
        Err(GraftError::PlanCorrupt(_))
    ));
    let _ = std::fs::remove_dir_all(&stopped.directory);
    let _ = std::fs::remove_dir_all(&later.directory);
}

#[test]
fn u_res_a_copy_stopped_half_way_resumes_to_the_uninterrupted_bytes() {
    use graft_core::journal::Phase;
    let directory = evidence_directory("res-half");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, destination, plan) = devices();
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let broken_at = windows.source_first_lba * 512 + 20 * MIB;
    let mut broken = dense_source().with_fault(MockFault::ReadErrorAt(broken_at));
    let mut destination = Recorder::new(destination);
    assert!(run(
        &plan,
        &mut broken,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None
    )
    .is_err());
    let copied = manifest_of(&store.path("manifest.tsv"));
    let earlier = earlier_in(store.root()).unwrap();
    let total = copy_segments(&plan).len();
    assert!(copied.len() > 1 && copied.len() < total);

    destination.log.clear();
    let mut source = dense_source();
    let (result, resumed) = resume_in(
        &earlier,
        &mut source,
        &mut destination,
        &directory,
        "run-y",
        &config(),
    );
    let report = result.unwrap();
    let missing: Vec<(u64, u64)> = copy_segments(&plan)
        .into_iter()
        .filter(|(_, offset, _)| !copied.iter().any(|record| record.offset == *offset))
        .map(|(_, offset, len)| (offset, len))
        .collect();
    assert_eq!(segment_writes(&destination, &plan), missing);
    let (verdict, expected) = uninterrupted();
    assert_eq!(report.verdict, verdict);
    assert_eq!(image(&mut destination, &plan), expected);
    let records = manifest_of(&resumed.path("manifest.tsv"));
    assert_eq!(records.len(), total);
    assert!(records.iter().all(|record| record.verified));
    assert_eq!(
        resumed.read("plan.json").unwrap(),
        store.read("plan.json").unwrap()
    );
    let journal =
        graft_core::journal::Journal::parse(&resumed.read("journal.tsv").unwrap()).unwrap();
    journal.state().unwrap();
    assert_eq!(journal.entries().last().unwrap().phase, Phase::Report);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_res_only_a_changed_segment_is_written_again() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{Boundary, Failpoint};
    let directory = evidence_directory("res-changed");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, mut destination, plan) = devices();
    let mut settings = config();
    settings.failpoint = Some(Failpoint {
        phase: Phase::Flush,
        boundary: Boundary::Enter,
    });
    assert!(run(
        &plan,
        &mut dense_source(),
        &mut destination,
        &settings,
        None,
        Some(&store),
        None
    )
    .is_err());
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let changed = windows.first_lba * 512 + 5 * MIB;
    destination.corrupt(changed + 700);
    let mut destination = Recorder::new(destination);
    let earlier = earlier_in(store.root()).unwrap();
    let (result, _resumed) = resume_in(
        &earlier,
        &mut dense_source(),
        &mut destination,
        &directory,
        "run-y",
        &config(),
    );
    let report = result.unwrap();
    assert_eq!(segment_writes(&destination, &plan), vec![(changed, MIB)]);
    assert!(report.outcome.mismatches.is_empty());
    assert_eq!(image(&mut destination, &plan), uninterrupted().1);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_res_04_resume_recopies_a_record_without_a_completed_write() {
    use graft_core::journal::Phase;
    use graft_core::manifest::SegmentRecord;
    use graft_engine::runner::Boundary;
    let stopped = stopped_at("res04", Phase::Copy, Boundary::Enter);
    let mut source = dense_source();
    let mut earlier = stopped.earlier.clone();
    for (partition, offset, len) in copy_segments(&stopped.plan) {
        let target = stopped
            .plan
            .partitions
            .iter()
            .find(|target| target.source_index == partition)
            .unwrap();
        let mut data = vec![0u8; len as usize];
        source
            .read_at(
                offset - target.first_lba * 512 + target.source_first_lba * 512,
                &mut data,
            )
            .unwrap();
        earlier.manifest.record(SegmentRecord {
            partition,
            offset,
            len,
            digest: graft_core::manifest::digest_bytes(&data),
            verified: true,
        });
    }
    let mut destination = Recorder::new(stopped.destination);
    let (result, _store) = resume_in(
        &earlier,
        &mut source,
        &mut destination,
        &stopped.directory,
        "run-y",
        &config(),
    );
    assert!(result.unwrap().outcome.mismatches.is_empty());
    let every: Vec<(u64, u64)> = copy_segments(&stopped.plan)
        .into_iter()
        .map(|(_, offset, len)| (offset, len))
        .collect();
    assert_eq!(segment_writes(&destination, &stopped.plan), every);
    assert_eq!(image(&mut destination, &stopped.plan), uninterrupted().1);
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_res_a_stopped_resume_can_be_resumed_again() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{Boundary, Failpoint};
    let mut stopped = stopped_at("res-twice", Phase::Copy, Boundary::Enter);
    let mut settings = config();
    settings.failpoint = Some(Failpoint {
        phase: Phase::Verify,
        boundary: Boundary::Enter,
    });
    let (first, second_run) = resume_in(
        &stopped.earlier,
        &mut dense_source(),
        &mut stopped.destination,
        &stopped.directory,
        "run-y",
        &settings,
    );
    assert!(first.is_err());
    let earlier = earlier_in(second_run.root()).unwrap();
    let mut destination = Recorder::new(stopped.destination);
    let (second, _store) = resume_in(
        &earlier,
        &mut dense_source(),
        &mut destination,
        &stopped.directory,
        "run-z",
        &config(),
    );
    assert!(second.unwrap().outcome.mismatches.is_empty());
    assert!(segment_writes(&destination, &stopped.plan).is_empty());
    assert_eq!(image(&mut destination, &stopped.plan), uninterrupted().1);
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn t_res_07_kill_at_every_phase_boundary_is_classified() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{classify_journal, Boundary, RunClass};
    let phases = [
        Phase::Preflight,
        Phase::Plan,
        Phase::Confirm,
        Phase::LockDestination,
        Phase::PartitionTable,
        Phase::Copy,
        Phase::Flush,
        Phase::Verify,
        Phase::BootConfig,
        Phase::Report,
    ];
    let mut resumable = 0;
    let mut restartable = 0;
    let mut unsafe_runs = 0;
    for phase in phases {
        for boundary in [Boundary::Enter, Boundary::Exit] {
            let tag = format!("res07-{}-{:?}", phase.as_str(), boundary);
            let (journal, mut destination, plan, error, directory) =
                interrupted_at(&tag, phase, boundary);
            match error {
                GraftError::Aborted(message) => assert_eq!(
                    message,
                    format!("failpoint at {:?} of {}", boundary, phase.as_str())
                ),
                other => panic!("expected failpoint abort, got {other:?}"),
            }
            let last = last_entry(&journal.render());
            assert_eq!(last.phase, phase);
            let state = journal.state().unwrap();
            assert_eq!(
                state.interrupted_phase.is_some(),
                boundary == Boundary::Enter
            );
            match classify_journal(&journal).unwrap() {
                RunClass::Restartable => {
                    assert!(!state.destroyed);
                    assert_eq!(destination.stats().0, 0);
                    restartable += 1;
                }
                RunClass::Resumable(next) => {
                    assert!(next.is_resumable());
                    assert_eq!(
                        graft_engine::runner::resume_gate(
                            &journal,
                            &mut destination,
                            "Destination NVMe",
                            &plan
                        ),
                        Ok(next),
                        "{tag}"
                    );
                    resumable += 1;
                }
                RunClass::Unsafe(reason) => {
                    assert!(reason.contains("full re-run is required"), "{reason}");
                    assert!(graft_engine::runner::resume_gate(
                        &journal,
                        &mut destination,
                        "Destination NVMe",
                        &plan
                    )
                    .is_err());
                    unsafe_runs += 1;
                }
                RunClass::Complete => panic!("{tag} classified as complete"),
            }
            let _ = std::fs::remove_dir_all(&directory);
        }
    }
    assert_eq!(resumable + restartable + unsafe_runs, 20);
    assert!(restartable >= 6);
    assert!(resumable >= 6);
    assert!(unsafe_runs >= 1);
}

fn lock_directory(tag: &str) -> std::path::PathBuf {
    evidence_directory(tag)
}

#[test]
fn t_res_08_run_lock_refuses_second_holder_and_records_pid_and_boot() {
    use graft_engine::lock::{current_boot_id, LockState, RunLock};
    let directory = lock_directory("res08a");
    let path = directory.join("run.lock");
    let first = RunLock::acquire(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        format!(
            "pid {}\nboot_id {}\n",
            std::process::id(),
            current_boot_id()
        )
    );
    assert_eq!(first.holder().pid, std::process::id());
    assert_eq!(
        RunLock::acquire(&path).unwrap_err(),
        GraftError::Refused(vec![format!(
            "run lock held by process {}",
            std::process::id()
        )])
    );
    assert_eq!(
        RunLock::inspect(&path, &|_| true, &current_boot_id()).unwrap(),
        LockState::Held(first.holder().clone())
    );
    drop(first);
    assert!(!path.exists());
    assert!(RunLock::acquire(&path).is_ok());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_res_08_run_lock_stale_from_dead_process_is_reclaimable() {
    use graft_engine::lock::{current_boot_id, LockHolder, LockState, RunLock};
    let directory = lock_directory("res08b");
    let path = directory.join("run.lock");
    let dead_pid = u32::MAX - 1;
    let alive = move |pid: u32| pid != dead_pid;
    std::fs::write(
        &path,
        format!("pid {dead_pid}\nboot_id {}\n", current_boot_id()),
    )
    .unwrap();
    let stale = LockHolder {
        pid: dead_pid,
        boot_id: current_boot_id(),
    };
    assert_eq!(
        RunLock::inspect(&path, &alive, &current_boot_id()).unwrap(),
        LockState::Stale(stale.clone())
    );
    assert!(matches!(
        RunLock::acquire_with(&path, &alive, &current_boot_id()),
        Err(GraftError::Refused(reasons)) if reasons[0].contains("dead process")
    ));
    assert_eq!(
        RunLock::reclaim_stale(&path, &alive, &current_boot_id()).unwrap(),
        stale
    );
    assert!(RunLock::acquire(&path).is_ok());
    std::fs::write(&path, "pid 1\nboot_id some-previous-boot\n").unwrap();
    assert!(matches!(
        RunLock::inspect(&path, &|_| true, &current_boot_id()).unwrap(),
        LockState::Stale(_)
    ));
    let _ = std::fs::remove_dir_all(&directory);
}

#[cfg(target_os = "linux")]
#[test]
fn u_res_lock_real_liveness_check_linux() {
    use graft_engine::lock::process_is_alive;
    assert!(process_is_alive(std::process::id()));
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let finished_pid = child.id();
    child.wait().unwrap();
    assert!(!process_is_alive(finished_pid));
}

#[test]
fn t_res_08_run_lock_refused_from_a_second_process() {
    use graft_engine::lock::RunLock;
    if let Ok(path) = std::env::var("GRAFT_LOCK_CHILD_PATH") {
        match RunLock::acquire(std::path::Path::new(&path)) {
            Err(GraftError::Refused(reasons)) => println!("CHILD_REFUSED {}", reasons[0]),
            other => println!("CHILD_UNEXPECTED {:?}", other.map(|_| ())),
        }
        return;
    }
    let directory = lock_directory("res08c");
    let path = directory.join("run.lock");
    let _held = RunLock::acquire(&path).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "t_res_08_run_lock_refused_from_a_second_process",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("GRAFT_LOCK_CHILD_PATH", &path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!(
            "CHILD_REFUSED run lock held by process {}",
            std::process::id()
        )),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_res_09_resume_against_shrunken_destination_refused() {
    use graft_core::journal::Phase;
    use graft_engine::runner::Boundary;
    let (journal, _destination, plan, _error, directory) =
        interrupted_at("res09", Phase::Copy, Boundary::Enter);
    let mut shrunken = MockDevice::new("shrunken", "DST0001", 64 * 1024 * 1024, 512);
    let before = shrunken.stats();
    assert_eq!(
        graft_engine::runner::resume_gate(&journal, &mut shrunken, "Destination NVMe", &plan),
        Err(GraftError::DestinationChanged {
            expected: "DST0001 134217728 bytes 512 sector model Destination NVMe".to_string(),
            found: "DST0001 67108864 bytes 512 sector model Destination NVMe".to_string()
        })
    );
    assert_eq!(shrunken.stats(), before);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_res_10_resume_after_completion_returns_recorded_outcome_without_writes() {
    use graft_core::journal::{Event, Journal, Phase};
    let directory = evidence_directory("res10");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-10").unwrap();
    let mut journal = Journal::new();
    for phase in Phase::ORDERED {
        if phase == Phase::Snapshot {
            continue;
        }
        journal.append(phase, Event::Enter, "");
        if phase == Phase::LockDestination {
            journal.append(phase, Event::DestinationDestroyed, "serial=DST0001");
        }
        journal.append(phase, Event::Exit, "");
    }
    store
        .write_verdict(Verdict::Pass, &RunOutcome::default())
        .unwrap();
    let (_source, mut destination, plan) = devices();
    let before = destination.stats();
    assert_eq!(
        graft_engine::runner::classify_journal(&journal),
        Ok(graft_engine::runner::RunClass::Complete)
    );
    assert_eq!(
        graft_engine::runner::recorded_verdict(&journal, &store),
        Ok(Verdict::Pass)
    );
    assert_eq!(
        graft_engine::runner::resume_gate(&journal, &mut destination, "Destination NVMe", &plan),
        Err(GraftError::Aborted(
            "run already recorded as complete".to_string()
        ))
    );
    assert_eq!(destination.stats(), before);
    let _ = std::fs::remove_dir_all(&directory);
}

fn sample_journal(entries: usize) -> graft_core::journal::Journal {
    use graft_core::journal::{Event, Journal, Phase};
    let mut journal = Journal::new();
    journal.append(Phase::Preflight, Event::Enter, "");
    if entries > 1 {
        journal.append(Phase::Preflight, Event::Exit, "");
    }
    journal
}

#[test]
fn u_evid_atomic_leftover_temp_never_replaces_valid_journal() {
    let directory = evidence_directory("atomic1");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-a1").unwrap();
    let first = sample_journal(1);
    store.write_journal(&first).unwrap();
    let leftover = store.root().join("journal.tsv.tmp");
    std::fs::write(&leftover, "garbage that is not a journal").unwrap();
    let on_disk = store.read("journal.tsv").unwrap();
    assert_eq!(on_disk, first.render());
    assert_eq!(
        graft_core::journal::Journal::parse(&on_disk)
            .unwrap()
            .render(),
        first.render()
    );
    let second = sample_journal(2);
    store.write_journal(&second).unwrap();
    assert_eq!(store.read("journal.tsv").unwrap(), second.render());
    assert!(!leftover.exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_evid_atomic_failed_write_keeps_previous_journal() {
    let directory = evidence_directory("atomic2");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-a2").unwrap();
    let first = sample_journal(1);
    store.write_journal(&first).unwrap();
    std::fs::create_dir(store.root().join("journal.tsv.tmp")).unwrap();
    let result = store.write_journal(&sample_journal(2));
    match result {
        Err(GraftError::Io(message)) => assert!(message.starts_with("open "), "{message}"),
        other => panic!("expected the temp file open to fail, got {other:?}"),
    }
    assert_eq!(store.read("journal.tsv").unwrap(), first.render());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_evid_atomic_no_temp_files_remain_after_a_run() {
    let directory = evidence_directory("atomic3");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-a3").unwrap();
    let (mut source, mut destination, plan) = devices();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    let mut names: Vec<String> = files_under(&directory)
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    names.sort();
    let mut expected: Vec<String> = graft_engine::evidence::REQUIRED_FILES
        .iter()
        .map(|name| name.to_string())
        .collect();
    expected.sort();
    assert_eq!(names, expected);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_evid_atomic_reader_never_sees_an_unparsable_journal_during_a_run() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let directory = evidence_directory("atomic4");
    let stop = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(std::sync::Mutex::new((0usize, Vec::<String>::new())));
    let journal_path = directory.join("run-a4").join("journal.tsv");
    let reader = {
        let stop = Arc::clone(&stop);
        let observed = Arc::clone(&observed);
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                if let Ok(text) = std::fs::read_to_string(&journal_path) {
                    let mut seen = observed.lock().unwrap();
                    seen.0 += 1;
                    let valid = !text.is_empty()
                        && graft_core::journal::Journal::parse(&text)
                            .map(|journal| journal.render() == text)
                            .unwrap_or(false);
                    if !valid {
                        seen.1.push(text);
                    }
                }
            }
        })
    };
    let store = graft_engine::evidence::Evidence::create(&directory, "run-a4").unwrap();
    for _ in 0..5 {
        let (mut source, mut destination, plan) = devices();
        run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            None,
            Some(&store),
            None,
        )
        .unwrap();
    }
    stop.store(true, Ordering::SeqCst);
    reader.join().unwrap();
    let seen = observed.lock().unwrap();
    assert!(seen.0 > 0);
    assert!(
        seen.1.is_empty(),
        "unparsable journal observed: {:?}",
        seen.1
    );
    let _ = std::fs::remove_dir_all(&directory);
}

fn plan_with_sector_size(
    sector_size: u32,
    scale: u64,
) -> (MockDevice, MockDevice, graft_core::layout::LayoutPlan) {
    let mut source_facts = source_facts();
    source_facts.disk.sector_size = sector_size;
    for partition in &mut source_facts.partitions {
        partition.first_lba /= scale;
        partition.last_lba = (partition.last_lba + 1) / scale - 1;
    }
    let mut destination = destination_disk();
    destination.sector_size = sector_size;
    let plan = build_plan(&source_facts, &destination, &SEED).unwrap();
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, sector_size);
    source.fill(0x41);
    let destination_device =
        MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, sector_size);
    (source, destination_device, plan)
}

fn assert_backup_tables(
    destination: &mut MockDevice,
    plan: &graft_core::layout::LayoutPlan,
    entries_lba: u64,
    header_lba: u64,
) {
    let sector = plan.sector_size as u64;
    let mut backup_header = vec![0u8; plan.sector_size as usize];
    destination
        .read_at(header_lba * sector, &mut backup_header)
        .unwrap();
    let header = graft_core::gpt::GptHeader::parse(&backup_header).unwrap();
    assert_eq!(header.current_lba, header_lba);
    assert_eq!(header.backup_lba, 1);
    assert_eq!(header.entries_lba, entries_lba);
    assert_eq!(header.first_usable_lba, plan.first_usable_lba);
    assert_eq!(header.last_usable_lba, plan.last_usable_lba);
    let mut backup_entries = vec![0u8; 128 * 128];
    destination
        .read_at(entries_lba * sector, &mut backup_entries)
        .unwrap();
    assert_eq!(
        graft_core::crc32::crc32(&backup_entries),
        header.entries_crc
    );
    let mut primary_entries = vec![0u8; 128 * 128];
    destination
        .read_at(2 * sector, &mut primary_entries)
        .unwrap();
    assert_eq!(backup_entries, primary_entries);
    assert_eq!(entries_lba + 128 * 128 / sector, header_lba);
    let table = read_partition_table(destination, plan.sector_size).unwrap();
    assert_eq!(
        table.verify_backup_relationship(plan.destination_sectors),
        Ok(())
    );
    assert_eq!(table.header.backup_lba, header_lba);
}

#[test]
fn u_plan_4096_backup_tables_land_where_sgdisk_puts_them() {
    let (mut source, mut destination, plan) = plan_with_sector_size(4096, 8);
    assert_eq!(plan.destination_sectors, 32768);
    assert_eq!(plan.sector_size, 4096);
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Incomplete);
    assert_backup_tables(&mut destination, &plan, 32763, 32767);
    let mut first_sector = vec![0u8; 4096];
    destination.read_at(0, &mut first_sector).unwrap();
    assert!(graft_core::mbr::Mbr::parse(&first_sector[..512]).is_ok());
    assert!(first_sector[512..].iter().all(|byte| *byte == 0));
}

#[test]
fn u_plan_512_backup_tables_land_where_sgdisk_puts_them() {
    let (mut source, mut destination, plan) = plan_with_sector_size(512, 1);
    assert_eq!(plan.destination_sectors, 262144);
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Incomplete);
    assert_backup_tables(&mut destination, &plan, 262111, 262143);
}

#[cfg(target_os = "linux")]
#[test]
fn u_evid_atomic_failed_write_leaves_no_temp_file() {
    let directory = evidence_directory("atomic5");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-a5").unwrap();
    let first = sample_journal(1);
    store.write_journal(&first).unwrap();
    let temporary = store.root().join("journal.tsv.tmp");
    std::os::unix::fs::symlink("/dev/full", &temporary).unwrap();
    let result = store.write_journal(&sample_journal(2));
    match result {
        Err(GraftError::Io(message)) => assert!(message.starts_with("write "), "{message}"),
        other => panic!("expected the write to fail, got {other:?}"),
    }
    assert!(std::fs::symlink_metadata(&temporary).is_err());
    assert_eq!(store.read("journal.tsv").unwrap(), first.render());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_evid_atomic_failed_rename_leaves_no_temp_file() {
    let directory = evidence_directory("atomic6");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-a6").unwrap();
    let target = store.root().join("journal.tsv");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("occupant"), b"x").unwrap();
    let result = store.write_journal(&sample_journal(1));
    match result {
        Err(GraftError::Io(message)) => assert!(message.starts_with("rename "), "{message}"),
        other => panic!("expected the rename to fail, got {other:?}"),
    }
    assert!(!store.root().join("journal.tsv.tmp").exists());
    assert!(target.join("occupant").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

type MatrixCell = (
    Option<Verdict>,
    graft_core::journal::Journal,
    bool,
    Option<String>,
);

fn matrix_cell(
    tag: &str,
    source_fault: MockFault,
    destination_fault: MockFault,
    failpoint: Option<graft_engine::runner::Failpoint>,
) -> MatrixCell {
    let directory = evidence_directory(tag);
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let mut source =
        MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512).with_fault(source_fault);
    source.fill(0x41);
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(destination_fault);
    let mut settings = config();
    settings.failpoint = failpoint;
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        Some(&store),
        None,
    );
    let text = std::fs::read_to_string(store.root().join("journal.tsv")).unwrap();
    let journal = graft_core::journal::Journal::parse(&text).unwrap();
    let verdict = result.as_ref().ok().map(|report| report.verdict);
    let in_memory_valid = match &result {
        Ok(report) => report.journal.render() == journal.render() && report.journal.state().is_ok(),
        Err(_) => true,
    };
    let recorded = std::fs::read_to_string(store.root().join("verdict.txt"))
        .ok()
        .map(|text| text.lines().next().unwrap_or("").to_string());
    let _ = std::fs::remove_dir_all(&directory);
    (verdict, journal, in_memory_valid, recorded)
}

fn assert_cell_is_never_pass(tag: &str, cell: MatrixCell) {
    let (verdict, journal, in_memory_valid, recorded) = cell;
    assert_ne!(recorded.as_deref(), Some("PASS"), "{tag} recorded PASS");
    if let Some(returned) = verdict {
        assert_eq!(recorded.as_deref(), Some(returned.as_str()), "{tag}");
    }
    assert_ne!(verdict, Some(Verdict::Pass), "{tag} passed");
    assert!(in_memory_valid, "{tag} report journal differs from disk");
    let state = journal
        .state()
        .unwrap_or_else(|error| panic!("{tag} {error:?}"));
    assert!(!state.complete, "{tag} journal says complete");
    assert!(
        graft_engine::runner::classify_journal(&journal).is_ok(),
        "{tag} journal is not classifiable"
    );
}

type Expected = (Option<Verdict>, Option<&'static str>);

const ABORT_RECORDED: Expected = (None, Some("ABORTED"));
const ABORT_INCOMPLETE: Expected = (None, Some("INCOMPLETE"));
const UNTOUCHED: Expected = (Some(Verdict::Incomplete), Some("INCOMPLETE"));
const CAUGHT_FAIL: Expected = (Some(Verdict::Fail), Some("FAIL"));

fn check_matrix(
    side: &str,
    cells: Vec<(&str, u64, MockFault, Expected)>,
    source_side: bool,
) -> usize {
    let mut count = 0;
    for (kind, point, fault, expected) in cells {
        let tag = format!("matrix-{side}-{kind}-{point}");
        let (source_fault, destination_fault) = if source_side {
            (fault, MockFault::None)
        } else {
            (MockFault::None, fault)
        };
        let cell = matrix_cell(&tag, source_fault, destination_fault, None);
        assert_eq!((cell.0, cell.3.as_deref()), expected, "{tag}");
        assert_cell_is_never_pass(&tag, cell);
        count += 1;
    }
    count
}

#[test]
fn u_res_every_destination_fault_has_its_pinned_outcome_and_journal_stays_valid() {
    let mib = 1024 * 1024u64;
    let last = 128 * mib - 512;
    let points = [0, 450, 512, mib, 20 * mib, 60 * mib, 127 * mib, last];
    let short_write = [
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        UNTOUCHED,
    ];
    let fail_writes = [ABORT_RECORDED; 8];
    let bit_flip = [
        CAUGHT_FAIL,
        CAUGHT_FAIL,
        CAUGHT_FAIL,
        CAUGHT_FAIL,
        CAUGHT_FAIL,
        CAUGHT_FAIL,
        UNTOUCHED,
        CAUGHT_FAIL,
    ];
    let read_error = [
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        UNTOUCHED,
        ABORT_INCOMPLETE,
    ];
    let short_read = [
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        ABORT_INCOMPLETE,
        UNTOUCHED,
    ];
    let mut cells: Vec<(&str, u64, MockFault, Expected)> = Vec::new();
    for (index, point) in points.iter().copied().enumerate() {
        cells.push((
            "short-write",
            point,
            MockFault::ShortWriteAfter(point),
            short_write[index],
        ));
        cells.push((
            "fail-writes",
            point,
            MockFault::FailAllWritesAfter(point),
            fail_writes[index],
        ));
        cells.push((
            "bit-flip",
            point,
            MockFault::BitFlipAt(point),
            bit_flip[index],
        ));
        cells.push((
            "read-error",
            point,
            MockFault::ReadErrorAt(point),
            read_error[index],
        ));
        cells.push((
            "short-read",
            point,
            MockFault::ShortReadAfter(point),
            short_read[index],
        ));
    }
    for (written, expected) in [
        (0, ABORT_RECORDED),
        (512, ABORT_RECORDED),
        (3 * mib, ABORT_RECORDED),
        (40 * mib, ABORT_RECORDED),
        (100 * mib, UNTOUCHED),
    ] {
        cells.push((
            "disconnect",
            written,
            MockFault::DisconnectAfter(written),
            expected,
        ));
    }
    assert_eq!(check_matrix("dst", cells, false), 45);
}

#[test]
fn u_res_every_source_fault_has_its_pinned_outcome_and_journal_stays_valid() {
    let mib = 1024 * 1024u64;
    let points = [0, 512, mib, 20 * mib, 63 * mib, 64 * mib - 512];
    let read_error = [
        UNTOUCHED,
        UNTOUCHED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        UNTOUCHED,
    ];
    let short_read = [
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        ABORT_RECORDED,
        UNTOUCHED,
        UNTOUCHED,
    ];
    let mut cells: Vec<(&str, u64, MockFault, Expected)> = Vec::new();
    for (index, point) in points.iter().copied().enumerate() {
        cells.push((
            "read-error",
            point,
            MockFault::ReadErrorAt(point),
            read_error[index],
        ));
        cells.push((
            "short-read",
            point,
            MockFault::ShortReadAfter(point),
            short_read[index],
        ));
    }
    assert_eq!(check_matrix("src", cells, true), 12);
}

#[test]
fn u_res_cancel_at_every_phase_boundary_never_passes_and_journal_stays_valid() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{Boundary, Failpoint};
    let phases = [
        Phase::Preflight,
        Phase::Plan,
        Phase::Confirm,
        Phase::LockDestination,
        Phase::PartitionTable,
        Phase::Copy,
        Phase::Flush,
        Phase::Verify,
        Phase::BootConfig,
        Phase::Report,
    ];
    let mut cells = 0;
    for phase in phases {
        for boundary in [Boundary::Enter, Boundary::Exit] {
            let tag = format!("matrix-cancel-{}-{:?}", phase.as_str(), boundary);
            let cell = matrix_cell(
                &tag,
                MockFault::None,
                MockFault::None,
                Some(Failpoint { phase, boundary }),
            );
            assert_eq!(cell.0, None, "{tag} returned a verdict");
            assert_cell_is_never_pass(&tag, cell);
            cells += 1;
        }
    }
    assert_eq!(cells, 20);
}

struct TableTamperDevice {
    inner: MockDevice,
}

impl BlockDevice for TableTamperDevice {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        if offset != 1024 {
            return self.inner.write_at(offset, data);
        }
        let mut entries = data.to_vec();
        entries[56] ^= 0x01;
        self.inner.write_at(offset, &entries)?;
        let crc = graft_core::crc32::crc32(&entries);
        let mut header = vec![0u8; 512];
        self.inner.read_at(512, &mut header)?;
        header[88..92].copy_from_slice(&crc.to_le_bytes());
        header[16..20].copy_from_slice(&[0, 0, 0, 0]);
        let header_crc = graft_core::crc32::crc32(&header[..92]);
        header[16..20].copy_from_slice(&header_crc.to_le_bytes());
        self.inner.write_at(512, &header)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.inner.flush()
    }
}

struct TableRun {
    result: Result<graft_engine::runner::RunReport, GraftError>,
    verdict_file: Option<String>,
    journal_file: Option<String>,
    manifest_file: Option<String>,
}

fn table_run<D: BlockDevice>(
    tag: &str,
    make: impl FnOnce(MockDevice) -> D,
    destination_fault: MockFault,
    failpoint: Option<graft_engine::runner::Failpoint>,
) -> TableRun {
    let directory = evidence_directory(tag);
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x41);
    let mut destination = make(
        MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
            .with_fault(destination_fault),
    );
    let mut settings = config();
    settings.failpoint = failpoint;
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        Some(&store),
        None,
    );
    let verdict_file = std::fs::read_to_string(store.root().join("verdict.txt")).ok();
    let journal_file = std::fs::read_to_string(store.root().join("journal.tsv")).ok();
    let manifest_file = std::fs::read_to_string(store.root().join("manifest.tsv")).ok();
    let _ = std::fs::remove_dir_all(&directory);
    TableRun {
        result,
        verdict_file,
        journal_file,
        manifest_file,
    }
}

fn assert_table_region_fail(tag: &str, offset: u64, fault: MockFault) {
    let run = table_run(tag, |device| device, fault, None);
    let report = run.result.unwrap();
    assert_eq!(report.verdict, Verdict::Fail, "{tag}");
    assert_eq!(report.outcome.mismatches.len(), 1, "{tag}");
    let mismatch = &report.outcome.mismatches[0];
    assert_eq!(
        mismatch.partition,
        graft_engine::runner::TABLE_REGION_PARTITION
    );
    assert_eq!(mismatch.offset, offset);
    assert_ne!(mismatch.source_digest, mismatch.destination_digest);
    assert_eq!(
        run.verdict_file.unwrap().lines().next(),
        Some("FAIL"),
        "{tag}"
    );
    assert_eq!(
        report.outcome.segments_verified,
        report.outcome.segments_total
    );
}

#[test]
fn u_verify_backup_header_flip_is_fail() {
    assert_table_region_fail(
        "verify-backup-header",
        128 * 1024 * 1024 - 512,
        MockFault::BitFlipAt(128 * 1024 * 1024 - 512),
    );
}

#[test]
fn u_verify_protective_mbr_flip_is_fail() {
    assert_table_region_fail("verify-mbr", 0, MockFault::BitFlipAt(450));
}

#[test]
fn u_verify_every_table_region_flip_is_fail() {
    let backup_entries = graft_core::layout::backup_entries_lba(128 * 1024 * 1024 / 512, 512) * 512;
    for (name, offset) in [
        ("mbr", 0u64),
        ("primary-header", 512),
        ("primary-entries", 1024),
        ("backup-entries", backup_entries),
        ("backup-header", 128 * 1024 * 1024 - 512),
    ] {
        assert_table_region_fail(
            &format!("verify-region-{name}"),
            offset,
            MockFault::BitFlipAt(offset + 1),
        );
    }
}

#[test]
fn u_verify_valid_but_different_primary_table_is_fail() {
    let outcome = table_run(
        "verify-different-table",
        |device| TableTamperDevice { inner: device },
        MockFault::None,
        None,
    );
    let report = outcome.result.unwrap();
    assert_eq!(report.verdict, Verdict::Fail);
    let offsets: Vec<u64> = report
        .outcome
        .mismatches
        .iter()
        .map(|mismatch| mismatch.offset)
        .collect();
    assert_eq!(offsets, vec![512, 1024]);
    assert_eq!(outcome.verdict_file.unwrap().lines().next(), Some("FAIL"));

    let directory = evidence_directory("verify-different-table-parse");
    let _ = std::fs::remove_dir_all(&directory);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x41);
    let mut destination = TableTamperDevice {
        inner: MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512),
    };
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        None,
        None,
    )
    .unwrap();
    let parsed = graft_engine::runner::read_partition_table(&mut destination, 512).unwrap();
    parsed
        .verify_backup_relationship(plan.destination_sectors)
        .unwrap();
    assert_eq!(
        graft_engine::runner::compare_table(&plan, &parsed),
        Err(GraftError::DestinationTableMismatch(
            "partition 0 name".to_string()
        ))
    );
}

#[test]
fn u_verify_table_parse_step_flags_a_table_that_disagrees_with_the_plan() {
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let mut other = plan.clone();
    other.partitions[0].first_lba += 8;
    let regions = graft_engine::runner::table_regions(&other).unwrap();
    let read_back: Vec<Vec<u8>> = regions.iter().map(|region| region.bytes.clone()).collect();
    let mismatches = graft_engine::runner::check_table_regions(&plan, &regions, &read_back);
    assert_eq!(mismatches.len(), 1);
    assert_eq!(mismatches[0].offset, 512);
    let consistent = graft_engine::runner::table_regions(&plan).unwrap();
    let read_back: Vec<Vec<u8>> = consistent
        .iter()
        .map(|region| region.bytes.clone())
        .collect();
    assert!(graft_engine::runner::check_table_regions(&plan, &consistent, &read_back).is_empty());
}

#[test]
fn u_evid_verdict_recorded_after_table_destroyed_read_error() {
    let run = table_run(
        "verdict-table-read-error",
        |device| device,
        MockFault::ReadErrorAt(512),
        None,
    );
    assert!(run.result.is_err());
    let text = run
        .verdict_file
        .expect("no verdict.txt after the table read error");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("INCOMPLETE"));
    assert_eq!(
        lines.next(),
        Some("io error: device io error: mock read error")
    );
    assert_eq!(lines.next(), Some(""));
    let journal = graft_core::journal::Journal::parse(&run.journal_file.unwrap()).unwrap();
    assert!(journal.state().unwrap().destroyed);
}

#[test]
fn u_evid_verdict_second_line_carries_the_write_error() {
    let run = table_run(
        "verdict-write-error",
        |device| device,
        MockFault::FailAllWritesAfter(0),
        None,
    );
    let error = run.result.unwrap_err().to_string();
    let text = run
        .verdict_file
        .expect("no verdict.txt after the write error");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("ABORTED"));
    assert_eq!(lines.next(), Some(error.as_str()));
    assert!(!error.is_empty());
}

#[test]
fn u_evid_verdict_absent_when_the_run_fails_before_its_first_write() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{Boundary, Failpoint};
    let run = table_run(
        "verdict-before-write",
        |device| device,
        MockFault::None,
        Some(Failpoint {
            phase: Phase::PartitionTable,
            boundary: Boundary::Enter,
        }),
    );
    assert!(run.result.is_err());
    assert!(run.verdict_file.is_none());
    assert!(run.journal_file.is_some());
}

#[test]
fn u_evid_verdict_recorded_for_a_failpoint_after_the_first_write() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{Boundary, Failpoint};
    let run = table_run(
        "verdict-after-write",
        |device| device,
        MockFault::None,
        Some(Failpoint {
            phase: Phase::Copy,
            boundary: Boundary::Enter,
        }),
    );
    let error = run.result.unwrap_err().to_string();
    let text = run
        .verdict_file
        .expect("no verdict.txt after a cancel past the table write");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("ABORTED"));
    assert_eq!(lines.next(), Some(error.as_str()));
}

#[test]
fn u_evid_verdict_failpoint_in_a_read_phase_is_aborted_not_incomplete() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{Boundary, Failpoint};
    for (phase, boundary) in [
        (Phase::Verify, Boundary::Enter),
        (Phase::Verify, Boundary::Exit),
        (Phase::BootConfig, Boundary::Enter),
        (Phase::Report, Boundary::Exit),
    ] {
        let run = table_run(
            &format!("verdict-read-phase-{}-{boundary:?}", phase.as_str()),
            |device| device,
            MockFault::None,
            Some(Failpoint { phase, boundary }),
        );
        assert!(run.result.is_err());
        let text = run.verdict_file.unwrap();
        assert_eq!(
            text.lines().next(),
            Some("ABORTED"),
            "{phase:?} {boundary:?}"
        );
    }
}

struct SabotageDevice {
    inner: MockDevice,
    run_directory: std::path::PathBuf,
    when_journal_contains: &'static str,
    replace_file: &'static str,
    done: bool,
}

impl SabotageDevice {
    fn new(
        tag: &str,
        inner: MockDevice,
        when_journal_contains: &'static str,
        replace_file: &'static str,
    ) -> SabotageDevice {
        SabotageDevice {
            inner,
            run_directory: std::env::temp_dir()
                .join(format!("graft-{tag}-{}", std::process::id()))
                .join("run-x"),
            when_journal_contains,
            replace_file,
            done: false,
        }
    }
}

impl BlockDevice for SabotageDevice {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        if !self.done {
            let journal =
                std::fs::read_to_string(self.run_directory.join("journal.tsv")).unwrap_or_default();
            if journal.contains(self.when_journal_contains) {
                let target = self.run_directory.join(self.replace_file);
                let _ = std::fs::remove_file(&target);
                std::fs::create_dir_all(&target).unwrap();
                std::fs::write(target.join("blocker"), b"x").unwrap();
                self.done = true;
            }
        }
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
fn u_evid_failed_exit_keeps_every_copied_segment_in_the_manifest() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{Boundary, Failpoint};
    let complete = table_run("manifest-complete", |device| device, MockFault::None, None);
    let expected = graft_core::manifest::Manifest::parse(&complete.manifest_file.unwrap()).unwrap();
    assert!(expected.records().len() >= 2);

    let stopped = table_run(
        "manifest-failed-exit",
        |device| device,
        MockFault::None,
        Some(Failpoint {
            phase: Phase::Verify,
            boundary: Boundary::Enter,
        }),
    );
    assert!(stopped.result.is_err());
    let found = graft_core::manifest::Manifest::parse(
        &stopped
            .manifest_file
            .expect("a failed exit left no manifest.tsv"),
    )
    .unwrap();
    let shape = |manifest: &graft_core::manifest::Manifest| {
        manifest
            .records()
            .iter()
            .map(|record| {
                (
                    record.partition,
                    record.offset,
                    record.len,
                    record.digest.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&found), shape(&expected));
    assert!(found.records().iter().all(|record| !record.verified));
    assert!(expected.records().iter().all(|record| record.verified));

    let journal = graft_core::journal::Journal::parse(&stopped.journal_file.unwrap()).unwrap();
    let last = journal.entries().last().unwrap();
    assert_eq!(last.phase, Phase::Verify);
    assert_eq!(last.event, graft_core::journal::Event::Enter);
}

#[test]
fn u_evid_failed_exit_in_boot_config_by_an_io_error_is_incomplete() {
    let tag = "failed-exit-bootconfig";
    let outcome = table_run(
        tag,
        |device| SabotageDevice::new(tag, device, "BootConfig", "journal.tsv"),
        MockFault::None,
        None,
    );
    let error = outcome.result.unwrap_err();
    assert!(!matches!(error, GraftError::Aborted(_)), "{error:?}");
    let text = outcome.verdict_file.expect("no verdict.txt");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("INCOMPLETE"));
    assert_eq!(lines.next(), Some(error.to_string().as_str()));
}

#[test]
fn u_evid_failed_exit_in_report_by_an_io_error_is_incomplete_and_still_records_the_verdict() {
    let tag = "failed-exit-report";
    let outcome = table_run(
        tag,
        |device| SabotageDevice::new(tag, device, "BootConfig", "manifest.tsv"),
        MockFault::None,
        None,
    );
    let error = outcome.result.unwrap_err();
    assert!(!matches!(error, GraftError::Aborted(_)), "{error:?}");
    let journal = graft_core::journal::Journal::parse(&outcome.journal_file.unwrap()).unwrap();
    assert_eq!(
        journal.entries().last().unwrap().phase,
        graft_core::journal::Phase::Report
    );
    let text = outcome
        .verdict_file
        .expect("an unwritable manifest.tsv stopped verdict.txt");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("INCOMPLETE"));
    assert_eq!(lines.next(), Some(error.to_string().as_str()));
}

fn first_writable_offset(plan: &graft_core::layout::LayoutPlan) -> u64 {
    plan.partitions[0].first_lba * 512
}

#[test]
fn u_write_arm_trims_and_compares_the_serial_case_insensitively() {
    let (_source, mut destination, plan) = devices();
    let offset = first_writable_offset(&plan);
    for typed in ["DST0001", "  DST0001  ", "dst0001", "\tdst0001\n"] {
        let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
        assert!(!writer.is_armed());
        writer
            .arm(typed)
            .unwrap_or_else(|error| panic!("{typed:?} {error:?}"));
        assert!(writer.is_armed());
        writer.write(&mut destination, offset, &[7u8; 512]).unwrap();
    }
    for typed in ["XDST0001", "PREFIX-DST0001", "DST00011", "DST000"] {
        let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
        assert!(writer.arm(typed).is_err(), "{typed:?} armed the writer");
        assert!(!writer.is_armed());
    }
}

#[test]
fn u_write_arm_error_messages_name_the_trimmed_serial_and_the_empty_case() {
    let (_source, _destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    assert_eq!(
        writer.arm("  WRONG  "),
        Err(refused(
            "typed serial `WRONG` does not match destination `DST0001`"
        ))
    );
    assert_eq!(writer.arm(""), Err(refused("typed serial is empty")));
    assert_eq!(writer.arm("   \t "), Err(refused("typed serial is empty")));
}

#[test]
fn u_write_counters_follow_the_writes() {
    let (_source, mut destination, plan) = devices();
    let offset = first_writable_offset(&plan);
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    assert_eq!(writer.bytes_written(), 0);
    assert!(!writer.write_attempted());
    writer.arm("DST0001").unwrap();
    writer.write(&mut destination, offset, &[1u8; 512]).unwrap();
    writer
        .write(&mut destination, offset + 512, &[2u8; 1024])
        .unwrap();
    assert_eq!(writer.bytes_written(), 1536);
    assert!(writer.write_attempted());
    assert_eq!(writer.writes().len(), 2);
}

#[test]
fn u_verify_report_counts_sums_and_orders_mismatches() {
    use graft_engine::verify::{SegmentDigest, VerificationReport};
    let segment = |partition: u32, offset: u64, len: u64, destination: &str| SegmentDigest {
        partition,
        offset,
        len,
        source_digest: "aa".to_string(),
        destination_digest: destination.to_string(),
    };
    let mut report = VerificationReport::new();
    assert!(report.is_clean());
    assert_eq!(report.total_segments(), 0);
    assert_eq!(report.first_mismatch(), None);
    report.record(segment(0, 0, 10, "aa"));
    report.record(segment(1, 100, 20, "bb"));
    report.record(segment(2, 200, 30, "cc"));
    assert_eq!(report.bytes_verified, 60);
    assert_eq!(report.total_segments(), 3);
    assert!(!report.is_clean());
    assert_eq!(report.mismatches().len(), 2);
    assert_eq!(report.first_mismatch().unwrap().partition, 1);
    let text = report.render_text();
    assert!(text.contains("first mismatch     partition 1 offset 100 length 20"));

    let mut saturated = VerificationReport::new();
    saturated.record(segment(0, 0, u64::MAX, "aa"));
    saturated.record(segment(0, 1, 5, "aa"));
    assert_eq!(saturated.bytes_verified, u64::MAX);
}

fn lock_probe_path(tag: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("graft-lockaudit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory.join("run.lock")
}

#[test]
fn u_res_lock_text_is_read_with_padding_around_the_values() {
    use graft_engine::lock::{LockHolder, LockState, RunLock};
    let path = lock_probe_path("padding");
    std::fs::write(&path, "pid  4242 \nboot_id  abc-def \n").unwrap();
    assert_eq!(
        RunLock::inspect(&path, &|_| true, "abc-def").unwrap(),
        LockState::Held(LockHolder {
            pid: 4242,
            boot_id: "abc-def".to_string()
        })
    );
    assert_eq!(
        RunLock::inspect(&path, &|_| true, "other").unwrap(),
        LockState::Stale(LockHolder {
            pid: 4242,
            boot_id: "abc-def".to_string()
        })
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn u_res_boot_id_is_the_kernel_boot_id_without_the_newline() {
    let raw = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
    let id = graft_engine::lock::current_boot_id();
    assert!(!id.is_empty());
    assert_ne!(id, "unknown");
    assert_eq!(id, raw.trim());
    assert!(!id.contains('\n'));
}

#[cfg(not(target_os = "linux"))]
#[test]
fn u_res_liveness_defaults_to_alive_where_it_cannot_be_checked() {
    assert!(graft_engine::lock::process_is_alive(u32::MAX));
}

#[test]
fn u_snap_extent_ending_exactly_at_the_disk_end_is_accepted() {
    let (mut raw, _destination, _plan) = devices();
    let (_, length) = windows_extent();
    let start = raw.info().capacity_bytes - length;
    let mut provider = MockSnapshotProvider::new(length, 512, SNAPSHOT_FILL);
    let source = SnapshotBackedSource::open(
        &mut provider,
        &mut raw,
        &[(start, length)],
        Duration::from_secs(30),
    );
    assert!(source.is_ok());
}

#[test]
fn u_snap_release_then_drop_releases_the_shadow_copy_once() {
    let (mut raw, _destination, _plan) = devices();
    let mut provider = snapshot_provider();
    let source = open_source(&mut provider, &mut raw).unwrap();
    source.release().unwrap();
    assert_eq!(provider.release_calls(), 1);
    assert_eq!(provider.live_count(), 0);
}

struct ScriptedDevice {
    info: DeviceInfo,
    failure: Option<DeviceError>,
    writes: Vec<(u64, usize)>,
    reads: u64,
    flushes: u64,
}

impl ScriptedDevice {
    fn new(serial: &str, sector_size: u32, failure: Option<DeviceError>) -> ScriptedDevice {
        ScriptedDevice {
            info: DeviceInfo {
                name: "scripted".to_string(),
                serial: serial.to_string(),
                capacity_bytes: 128 * 1024 * 1024,
                sector_size,
                writable: true,
            },
            failure,
            writes: Vec::new(),
            reads: 0,
            flushes: 0,
        }
    }

    fn outcome(&self) -> Result<(), DeviceError> {
        match &self.failure {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

impl BlockDevice for ScriptedDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, _offset: u64, _buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.reads += 1;
        self.outcome()
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.writes.push((offset, data.len()));
        self.outcome()
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.flushes += 1;
        self.outcome()
    }
}

fn armed_writer() -> (GuardedWriter, LayoutPlan) {
    let (_, _, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    (writer, plan)
}

#[test]
fn u_guard_zero_length_write_never_reaches_the_device() {
    let (mut writer, _) = armed_writer();
    let mut device = ScriptedDevice::new("DST0001", 512, None);
    assert_eq!(
        writer.write(&mut device, 0, &[]),
        Err(GraftError::Io("zero length write".to_string()))
    );
    assert!(device.writes.is_empty());
    assert!(!writer.write_attempted());
    assert!(writer.writes().is_empty());
}

#[test]
fn u_guard_verify_destination_checks_serial_and_sector_size() {
    let (writer, _) = armed_writer();
    let matching = ScriptedDevice::new("dst0001", 512, None);
    assert_eq!(writer.verify_destination(&matching), Ok(()));
    let wide = ScriptedDevice::new("DST0001", 4096, None);
    assert_eq!(
        writer.verify_destination(&wide),
        Err(GraftError::SectorSizeMismatch {
            source: 512,
            destination: 4096
        })
    );
    let other = ScriptedDevice::new("OTHER", 512, None);
    assert_eq!(
        writer.verify_destination(&other),
        Err(GraftError::DestinationChanged {
            expected: "DST0001".to_string(),
            found: "OTHER".to_string()
        })
    );
}

#[test]
fn u_guard_unaligned_read_never_reaches_the_device() {
    let (mut writer, _) = armed_writer();
    let mut device = ScriptedDevice::new("DST0001", 512, None);
    for (offset, len) in [(1u64, 512usize), (0, 100)] {
        let mut buffer = vec![0u8; len];
        assert_eq!(
            writer.read(&mut device, offset, &mut buffer),
            Err(GraftError::Unaligned {
                requested: offset,
                alignment: 512
            })
        );
    }
    assert_eq!(device.reads, 0);
    let mut buffer = vec![0u8; 512];
    assert_eq!(writer.read(&mut device, 512, &mut buffer), Ok(()));
    assert_eq!(device.reads, 1);
}

#[test]
fn u_guard_every_device_error_arm_is_mapped() {
    let cases = [
        (
            DeviceError::Cancelled,
            GraftError::Aborted("cancelled".to_string()),
        ),
        (
            DeviceError::Disconnected("gone".to_string()),
            GraftError::Aborted("device disconnected: gone".to_string()),
        ),
        (
            DeviceError::ShortRead {
                wanted: 1024,
                got: 512,
            },
            GraftError::ShortRead {
                wanted: 1024,
                got: 512,
            },
        ),
        (
            DeviceError::ShortWrite {
                wanted: 2048,
                wrote: 512,
            },
            GraftError::ShortWrite {
                wanted: 2048,
                wrote: 512,
            },
        ),
        (
            DeviceError::Unaligned {
                offset: 4096,
                len: 100,
                alignment: 512,
            },
            GraftError::Unaligned {
                requested: 4096,
                alignment: 512,
            },
        ),
        (
            DeviceError::Unaligned {
                offset: 0,
                len: 100,
                alignment: 512,
            },
            GraftError::Unaligned {
                requested: 100,
                alignment: 512,
            },
        ),
        (
            DeviceError::ReadOnly,
            GraftError::Io("device is read-only".to_string()),
        ),
        (
            DeviceError::OutOfRange {
                offset: 512,
                len: 1024,
                capacity: 4096,
            },
            GraftError::OutOfPlan {
                offset: 512,
                len: 4096,
            },
        ),
        (
            DeviceError::Io("boom".to_string()),
            GraftError::Io("device io error: boom".to_string()),
        ),
    ];
    for (raised, expected) in cases {
        let (mut writer, _) = armed_writer();
        let mut device = ScriptedDevice::new("DST0001", 512, Some(raised.clone()));
        let mut buffer = vec![0u8; 512];
        assert_eq!(
            writer.read(&mut device, 0, &mut buffer),
            Err(expected.clone()),
            "read {raised:?}"
        );
        assert_eq!(
            writer.write(&mut device, 0, &buffer),
            Err(expected.clone()),
            "write {raised:?}"
        );
        assert!(writer.write_attempted(), "{raised:?}");
        assert!(writer.writes().is_empty(), "{raised:?}");
        assert_eq!(writer.bytes_written(), 0, "{raised:?}");
        assert_eq!(writer.flush(&mut device), Err(expected), "flush {raised:?}");
        let tries = if matches!(raised, DeviceError::Io(_)) {
            3
        } else {
            1
        };
        assert_eq!(
            (device.reads, device.writes.len(), device.flushes),
            (tries, tries as usize, 1),
            "{raised:?}"
        );
    }
}

#[test]
fn u_guard_flush_reaches_the_device_and_reports_its_failure() {
    let (mut writer, _) = armed_writer();
    let mut healthy = ScriptedDevice::new("DST0001", 512, None);
    assert_eq!(writer.flush(&mut healthy), Ok(()));
    assert_eq!(healthy.flushes, 1);
    let mut failing =
        ScriptedDevice::new("DST0001", 512, Some(DeviceError::Io("boom".to_string())));
    assert_eq!(
        writer.flush(&mut failing),
        Err(GraftError::Io("device io error: boom".to_string()))
    );
    assert_eq!(failing.flushes, 1);
}

#[test]
fn u_guard_write_accounting_follows_the_device() {
    let (mut writer, plan) = armed_writer();
    assert!(writer.is_armed());
    assert_eq!(writer.allowed_ranges(), plan.writable_ranges().as_slice());
    let mut device = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512);
    let data = vec![0xAB; 512];
    writer.write(&mut device, 0, &data).unwrap();
    assert_eq!(device.peek(0, 512), data);
    assert!(writer.write_attempted());
    assert_eq!(writer.bytes_written(), 512);
    assert_eq!(writer.writes().len(), 1);
    assert_eq!(
        (writer.writes()[0].offset, writer.writes()[0].len),
        (0, 512)
    );

    let (mut writer, _) = armed_writer();
    let mut failing =
        ScriptedDevice::new("DST0001", 512, Some(DeviceError::Io("boom".to_string())));
    assert_eq!(
        writer.write(&mut failing, 0, &data),
        Err(GraftError::Io("device io error: boom".to_string()))
    );
    assert_eq!(failing.writes, vec![(0, 512); 3]);
    assert!(writer.write_attempted());
    assert_eq!(writer.bytes_written(), 0);
    assert!(writer.writes().is_empty());
}

#[test]
fn u_guard_arm_decides_whether_the_device_is_written() {
    let (_, _, plan) = devices();
    let data = vec![1u8; 512];
    for typed in ["", "   ", "OTHER"] {
        let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
        assert!(writer.arm(typed).is_err(), "{typed:?}");
        assert!(!writer.is_armed());
        let mut device = ScriptedDevice::new("DST0001", 512, None);
        assert!(writer.write(&mut device, 0, &data).is_err());
        assert!(device.writes.is_empty());
    }
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm(" dst0001 ").unwrap();
    let mut device = ScriptedDevice::new("DST0001", 512, None);
    writer.write(&mut device, 0, &data).unwrap();
    assert_eq!(device.writes, vec![(0, 512)]);
}

#[test]
fn u_verify_accumulator_counts_every_byte() {
    let mut accumulator = DigestAccumulator::new();
    accumulator.update(&[1u8; 700]);
    accumulator.update(&[2u8; 300]);
    assert_eq!(accumulator.bytes(), 1000);
    assert_eq!(accumulator.finish().1, 1000);
}

#[test]
fn u_verify_report_text_is_exact() {
    let mut report = graft_engine::verify::VerificationReport::new();
    for (offset, source, destination) in [(0u64, "a", "a"), (512, "b", "c"), (1024, "d", "d")] {
        report.record(graft_engine::verify::SegmentDigest {
            partition: 2,
            offset,
            len: 512,
            source_digest: source.to_string(),
            destination_digest: destination.to_string(),
        });
    }
    assert_eq!(
        report.render_text(),
        "segments checked   3\nbytes verified     1536\nmismatches         1\nfirst mismatch     partition 2 offset 512 length 512\n  source      b\n  destination c\n"
    );
}

fn guard_lock_directory(tag: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("graft-e21-lock-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

#[test]
fn u_lock_reclaim_leaves_a_held_lock_in_place() {
    let directory = guard_lock_directory("held");
    let path = directory.join("run.lock");
    let text = "pid 7\nboot_id here\n";
    std::fs::write(&path, text).unwrap();
    let result = graft_engine::lock::RunLock::reclaim_stale(&path, &|_| true, "here");
    assert_eq!(
        result,
        Err(GraftError::Refused(vec![
            "run lock held by process 7".to_string()
        ]))
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_lock_that_cannot_be_read_is_not_free() {
    let directory = guard_lock_directory("unreadable");
    let path = directory.join("run.lock");
    std::fs::create_dir_all(&path).unwrap();
    let result = graft_engine::lock::RunLock::inspect(&path, &|_| true, "here");
    assert!(matches!(result, Err(GraftError::Io(_))), "{result:?}");
    let _ = std::fs::remove_dir_all(&directory);
}

struct CountingSnapshots {
    created: u32,
}

impl graft_engine::snapshot::SnapshotProvider for CountingSnapshots {
    type Device = MockDevice;

    fn create(
        &mut self,
        _timeout: Duration,
    ) -> Result<
        graft_engine::snapshot::SnapshotSet<MockDevice>,
        graft_engine::snapshot::SnapshotError,
    > {
        self.created += 1;
        Ok(graft_engine::snapshot::SnapshotSet {
            id: "set".to_string(),
            devices: vec![MockDevice::new("snapshot", "SRC0001", 1024 * 1024, 512)],
        })
    }

    fn release(&mut self, _id: &str) -> Result<(), graft_engine::snapshot::SnapshotError> {
        Ok(())
    }
}

#[test]
fn u_snapshot_empty_extent_is_refused_before_a_snapshot_exists() {
    let mut provider = CountingSnapshots { created: 0 };
    let mut raw = MockDevice::new("source", "SRC0001", 4 * 1024 * 1024, 512);
    let refused = matches!(
        SnapshotBackedSource::open(
            &mut provider,
            &mut raw,
            &[(1024 * 1024, 0)],
            Duration::from_secs(1)
        ),
        Err(GraftError::Refused(_))
    );
    assert!(refused);
    assert_eq!(provider.created, 0);
}

#[test]
fn u_boot_plan_without_windows_partition_is_failed() {
    let (_, _, mut plan) = devices();
    plan.partitions
        .retain(|partition| partition.kind != PartitionKind::Windows);
    let checks = boot_checks_from_read_back(
        &plan,
        Ok(graft_engine::boot::BootReadBack {
            windows_entry_count: 1,
            device_disk_guid: plan.disk_guid,
            device_partition_guid: plan.disk_guid,
            osdevice_disk_guid: plan.disk_guid,
            osdevice_partition_guid: plan.disk_guid,
            loader_present: true,
            source_bcd_digest_unchanged: true,
        }),
    );
    assert_eq!(
        check_kinds(&checks),
        vec![BootCheck::BootLoaderPresent, BootCheck::Failed]
    );
    assert_eq!(checks[1].1, "plan has no Windows partition to match");
}

#[test]
fn u_lock_creation_failure_is_reported_as_such() {
    let directory = guard_lock_directory("nocreate");
    let path = directory.join("missing").join("run.lock");
    match graft_engine::lock::RunLock::acquire_with(&path, &|_| true, "here") {
        Err(GraftError::Io(message)) => {
            assert!(message.starts_with("create lock "), "{message}")
        }
        other => panic!("expected Io, got {other:?}"),
    }
    let _ = std::fs::remove_dir_all(&directory);
}

struct FailingRelease {
    releases: u32,
}

impl graft_engine::snapshot::SnapshotProvider for FailingRelease {
    type Device = MockDevice;

    fn create(
        &mut self,
        _timeout: Duration,
    ) -> Result<
        graft_engine::snapshot::SnapshotSet<MockDevice>,
        graft_engine::snapshot::SnapshotError,
    > {
        Ok(graft_engine::snapshot::SnapshotSet {
            id: "set".to_string(),
            devices: vec![MockDevice::new("snapshot", "SRC0001", 1024 * 1024, 512)],
        })
    }

    fn release(&mut self, _id: &str) -> Result<(), graft_engine::snapshot::SnapshotError> {
        self.releases += 1;
        Err(graft_engine::snapshot::SnapshotError::ReleaseFailed(
            "stuck".to_string(),
        ))
    }
}

#[test]
fn u_snapshot_failed_release_is_reported_once() {
    let mut provider = FailingRelease { releases: 0 };
    let mut raw = MockDevice::new("source", "SRC0001", 4 * 1024 * 1024, 512);
    let result = SnapshotBackedSource::open(
        &mut provider,
        &mut raw,
        &[(0, 1024 * 1024)],
        Duration::from_secs(1),
    )
    .and_then(|source| source.release());
    assert_eq!(
        result,
        Err(GraftError::Refused(vec![
            "VSS snapshot release failed: stuck".to_string()
        ]))
    );
    assert_eq!(provider.releases, 1);
}

#[test]
fn u_verify_digest_buffer_is_blake3() {
    assert_eq!(
        graft_engine::verify::digest_buffer(b"abc"),
        blake3::hash(b"abc").to_hex().to_string()
    );
}

fn fresh_evidence_root(tag: &str) -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!("graft-run-id-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    directory
}

#[test]
fn u_evid_run_id_is_utc_time_and_process_id() {
    use graft_engine::evidence::run_id_at;
    for (seconds, stamp) in [
        (0, "19700101T000000Z"),
        (951_782_399, "20000228T235959Z"),
        (951_782_400, "20000229T000000Z"),
        (1_798_761_599, "20261231T235959Z"),
        (1_798_761_600, "20270101T000000Z"),
        (4_107_542_399, "21000228T235959Z"),
        (4_107_542_400, "21000301T000000Z"),
        (3_723, "19700101T010203Z"),
    ] {
        assert_eq!(run_id_at(seconds, 4242), format!("run-{stamp}-4242"));
    }
}

#[test]
fn u_evid_run_id_follows_the_calendar_day_by_day() {
    let (mut year, mut month, mut day) = (1970u64, 1u64, 1u64);
    for days in 0..200_000u64 {
        assert_eq!(
            graft_engine::evidence::run_id_at(days * 86_400, 1),
            format!("run-{year:04}{month:02}{day:02}T000000Z-1")
        );
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let length = match month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        day += 1;
        if day > length {
            day = 1;
            month += 1;
        }
        if month > 12 {
            month = 1;
            year += 1;
        }
    }
}

#[test]
fn u_evid_run_directory_is_never_reused() {
    let root = fresh_evidence_root("reuse").join("nested");
    let first = graft_engine::evidence::Evidence::create_new(&root, "run-x").unwrap();
    std::fs::write(first.path("journal.tsv"), "first").unwrap();
    std::fs::write(root.join("run-x-2"), "a file holds this name").unwrap();
    let second = graft_engine::evidence::Evidence::create_new(&root, "run-x").unwrap();
    let third = graft_engine::evidence::Evidence::create_new(&root, "run-x").unwrap();
    for (store, id) in [(&first, "run-x"), (&second, "run-x-3"), (&third, "run-x-4")] {
        assert_eq!(store.run_id(), id);
        assert_eq!(store.root(), root.join(id));
        assert!(store.root().is_dir());
    }
    assert_eq!(
        std::fs::read_to_string(first.path("journal.tsv")).unwrap(),
        "first"
    );
    assert!(!second.path("journal.tsv").exists());
    let _ = std::fs::remove_dir_all(fresh_evidence_root("reuse"));
}

#[test]
fn u_evid_run_directory_errors_are_reported_not_retried() {
    let root = fresh_evidence_root("errors");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("file"), "x").unwrap();
    for error in [
        graft_engine::evidence::Evidence::create_new(&root.join("file").join("under"), "run-x")
            .unwrap_err(),
        graft_engine::evidence::Evidence::create_new(&root, "missing/child").unwrap_err(),
    ] {
        let message = error.to_string();
        assert!(message.contains("evidence dir: "), "{message}");
        assert!(!message.contains("no free name"), "{message}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

struct ScriptedBoot {
    inner: MockBootWriter,
    failure: Option<(&'static str, BootError)>,
    calls: Vec<&'static str>,
}

impl ScriptedBoot {
    fn new(failure: Option<(&'static str, BootError)>) -> ScriptedBoot {
        ScriptedBoot {
            inner: MockBootWriter::new(),
            failure,
            calls: Vec::new(),
        }
    }

    fn step(&mut self, name: &'static str) -> Result<(), BootError> {
        self.calls.push(name);
        match &self.failure {
            Some((step, error)) if *step == name => Err(error.clone()),
            _ => Ok(()),
        }
    }
}

impl BootWriter for ScriptedBoot {
    fn install_boot_files(&mut self, plan: &LayoutPlan) -> Result<(), BootError> {
        self.step("install")?;
        self.inner.install_boot_files(plan)
    }

    fn ensure_fallback_loader(&mut self, plan: &LayoutPlan) -> Result<(), BootError> {
        self.step("fallback")?;
        self.inner.ensure_fallback_loader(plan)
    }

    fn read_back(&mut self) -> Result<graft_engine::boot::BootReadBack, BootError> {
        self.step("read_back")?;
        self.inner.read_back()
    }
}

fn run_with_boot(
    boot: Option<&mut dyn BootWriter>,
    settings: &RunConfig,
) -> Result<graft_engine::runner::RunReport, GraftError> {
    let (mut source, mut destination, plan) = devices();
    run(
        &plan,
        &mut source,
        &mut destination,
        settings,
        None,
        None,
        boot,
    )
}

#[test]
fn u_boot_run_with_a_matching_writer_passes() {
    let mut boot = ScriptedBoot::new(None);
    let report = run_with_boot(Some(&mut boot), &config()).unwrap();
    assert_eq!(boot.calls, ["install", "fallback", "read_back"]);
    assert_eq!(
        check_kinds(&report.outcome.boot_checks),
        vec![
            BootCheck::BootLoaderPresent,
            BootCheck::BcdReferencesDestination
        ]
    );
    assert_eq!(report.verdict, Verdict::Pass);
    assert!(report.journal.state().unwrap().complete);
}

#[test]
fn u_boot_run_stops_at_the_failed_step() {
    let errors = [
        (
            BootError::Install("no".to_string()),
            BootCheck::Failed,
            Verdict::Fail,
        ),
        (
            BootError::StoreMissing("no".to_string()),
            BootCheck::Failed,
            Verdict::Fail,
        ),
        (
            BootError::StoreUnreadable("no".to_string()),
            BootCheck::Unverified,
            Verdict::Incomplete,
        ),
    ];
    let steps = ["install", "fallback", "read_back"];
    for (position, step) in steps.iter().enumerate() {
        for (error, check, verdict) in &errors {
            let mut boot = ScriptedBoot::new(Some((step, error.clone())));
            let report = run_with_boot(Some(&mut boot), &config()).unwrap();
            assert_eq!(boot.calls, steps[..=position], "{step} {error}");
            assert_eq!(
                report.outcome.boot_checks,
                vec![(*check, error.to_string())],
                "{step} {error}"
            );
            assert_eq!(report.verdict, *verdict, "{step} {error}");
            assert!(!report.journal.state().unwrap().complete);
        }
    }
}

#[test]
fn u_boot_run_without_a_writer_is_incomplete() {
    let report = run_with_boot(None, &config()).unwrap();
    assert!(report
        .outcome
        .boot_checks
        .iter()
        .any(|(check, _)| *check == BootCheck::Unverified));
    assert_eq!(report.verdict, Verdict::Incomplete);
}

#[test]
fn u_boot_run_calls_no_step_before_the_boot_phase_is_journalled() {
    let mut boot = ScriptedBoot::new(None);
    let mut settings = config();
    settings.failpoint = Some(graft_engine::runner::Failpoint {
        phase: graft_core::journal::Phase::BootConfig,
        boundary: graft_engine::runner::Boundary::Enter,
    });
    assert!(run_with_boot(Some(&mut boot), &settings).is_err());
    assert!(boot.calls.is_empty());
    let mut settings = config();
    settings.typed_serial = "not-the-destination".to_string();
    let report = run_with_boot(Some(&mut boot), &settings).unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert!(boot.calls.is_empty());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Io {
    Read(u64),
    Write(u64, u64),
    Flush,
}

struct Recorder {
    inner: MockDevice,
    log: Vec<Io>,
    flushes_allowed: usize,
}

impl Recorder {
    fn new(inner: MockDevice) -> Recorder {
        Recorder {
            inner,
            log: Vec::new(),
            flushes_allowed: usize::MAX,
        }
    }

    fn writes(&self) -> Vec<(u64, u64)> {
        self.log
            .iter()
            .filter_map(|io| match io {
                Io::Write(offset, len) => Some((*offset, *len)),
                _ => None,
            })
            .collect()
    }

    fn position_of_write(&self, offset: u64) -> usize {
        self.log
            .iter()
            .position(|io| matches!(io, Io::Write(at, _) if *at == offset))
            .unwrap()
    }

    fn last_position_of_write(&self, offset: u64) -> usize {
        self.log
            .iter()
            .rposition(|io| matches!(io, Io::Write(at, _) if *at == offset))
            .unwrap()
    }
}

impl BlockDevice for Recorder {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.log.push(Io::Read(offset));
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.log.push(Io::Write(offset, data.len() as u64));
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        if self.log.iter().filter(|io| **io == Io::Flush).count() >= self.flushes_allowed {
            return Err(DeviceError::Io("flush refused".to_string()));
        }
        self.log.push(Io::Flush);
        self.inner.flush()
    }
}

fn recorded_run(
    plan: &LayoutPlan,
    source: &mut Recorder,
    destination: &mut Recorder,
    settings: &RunConfig,
) -> Result<RunReport, GraftError> {
    run(plan, source, destination, settings, None, None, None)
}

fn recorded_devices() -> (Recorder, Recorder, LayoutPlan) {
    let (source, destination, plan) = devices();
    (Recorder::new(source), Recorder::new(destination), plan)
}

fn assert_refused_without_a_write(settings: &RunConfig) {
    let (mut source, mut destination, plan) = recorded_devices();
    let report = recorded_run(&plan, &mut source, &mut destination, settings).unwrap();
    assert_eq!(report.verdict, Verdict::Refused, "{settings:?}");
    assert_eq!(destination.writes(), vec![], "{settings:?}");
    assert!(!report
        .journal
        .entries()
        .iter()
        .any(|entry| entry.event == graft_core::journal::Event::DestinationDestroyed));
}

#[test]
fn m_write_01_typed_serial_gates_the_first_write() {
    for typed in ["", "WRONG", "SRC0001"] {
        let mut settings = config();
        settings.typed_serial = typed.to_string();
        assert_refused_without_a_write(&settings);
    }
    let (mut source, mut destination, plan) = recorded_devices();
    recorded_run(&plan, &mut source, &mut destination, &config()).unwrap();
    assert!(!destination.writes().is_empty());
}

#[test]
fn m_write_02_second_confirmation_gates_the_first_write() {
    for typed in [
        "",
        "DST0001",
        "ERASE",
        "ERASE SRC0001",
        "erase DST0001",
        "ERASE DST0001 ",
        "ERASE  DST0001",
    ] {
        let mut settings = config();
        settings.confirm_destroy = typed.to_string();
        assert_refused_without_a_write(&settings);
    }
}

#[test]
fn m_write_05_primary_table_then_payloads_then_backup_table() {
    let (mut source, mut destination, plan) = recorded_devices();
    recorded_run(&plan, &mut source, &mut destination, &config()).unwrap();
    let table: Vec<(u64, u64)> = graft_engine::runner::table_regions(&plan)
        .unwrap()
        .iter()
        .map(|region| (region.offset, region.bytes.len() as u64))
        .collect();
    let writes = destination.writes();
    let (cleared, after) = writes.split_at(2);
    let (head, rest) = after.split_at(3);
    let (payload, tail) = rest.split_at(rest.len() - 2);
    assert_eq!(cleared, &table[3..]);
    assert_eq!(head, &table[..3]);
    assert_eq!(tail, &table[3..]);
    assert!(!payload.is_empty());
    for (offset, len) in payload {
        assert!(
            plan.partitions.iter().any(|partition| {
                let start = partition.first_lba * 512;
                *offset >= start && offset + len <= start + partition.byte_len(512)
            }),
            "{offset} {len}"
        );
    }
}

#[test]
fn m_write_06_no_write_leaves_the_plan_ranges() {
    let inside = |plan: &LayoutPlan, writes: &[(u64, u64)]| {
        writes.iter().all(|(offset, len)| {
            plan.writable_ranges()
                .iter()
                .any(|(start, size)| offset >= start && offset + len <= start + size)
        })
    };
    let (mut source, mut destination, plan) = recorded_devices();
    recorded_run(&plan, &mut source, &mut destination, &config()).unwrap();
    assert!(inside(&plan, &destination.writes()));

    let (mut source, mut destination, mut plan) = recorded_devices();
    let esp = plan
        .partitions
        .iter_mut()
        .find(|partition| partition.kind == PartitionKind::Esp)
        .unwrap();
    esp.copy_bytes = esp.byte_len(512) + 512;
    let mut settings = config();
    settings.chunk_bytes = esp.copy_bytes;
    let result = recorded_run(&plan, &mut source, &mut destination, &settings);
    assert!(matches!(result, Err(GraftError::OutOfPlan { .. })));
    assert!(inside(&plan, &destination.writes()));
}

#[test]
fn m_write_07_flush_after_each_write_phase_before_verification_and_at_the_end() {
    let (mut source, mut destination, plan) = recorded_devices();
    recorded_run(&plan, &mut source, &mut destination, &config()).unwrap();
    let regions = graft_engine::runner::table_regions(&plan).unwrap();
    let writes = destination.writes();
    let flush_between = |from: usize, to: usize| destination.log[from..to].contains(&Io::Flush);
    let cleared = destination.position_of_write(regions[4].offset);
    let first_primary = destination.position_of_write(regions[0].offset);
    let last_primary = destination.position_of_write(regions[2].offset);
    let first_payload = destination.position_of_write(writes[5].0);
    let last_payload = destination.position_of_write(writes[writes.len() - 3].0);
    let first_backup = destination.last_position_of_write(regions[3].offset);
    let last_backup = destination.last_position_of_write(regions[4].offset);
    let first_verify = last_backup
        + destination.log[last_backup..]
            .iter()
            .position(|io| matches!(io, Io::Read(_)))
            .unwrap();
    assert!(flush_between(cleared, first_primary));
    assert!(flush_between(last_primary, first_payload));
    assert!(flush_between(last_payload, first_backup));
    assert!(flush_between(last_backup, first_verify));
    assert_eq!(destination.log.last(), Some(&Io::Flush));
    let flushes = destination
        .log
        .iter()
        .filter(|io| **io == Io::Flush)
        .count();

    let (mut source, mut destination, plan) = recorded_devices();
    destination.flushes_allowed = flushes - 1;
    let result = recorded_run(&plan, &mut source, &mut destination, &config());
    assert!(matches!(result, Err(GraftError::Io(message)) if message.contains("flush refused")));
}

#[test]
fn m_write_08_the_source_is_never_written() {
    let (mut source, mut destination, plan) = recorded_devices();
    recorded_run(&plan, &mut source, &mut destination, &config()).unwrap();
    assert!(source.log.iter().all(|io| matches!(io, Io::Read(_))));

    let (mut source, _, plan) = recorded_devices();
    let mut same = Recorder::new(MockDevice::new(
        "destination",
        "SRC0001",
        128 * 1024 * 1024,
        512,
    ));
    let mut settings = config();
    settings.typed_serial = "SRC0001".to_string();
    settings.confirm_destroy = "ERASE SRC0001".to_string();
    match recorded_run(&plan, &mut source, &mut same, &settings) {
        Err(GraftError::Refused(reasons)) => assert!(reasons[0].starts_with("R01 ")),
        other => panic!("expected R01, got {:?}", other.map(|report| report.verdict)),
    }
    assert_eq!(same.writes(), vec![]);
}

fn second_reference(offset: u64, length: usize) -> Vec<u8> {
    let mut reference = MockDevice::new("reference", "REF0003", SECOND_EXTENT.1, 512);
    reference.fill(SECOND_FILL);
    let mut buffer = vec![0u8; length];
    reference.read_at(offset, &mut buffer).unwrap();
    buffer
}

fn open_refusal(provider: &mut MockSnapshotProvider, extents: &[(u64, u64)]) -> Option<GraftError> {
    let (mut raw, _destination, _plan) = devices();
    let result =
        SnapshotBackedSource::open(provider, &mut raw, extents, Duration::from_secs(30)).err();
    assert_eq!(raw.stats().1, 0);
    result
}

#[test]
fn m_snap_01_one_set_covers_every_extent() {
    let (start, length) = windows_extent();
    assert_ne!(second_reference(0, 512), expected_raw(SECOND_EXTENT.0, 512));
    assert_ne!(second_reference(0, 512), expected_snapshot(0, 512));
    let (mut raw, _destination, _plan) = devices();
    let mut provider = snapshot_provider();
    let mut first = vec![0u8; 512];
    let mut second = vec![0u8; 512];
    let mut second_tail = vec![0u8; 512];
    {
        let mut source = open_source(&mut provider, &mut raw).unwrap();
        source.read_at(start + length - 512, &mut first).unwrap();
        source.read_at(SECOND_EXTENT.0, &mut second).unwrap();
        source
            .read_at(SECOND_EXTENT.0 + SECOND_EXTENT.1 - 512, &mut second_tail)
            .unwrap();
    }
    assert_eq!(first, expected_snapshot(length - 512, 512));
    assert_eq!(second, second_reference(0, 512));
    assert_eq!(second_tail, second_reference(SECOND_EXTENT.1 - 512, 512));
    assert_eq!(raw.stats().1, 0);
    assert_eq!(provider.created_count(), 1);
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));
}

#[test]
fn u_snap_read_across_both_extents_is_split_at_every_edge() {
    let (mut raw, _destination, _plan) = devices();
    let mut provider =
        MockSnapshotProvider::new(1024, 512, SNAPSHOT_FILL).with_volume(1024, SECOND_FILL);
    let mut buffer = vec![0u8; 3072 + 1024];
    {
        let mut source = SnapshotBackedSource::open(
            &mut provider,
            &mut raw,
            &[(8192, 1024), (10240, 1024)],
            Duration::from_secs(30),
        )
        .unwrap();
        source.read_at(7680, &mut buffer).unwrap();
    }
    assert_eq!(buffer[..512], expected_raw(7680, 512)[..]);
    assert_eq!(buffer[512..1536], expected_snapshot(0, 1024)[..]);
    assert_eq!(buffer[1536..2560], expected_raw(9216, 1024)[..]);
    assert_eq!(buffer[2560..3584], second_reference(0, 1024)[..]);
    assert_eq!(buffer[3584..], expected_raw(11264, 512)[..]);
    assert_eq!(raw.stats().1, 3);
}

#[test]
fn u_snap_adjacent_extents_are_not_overlapping() {
    let (mut raw, _destination, _plan) = devices();
    let mut provider =
        MockSnapshotProvider::new(1024, 512, SNAPSHOT_FILL).with_volume(1024, SECOND_FILL);
    let mut buffer = vec![0u8; 2048];
    {
        let mut source = SnapshotBackedSource::open(
            &mut provider,
            &mut raw,
            &[(9216, 1024), (8192, 1024)],
            Duration::from_secs(30),
        )
        .unwrap();
        source.read_at(8192, &mut buffer).unwrap();
    }
    assert_eq!(buffer[..1024], second_reference(0, 1024)[..]);
    assert_eq!(buffer[1024..], expected_snapshot(0, 1024)[..]);
    assert_eq!(raw.stats().1, 0);
}

#[test]
fn u_snap_bad_extent_lists_are_refused_before_a_snapshot() {
    let cases: [(&[(u64, u64)], &str); 4] = [
        (&[], "no volume extent to snapshot"),
        (
            &[(8192, 1024), (65536, 0)],
            "volume extent 65536+0 lies outside the source disk",
        ),
        (
            &[(9216, 1024), (8192, 1536)],
            "volume extents 8192+1536 and 9216+1024 overlap",
        ),
        (
            &[(8192, 1024), (8192, 1024)],
            "volume extents 8192+1024 and 8192+1024 overlap",
        ),
    ];
    for (extents, message) in cases {
        let mut provider = snapshot_provider();
        assert_eq!(open_refusal(&mut provider, extents), Some(refused(message)));
        assert_eq!(provider.created_count(), 0, "{message}");
    }
}

#[test]
fn u_snap_device_count_mismatch_releases_the_set() {
    let fewer: &[(u64, u64)] = &[(8192, 1024)];
    let more: &[(u64, u64)] = &[(8192, 1024), (16384, 1024), (32768, 1024)];
    for extents in [fewer, more] {
        let mut provider = snapshot_provider();
        let message = format!(
            "snapshot set holds 2 devices for {} volume extents",
            extents.len()
        );
        assert_eq!(
            open_refusal(&mut provider, extents),
            Some(refused(&message))
        );
        assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));
    }
}

#[test]
fn u_snap_undersized_second_device_releases_the_set() {
    let mut provider =
        MockSnapshotProvider::new(1024, 512, SNAPSHOT_FILL).with_volume(512, SECOND_FILL);
    assert_eq!(
        open_refusal(&mut provider, &[(8192, 1024), (16384, 1024)]),
        Some(refused(
            "snapshot device holds 512 bytes, volume extent 16384+1024 needs 1024"
        ))
    );
    assert_eq!((provider.live_count(), provider.release_calls()), (0, 1));
}

struct WatchedSource {
    inner: MockDevice,
    manifest: std::path::PathBuf,
    break_at_read: Option<usize>,
    on_disk_at_read: Vec<usize>,
}

impl WatchedSource {
    fn new(inner: MockDevice, store: &graft_engine::evidence::Evidence) -> WatchedSource {
        WatchedSource {
            inner,
            manifest: store.path("manifest.tsv"),
            break_at_read: None,
            on_disk_at_read: Vec::new(),
        }
    }
}

impl BlockDevice for WatchedSource {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        let on_disk = std::fs::read_to_string(&self.manifest).unwrap_or_default();
        if self.break_at_read == Some(self.on_disk_at_read.len()) {
            std::fs::rename(&self.manifest, self.manifest.with_extension("kept")).unwrap();
            std::fs::create_dir(&self.manifest).unwrap();
        }
        self.on_disk_at_read.push(on_disk.lines().count());
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.inner.flush()
    }
}

fn manifest_of(path: &std::path::Path) -> Vec<graft_core::manifest::SegmentRecord> {
    let text = std::fs::read_to_string(path).unwrap();
    graft_core::manifest::Manifest::parse(&text)
        .unwrap()
        .records()
        .to_vec()
}

fn clean_copy_records(tag: &str) -> (Vec<graft_core::manifest::SegmentRecord>, Vec<u64>) {
    let directory = evidence_directory(tag);
    let store = graft_engine::evidence::Evidence::create(&directory, "run").unwrap();
    let (mut source, mut destination, plan) = devices();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    let mut records = manifest_of(&store.path("manifest.tsv"));
    for record in &mut records {
        record.verified = false;
    }
    let source_offsets = plan
        .partitions
        .iter()
        .filter(|partition| partition.action == graft_core::layout::TargetAction::Copy)
        .flat_map(|partition| {
            plan.segments_for(partition, config().chunk_bytes)
                .into_iter()
                .map(move |(offset, _)| partition.source_first_lba * 512 + offset)
        })
        .collect();
    let _ = std::fs::remove_dir_all(&directory);
    (records, source_offsets)
}

#[test]
fn u_res_02_each_segment_is_on_disk_before_the_next_read() {
    let (clean, _) = clean_copy_records("res02cleanorder");
    assert!(clean.len() > 3);
    let directory = evidence_directory("res02order");
    let store = graft_engine::evidence::Evidence::create(&directory, "run").unwrap();
    let (source, mut destination, plan) = devices();
    let mut source = WatchedSource::new(source, &store);
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    assert_eq!(source.on_disk_at_read, (0..clean.len()).collect::<Vec<_>>());
    let finished = manifest_of(&store.path("manifest.tsv"));
    assert_eq!(finished.len(), clean.len());
    assert!(finished.iter().all(|record| record.verified));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn t_res_02_a_failed_manifest_append_stops_the_copy_one_segment_ahead() {
    let (clean, _) = clean_copy_records("res02cleanappend");
    for completed in [0, 1, 3] {
        let directory = evidence_directory("res02append");
        let store = graft_engine::evidence::Evidence::create(&directory, "run").unwrap();
        let (source, destination, plan) = devices();
        let mut source = WatchedSource::new(source, &store);
        source.break_at_read = Some(completed);
        let mut destination = Recorder::new(destination);
        let message = io_message(run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            None,
            Some(&store),
            None,
        ));
        assert!(message.contains("manifest.tsv"), "{message}");
        assert_eq!(
            manifest_of(&store.path("manifest.kept")),
            clean[..completed]
        );
        let payload_writes = destination.writes().len() - 5;
        assert_eq!(payload_writes, completed + 1);
        assert!(store.read("verdict.txt").unwrap().starts_with("ABORTED\n"));
        let _ = std::fs::remove_dir_all(&directory);
    }
}

#[test]
fn u_res_02_a_source_fault_leaves_exactly_the_completed_segments() {
    let (clean, source_offsets) = clean_copy_records("res02cleanfault");
    for completed in [0, 1, 3, clean.len() - 1] {
        let directory = evidence_directory("res02fault");
        let store = graft_engine::evidence::Evidence::create(&directory, "run").unwrap();
        let (source, mut destination, plan) = devices();
        let mut source = source.with_fault(graft_engine::mock::MockFault::ReadErrorAt(
            source_offsets[completed],
        ));
        let message = io_message(run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            None,
            Some(&store),
            None,
        ));
        assert!(message.contains("source read"), "{message}");
        assert_eq!(manifest_of(&store.path("manifest.tsv")), clean[..completed]);
        let _ = std::fs::remove_dir_all(&directory);
    }
}

#[test]
fn u_res_02_a_stop_at_the_end_of_copy_keeps_every_segment() {
    let (clean, _) = clean_copy_records("res02cleanstop");
    let directory = evidence_directory("res02stop");
    let store = graft_engine::evidence::Evidence::create(&directory, "run").unwrap();
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.failpoint = Some(graft_engine::runner::Failpoint {
        phase: graft_core::journal::Phase::Copy,
        boundary: graft_engine::runner::Boundary::Exit,
    });
    assert!(run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        Some(&store),
        None,
    )
    .is_err());
    assert_eq!(manifest_of(&store.path("manifest.tsv")), clean);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_boot_run_leaves_the_writer_alone_after_a_mismatch() {
    let (_, _, plan) = devices();
    let windows = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .unwrap();
    for point in [windows.first_lba * 512 + 2048, 128 * 1024 * 1024 - 512] {
        let (mut source, destination, plan) = devices();
        let mut destination =
            destination.with_fault(graft_engine::mock::MockFault::BitFlipAt(point));
        let mut boot = ScriptedBoot::new(None);
        let report = run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            None,
            None,
            Some(&mut boot),
        )
        .unwrap();
        assert!(boot.calls.is_empty(), "{point} {:?}", boot.calls);
        assert_eq!(
            report.outcome.boot_checks,
            vec![(
                BootCheck::Unverified,
                format!(
                    "boot files not written: verification found {} mismatches",
                    report.outcome.mismatches.len()
                )
            )]
        );
        assert!(!report.outcome.mismatches.is_empty());
        assert_eq!(report.verdict, Verdict::Fail);
    }
}

#[test]
fn u_write_no_old_backup_table_survives_a_stop_in_copy() {
    for (sector, mib) in [(512u32, 1), (4096, 8)] {
        let (source, mut destination, plan) = plan_with_sector_size(sector, mib);
        let mut old = plan.clone();
        old.disk_guid = Guid::derive(&SEED, 99);
        let backup = graft_engine::runner::table_regions(&old)
            .unwrap()
            .split_off(3);
        for region in &backup {
            destination.write_at(region.offset, &region.bytes).unwrap();
        }
        let last = (plan.destination_sectors - 1) * u64::from(sector);
        let mut header = vec![0u8; sector as usize];
        destination.read_at(last, &mut header).unwrap();
        assert!(graft_core::gpt::GptHeader::parse(&header).is_ok());

        let windows = plan
            .partitions
            .iter()
            .find(|partition| partition.kind == PartitionKind::Windows)
            .unwrap();
        let mut source = source.with_fault(graft_engine::mock::MockFault::ReadErrorAt(
            windows.source_first_lba * u64::from(sector),
        ));
        let message = io_message(run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            None,
            None,
            None,
        ));
        assert!(message.contains("source read"), "{message}");

        for region in &backup {
            let mut found = vec![0xAAu8; region.bytes.len()];
            destination.read_at(region.offset, &mut found).unwrap();
            assert!(
                found.iter().all(|byte| *byte == 0),
                "{sector} {}",
                region.name
            );
        }
        let primary = read_partition_table(&mut destination, sector).unwrap();
        assert_eq!(primary.header.disk_guid, plan.disk_guid);
    }
}

struct Watched {
    inner: Recorder,
    progress: graft_engine::Progress,
    cancel_at: Option<(
        graft_core::journal::Phase,
        u64,
        graft_engine::device::CancelToken,
    )>,
    seen: Vec<(Io, graft_engine::ProgressSnapshot)>,
}

impl Watched {
    fn new(inner: MockDevice, progress: graft_engine::Progress) -> Watched {
        Watched {
            inner: Recorder::new(inner),
            progress,
            cancel_at: None,
            seen: Vec::new(),
        }
    }

    fn observe(&mut self, io: Io) {
        let now = self.progress.read();
        if let Some((phase, offset, token)) = &self.cancel_at {
            let at = match io {
                Io::Read(at) | Io::Write(at, _) => Some(at),
                Io::Flush => None,
            };
            if *phase == now.phase && at == Some(*offset) {
                token.cancel();
            }
        }
        self.seen.push((io, now));
    }

    fn during(&self, phase: graft_core::journal::Phase) -> impl Iterator<Item = &Io> {
        self.seen
            .iter()
            .filter(move |(_, now)| now.phase == phase)
            .map(|(io, _)| io)
    }
}

impl BlockDevice for Watched {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.observe(Io::Read(offset));
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.observe(Io::Write(offset, data.len() as u64));
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.observe(Io::Flush);
        self.inner.flush()
    }
}

fn cancelled_run(
    tag: &str,
    phase: graft_core::journal::Phase,
    offset: u64,
    boot: Option<&mut dyn BootWriter>,
) -> (
    Watched,
    LayoutPlan,
    graft_engine::evidence::Evidence,
    std::path::PathBuf,
) {
    let directory = evidence_directory(tag);
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, destination, plan) = devices();
    let settings = config();
    let token = graft_engine::device::CancelToken::new();
    let mut destination = Watched::new(destination, settings.progress.clone());
    destination.cancel_at = Some((phase, offset, token.clone()));
    let report = run(
        &plan,
        &mut dense_source(),
        &mut destination,
        &settings,
        Some(&token),
        Some(&store),
        boot,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Aborted);
    assert!(store.read("verdict.txt").unwrap().starts_with("ABORTED\n"));
    assert!(store
        .read("environment.txt")
        .unwrap()
        .contains("verdict ABORTED"));
    assert!(store.read("log.txt").unwrap().starts_with("segments "));
    assert!(store.read("plan.json").is_ok());
    (destination, plan, store, directory)
}

fn journal_of(store: &graft_engine::evidence::Evidence) -> graft_core::journal::Journal {
    graft_core::journal::Journal::parse(&store.read("journal.tsv").unwrap()).unwrap()
}

fn resumes_to_the_uninterrupted_bytes(
    destination: MockDevice,
    plan: &LayoutPlan,
    store: &graft_engine::evidence::Evidence,
    directory: &std::path::Path,
) {
    let earlier = earlier_in(store.root()).unwrap();
    let settings = config();
    let mut destination = destination;
    let (result, _store) = resume_in(
        &earlier,
        &mut dense_source(),
        &mut destination,
        directory,
        "run-y",
        &settings,
    );
    assert!(result.unwrap().outcome.mismatches.is_empty());
    assert_eq!(image(&mut destination, plan), uninterrupted().1);
    let end = settings.progress.read();
    assert_eq!(
        (end.written_bytes, end.verified_bytes),
        (plan.total_copy_bytes(), plan.total_copy_bytes())
    );
}

#[test]
fn m_perf_03_cancel_moves_no_further_segment_and_the_run_can_be_resumed() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{classify_journal, RunClass};
    for phase in [Phase::Copy, Phase::Verify] {
        let (_source, _destination, plan) = devices();
        let segments: Vec<(u64, u64)> = copy_segments(&plan)
            .into_iter()
            .map(|(_, offset, len)| (offset, len))
            .collect();
        let third = segments[2].0;
        let tag = format!("perf03-{}", phase.as_str());
        let (destination, plan, store, directory) = cancelled_run(&tag, phase, third, None);
        let moved: Vec<u64> = destination
            .during(phase)
            .filter_map(|io| match (phase, io) {
                (Phase::Copy, Io::Write(at, _)) | (Phase::Verify, Io::Read(at)) => Some(*at),
                _ => None,
            })
            .collect();
        let first_three: Vec<u64> = segments[..3].iter().map(|(offset, _)| *offset).collect();
        assert_eq!(moved, first_three, "{phase:?}");
        let written = if phase == Phase::Copy {
            assert_eq!(destination.inner.log.last(), Some(&Io::Flush));
            segments[..3].to_vec()
        } else {
            segments.clone()
        };
        let recorded: Vec<(u64, u64)> = manifest_of(&store.path("manifest.tsv"))
            .iter()
            .map(|record| (record.offset, record.len))
            .collect();
        assert_eq!(recorded, written, "{phase:?}");
        let journal = journal_of(&store);
        journal.state().unwrap();
        let last = journal.entries().last().unwrap();
        assert_eq!(
            (last.phase, last.event, last.detail.as_str()),
            (phase, graft_core::journal::Event::Failure, "cancelled")
        );
        assert_eq!(
            classify_journal(&journal).unwrap(),
            RunClass::Resumable(phase)
        );
        resumes_to_the_uninterrupted_bytes(destination.inner.inner, &plan, &store, &directory);
        let _ = std::fs::remove_dir_all(&directory);
    }
}

#[test]
fn u_perf_cancel_during_the_table_write_copies_no_segment() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{classify_journal, RunClass};
    let (destination, plan, store, directory) =
        cancelled_run("perf-table", Phase::PartitionTable, 1024, None);
    assert_eq!(destination.during(Phase::Copy).count(), 1);
    assert_eq!(destination.during(Phase::Copy).next(), Some(&Io::Flush));
    assert!(manifest_of(&store.path("manifest.tsv")).is_empty());
    assert_eq!(
        classify_journal(&journal_of(&store)).unwrap(),
        RunClass::Resumable(Phase::Copy)
    );
    resumes_to_the_uninterrupted_bytes(destination.inner.inner, &plan, &store, &directory);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_perf_cancel_after_the_last_verified_segment_writes_no_boot_files() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{classify_journal, RunClass};
    let (_source, _destination, plan) = devices();
    let backup_header = (plan.destination_sectors - 1) * 512;
    let mut boot = ScriptedBoot::new(None);
    let (destination, plan, store, directory) =
        cancelled_run("perf-boot", Phase::Verify, backup_header, Some(&mut boot));
    assert!(boot.calls.is_empty());
    let journal = journal_of(&store);
    assert!(journal
        .entries()
        .iter()
        .all(|entry| entry.phase < Phase::BootConfig));
    assert_eq!(
        classify_journal(&journal).unwrap(),
        RunClass::Resumable(Phase::Verify)
    );
    resumes_to_the_uninterrupted_bytes(destination.inner.inner, &plan, &store, &directory);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_perf_cancel_before_the_table_write_leaves_full_evidence() {
    let directory = evidence_directory("perf-early");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (mut source, mut destination, plan) = devices();
    let token = graft_engine::device::CancelToken::new();
    token.cancel();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        Some(&token),
        Some(&store),
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Aborted);
    assert_eq!(destination.stats().0, 0);
    for name in [
        "journal.tsv",
        "manifest.tsv",
        "verdict.txt",
        "environment.txt",
        "log.txt",
    ] {
        assert!(store.read(name).is_ok(), "{name}");
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_perf_progress_rises_with_each_segment_to_the_plan_totals() {
    use graft_core::journal::Phase;
    let (_source, destination, plan) = devices();
    let total = plan.total_copy_bytes();
    let settings = config();
    let reader = settings.progress.clone();
    let mut destination = Watched::new(destination, settings.progress.clone());
    for _ in 0..2 {
        destination.seen.clear();
        run(
            &plan,
            &mut dense_source(),
            &mut destination,
            &settings,
            None,
            None,
            None,
        )
        .unwrap();
        let samples = destination.seen.iter().map(|(_, now)| *now);
        for (earlier, later) in samples.clone().zip(samples.clone().skip(1)) {
            assert!(earlier.phase <= later.phase);
            assert!(earlier.written_bytes <= later.written_bytes);
            assert!(earlier.verified_bytes <= later.verified_bytes);
        }
        assert!(samples.clone().all(|now| now.total_bytes == total));
        let segments = copy_segments(&plan);
        for phase in [Phase::Copy, Phase::Verify] {
            let mut done = 0;
            let mut checked = 0;
            for (io, now) in &destination.seen {
                let at = match (phase, io) {
                    (Phase::Copy, Io::Write(at, _)) | (Phase::Verify, Io::Read(at))
                        if now.phase == phase =>
                    {
                        *at
                    }
                    _ => continue,
                };
                let Some((_, _, len)) = segments.iter().find(|(_, offset, _)| *offset == at) else {
                    continue;
                };
                let counted = if phase == Phase::Copy {
                    now.written_bytes
                } else {
                    now.verified_bytes
                };
                assert_eq!(counted, done, "{phase:?} at {at}");
                done += len;
                checked += 1;
            }
            assert_eq!(checked, segments.len());
        }
        let end = std::thread::spawn({
            let reader = reader.clone();
            move || reader.read()
        })
        .join()
        .unwrap();
        assert_eq!(
            (end.phase, end.written_bytes, end.verified_bytes),
            (Phase::Report, total, total)
        );
    }
}

#[test]
fn u_verify_only_the_mismatched_segment_stays_unverified() {
    let directory = evidence_directory("verify-one-bad");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, destination, plan) = devices();
    let (_, bad, len) = copy_segments(&plan)[2];
    let mut destination = destination.with_fault(MockFault::BitFlipAt(bad + 7));
    let report = run(
        &plan,
        &mut dense_source(),
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Fail);
    let unverified: Vec<(u64, u64)> = manifest_of(&store.path("manifest.tsv"))
        .iter()
        .filter(|record| !record.verified)
        .map(|record| (record.offset, record.len))
        .collect();
    assert_eq!(unverified, vec![(bad, len)]);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_perf_cancel_after_a_mismatch_still_ends_in_fail() {
    use graft_core::journal::Phase;
    let directory = evidence_directory("perf-mismatch");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, destination, plan) = devices();
    let segments = copy_segments(&plan);
    let last = segments.last().unwrap().1;
    let settings = config();
    let token = graft_engine::device::CancelToken::new();
    let destination = destination.with_fault(MockFault::BitFlipAt(segments[0].1));
    let mut destination = Watched::new(destination, settings.progress.clone());
    destination.cancel_at = Some((Phase::Verify, last, token.clone()));
    let report = run(
        &plan,
        &mut dense_source(),
        &mut destination,
        &settings,
        Some(&token),
        Some(&store),
        None,
    )
    .unwrap();
    assert!(token.is_cancelled());
    assert_eq!(report.outcome.mismatches.len(), 1);
    assert_eq!(report.verdict, Verdict::Fail);
    assert!(store.read("verdict.txt").unwrap().starts_with("FAIL\n"));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cancel_check_fails_only_after_cancel() {
    let token = graft_engine::device::CancelToken::new();
    let shared = token.clone();
    assert!(token.check().is_ok());
    shared.cancel();
    assert!(matches!(token.check(), Err(DeviceError::Cancelled)));
}

#[test]
fn u_evid_exists_is_true_only_for_a_written_file() {
    let directory = evidence_directory("exists");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    assert!(!store.exists("log.txt"));
    store.write_log("line\n").unwrap();
    assert!(store.exists("log.txt"));
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn u_evid_dot_dot_is_resolved_before_the_disk_check() {
    let on = |mount: &str, path: &str| {
        let disk = disk_with_volume(destination_disk(), mount);
        graft_engine::evidence::path_is_on_disk(std::path::Path::new(path), &disk)
    };
    assert!(on("D:\\a\\x", "D:\\a\\b\\..\\x\\evidence"));
    assert!(on("D:\\a\\x", "D:/a/./x/evidence"));
    assert!(!on("D:\\a\\x", "D:\\a\\x\\..\\evidence"));
    assert!(on("E:\\", "E:\\..\\evidence"));
    assert!(on("E:\\", "E:\\a\\..\\..\\evidence"));
}

fn plan_with(
    plan: &LayoutPlan,
    kind: PartitionKind,
    change: impl Fn(&mut graft_core::layout::TargetPartition),
) -> LayoutPlan {
    let mut altered = plan.clone();
    altered
        .partitions
        .iter_mut()
        .filter(|partition| partition.kind == kind)
        .for_each(change);
    altered
}

#[test]
fn u_boot_windows_entry_must_match_the_plan_exactly() {
    let (mut destination, plan) = destination_with_esp(&fat32_esp_image(b"BOOTMGFWEFI"));
    let altered = [
        plan_with(&plan, PartitionKind::Windows, |p| p.first_lba += 1),
        plan_with(&plan, PartitionKind::Windows, |p| p.last_lba -= 1),
        plan_with(&plan, PartitionKind::Windows, |p| {
            p.new_unique_guid = plan.disk_guid
        }),
    ];
    for wrong in &altered {
        let checks = check_boot_configuration(&mut destination, wrong).unwrap();
        assert_eq!(
            checks[1],
            (
                BootCheck::Failed,
                "destination Windows partition absent from destination table".to_string()
            )
        );
    }
}

#[test]
fn u_esp_a_read_that_ends_at_the_partition_end_is_allowed() {
    let (mut destination, plan) = destination_with_esp(&fat32_esp_image(b"BOOTMGFWEFI"));
    let mut loader = |sectors: u64| {
        let shorter = plan_with(&plan, PartitionKind::Esp, |p| {
            p.last_lba = p.first_lba + sectors - 1
        });
        check_boot_configuration(&mut destination, &shorter).unwrap()[0].0
    };
    assert_eq!(loader(6), BootCheck::BootLoaderPresent);
    assert_eq!(loader(5), BootCheck::Unverified);
}

#[test]
fn u_verify_reads_a_record_longer_than_one_chunk() {
    let (_source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    let windows = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .unwrap();
    let offset = windows.first_lba * 512;
    let mut data = vec![0x11u8; 4 * 1024 * 1024 + 512];
    data[4 * 1024 * 1024..].fill(0xAB);
    writer.write(&mut destination, offset, &data).unwrap();
    let record = graft_core::manifest::SegmentRecord {
        partition: windows.source_index,
        offset,
        len: data.len() as u64,
        digest: graft_core::manifest::digest_bytes(&data),
        verified: false,
    };
    let report = graft_engine::runner::verify_records(
        &mut writer,
        &mut destination,
        &[record],
        None,
        &graft_engine::Progress::default(),
    )
    .unwrap();
    assert_eq!(report.total_segments(), 1);
    assert!(report.is_clean(), "{}", report.render_text());
}

#[test]
fn u_res_resume_refuses_another_source_disk() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{resume_admit, Boundary};
    let stopped = stopped_at("res-identity", Phase::Copy, Boundary::Enter);
    let facts = source_facts();
    let info = stopped.destination.info().clone();
    let model = source_disk().model;
    let admit = |earlier: &graft_engine::EarlierRun, serial: &str, source_model: &str| {
        resume_admit(
            graft_engine::Resume {
                earlier,
                source_partitions: &facts.partitions,
                source_serial: serial,
                source_model,
            },
            &info,
            "Destination NVMe",
            MIB,
        )
    };
    assert_eq!(admit(&stopped.earlier, "SRC0001", &model), Ok(Phase::Copy));
    for (serial, source_model) in [("SRC0002", model.as_str()), ("SRC0001", "Another model")] {
        assert!(matches!(
            admit(&stopped.earlier, serial, source_model),
            Err(GraftError::Refused(_))
        ));
    }
    let mut silent = graft_core::journal::Journal::new();
    for entry in stopped.earlier.journal.entries() {
        if !entry.detail.starts_with("source serial=") {
            silent.append(entry.phase, entry.event, &entry.detail);
        }
    }
    let unrecorded = graft_engine::EarlierRun {
        journal: silent,
        plan: stopped.earlier.plan.clone(),
        manifest: stopped.earlier.manifest.clone(),
    };
    assert!(matches!(
        admit(&unrecorded, "SRC0001", &model),
        Err(GraftError::JournalCorrupt(_))
    ));
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

#[test]
fn u_boot_recheck_that_hashed_nothing_is_not_made() {
    use graft_engine::recheck::{recheck, Outcome, CONTENT};
    let (mut source, mut destination, plan) = devices();
    let store_root =
        std::env::temp_dir().join(format!("graft-recheck-none-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&store_root);
    let store = graft_engine::evidence::Evidence::create(&store_root, "run-n").unwrap();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    let manifest =
        graft_core::manifest::Manifest::parse(&store.read("manifest.tsv").unwrap()).unwrap();
    let mut rewritten = plan.clone();
    rewritten
        .partitions
        .retain(|target| matches!(target.kind, PartitionKind::Esp | PartitionKind::Windows));
    let content = |plan: &LayoutPlan, destination: &mut MockDevice| {
        recheck(destination, plan, &manifest, MIB)
            .into_iter()
            .find(|check| check.name == CONTENT)
            .unwrap()
    };
    let partly = content(&plan, &mut destination);
    assert_eq!(partly.outcome, Outcome::Partly, "{}", partly.detail);
    let none = content(&rewritten, &mut destination);
    assert_eq!(none.outcome, Outcome::NotMade, "{}", none.detail);
    let mut unskipped = plan.clone();
    unskipped
        .partitions
        .retain(|target| !matches!(target.kind, PartitionKind::Esp | PartitionKind::Windows));
    let whole = content(&unskipped, &mut destination);
    assert_eq!(whole.outcome, Outcome::Holds, "{}", whole.detail);
    let _ = std::fs::remove_dir_all(&store_root);
}

#[test]
fn u_boot_recheck_names_a_hidden_partition_that_changed_and_still_fails_any_other() {
    use graft_engine::recheck::{recheck, Outcome, CONTENT};
    let (mut source, mut destination, plan) = devices();
    let store_root =
        std::env::temp_dir().join(format!("graft-recheck-hidden-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&store_root);
    let store = graft_engine::evidence::Evidence::create(&store_root, "run-h").unwrap();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    let manifest =
        graft_core::manifest::Manifest::parse(&store.read("manifest.tsv").unwrap()).unwrap();
    let recovery = plan
        .partitions
        .iter()
        .position(|target| target.kind == PartitionKind::WinRe)
        .unwrap();
    let mut hidden = plan.clone();
    hidden.partitions[recovery].attributes |= 1 << 62;
    let start = plan.partitions[recovery].first_lba * u64::from(plan.sector_size);
    destination.corrupt(start + 100);
    let content = |plan: &LayoutPlan, destination: &mut MockDevice| {
        recheck(destination, plan, &manifest, MIB)
            .into_iter()
            .find(|check| check.name == CONTENT)
            .unwrap()
    };
    let visible = content(&plan, &mut destination);
    assert_eq!(visible.outcome, Outcome::Fails, "{}", visible.detail);
    let named = content(&hidden, &mut destination);
    assert_eq!(named.outcome, Outcome::Partly, "{}", named.detail);
    assert!(
        named.detail.contains(&format!("(WinRE) at {start}")),
        "{}",
        named.detail
    );
    let mut only_hidden = hidden.clone();
    only_hidden
        .partitions
        .retain(|target| target.kind == PartitionKind::WinRe);
    let alone = content(&only_hidden, &mut destination);
    assert_eq!(alone.outcome, Outcome::Partly, "{}", alone.detail);
    let _ = std::fs::remove_dir_all(&store_root);
}

fn ticking() -> u64 {
    static NOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NOW.fetch_add(250, std::sync::atomic::Ordering::SeqCst)
}

#[test]
fn u_run_report_times_copy_and_verify_on_run_and_resume() {
    use graft_core::journal::Phase;
    use graft_engine::runner::Boundary;
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.clock = ticking;
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        (report.outcome.copy_millis, report.outcome.verify_millis),
        (250, 250)
    );
    let mut stopped = stopped_at("timed", Phase::Copy, Boundary::Enter);
    let (mut source, _destination, _plan) = devices();
    let (result, _store) = resume_in(
        &stopped.earlier,
        &mut source,
        &mut stopped.destination,
        &stopped.directory,
        "run-t",
        &settings,
    );
    let resumed = result.unwrap();
    assert_eq!(
        (resumed.outcome.copy_millis, resumed.outcome.verify_millis),
        (250, 250)
    );
    let first = graft_engine::runner::monotonic_millis();
    std::thread::sleep(Duration::from_millis(5));
    assert!(graft_engine::runner::monotonic_millis() >= first + 5);
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

struct Trip {
    inner: MockDevice,
    at: u64,
    cancel: Option<graft_engine::device::CancelToken>,
}

impl BlockDevice for Trip {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        if offset == self.at {
            match &self.cancel {
                Some(token) => token.cancel(),
                None => return Err(DeviceError::Io("tripped read".to_string())),
            }
        }
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.inner.flush()
    }
}

enum AfterMismatch {
    ReadError,
    Cancel,
    FailureAtVerifyExit,
}

fn mismatch_then(tag: &str, then: AfterMismatch) -> (RunReport, String) {
    let (mut source, destination, plan) = devices();
    let second = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .map(|partition| partition.first_lba * 512 + 1024 * 1024)
        .unwrap();
    let token = graft_engine::device::CancelToken::new();
    let mut destination = Trip {
        inner: destination.with_fault(MockFault::BitFlipAt(plan.partitions[0].first_lba * 512)),
        at: match then {
            AfterMismatch::FailureAtVerifyExit => u64::MAX,
            _ => second,
        },
        cancel: matches!(then, AfterMismatch::Cancel).then(|| token.clone()),
    };
    let directory = evidence_directory(tag);
    let store = graft_engine::evidence::Evidence::create_new(&directory, "run-m").unwrap();
    let mut config = config();
    if matches!(then, AfterMismatch::FailureAtVerifyExit) {
        config.failpoint = Some(graft_engine::runner::Failpoint {
            phase: graft_core::journal::Phase::Verify,
            boundary: graft_engine::runner::Boundary::Exit,
        });
    }
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config,
        Some(&token),
        Some(&store),
        None,
    )
    .unwrap();
    let text = store.read("verdict.txt").unwrap();
    let _ = std::fs::remove_dir_all(&directory);
    (report, text)
}

fn assert_failed_with_one_mismatch(report: &RunReport, text: &str) {
    assert_eq!(report.verdict, Verdict::Fail);
    assert_eq!(report.outcome.mismatches.len(), 1);
    assert!(text.starts_with("FAIL\n"), "{text}");
    assert!(text.contains("verdict                FAIL\n"), "{text}");
    assert!(text.contains("segments mismatched    1\n"), "{text}");
    assert!(
        text.contains("first mismatch         partition 0"),
        "{text}"
    );
    assert!(text.contains("\ndestination_serial DST0001\n"), "{text}");
}

#[test]
fn u_verify_a_mismatch_survives_a_later_read_error() {
    let (report, text) = mismatch_then("keep-read", AfterMismatch::ReadError);
    assert_failed_with_one_mismatch(&report, &text);
    assert!(report.stopped.unwrap().contains("tripped read"));
}

#[test]
fn u_verify_a_mismatch_survives_a_cancel() {
    let (report, text) = mismatch_then("keep-cancel", AfterMismatch::Cancel);
    assert_failed_with_one_mismatch(&report, &text);
}

#[test]
fn u_verify_a_failure_after_verify_stays_a_fail() {
    let (report, text) = mismatch_then("keep-late", AfterMismatch::FailureAtVerifyExit);
    assert_failed_with_one_mismatch(&report, &text);
    assert!(report.stopped.unwrap().contains("failpoint"));
}

#[test]
fn u_evid_a_refused_verdict_reads_refused_on_line_three() {
    let (mut source, _, plan) = devices();
    let mut destination = MockDevice::new("destination", "OTHER", 128 * 1024 * 1024, 512);
    let directory = evidence_directory("refused-line");
    let store = graft_engine::evidence::Evidence::create_new(&directory, "run-r").unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    let text = store.read("verdict.txt").unwrap();
    assert_eq!(text.lines().nth(2), Some("verdict                REFUSED"));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_evid_verdict_names_both_disks() {
    let (mut source, mut destination, plan) = devices();
    let directory = evidence_directory("identity");
    let store = graft_engine::evidence::Evidence::create_new(&directory, "run-i").unwrap();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    let text = store.read("verdict.txt").unwrap();
    for line in [
        "source_serial SRC0001",
        "source_model Source NVMe",
        "source_capacity 67108864",
        "source_sector 512",
        "destination_serial DST0001",
        "destination_model Destination NVMe",
        "destination_capacity 134217728",
        "destination_sector 512",
    ] {
        assert!(text.lines().any(|found| found == line), "{line}: {text}");
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_snap_the_snapshot_is_taken_inside_its_journalled_phase() {
    let (_, mut destination, plan) = devices();
    let mut provider = snapshot_provider();
    let mut raw = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    let directory = evidence_directory("snap-journal");
    let store = graft_engine::evidence::Evidence::create_new(&directory, "run-s").unwrap();
    let mut seen = String::new();
    {
        let mut source = SnapshotBackedSource::deferred(
            &mut provider,
            &mut raw,
            &two_extents(),
            Duration::from_secs(30),
            Box::new(|| {
                seen = store.read("journal.tsv")?;
                Ok(())
            }),
        )
        .unwrap();
        assert!(source.read_at(0, &mut [0u8; 512]).is_err());
        run(
            &plan,
            &mut source,
            &mut destination,
            &config(),
            None,
            Some(&store),
            None,
        )
        .unwrap();
    }
    assert!(seen.contains("\tSnapshot\tenter\t"), "{seen}");
    assert!(!seen.contains("\tSnapshot\texit\t"), "{seen}");
    let journal = store.read("journal.tsv").unwrap();
    assert!(journal.contains("\tSnapshot\texit\t"), "{journal}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_snap_a_snapshot_refused_during_the_run_writes_nothing() {
    let (_, mut destination, plan) = devices();
    let mut provider =
        snapshot_provider().with_fault(MockSnapshotFault::CreateFails("vss".to_string()));
    let mut raw = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    let directory = evidence_directory("snap-refused");
    let store = graft_engine::evidence::Evidence::create_new(&directory, "run-x").unwrap();
    let mut source = SnapshotBackedSource::deferred(
        &mut provider,
        &mut raw,
        &two_extents(),
        Duration::from_secs(30),
        Box::new(|| Ok(())),
    )
    .unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert!(report.stopped.unwrap().contains("vss"));
    assert_eq!(destination.resident_bytes(), 0);
    let verdict = store.read("verdict.txt").unwrap();
    assert!(verdict.starts_with("REFUSED\n"), "{verdict}");
    assert!(
        verdict.contains("\nverdict                REFUSED\n"),
        "{verdict}"
    );
    assert!(verdict.contains("\nsource_serial SRC0001\n"), "{verdict}");
    let journal = store.read("journal.tsv").unwrap();
    assert!(journal.contains("\tSnapshot\texit\t"), "{journal}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_verify_a_cancelled_verify_counts_the_segments_left_over() {
    let (mut source, destination, plan) = devices();
    let second = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .map(|partition| partition.first_lba * 512 + 1024 * 1024)
        .unwrap();
    let token = graft_engine::device::CancelToken::new();
    let mut destination = Trip {
        inner: destination,
        at: second,
        cancel: Some(token.clone()),
    };
    let directory = evidence_directory("cancel-count");
    let store = graft_engine::evidence::Evidence::create_new(&directory, "run-c").unwrap();
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        Some(&token),
        Some(&store),
        None,
    )
    .unwrap();
    let copied = store.read("manifest.tsv").unwrap();
    let records = graft_core::manifest::Manifest::parse(&copied)
        .unwrap()
        .records()
        .len() as u64;
    assert_eq!(report.verdict, Verdict::Aborted);
    assert_eq!(report.outcome.segments_total, records);
    assert!(report.outcome.segments_verified > 0);
    assert!(report.outcome.segments_verified < records);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_snap_a_failure_after_the_snapshot_aborts_before_any_write() {
    let (_, mut destination, plan) = devices();
    let mut provider = snapshot_provider();
    let mut raw = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    let directory = evidence_directory("snap-hook");
    let store = graft_engine::evidence::Evidence::create_new(&directory, "run-h").unwrap();
    let mut source = SnapshotBackedSource::deferred(
        &mut provider,
        &mut raw,
        &two_extents(),
        Duration::from_secs(30),
        Box::new(|| Err(GraftError::Io("automount stayed on".to_string()))),
    )
    .unwrap();
    let error = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None,
    )
    .unwrap_err();
    assert!(error.to_string().contains("automount stayed on"));
    assert_eq!(destination.resident_bytes(), 0);
    let verdict = store.read("verdict.txt").unwrap();
    assert!(
        verdict.starts_with("ABORTED\n") && verdict.contains("automount stayed on"),
        "{verdict}"
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_jrn_a_failed_table_write_is_not_journaled_as_completed() {
    use graft_engine::runner::{classify_journal, RunClass};
    let directory = evidence_directory("jrn-table");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, destination, plan) = devices();
    let mut destination = destination.with_fault(MockFault::FailAllWritesAfter(0));
    assert!(run(
        &plan,
        &mut dense_source(),
        &mut destination,
        &config(),
        None,
        Some(&store),
        None
    )
    .is_err());
    let class = classify_journal(&journal_of(&store)).unwrap();
    assert!(matches!(class, RunClass::Unsafe(_)), "{class:?}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_jrn_a_failed_copy_resumes_at_copy() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{classify_journal, RunClass};
    let directory = evidence_directory("jrn-copy");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, mut destination, plan) = devices();
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let broken_at = windows.source_first_lba * 512 + 20 * MIB;
    let mut broken = dense_source().with_fault(MockFault::ReadErrorAt(broken_at));
    assert!(run(
        &plan,
        &mut broken,
        &mut destination,
        &config(),
        None,
        Some(&store),
        None
    )
    .is_err());
    assert_eq!(
        classify_journal(&journal_of(&store)).unwrap(),
        RunClass::Resumable(Phase::Copy)
    );
    resumes_to_the_uninterrupted_bytes(destination, &plan, &store, &directory);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_jrn_a_failed_verify_resumes_at_verify() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{classify_journal, RunClass};
    let directory = evidence_directory("jrn-verify");
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, destination, plan) = devices();
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let broken_at = windows.first_lba * 512 + 20 * MIB;
    let mut destination = destination.with_fault(MockFault::ReadErrorAt(broken_at));
    assert!(run(
        &plan,
        &mut dense_source(),
        &mut destination,
        &config(),
        None,
        Some(&store),
        None
    )
    .is_err());
    assert_eq!(
        classify_journal(&journal_of(&store)).unwrap(),
        RunClass::Resumable(Phase::Verify)
    );
    let destination = destination.with_fault(MockFault::None);
    resumes_to_the_uninterrupted_bytes(destination, &plan, &store, &directory);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_jrn_a_refused_table_comparison_is_not_journaled_as_completed() {
    use graft_core::journal::Phase;
    use graft_engine::runner::{classify_journal, Boundary, RunClass};
    let mut stopped = stopped_at("jrn-refused", Phase::Copy, Boundary::Enter);
    stopped.destination.write_at(1024, &[0xAB; 512]).unwrap();
    let (result, store) = resume_in(
        &stopped.earlier,
        &mut dense_source(),
        &mut stopped.destination,
        &stopped.directory,
        "run-y",
        &config(),
    );
    assert!(result.is_err());
    let class = classify_journal(&journal_of(&store)).unwrap();
    assert!(matches!(class, RunClass::Unsafe(_)), "{class:?}");
    let _ = std::fs::remove_dir_all(&stopped.directory);
}

struct CancelDuringPrepare {
    inner: MockDevice,
    token: graft_engine::device::CancelToken,
    prepared: u32,
}

impl BlockDevice for CancelDuringPrepare {
    fn info(&self) -> &graft_engine::device::DeviceInfo {
        self.inner.info()
    }

    fn read_at(
        &mut self,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<(), graft_engine::device::DeviceError> {
        self.inner.read_at(offset, buffer)
    }

    fn write_at(
        &mut self,
        offset: u64,
        data: &[u8],
    ) -> Result<(), graft_engine::device::DeviceError> {
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), graft_engine::device::DeviceError> {
        self.inner.flush()
    }

    fn prepare(&mut self) -> Result<(), GraftError> {
        self.prepared += 1;
        self.token.cancel();
        Ok(())
    }
}

fn cancelled_early(tag: &str, cancel_first: bool) -> (u32, u64) {
    use graft_engine::runner::{classify_journal, RunClass};
    let directory = evidence_directory(tag);
    let store = graft_engine::evidence::Evidence::create(&directory, "run-x").unwrap();
    let (_source, mut destination, plan) = devices();
    let token = graft_engine::device::CancelToken::new();
    if cancel_first {
        token.cancel();
    }
    let mut source = CancelDuringPrepare {
        inner: dense_source(),
        token: token.clone(),
        prepared: 0,
    };
    let report = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        Some(&token),
        Some(&store),
        None,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Aborted);
    assert_eq!(
        classify_journal(&journal_of(&store)).unwrap(),
        RunClass::Restartable
    );
    let writes = destination.stats().0;
    let _ = std::fs::remove_dir_all(&directory);
    (source.prepared, writes)
}

#[test]
fn u_jrn_a_cancel_during_the_snapshot_leaves_the_destination_untouched() {
    assert_eq!(cancelled_early("jrn-snapshot", false), (1, 0));
}

#[test]
fn u_jrn_a_cancel_before_the_snapshot_takes_none() {
    assert_eq!(cancelled_early("jrn-early", true), (0, 0));
}

struct Repairable {
    root: std::path::PathBuf,
    earlier: graft_engine::runner::EarlierRun,
    destination: MockDevice,
}

fn repairable_with(
    tag: &str,
    writer: &mut MockBootWriter,
    settings: RunConfig,
    fault: Option<MockFault>,
) -> Repairable {
    let (mut source, destination, plan) = devices();
    let mut destination = match fault {
        Some(fault) => destination.with_fault(fault),
        None => destination,
    };
    let root = std::env::temp_dir().join(format!("graft-repair-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = graft_engine::Evidence::create(&root, "run-first").unwrap();
    let _ = run(
        &plan,
        &mut source,
        &mut destination,
        &settings,
        None,
        Some(&store),
        Some(writer),
    );
    Repairable {
        earlier: load_run(&store),
        root,
        destination,
    }
}

fn repairable(tag: &str) -> Repairable {
    let mut writer = MockBootWriter::new().without_loader();
    repairable_with(tag, &mut writer, config(), None)
}

fn load_run(store: &graft_engine::Evidence) -> graft_engine::runner::EarlierRun {
    let path = store.path("journal.tsv");
    let journal =
        graft_core::journal::Journal::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    graft_engine::runner::load_earlier_run(&path, journal).unwrap()
}

fn repair(
    case: &mut Repairable,
    settings: &RunConfig,
    cancel: Option<&graft_engine::device::CancelToken>,
    writer: &mut MockBootWriter,
    run_id: &str,
) -> (Result<RunReport, GraftError>, graft_engine::Evidence) {
    let store = graft_engine::Evidence::create(&case.root, run_id).unwrap();
    let request = graft_engine::Resume {
        earlier: &case.earlier,
        source_partitions: &[],
        source_serial: "SRC0001",
        source_model: &settings.source_model,
    };
    let result = graft_engine::repair_boot(
        request,
        &mut case.destination,
        settings,
        cancel,
        Some(&store),
        writer,
    );
    (result, store)
}

fn refused_repair(mut case: Repairable, settings: RunConfig) -> String {
    let before = case.destination.stats().0;
    let mut writer = MockBootWriter::new();
    let (result, _) = repair(&mut case, &settings, None, &mut writer, "run-second");
    let error = match result {
        Ok(report) => panic!("repaired with {}", report.verdict.as_str()),
        Err(error) => error.to_string(),
    };
    assert_eq!(writer.windows_entry_count(), 0, "{error}");
    assert_eq!(case.destination.stats().0, before, "{error}");
    error
}

fn class_of(store: &graft_engine::Evidence) -> graft_engine::runner::RunClass {
    let text = store.read("journal.tsv").unwrap();
    let journal = graft_core::journal::Journal::parse(&text).unwrap();
    graft_engine::runner::classify_journal(&journal).unwrap()
}

#[test]
fn u_repair_a_run_whose_boot_step_failed_passes_without_copying_again() {
    let mut case = repairable("passes");
    let before = case.destination.stats().0;
    let mut writer = MockBootWriter::new();
    let (result, store) = repair(&mut case, &config(), None, &mut writer, "run-second");
    let report = result.unwrap();
    assert_eq!(report.verdict, Verdict::Pass);
    assert_eq!(case.destination.stats().0, before);
    assert_eq!(writer.windows_entry_count(), 1);
    assert!(report.outcome.segments_total > 0);
    assert_eq!(
        report.outcome.segments_verified,
        report.outcome.segments_total
    );
    assert_eq!(class_of(&store), graft_engine::runner::RunClass::Complete);
    assert!(store.read("verdict.txt").unwrap().starts_with("PASS\n"));
    assert_eq!(
        load_run(&store).manifest.render(),
        case.earlier.manifest.render()
    );
    let _ = std::fs::remove_dir_all(&case.root);
}

struct AsLeftByAKill {
    inner: MockBootWriter,
    from: std::path::PathBuf,
    to: std::path::PathBuf,
}

impl BootWriter for AsLeftByAKill {
    fn install_boot_files(&mut self, plan: &LayoutPlan) -> Result<(), BootError> {
        std::fs::create_dir_all(&self.to).unwrap();
        for name in ["plan.json", "manifest.tsv", "journal.tsv"] {
            std::fs::copy(self.from.join(name), self.to.join(name)).unwrap();
        }
        self.inner.install_boot_files(plan)
    }

    fn ensure_fallback_loader(&mut self, plan: &LayoutPlan) -> Result<(), BootError> {
        self.inner.ensure_fallback_loader(plan)
    }

    fn read_back(&mut self) -> Result<graft_engine::BootReadBack, BootError> {
        self.inner.read_back()
    }
}

#[test]
fn u_repair_a_run_killed_in_the_boot_step_can_be_repaired() {
    let (mut source, destination, plan) = devices();
    let root = std::env::temp_dir().join(format!("graft-repair-killed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = graft_engine::Evidence::create(&root, "run-first").unwrap();
    let mut killed = AsLeftByAKill {
        inner: MockBootWriter::new(),
        from: store.root().to_path_buf(),
        to: root.join("run-killed"),
    };
    let mut destination = destination;
    run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        Some(&mut killed),
    )
    .unwrap();
    let path = killed.to.join("journal.tsv");
    let journal =
        graft_core::journal::Journal::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut case = Repairable {
        earlier: graft_engine::runner::load_earlier_run(&path, journal).unwrap(),
        root,
        destination,
    };
    let mut writer = MockBootWriter::new();
    let (result, _) = repair(&mut case, &config(), None, &mut writer, "run-second");
    assert_eq!(result.unwrap().verdict, Verdict::Pass);
    let _ = std::fs::remove_dir_all(&case.root);
}

#[test]
fn u_repair_a_repair_that_fails_can_be_repaired_again() {
    let mut case = repairable("again");
    let mut failing = MockBootWriter::new().without_loader();
    let (result, store) = repair(&mut case, &config(), None, &mut failing, "run-second");
    assert_eq!(result.unwrap().verdict, Verdict::Fail);
    case.earlier = load_run(&store);
    let mut writer = MockBootWriter::new();
    let (result, _) = repair(&mut case, &config(), None, &mut writer, "run-third");
    assert_eq!(result.unwrap().verdict, Verdict::Pass);
    let _ = std::fs::remove_dir_all(&case.root);
}

#[test]
fn u_repair_is_refused_without_a_recorded_clean_verify() {
    let windows = devices()
        .2
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .map(|partition| partition.first_lba * 512)
        .unwrap();
    let mut writer = MockBootWriter::new();
    let mismatched = repairable_with(
        "mismatch",
        &mut writer,
        config(),
        Some(MockFault::BitFlipAt(windows + 5)),
    );
    let error = refused_repair(mismatched, config());
    assert!(error.contains("no clean verification"), "{error}");

    let mut settings = config();
    settings.failpoint = Some(graft_engine::runner::Failpoint {
        phase: graft_core::journal::Phase::Verify,
        boundary: graft_engine::runner::Boundary::Enter,
    });
    let unverified = repairable_with("unverified", &mut writer, settings, None);
    let error = refused_repair(unverified, config());
    assert!(error.contains("no clean verification"), "{error}");
}

#[test]
fn u_repair_is_refused_when_the_manifest_does_not_mark_every_segment() {
    let mut case = repairable("manifest");
    let mut manifest = graft_core::manifest::Manifest::new();
    for (position, record) in case.earlier.manifest.records().iter().enumerate() {
        let mut record = record.clone();
        record.verified = position != 0;
        manifest.record(record);
    }
    case.earlier.manifest = manifest;
    let error = refused_repair(case, config());
    assert!(error.contains("planned segments verified"), "{error}");
}

#[test]
fn u_repair_is_refused_on_any_other_disk_or_confirmation() {
    let mut cases = Vec::new();
    let mut settings = config();
    settings.typed_serial = "OTHER".to_string();
    cases.push(("serial", settings, "does not match destination"));
    let mut settings = config();
    settings.confirm_destroy = "ERASE OTHER".to_string();
    cases.push(("erase", settings, "second confirmation"));
    let mut settings = config();
    settings.destination_model = "Another model".to_string();
    cases.push(("model", settings, "Another model"));
    let mut settings = config();
    settings.source_model = "Another source".to_string();
    cases.push(("source", settings, "Another source"));

    for (tag, settings, expected) in cases {
        let error = refused_repair(repairable(tag), settings);
        assert!(error.contains(expected), "{tag}: {error}");
    }

    let mut case = repairable("table");
    case.destination.corrupt(512);
    let error = refused_repair(case, config());
    assert!(error.contains("unreadable"), "{error}");
}

#[test]
fn u_repair_is_refused_for_a_run_that_passed() {
    let mut writer = MockBootWriter::new();
    let case = repairable_with("passed", &mut writer, config(), None);
    let error = refused_repair(case, config());
    assert!(error.contains("already recorded as complete"), "{error}");
}

#[test]
fn u_repair_cancelled_before_the_boot_step_does_not_call_it() {
    let mut case = repairable("cancel");
    let token = graft_engine::device::CancelToken::new();
    token.cancel();
    let mut writer = MockBootWriter::new();
    let (result, store) = repair(
        &mut case,
        &config(),
        Some(&token),
        &mut writer,
        "run-second",
    );
    assert_eq!(result.unwrap().verdict, Verdict::Aborted);
    assert_eq!(writer.windows_entry_count(), 0);
    assert!(store.read("verdict.txt").unwrap().starts_with("ABORTED\n"));
    case.earlier = load_run(&store);
    let (result, _) = repair(&mut case, &config(), None, &mut writer, "run-third");
    assert_eq!(result.unwrap().verdict, Verdict::Pass);
    let _ = std::fs::remove_dir_all(&case.root);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operation {
    Read,
    Write,
    Flush,
}

struct Flaky {
    inner: MockDevice,
    operation: Operation,
    offset: u64,
    error: DeviceError,
    failures: u32,
    attempts: u32,
}

impl Flaky {
    fn new(inner: MockDevice, operation: Operation, offset: u64, failures: u32) -> Flaky {
        Flaky {
            inner,
            operation,
            offset,
            error: DeviceError::Io("transient".to_string()),
            failures,
            attempts: 0,
        }
    }

    fn trip(&mut self, operation: Operation, offset: u64, len: u64) -> Result<(), DeviceError> {
        if self.operation != operation || self.offset < offset || self.offset - offset >= len {
            return Ok(());
        }
        self.attempts += 1;
        if self.failures == 0 {
            return Ok(());
        }
        self.failures -= 1;
        Err(self.error.clone())
    }
}

impl BlockDevice for Flaky {
    fn info(&self) -> &DeviceInfo {
        self.inner.info()
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.trip(Operation::Read, offset, buffer.len() as u64)?;
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.trip(Operation::Write, offset, data.len() as u64)?;
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.trip(Operation::Flush, self.offset, 1)?;
        self.inner.flush()
    }
}

struct Flakes {
    result: Result<RunReport, GraftError>,
    source: u32,
    destination: u32,
    recorded: String,
}

fn windows_offsets() -> (u64, u64) {
    let plan = devices().2;
    let windows = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .unwrap();
    (windows.source_first_lba * 512, windows.first_lba * 512)
}

fn flaky_run(
    tag: &str,
    on_source: (Operation, u64, u32),
    on_destination: (Operation, u64, u32),
    error: Option<DeviceError>,
) -> Flakes {
    let (source, destination, plan) = devices();
    let mut source = Flaky::new(source, on_source.0, on_source.1, on_source.2);
    let mut destination = Flaky::new(
        destination,
        on_destination.0,
        on_destination.1,
        on_destination.2,
    );
    if let Some(error) = error {
        destination.error = error;
    }
    let root = std::env::temp_dir().join(format!("graft-retry-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = graft_engine::Evidence::create(&root, "run-r").unwrap();
    let mut writer = MockBootWriter::new();
    let result = run(
        &plan,
        &mut source,
        &mut destination,
        &config(),
        None,
        Some(&store),
        Some(&mut writer),
    );
    let recorded = store.read("retries.tsv").unwrap_or_default();
    let _ = std::fs::remove_dir_all(&root);
    Flakes {
        result,
        source: source.attempts,
        destination: destination.attempts,
        recorded,
    }
}

const QUIET: (Operation, u64, u32) = (Operation::Flush, u64::MAX, 0);

fn lines_of(recorded: &str) -> Vec<Vec<&str>> {
    recorded
        .lines()
        .map(|line| line.split('\t').collect())
        .collect()
}

#[test]
fn u_retry_one_failed_source_read_is_recorded_and_the_run_passes() {
    let (on_source, _) = windows_offsets();
    let done = flaky_run("source", (Operation::Read, on_source, 1), QUIET, None);
    assert_eq!(done.result.unwrap().verdict, Verdict::Pass);
    assert_eq!(done.source, 2);
    let lines = lines_of(&done.recorded);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0][0], "source read");
    assert_eq!(lines[0][1], on_source.to_string());
    assert_eq!(&lines[0][3..], ["1", "device io error: transient"]);
}

#[test]
fn u_retry_one_failed_write_or_read_back_is_recorded_and_the_run_passes() {
    let (_, on_destination) = windows_offsets();
    for (operation, named) in [
        (Operation::Write, "destination write"),
        (Operation::Read, "destination read"),
    ] {
        let done = flaky_run(named, QUIET, (operation, on_destination, 1), None);
        assert_eq!(done.result.unwrap().verdict, Verdict::Pass, "{named}");
        assert_eq!(done.destination, 2, "{named}");
        let lines = lines_of(&done.recorded);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0][0], named);
    }
}

#[test]
fn u_retry_three_failures_end_the_run_as_one_did_before() {
    let (on_source, on_destination) = windows_offsets();
    let read = flaky_run("source3", (Operation::Read, on_source, 3), QUIET, None);
    let message = io_message(read.result);
    assert!(message.starts_with("source read at "), "{message}");
    assert_eq!(read.source, 3);
    assert_eq!(read.recorded.lines().count(), 2);

    for (operation, tag) in [(Operation::Write, "write3"), (Operation::Read, "back3")] {
        let done = flaky_run(tag, QUIET, (operation, on_destination, 3), None);
        assert_eq!(
            io_message(done.result),
            "device io error: transient",
            "{tag}"
        );
        assert_eq!(done.destination, 3, "{tag}");
        assert_eq!(done.recorded.lines().count(), 2, "{tag}");
    }
}

#[test]
fn u_retry_flush_disconnect_and_short_transfers_are_tried_once() {
    let (_, on_destination) = windows_offsets();
    let flush = flaky_run("flush", QUIET, (Operation::Flush, 0, 1), None);
    assert_eq!(io_message(flush.result), "device io error: transient");
    assert_eq!(flush.destination, 1);
    assert_eq!(flush.recorded, "");

    for (tag, operation, error) in [
        (
            "gone-write",
            Operation::Write,
            DeviceError::Disconnected("gone".to_string()),
        ),
        (
            "gone-read",
            Operation::Read,
            DeviceError::Disconnected("gone".to_string()),
        ),
        (
            "short",
            Operation::Write,
            DeviceError::ShortWrite {
                wanted: 512,
                wrote: 0,
            },
        ),
    ] {
        let done = flaky_run(tag, QUIET, (operation, on_destination, 1), Some(error));
        assert!(done.result.is_err(), "{tag}");
        assert_eq!(done.destination, 1, "{tag}");
        assert_eq!(done.recorded, "", "{tag}");
    }
}

#[test]
fn u_retry_covers_the_reads_of_a_resumed_run() {
    let (_, on_destination) = windows_offsets();
    for (tag, offset) in [("table", 512), ("kept", on_destination)] {
        let (mut source, mut destination, plan) = devices();
        let root =
            std::env::temp_dir().join(format!("graft-retry-resume-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let first = graft_engine::Evidence::create(&root, "run-first").unwrap();
        let mut settings = config();
        settings.failpoint = Some(graft_engine::runner::Failpoint {
            phase: graft_core::journal::Phase::Copy,
            boundary: graft_engine::runner::Boundary::Exit,
        });
        run(
            &plan,
            &mut source,
            &mut destination,
            &settings,
            None,
            Some(&first),
            None,
        )
        .unwrap_err();
        let earlier = load_run(&first);
        let second = graft_engine::Evidence::create(&root, "run-second").unwrap();
        let mut destination = Flaky::new(destination, Operation::Read, offset, 1);
        let mut writer = MockBootWriter::new();
        let report = graft_engine::resume(
            graft_engine::Resume {
                earlier: &earlier,
                source_partitions: &source_facts().partitions,
                source_serial: "SRC0001",
                source_model: &config().source_model,
            },
            &mut source,
            &mut destination,
            &config(),
            None,
            Some(&second),
            Some(&mut writer),
        )
        .unwrap();
        assert_eq!(report.verdict, Verdict::Pass, "{tag}");
        let recorded = second.read("retries.tsv").unwrap();
        assert_eq!(recorded.lines().count(), 1, "{tag}: {recorded}");
        assert!(recorded.starts_with("destination read\t"), "{recorded}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn u_retry_is_not_made_when_it_cannot_be_recorded() {
    let root = std::env::temp_dir().join(format!("graft-retry-unrecorded-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = graft_engine::Evidence::create(&root, "run-u").unwrap();
    std::fs::create_dir_all(store.path("retries.tsv")).unwrap();
    let mut log = graft_engine::retry::RetryLog::default();
    log.record_to(store);
    let mut attempts = 0;
    let result = log.run("destination write", 0, 512, || {
        attempts += 1;
        Err(DeviceError::Io("transient".to_string()))
    });
    assert_eq!(result, Err(DeviceError::Io("transient".to_string())));
    assert_eq!(attempts, 1);
    let _ = std::fs::remove_dir_all(&root);
}

fn lock_case(tag: &str, contents: &str) -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!("graft-lock-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("run.lock");
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn u_lock_takeover_takes_a_dead_holder_once() {
    let path = lock_case("once", "pid 7\nboot_id before\n");
    let nobody = |pid: u32| pid == std::process::id();
    let (lock, left) = graft_engine::RunLock::acquire_taking_over(&path, &nobody, "now").unwrap();
    assert_eq!(left.map(|holder| holder.pid), Some(7));
    let second = graft_engine::RunLock::acquire_taking_over(&path, &nobody, "now");
    assert!(
        matches!(&second, Err(GraftError::Refused(reasons)) if reasons[0].contains("held by")),
        "{second:?}"
    );
    drop(lock);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn u_lock_takeover_waits_for_no_other_claimant_and_clears_a_dead_one() {
    let path = lock_case("claim", "pid 7\nboot_id before\n");
    let claim = path.with_extension("lock.takeover");
    let alive = |pid: u32| pid == 8;
    std::fs::write(&claim, "pid 8\nboot_id now\n").unwrap();
    let refused = graft_engine::RunLock::acquire_taking_over(&path, &alive, "now");
    assert!(
        matches!(refused, Err(GraftError::Refused(_))),
        "{refused:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "pid 7\nboot_id before\n"
    );
    std::fs::write(&claim, "pid 9\nboot_id before\n").unwrap();
    let (lock, left) = graft_engine::RunLock::acquire_taking_over(&path, &alive, "now").unwrap();
    assert_eq!(left.map(|holder| holder.pid), Some(7));
    assert!(!claim.exists());
    drop(lock);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn u_lock_takeover_leaves_a_live_holder_whose_boot_is_unknown() {
    for (tag, recorded, current) in [
        ("no-current", "pid 7\nboot_id before\n", "unknown"),
        ("no-recorded", "pid 7\nboot_id unknown\n", "now"),
    ] {
        let path = lock_case(tag, recorded);
        let running = |_: u32| true;
        let result = graft_engine::RunLock::acquire_taking_over(&path, &running, current);
        assert!(
            matches!(result, Err(GraftError::Refused(_))),
            "{tag}: {result:?}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), recorded, "{tag}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
