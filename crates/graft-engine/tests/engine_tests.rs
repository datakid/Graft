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
use graft_engine::mock::{MockBootStore, MockBootWriter, MockDevice, MockFault};
use graft_engine::run;
use graft_engine::runner::{
    check_boot_configuration, classify_resume, compare_table, environment_text,
    read_partition_table, write_partition_table, RunConfig, RunReport,
};
use graft_engine::verify::DigestAccumulator;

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

fn config() -> RunConfig {
    RunConfig {
        run_id: "test".to_string(),
        typed_serial: "DST0001".to_string(),
        chunk_bytes: 1024 * 1024,
        seed: SEED,
        evidence_dir: None,
        windows_build: 22631,
    }
}

#[test]
fn t_copy_01_source_digests_match_independent_hash() {
    let (mut source, mut destination, plan) = devices();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
    for target in &plan.partitions {
        let segments = plan.segments_for(target, 1024 * 1024);
        let total: u64 = segments.iter().map(|(_, len)| len).sum();
        assert_eq!(total, target.copy_bytes);
        for (_, len) in &segments {
            assert_eq!(len % 512, 0);
        }
    }
}

#[test]
fn t_copy_03_unaligned_chunk_rejected() {
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.chunk_bytes = 513;
    let result = run(&plan, &mut source, &mut destination, &settings, None, None);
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
    let result = run(&plan, &mut source, &mut destination, &config(), None, None);
    let message = io_message(result);
    assert!(message.contains("short write"), "got {message}");
}

#[test]
fn t_copy_05_write_failure_aborts() {
    let mut destination = MockDevice::new("destination", "DST0001", 128 * 1024 * 1024, 512)
        .with_fault(MockFault::FailAllWritesAfter(3 * 1024 * 1024));
    let mut source = MockDevice::new("source", "SRC0001", 64 * 1024 * 1024, 512);
    source.fill(0x33);
    let facts = source_facts();
    let plan = build_plan(&facts, &destination_disk(), &SEED).unwrap();
    let result = run(&plan, &mut source, &mut destination, &config(), None, None);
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
    for target in &plan.partitions {
        for (_, len) in plan.segments_for(target, chunk) {
            assert!(len <= chunk);
        }
    }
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
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
    destination.corrupt(1024);
    assert!(matches!(
        read_partition_table(&mut destination, plan.sector_size),
        Err(GraftError::EntriesCrc { .. })
    ));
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
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
    let result = run(&plan, &mut source, &mut destination, &config(), None, None);
    let message = io_message(result);
    assert!(message.contains("mock read error"), "got {message}");
}

#[test]
fn t_write_01_typed_confirmation_required() {
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.typed_serial = String::new();
    let report = run(&plan, &mut source, &mut destination, &settings, None, None).unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert_eq!(destination.stats().0, 0);
}

#[test]
fn t_write_02_wrong_serial_rejected() {
    let (mut source, mut destination, plan) = devices();
    let mut settings = config();
    settings.typed_serial = "WRONG".to_string();
    let report = run(&plan, &mut source, &mut destination, &settings, None, None).unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert_eq!(destination.stats().0, 0);
}

#[test]
fn t_write_03_serial_change_refuses_run() {
    let (mut source, mut destination, plan) = devices();
    destination.set_serial("SWAPPED");
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
    assert_eq!(report.verdict, Verdict::Refused);
    assert_eq!(destination.stats().0, 0);
}

#[test]
fn t_write_04_guarded_writer_rejects_unarmed() {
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
fn t_write_05_out_of_plan_rejected() {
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
fn t_write_06_source_serial_equals_destination_refused() {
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
fn t_write_07_unaligned_write_refused() {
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
fn t_write_08_source_untouched() {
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
    run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
fn t_write_09_write_order_documented() {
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
fn t_write_10_backup_gpt_relationship() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let table = read_partition_table(&mut destination, plan.sector_size).unwrap();
    assert_eq!(table.header.current_lba, 1);
    assert_eq!(table.header.backup_lba, plan.destination_sectors - 1);
    assert!(table
        .verify_backup_relationship(plan.destination_sectors)
        .is_ok());
    let _ = source;
}

#[test]
fn t_write_11_stale_table_beyond_plan_erased() {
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
fn t_boot_01_missing_boot_loader_is_not_claimed() {
    let (source, mut destination, plan) = devices();
    let mut writer = GuardedWriter::new(&plan, "DST0001", "SRC0001");
    writer.arm("DST0001").unwrap();
    write_partition_table(&mut writer, &mut destination, &plan).unwrap();
    let checks = check_boot_configuration(&mut destination, &plan).unwrap();
    for (check, detail) in &checks {
        assert_ne!(
            *check,
            graft_core::verdict::BootCheck::BootLoaderPresent,
            "loader must never be claimed present without being located: {detail}"
        );
    }
    assert!(checks
        .iter()
        .any(|(check, _)| *check == graft_core::verdict::BootCheck::Unverified));
    let _ = source;
}

#[test]
fn t_boot_02_unverifiable_boot_means_not_pass() {
    let (mut source, mut destination, plan) = devices();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
fn t_res_01_journal_records_every_phase() {
    let (mut source, mut destination, plan) = devices();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
    let phases: Vec<&str> = report
        .journal
        .entries()
        .iter()
        .map(|entry| entry.phase.as_str())
        .collect();
    for expected in [
        "Preflight",
        "Plan",
        "Confirm",
        "LockDestination",
        "PartitionTable",
        "Copy",
        "Flush",
        "Verify",
        "BootConfig",
        "Report",
    ] {
        assert!(
            phases.contains(&expected),
            "phase {expected} missing from journal"
        );
    }
}

#[test]
fn t_res_02_destroyed_event_present() {
    let (mut source, mut destination, plan) = devices();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
    assert!(report.journal.state().unwrap().destroyed);
}

#[test]
fn t_res_03_resume_refused_on_serial_change() {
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
    assert_eq!(
        classify_resume(&journal, "OTHER", "DST0001"),
        Err(GraftError::DestinationChanged {
            expected: "DST0001".to_string(),
            found: "OTHER".to_string()
        })
    );
}

#[test]
fn t_res_04_resume_requires_resumable_phase() {
    let (mut source, mut destination, plan) = devices();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
fn t_res_05_resume_allowed_from_copy() {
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
fn t_res_06_resume_after_completion_refused() {
    let (mut source, mut destination, plan) = devices();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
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
fn t_res_07_manifest_marks_verified_segments() {
    let (mut source, mut destination, plan) = devices();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
    assert_eq!(
        report.outcome.segments_verified,
        report.outcome.segments_total
    );
}

#[test]
fn t_env_01_environment_text_contains_serials() {
    let text = environment_text(&source_disk(), &destination_disk(), 22631);
    assert!(text.contains("SRC0001"));
    assert!(text.contains("DST0001"));
    assert!(text.contains("22631"));
    assert!(!text.contains("C:\\"));
}

#[test]
fn t_device_01_alignment_check() {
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
fn t_device_02_bounds_check() {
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
fn t_device_03_read_only_refuses_write() {
    let mut device = MockDevice::new("x", "S", 4096, 512).read_only();
    assert_eq!(device.write_at(0, &[0u8; 512]), Err(DeviceError::ReadOnly));
}

#[test]
fn t_device_04_disconnect_mid_write() {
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
fn t_device_05_flush_counted() {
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
    let mut writer = writer;
    writer.install_boot_files(plan).unwrap();
    for _ in 0..entries {
        writer.register_firmware_entry(plan).unwrap();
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

#[test]
fn m_boot_01_boot_entry() {
    let (_source, _destination, plan) = devices();
    let mut writer = MockBootWriter::new();
    assert_eq!(
        writer.register_firmware_entry(&plan),
        Err(BootError::Install("boot files not installed".to_string()))
    );
    assert_eq!(writer.windows_entry_count(), 0);
    writer.install_boot_files(&plan).unwrap();
    writer.register_firmware_entry(&plan).unwrap();
    assert_eq!(writer.windows_entry_count(), 1);
    let read_back = writer.read_back().unwrap();
    assert_eq!(read_back.windows_entry_count, 1);
    assert_eq!(read_back.device_disk_guid, plan.disk_guid);
    assert_eq!(read_back.device_partition_guid, windows_guid(&plan));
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
fn m_esp_01_real_fat32_tree_gives_loader_present_and_bcd_unverified() {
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
fn m_esp_02_fat32_tree_without_loader_fails() {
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
fn m_esp_03_corrupt_fat32_boot_sector_is_unverified_not_present() {
    let mut image = fat32_esp_image(b"BOOTMGFWEFI");
    image[510] = 0x00;
    let (mut destination, plan) = destination_with_esp(&image);
    let checks = check_boot_configuration(&mut destination, &plan).unwrap();
    assert_eq!(checks[0].0, BootCheck::Unverified);
    assert!(checks[0].1.starts_with("ESP unreadable:"));
    assert!(!check_kinds(&checks).contains(&BootCheck::BootLoaderPresent));
}

#[test]
fn m_esp_04_run_copies_real_fat32_esp_and_reports_loader_present() {
    let (mut source, mut destination, plan) = devices();
    source
        .write_at(esp_extent(&plan), &fat32_esp_image(b"BOOTMGFWEFI"))
        .unwrap();
    let report = run(&plan, &mut source, &mut destination, &config(), None, None).unwrap();
    let kinds = check_kinds(&report.outcome.boot_checks);
    assert!(kinds.contains(&BootCheck::BootLoaderPresent));
    assert!(kinds.contains(&BootCheck::Unverified));
    assert!(!kinds.contains(&BootCheck::Failed));
    assert_eq!(report.verdict, Verdict::Incomplete);
    assert_eq!(report.verdict.exit_code(), 3);
}
