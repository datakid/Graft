use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
    VolumeFacts,
};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::build_plan;
use graft_core::policy::{evaluate, serial_is_shared, Code, Decision, Request, Severity};
use graft_core::{MAX_WINDOWS_BUILD, MIN_WINDOWS_BUILD};

const SEED: [u8; 32] = [0x33u8; 32];

fn base_disk(index: u32, capacity_gb: u64) -> DiskFacts {
    DiskFacts {
        index,
        model: format!("Drive {index}"),
        serial: format!("SER{index:03}"),
        bus: BusType::Nvme,
        capacity_bytes: capacity_gb * 1_000_000_000,
        sector_size: 512,
        partition_style: PartitionStyle::Gpt,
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

fn base_partition(
    index: u32,
    kind: PartitionKind,
    first_lba: u64,
    last_lba: u64,
) -> SourcePartition {
    let type_guid = match kind {
        PartitionKind::Esp => ESP_TYPE,
        PartitionKind::Msr => MSR_TYPE,
        PartitionKind::WinRe => WINRE_TYPE,
        _ => BASIC_DATA_TYPE,
    };
    SourcePartition {
        index,
        kind,
        type_guid,
        unique_guid: Guid::derive(&SEED, index),
        first_lba,
        last_lba,
        attributes: 0,
        name: String::new(),
        fs: if kind == PartitionKind::Esp {
            "FAT32".to_string()
        } else {
            "NTFS".to_string()
        },
        used_bytes: 0,
    }
}

fn base_source() -> SourceFacts {
    SourceFacts {
        disk: base_disk(0, 512),
        windows_build: 22631,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions: vec![
            base_partition(0, PartitionKind::Esp, 2048, 206847),
            base_partition(1, PartitionKind::Msr, 206848, 239615),
            base_partition(2, PartitionKind::Windows, 239616, 500_000_000),
            base_partition(3, PartitionKind::WinRe, 500_000_001, 501_000_000),
        ],
        multi_disk: false,
        windows_partition_index: 2,
        virtual_machine: false,
    }
}

fn base_request() -> Request {
    Request {
        source_index: 0,
        destination_index: 1,
        destination_serial_expected: "SER001".to_string(),
        evidence_on_source_or_destination: false,
        run_lock_held: false,
    }
}

fn decision_for(source: &SourceFacts, destination: &DiskFacts) -> Decision {
    let plan = build_plan(source, destination, &SEED).ok();
    evaluate(source, destination, &base_request(), plan.as_ref())
}

fn only_code(decision: &Decision) -> Code {
    assert_eq!(
        decision.findings.len(),
        1,
        "expected exactly one finding, got {:?}",
        decision.codes()
    );
    decision.findings[0].code
}

fn warnings_of(decision: &Decision) -> Vec<Code> {
    decision
        .warnings()
        .iter()
        .map(|finding| finding.code)
        .collect()
}

#[test]
fn t_pol_01_baseline_passes() {
    let source = base_source();
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert!(
        decision.allowed,
        "baseline should pass but got {:?}",
        decision.codes()
    );
    assert!(decision.refusals().is_empty());
    assert!(!decision.has(Code::W03));
}

#[test]
fn t_pol_02_same_disk() {
    let source = base_source();
    let destination = base_disk(0, 512);
    let mut request = base_request();
    request.destination_index = 0;
    request.destination_serial_expected = destination.serial.clone();
    let plan = build_plan(&source, &destination, &SEED).ok();
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert!(!decision.allowed);
    assert_eq!(decision.codes(), vec![Code::R01]);
}

#[test]
fn t_pol_03_mounted_volume() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{1}\\".to_string(),
        mount_point: Some("E:\\".to_string()),
        label: "old".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        disk_index: 1,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R02]);
    assert!(!decision.allowed);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_04_page_file() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{2}\\".to_string(),
        mount_point: None,
        label: "paging".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: true,
        hibernation_file: false,
        disk_index: 1,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R03]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_05_hibernation_file() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{3}\\".to_string(),
        mount_point: None,
        label: "hiber".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: true,
        disk_index: 1,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R03]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_06_system_flag() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.system_flag = true;
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R04]);
    assert!(!decision.allowed);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_07_destination_too_small() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.capacity_bytes = 100_000_000_000;
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R05]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_08_no_esp() {
    let mut source = base_source();
    source
        .partitions
        .retain(|partition| partition.kind != PartitionKind::Esp);
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R06]);
    assert!(!decision.allowed);
    assert!(!decision.has(Code::R15));
}

#[test]
fn t_pol_09_mbr_source() {
    let mut source = base_source();
    source.disk.partition_style = PartitionStyle::Mbr;
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R07]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_10_encrypted_source() {
    let mut source = base_source();
    source.disk.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{c}\\".to_string(),
        mount_point: Some("C:\\".to_string()),
        label: "Windows".to_string(),
        fs: "NTFS".to_string(),
        encrypted: true,
        page_file: true,
        hibernation_file: true,
        disk_index: 0,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R08]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_11_dynamic_disk() {
    let mut source = base_source();
    source.disk.dynamic = true;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(decision.codes(), vec![Code::R09]);
    assert!(!decision.allowed);

    let mut destination = base_disk(1, 512);
    destination.dynamic = true;
    let decision = decision_for(&base_source(), &destination);
    assert_eq!(decision.codes(), vec![Code::R09]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_12_storage_spaces() {
    let mut source = base_source();
    source.disk.storage_spaces = true;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(decision.codes(), vec![Code::R09]);
    assert!(!decision.allowed);

    let mut destination = base_disk(1, 512);
    destination.storage_spaces = true;
    let decision = decision_for(&base_source(), &destination);
    assert_eq!(decision.codes(), vec![Code::R09]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_13_sector_mismatch() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.sector_size = 4096;
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R10]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_14_not_elevated() {
    let mut source = base_source();
    source.elevated = false;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(decision.codes(), vec![Code::R11]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_15_windows_too_old() {
    let mut source = base_source();
    source.windows_build = 19045;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(decision.codes(), vec![Code::R12]);
    assert!(!decision.allowed);
    assert!(!decision.has(Code::W09));
}

#[test]
fn t_pol_16_bios_firmware() {
    let mut source = base_source();
    source.firmware = Firmware::Bios;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(decision.codes(), vec![Code::R13]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_17_multi_disk() {
    let mut source = base_source();
    source.multi_disk = true;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(decision.codes(), vec![Code::R14]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_18_inconsistent_table() {
    let mut source = base_source();
    source.partitions[2].first_lba = source.partitions[1].first_lba + 4;
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.codes(), vec![Code::R15]);
    assert!(!decision.allowed);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_19_read_only_destination() {
    let mut destination = base_disk(1, 512);
    destination.read_only = true;
    let decision = decision_for(&base_source(), &destination);
    assert_eq!(decision.codes(), vec![Code::R16]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_20_evidence_on_target() {
    let source = base_source();
    let destination = base_disk(1, 512);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.evidence_on_source_or_destination = true;
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert_eq!(decision.codes(), vec![Code::R17]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_21_serial_mismatch() {
    let source = base_source();
    let destination = base_disk(1, 512);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.destination_serial_expected = "WRONG".to_string();
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert_eq!(decision.codes(), vec![Code::R18]);
    assert!(!decision.allowed);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_22_run_lock_held() {
    let source = base_source();
    let destination = base_disk(1, 512);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.run_lock_held = true;
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert_eq!(decision.codes(), vec![Code::R19]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_23_source_not_ntfs() {
    let mut source = base_source();
    source.partitions[2].fs = "exFAT".to_string();
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(decision.codes(), vec![Code::R20]);
    assert!(!decision.allowed);
}

fn everything_invalid() -> (SourceFacts, DiskFacts, Request) {
    let mut source = base_source();
    source.firmware = Firmware::Bios;
    source.elevated = false;
    source.windows_build = 19045;
    source.multi_disk = true;
    source.secure_boot = false;
    source.disk.dynamic = true;
    source.disk.partition_style = PartitionStyle::Mbr;
    source.disk.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{enc}\\".to_string(),
        mount_point: Some("C:\\".to_string()),
        label: "Windows".to_string(),
        fs: "NTFS".to_string(),
        encrypted: true,
        page_file: true,
        hibernation_file: true,
        disk_index: 0,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    source.partitions[2].fs = "exFAT".to_string();
    source.partitions[2].first_lba = source.partitions[1].first_lba + 1;
    let mut destination = base_disk(1, 512);
    destination.sector_size = 4096;
    destination.read_only = true;
    destination.system_flag = true;
    destination.removable = true;
    let mut request = base_request();
    request.destination_serial_expected = "NOPE".to_string();
    request.run_lock_held = true;
    request.evidence_on_source_or_destination = true;
    (source, destination, request)
}

#[test]
fn t_pol_24_everything_invalid_reports_all() {
    let (source, destination, request) = everything_invalid();
    let decision = evaluate(&source, &destination, &request, None);
    for code in [
        Code::R04,
        Code::R07,
        Code::R08,
        Code::R09,
        Code::R10,
        Code::R11,
        Code::R12,
        Code::R13,
        Code::R14,
        Code::R15,
        Code::R16,
        Code::R17,
        Code::R18,
        Code::R19,
        Code::R20,
    ] {
        assert!(
            decision.has(code),
            "missing {} in {:?}",
            code.as_str(),
            decision.codes()
        );
    }
    assert!(!decision.allowed);
}

#[test]
fn t_pol_25_multiple_faults_not_truncated() {
    let mut source = base_source();
    source.elevated = false;
    source.firmware = Firmware::Bios;
    source.multi_disk = true;
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_eq!(decision.findings.len(), 3, "got {:?}", decision.codes());
    assert_eq!(decision.codes(), vec![Code::R11, Code::R13, Code::R14]);
}

#[test]
fn t_pol_26_serial_changed_after_plan() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    destination.serial = "DIFFERENT".to_string();
    let decision = evaluate(&source, &destination, &base_request(), Some(&plan));
    assert_eq!(decision.codes(), vec![Code::R18]);
    assert!(!decision.allowed);
}

#[test]
fn t_pol_27_no_override_of_refusal() {
    let (source, destination, request) = everything_invalid();
    let baseline = evaluate(&source, &destination, &request, None);
    assert!(!baseline.allowed);
    let refused: Vec<Code> = baseline.refusals().iter().map(|f| f.code).collect();
    assert!(refused.len() >= 15, "got {:?}", refused);
    for evidence in [false, true] {
        for lock in [false, true] {
            for serial in ["NOPE", "SER001", ""] {
                let mut flagged = request.clone();
                flagged.evidence_on_source_or_destination = evidence;
                flagged.run_lock_held = lock;
                flagged.destination_serial_expected = serial.to_string();
                let decision = evaluate(&source, &destination, &flagged, None);
                assert!(!decision.allowed);
                for code in [
                    Code::R04,
                    Code::R07,
                    Code::R08,
                    Code::R09,
                    Code::R10,
                    Code::R11,
                    Code::R12,
                    Code::R13,
                    Code::R14,
                    Code::R15,
                    Code::R16,
                    Code::R20,
                ] {
                    assert!(decision.has(code), "{} dropped", code.as_str());
                }
            }
        }
    }
}

#[test]
fn t_pol_28_every_code_documented() {
    let document = include_str!("../../../docs/REFUSALS.md");
    assert!(graft_core::policy::refusal_codes_documented(document));
    assert!(!graft_core::policy::refusal_codes_documented(
        &document.replace("R20", "")
    ));
    for code in Code::ALL {
        assert!(
            document.contains(code.as_str()),
            "{} missing from docs/REFUSALS.md",
            code.as_str()
        );
    }
}

#[test]
fn u_pol_removable_usb_adds_bus_warning() {
    let source = base_source();
    let mut destination = base_disk(1, 1000);
    destination.removable = true;
    destination.bus = BusType::Usb;
    let decision = decision_for(&source, &destination);
    assert!(
        decision.allowed,
        "removable must not refuse: {:?}",
        decision.codes()
    );
    assert!(decision.has(Code::W01));
    assert!(decision.has(Code::W08));
    assert!(decision.refusals().is_empty());
}

#[test]
fn t_pol_29_removable_warning_only() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.removable = true;
    let decision = decision_for(&source, &destination);
    assert!(
        decision.allowed,
        "removable must not refuse: {:?}",
        decision.codes()
    );
    assert_eq!(decision.codes(), vec![Code::W01]);
    let refusals = decision.refusals();
    assert!(
        refusals.is_empty(),
        "unexpected refusals {:?}",
        refusals
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn t_pol_30_secure_boot_off_warning() {
    let mut source = base_source();
    source.secure_boot = false;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert!(decision.allowed);
    assert_eq!(decision.codes(), vec![Code::W02]);
}

#[test]
fn t_pol_31_destination_larger_than_needed() {
    let source = base_source();
    let decision = decision_for(&source, &base_disk(1, 1000));
    assert!(decision.allowed, "got {:?}", decision.codes());
    assert_eq!(decision.codes(), vec![Code::W06]);
}

#[test]
fn u_pol_no_partition_table_and_large_destination() {
    let source = base_source();
    let mut destination = base_disk(1, 4000);
    destination.partition_style = PartitionStyle::Unknown;
    let decision = decision_for(&source, &destination);
    assert!(decision.allowed, "got {:?}", decision.codes());
    assert!(decision.has(Code::W03));
    assert!(decision.has(Code::W06));
}

#[test]
fn t_pol_32_many_warnings_allowed() {
    let mut source = base_source();
    source.secure_boot = false;
    source.virtual_machine = true;
    source.disk.smart_flagged = true;
    source.disk.bus = BusType::Sata;
    source.windows_build = 26200;
    source.partitions[2].used_bytes = source.partitions[2].byte_len(512) * 95 / 100;
    let mut destination = base_disk(1, 4000);
    destination.partition_style = PartitionStyle::Unknown;
    destination.bus = BusType::Nvme;
    let decision = decision_for(&source, &destination);
    assert!(decision.allowed, "got {:?}", decision.codes());
    let warnings = decision.warnings().len();
    assert_eq!(warnings, 8, "got {:?}", decision.codes());
    assert_eq!(decision.findings.len(), 8);
    for code in [
        Code::W02,
        Code::W03,
        Code::W04,
        Code::W05,
        Code::W06,
        Code::W07,
        Code::W08,
        Code::W09,
    ] {
        assert!(decision.has(code), "missing {}", code.as_str());
    }
}

#[test]
fn u_pol_source_nearly_full_warning() {
    let mut source = base_source();
    source.partitions[2].used_bytes = source.partitions[2].byte_len(512) * 85 / 100;
    let decision = decision_for(&source, &base_disk(1, 1000));
    assert_eq!(warnings_of(&decision), vec![Code::W04, Code::W06]);
    assert!(decision.allowed);
}

#[test]
fn u_pol_smart_flag_warning() {
    let mut source = base_source();
    source.disk.smart_flagged = true;
    let decision = decision_for(&source, &base_disk(1, 1000));
    assert_eq!(warnings_of(&decision), vec![Code::W05, Code::W06]);
    assert!(decision.allowed);
}

#[test]
fn u_pol_virtual_machine_warning() {
    let mut source = base_source();
    source.virtual_machine = true;
    let decision = decision_for(&source, &base_disk(1, 1000));
    assert_eq!(warnings_of(&decision), vec![Code::W06, Code::W07]);
    assert!(decision.allowed);
}

#[test]
fn u_pol_bus_type_differs() {
    let mut source = base_source();
    source.disk.bus = BusType::Sata;
    let decision = decision_for(&source, &base_disk(1, 1000));
    assert_eq!(warnings_of(&decision), vec![Code::W06, Code::W08]);
    assert!(decision.allowed);
}

#[test]
fn u_pol_newer_build_warning() {
    let mut source = base_source();
    source.windows_build = 27000;
    let decision = decision_for(&source, &base_disk(1, 1000));
    assert_eq!(warnings_of(&decision), vec![Code::W06, Code::W09]);
    assert!(decision.allowed);
}

#[test]
fn u_pol_severity_partition() {
    let refusals = Code::ALL
        .iter()
        .filter(|code| code.severity() == Severity::Refusal)
        .count();
    let warnings = Code::ALL
        .iter()
        .filter(|code| code.severity() == Severity::Warning)
        .count();
    assert_eq!(refusals, 20);
    assert_eq!(warnings, 9);
}

#[test]
fn u_pol_empty_expected_serial_allows_discovery() {
    let source = base_source();
    let destination = base_disk(1, 1000);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.destination_serial_expected = String::new();
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert!(!decision.has(Code::R18));
    assert!(decision.allowed);
}

#[test]
fn u_pol_serial_case_insensitive() {
    let source = base_source();
    let destination = base_disk(1, 1000);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.destination_serial_expected = "ser001".to_string();
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert!(!decision.has(Code::R18));
    assert!(decision.allowed);
}

#[test]
fn u_pol_render_text_lists_every_finding() {
    let mut source = base_source();
    source.elevated = false;
    source.firmware = Firmware::Bios;
    let decision = decision_for(&source, &base_disk(1, 1000));
    let text = decision.render_text();
    for finding in &decision.findings {
        assert!(text.contains(finding.code.as_str()));
    }
    assert!(text.contains("allowed: false"));
}

#[test]
fn u_pol_single_code_helper_is_exact() {
    let mut source = base_source();
    source.elevated = false;
    let mut destination = base_disk(1, 1);
    destination.capacity_bytes = (source.last_used_lba() + 1) * 512u64;
    let plan = build_plan(&source, &destination, &SEED).ok();
    let decision = evaluate(&source, &destination, &base_request(), plan.as_ref());
    assert_eq!(only_code(&decision), Code::R11);
}

fn findings_of(decision: &Decision) -> Vec<(Code, Severity)> {
    decision
        .findings
        .iter()
        .map(|finding| (finding.code, finding.severity))
        .collect()
}

fn required_bytes(source: &SourceFacts) -> u64 {
    (source.last_used_lba() + 1) * source.disk.sector_size as u64
}

#[test]
fn u_pol_capacity_boundary_r05() {
    let source = base_source();
    let required = required_bytes(&source);
    let cases = [
        (required - 1, vec![(Code::R05, Severity::Refusal)]),
        (required, vec![]),
        (required + 1, vec![]),
    ];
    for (capacity, expected) in cases {
        let mut destination = base_disk(1, 512);
        destination.capacity_bytes = capacity;
        let decision = decision_for(&source, &destination);
        assert_eq!(findings_of(&decision), expected, "capacity {capacity}");
        assert_eq!(decision.allowed, expected.is_empty());
    }
}

#[test]
fn u_pol_windows_build_boundary_r12() {
    let cases = [
        (MIN_WINDOWS_BUILD - 1, vec![(Code::R12, Severity::Refusal)]),
        (MIN_WINDOWS_BUILD, vec![]),
        (MIN_WINDOWS_BUILD + 1, vec![]),
    ];
    for (build, expected) in cases {
        let mut source = base_source();
        source.windows_build = build;
        let decision = decision_for(&source, &base_disk(1, 512));
        assert_eq!(findings_of(&decision), expected, "build {build}");
        assert_eq!(decision.allowed, expected.is_empty());
    }
}

#[test]
fn u_pol_used_ratio_boundary_w04() {
    let cases = [
        (79u64, vec![]),
        (80, vec![]),
        (81, vec![(Code::W04, Severity::Warning)]),
    ];
    for (percent, expected) in cases {
        let mut source = base_source();
        let total = source.partitions[2].byte_len(512);
        source.partitions[2].used_bytes = (total * percent).div_ceil(100);
        assert_eq!(
            source.windows_used_ratio_percent(),
            Some(percent as u32),
            "fixture for {percent}"
        );
        let decision = decision_for(&source, &base_disk(1, 512));
        assert_eq!(findings_of(&decision), expected, "percent {percent}");
        assert!(decision.allowed);
    }
}

#[test]
fn u_pol_capacity_boundary_w06() {
    let source = base_source();
    let double = required_bytes(&source) * 2;
    let cases = [
        (double - 1, vec![]),
        (double, vec![]),
        (double + 1, vec![(Code::W06, Severity::Warning)]),
    ];
    for (capacity, expected) in cases {
        let mut destination = base_disk(1, 512);
        destination.capacity_bytes = capacity;
        let decision = decision_for(&source, &destination);
        assert_eq!(findings_of(&decision), expected, "capacity {capacity}");
        assert!(decision.allowed);
    }
}

#[test]
fn u_pol_windows_build_boundary_w09() {
    let cases = [
        (MAX_WINDOWS_BUILD - 1, vec![]),
        (MAX_WINDOWS_BUILD, vec![]),
        (MAX_WINDOWS_BUILD + 1, vec![(Code::W09, Severity::Warning)]),
    ];
    for (build, expected) in cases {
        let mut source = base_source();
        source.windows_build = build;
        let decision = decision_for(&source, &base_disk(1, 512));
        assert_eq!(findings_of(&decision), expected, "build {build}");
        assert!(decision.allowed);
    }
}

fn assert_single(decision: &Decision, code: Code) {
    let expected = if code.as_str().starts_with('R') {
        Severity::Refusal
    } else {
        Severity::Warning
    };
    assert_eq!(code.severity(), expected);
    assert_eq!(decision.codes(), vec![code]);
    assert_eq!(decision.findings.len(), 1);
    assert_eq!(decision.findings[0].severity, expected);
    assert_eq!(decision.allowed, expected == Severity::Warning);
}

#[test]
fn u_pol_code_r01() {
    let source = base_source();
    let destination = base_disk(0, 512);
    let mut request = base_request();
    request.destination_index = 0;
    request.destination_serial_expected = destination.serial.clone();
    let plan = build_plan(&source, &destination, &SEED).ok();
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert_single(&decision, Code::R01);
}

#[test]
fn u_pol_code_r02() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{1}\\".to_string(),
        mount_point: Some("E:\\".to_string()),
        label: "old".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        disk_index: 1,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R02);
}

#[test]
fn u_pol_code_r03() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{2}\\".to_string(),
        mount_point: None,
        label: "paging".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: true,
        hibernation_file: false,
        disk_index: 1,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R03);
}

#[test]
fn u_pol_code_r04() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.system_flag = true;
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R04);
}

#[test]
fn u_pol_code_r05() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.capacity_bytes = 100_000_000_000;
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R05);
}

#[test]
fn u_pol_code_r06() {
    let mut source = base_source();
    source
        .partitions
        .retain(|partition| partition.kind != PartitionKind::Esp);
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R06);
}

#[test]
fn u_pol_code_r07() {
    let mut source = base_source();
    source.disk.partition_style = PartitionStyle::Mbr;
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R07);
}

#[test]
fn u_pol_code_r08() {
    let mut source = base_source();
    source.disk.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{c}\\".to_string(),
        mount_point: Some("C:\\".to_string()),
        label: "Windows".to_string(),
        fs: "NTFS".to_string(),
        encrypted: true,
        page_file: true,
        hibernation_file: true,
        disk_index: 0,
        offset_bytes: 0,
        len_bytes: 1000,
    });
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R08);
}

#[test]
fn u_pol_code_r09() {
    let mut source = base_source();
    source.disk.dynamic = true;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::R09);
}

#[test]
fn u_pol_code_r10() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.sector_size = 4096;
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R10);
}

#[test]
fn u_pol_code_r11() {
    let mut source = base_source();
    source.elevated = false;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::R11);
}

#[test]
fn u_pol_code_r12() {
    let mut source = base_source();
    source.windows_build = 19045;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::R12);
}

#[test]
fn u_pol_code_r13() {
    let mut source = base_source();
    source.firmware = Firmware::Bios;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::R13);
}

#[test]
fn u_pol_code_r14() {
    let mut source = base_source();
    source.multi_disk = true;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::R14);
}

#[test]
fn u_pol_code_r15() {
    let mut source = base_source();
    source.partitions[2].first_lba = source.partitions[1].first_lba + 4;
    let destination = base_disk(1, 512);
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::R15);
}

#[test]
fn u_pol_code_r16() {
    let mut destination = base_disk(1, 512);
    destination.read_only = true;
    let decision = decision_for(&base_source(), &destination);
    assert_single(&decision, Code::R16);
}

#[test]
fn u_pol_code_r17() {
    let source = base_source();
    let destination = base_disk(1, 512);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.evidence_on_source_or_destination = true;
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert_single(&decision, Code::R17);
}

#[test]
fn u_pol_code_r18() {
    let source = base_source();
    let destination = base_disk(1, 512);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.destination_serial_expected = "WRONG".to_string();
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert_single(&decision, Code::R18);
}

#[test]
fn u_pol_code_r19() {
    let source = base_source();
    let destination = base_disk(1, 512);
    let plan = build_plan(&source, &destination, &SEED).ok();
    let mut request = base_request();
    request.run_lock_held = true;
    let decision = evaluate(&source, &destination, &request, plan.as_ref());
    assert_single(&decision, Code::R19);
}

#[test]
fn u_pol_code_r20() {
    let mut source = base_source();
    source.partitions[2].fs = "exFAT".to_string();
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::R20);
}

#[test]
fn u_pol_code_w01() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.removable = true;
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::W01);
}

#[test]
fn u_pol_code_w02() {
    let mut source = base_source();
    source.secure_boot = false;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::W02);
}

#[test]
fn u_pol_code_w03() {
    let source = base_source();
    let mut destination = base_disk(1, 512);
    destination.partition_style = PartitionStyle::Unknown;
    let decision = decision_for(&source, &destination);
    assert_single(&decision, Code::W03);
}

#[test]
fn u_pol_code_w04() {
    let mut source = base_source();
    source.partitions[2].used_bytes = source.partitions[2].byte_len(512) * 85 / 100;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::W04);
}

#[test]
fn u_pol_code_w05() {
    let mut source = base_source();
    source.disk.smart_flagged = true;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::W05);
}

#[test]
fn u_pol_code_w06() {
    let source = base_source();
    let decision = decision_for(&source, &base_disk(1, 1000));
    assert_single(&decision, Code::W06);
}

#[test]
fn u_pol_code_w07() {
    let mut source = base_source();
    source.virtual_machine = true;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::W07);
}

#[test]
fn u_pol_code_w08() {
    let mut source = base_source();
    source.disk.bus = BusType::Sata;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::W08);
}

#[test]
fn u_pol_code_w09() {
    let mut source = base_source();
    source.windows_build = 27000;
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_single(&decision, Code::W09);
}

#[test]
fn u_pol_code_matrix_covers_every_code() {
    let tests = include_str!("policy_tests.rs");
    let docs = include_str!("../../../docs/REFUSALS.md");
    for code in Code::ALL.iter() {
        let name = format!("fn u_pol_code_{}()", code.as_str().to_lowercase());
        assert!(tests.contains(&name), "no test {name}");
        assert!(
            docs.contains(code.as_str()),
            "REFUSALS.md omits {}",
            code.as_str()
        );
    }
    let per_code = tests
        .lines()
        .filter(|line| line.starts_with("fn u_pol_code_") && !line.contains("matrix"))
        .count();
    assert_eq!(per_code, Code::ALL.len());
}

#[test]
fn u_pol_error_text_is_exact() {
    use graft_core::GraftError as E;
    let text = |value: &str| value.to_string();
    let cases = [
        (
            E::TooShort { needed: 2, got: 1 },
            "buffer too short: needed 2, got 1",
        ),
        (E::BadSignature, "bad GPT signature"),
        (
            E::UnsupportedRevision(0x000A_000B),
            "unsupported GPT revision 0x000A000B",
        ),
        (E::InvalidHeaderSize(1), "invalid GPT header size 1"),
        (
            E::HeaderCrc {
                stored: 10,
                computed: 11,
            },
            "GPT header CRC mismatch: stored 0000000A, computed 0000000B",
        ),
        (
            E::EntriesCrc {
                stored: 10,
                computed: 11,
            },
            "GPT entry array CRC mismatch: stored 0000000A, computed 0000000B",
        ),
        (
            E::InvalidBounds {
                first_usable: 1,
                last_usable: 2,
            },
            "invalid GPT bounds: first usable 1, last usable 2",
        ),
        (
            E::BackupMismatch {
                expected: 1,
                found: 2,
            },
            "backup GPT mismatch: expected 1, found 2",
        ),
        (
            E::NameTooLong(37),
            "partition name too long: 37 UTF-16 units",
        ),
        (E::EntrySizeUnsupported(1), "unsupported GPT entry size 1"),
        (E::EntryCountUnsupported(1), "unsupported GPT entry count 1"),
        (
            E::Unaligned {
                requested: 1,
                alignment: 2,
            },
            "unaligned request: 1 against 2",
        ),
        (
            E::OutOfPlan { offset: 1, len: 2 },
            "write outside confirmed plan at 1 length 2",
        ),
        (
            E::SourceExtent { offset: 1, len: 2 },
            "write overlaps source extent at 1 length 2",
        ),
        (
            E::ShortWrite {
                wanted: 2,
                wrote: 1,
            },
            "short write: wanted 2, wrote 1",
        ),
        (
            E::ShortRead { wanted: 2, got: 1 },
            "short read: wanted 2, got 1",
        ),
        (E::EmptyPartition { index: 1 }, "partition 1 is empty"),
        (
            E::PartitionsOverlap {
                first: 1,
                second: 2,
            },
            "partitions 1 and 2 overlap",
        ),
        (
            E::PartitionsUnordered {
                previous: 1,
                current: 2,
            },
            "partition order invalid: 1 then 2",
        ),
        (
            E::InsufficientCapacity {
                required: 2,
                available: 1,
            },
            "insufficient capacity: required 2, available 1",
        ),
        (
            E::OutOfBounds {
                partition: 1,
                last_lba: 3,
                last_usable: 2,
            },
            "partition 1 ends at LBA 3 beyond usable 2",
        ),
        (
            E::SectorSizeMismatch {
                source: 512,
                destination: 4096,
            },
            "sector size mismatch: source 512, destination 4096",
        ),
        (E::SectorSizeUnsupported(1), "unsupported sector size 1"),
        (E::JournalCorrupt(text("d")), "journal corrupt: d"),
        (E::ManifestCorrupt(text("d")), "manifest corrupt: d"),
        (E::Fat32Corrupt(text("d")), "fat32 corrupt: d"),
        (E::PlanCorrupt(text("d")), "plan corrupt: d"),
        (E::InvalidName, "gpt entry name is not valid UTF-16"),
        (
            E::DestinationChanged {
                expected: text("a"),
                found: text("b"),
            },
            "destination changed: expected serial a, found b",
        ),
        (
            E::DestinationTableMismatch(text("d")),
            "destination table mismatch: d",
        ),
        (
            E::SegmentMismatch {
                offset: 1,
                len: 2,
                source_digest: text("a"),
                destination_digest: text("b"),
            },
            "segment mismatch at 1 length 2: source a, destination b",
        ),
        (E::Io(text("d")), "io error: d"),
        (
            E::Refused(vec![text("R01"), text("R02")]),
            "refused: R01, R02",
        ),
        (E::Aborted(text("d")), "aborted: d"),
        (E::VerificationFailed(text("d")), "verification failed: d"),
        (
            E::BootConfigUnverified(text("d")),
            "boot configuration unverified: d",
        ),
        (E::LockHeld(text("d")), "run lock held: d"),
    ];
    for (error, expected) in cases {
        assert_eq!(error.to_string(), expected);
    }
}

fn source_partition(kind: PartitionKind) -> SourcePartition {
    SourcePartition {
        index: 3,
        kind,
        type_guid: BASIC_DATA_TYPE,
        unique_guid: BASIC_DATA_TYPE,
        first_lba: 2048,
        last_lba: 2048,
        attributes: 0,
        name: String::new(),
        fs: String::new(),
        used_bytes: 0,
    }
}

#[test]
fn u_pol_partition_helpers_boundaries() {
    let mut partition = source_partition(PartitionKind::Basic);
    assert_eq!(partition.sector_len(), 1);
    partition.attributes = 1 << 63;
    assert!(partition.has_required_attribute());
    partition.attributes = !(1 << 63);
    assert!(!partition.has_required_attribute());
}

#[test]
fn u_pol_partition_classification_and_labels() {
    for (guid, kind, label) in [
        (ESP_TYPE, PartitionKind::Esp, "ESP"),
        (MSR_TYPE, PartitionKind::Msr, "MSR"),
        (WINRE_TYPE, PartitionKind::WinRe, "WinRE"),
        (BASIC_DATA_TYPE, PartitionKind::Basic, "Basic"),
    ] {
        assert_eq!(SourcePartition::classify(&guid), kind);
        assert_eq!(kind.as_str(), label);
    }
    assert_eq!(PartitionKind::Windows.as_str(), "Windows");
    assert_eq!(PartitionKind::LdmMeta.as_str(), "LDM");
    assert_eq!(PartitionKind::Other.as_str(), "Other");
}

#[test]
fn u_pol_reclassify_needs_index_and_basic_kind() {
    for (index, kind, expected) in [
        (3, PartitionKind::Basic, PartitionKind::Windows),
        (4, PartitionKind::Basic, PartitionKind::Basic),
        (3, PartitionKind::Other, PartitionKind::Other),
    ] {
        let mut partition = source_partition(kind);
        partition.reclassify_as_windows(index);
        assert_eq!(partition.kind, expected);
    }
}

#[test]
fn u_pol_disk_description_is_exact() {
    for (bus, label) in [
        (BusType::Nvme, "NVMe"),
        (BusType::Sata, "SATA"),
        (BusType::Usb, "USB"),
        (BusType::Raid, "RAID"),
        (BusType::Virtual, "Virtual"),
        (BusType::Other, "Other"),
    ] {
        assert_eq!(bus.as_str(), label);
    }
    let disk = DiskFacts {
        index: 2,
        model: "M".to_string(),
        serial: String::new(),
        bus: BusType::Nvme,
        capacity_bytes: 500_107_862_016,
        sector_size: 512,
        partition_style: PartitionStyle::Gpt,
        removable: false,
        read_only: false,
        dynamic: false,
        storage_spaces: false,
        system_flag: false,
        boot_flag: false,
        smart_flagged: false,
        volumes: Vec::new(),
    };
    assert_eq!(
        disk.describe(),
        "disk 2 · M · NVMe · 500 GB · 512 B sectors · serial <unknown>"
    );
}

fn with_volume(partition: usize, mount_point: Option<&str>, fs: &str) -> SourceFacts {
    let mut source = base_source();
    let offset_bytes = source.partitions[partition].first_lba * 512;
    source.disk.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{data}\\".to_string(),
        mount_point: mount_point.map(str::to_string),
        label: "data".to_string(),
        fs: fs.to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        disk_index: 0,
        offset_bytes,
        len_bytes: 1000,
    });
    source
}

fn data_volume(mount_point: Option<&str>, fs: &str) -> Decision {
    let mut source = with_volume(3, mount_point, fs);
    source.partitions[3].kind = PartitionKind::Basic;
    source.partitions[3].fs = fs.to_string();
    decision_for(&source, &base_disk(1, 512))
}

#[test]
fn u_pol_mounted_non_ntfs_data_volume_refuses() {
    for (mount_point, fs) in [
        ("D:\\", "FAT32"),
        ("C:\\mnt\\data\\", "exFAT"),
        ("E:\\", ""),
    ] {
        let decision = data_volume(Some(mount_point), fs);
        assert_eq!(only_code(&decision), Code::R20);
        assert_eq!(
            decision.findings[0].detail,
            format!("partition 3 reports {fs}")
        );
    }
}

#[test]
fn u_pol_unmounted_or_ntfs_data_volume_passes() {
    assert!(data_volume(None, "FAT32").allowed);
    assert!(data_volume(Some("D:\\"), "NTFS").allowed);
    assert!(data_volume(Some("D:\\"), "ntfs").allowed);
}

#[test]
fn u_pol_mounted_esp_passes() {
    let source = with_volume(0, Some("S:\\"), "FAT32");
    assert!(decision_for(&source, &base_disk(1, 512)).allowed);
}

#[test]
fn u_pol_volume_matches_the_partition_by_byte_offset() {
    let mut source = with_volume(3, Some("D:\\"), "FAT32");
    source.disk.volumes[0].offset_bytes += 512;
    assert!(decision_for(&source, &base_disk(1, 512)).allowed);
    let mut source = with_volume(3, Some("D:\\"), "FAT32");
    source.disk.sector_size = 4096;
    assert!(source.non_ntfs_mounted_volume().is_none());
    source.disk.volumes[0].offset_bytes = source.partitions[3].first_lba * 4096;
    let (partition, volume) = source.non_ntfs_mounted_volume().unwrap();
    assert_eq!((partition.index, volume.fs.as_str()), (3, "FAT32"));
}

#[test]
fn u_pol_mounted_refusal_reports_the_volume_filesystem() {
    let source = with_volume(3, Some("D:\\"), "FAT32");
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(only_code(&decision), Code::R20);
    assert_eq!(decision.findings[0].detail, "partition 3 reports FAT32");
}

#[test]
fn u_pol_unordered_or_oversized_source_table_refuses() {
    let destination = base_disk(1, 512);
    let mut unordered = base_source();
    unordered.partitions[2].index = 0;
    let mut oversized = base_source();
    let last = oversized.partitions.len() - 1;
    oversized.partitions[last].last_lba = oversized.disk.capacity_bytes / 512;
    for source in [unordered, oversized] {
        let decision = decision_for(&source, &destination);
        assert!(decision.codes().contains(&Code::R15));
        assert!(!decision.allowed);
    }
}

#[test]
fn u_pol_only_the_running_windows_may_claim_the_windows_kind() {
    let mut source = base_source();
    source.partitions[3].kind = PartitionKind::Basic;
    assert!(!source.has_stray_windows_partition());
    source.partitions[3].kind = PartitionKind::Windows;
    source.partitions[3].fs = "NTFS".to_string();
    assert!(source.has_stray_windows_partition());
    let decision = decision_for(&source, &base_disk(1, 512));
    assert_eq!(only_code(&decision), Code::R15);
}

#[test]
fn u_pol_a_destination_without_a_serial_is_refused_and_a_source_without_one_is_not() {
    for serial in ["", "   "] {
        for expected in ["", serial, "TYPED"] {
            let mut destination = base_disk(1, 512);
            destination.serial = serial.to_string();
            let mut request = base_request();
            request.destination_serial_expected = expected.to_string();
            let decision = evaluate(&base_source(), &destination, &request, None);
            assert_eq!(decision.codes(), vec![Code::R18], "{serial:?} {expected:?}");
        }
    }
    let mut source = base_source();
    source.disk.serial = String::new();
    let decision = evaluate(&source, &base_disk(1, 512), &base_request(), None);
    assert!(!decision.has(Code::R18));
}

#[test]
fn a_serial_two_disks_report_identifies_neither() {
    let mut first = base_disk(1, 512);
    first.serial = "0123456789AB".to_string();
    let mut second = base_disk(2, 512);
    second.serial = " 0123456789ab ".to_string();
    let other = base_disk(3, 512);
    let disks = vec![first, second, other];
    assert!(serial_is_shared(&disks, 1));
    assert!(serial_is_shared(&disks, 2));
    assert!(!serial_is_shared(&disks, 3));
    assert!(!serial_is_shared(&disks, 9));
}
