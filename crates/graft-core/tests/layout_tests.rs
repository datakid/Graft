use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
    VolumeFacts,
};
use graft_core::gpt::GptHeader;
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::{
    backup_entries_lba, build_plan, gpt_entry_sectors, gpt_reserved_sectors, validate_source,
    LayoutPlan, PlanError,
};
use graft_core::policy::{evaluate, Code, Request};
use std::collections::BTreeMap;

const SEED: [u8; 32] = [0x5Au8; 32];

fn disk(index: u32, capacity_gb: u64, sector_size: u32) -> DiskFacts {
    DiskFacts {
        index,
        model: format!("Model {index}"),
        serial: format!("SN{index:04}"),
        bus: BusType::Nvme,
        capacity_bytes: capacity_gb * 1_000_000_000,
        sector_size,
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

fn partition(
    index: u32,
    kind: PartitionKind,
    first_lba: u64,
    last_lba: u64,
    name: &str,
    fs: &str,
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
        unique_guid: Guid::parse(&format!("AAAAAAAA-000{index}-4000-8000-00000000000{index}"))
            .unwrap(),
        first_lba,
        last_lba,
        attributes: if kind == PartitionKind::Msr || kind == PartitionKind::WinRe {
            1
        } else {
            0
        },
        name: name.to_string(),
        fs: fs.to_string(),
        used_bytes: (last_lba - first_lba) * 512u64,
    }
}

fn win11_source() -> SourceFacts {
    SourceFacts {
        disk: disk(0, 512, 512),
        windows_build: 22631,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions: vec![
            partition(
                0,
                PartitionKind::Esp,
                2048,
                206847,
                "EFI System Partition",
                "FAT32",
            ),
            partition(
                1,
                PartitionKind::Msr,
                206848,
                239615,
                "Microsoft reserved partition",
                "",
            ),
            partition(
                2,
                PartitionKind::Windows,
                239616,
                974_000_000,
                "Basic data partition",
                "NTFS",
            ),
            partition(
                3,
                PartitionKind::WinRe,
                974_000_001,
                975_048_704,
                "Recovery",
                "NTFS",
            ),
        ],
        multi_disk: false,
        windows_partition_index: 2,
        virtual_machine: false,
    }
}

#[test]
fn t_plan_01_preserves_type_guid_attributes_and_name() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    assert_eq!(plan.partitions.len(), 4);
    for (target, origin) in plan.partitions.iter().zip(source.partitions.iter()) {
        assert_eq!(
            target.type_guid, origin.type_guid,
            "type GUID for partition {}",
            origin.index
        );
        assert_eq!(
            target.attributes, origin.attributes,
            "attributes for partition {}",
            origin.index
        );
        assert_eq!(
            target.name, origin.name,
            "name for partition {}",
            origin.index
        );
        assert_eq!(
            target.sector_len(),
            origin.sector_len(),
            "length for partition {}",
            origin.index
        );
        assert_eq!(target.kind, origin.kind);
    }
    assert_eq!(plan.partitions[0].type_guid, ESP_TYPE);
    assert_eq!(plan.partitions[1].type_guid, MSR_TYPE);
    assert_eq!(plan.partitions[3].type_guid, WINRE_TYPE);
}

#[test]
fn t_plan_02_insufficient_capacity() {
    let source = win11_source();
    let required = (source.last_used_lba() + 1) * 512;
    let mut destination = disk(1, 1000, 512);
    destination.capacity_bytes = required - 1_000_000_000;
    let result = build_plan(&source, &destination, &SEED);
    assert_eq!(
        result,
        Err(PlanError::InsufficientCapacity {
            required,
            available: required - 1_000_000_000
        })
    );
}

#[test]
fn t_plan_03_overlapping_partitions() {
    let mut source = win11_source();
    source.partitions[2].first_lba = source.partitions[1].first_lba + 10;
    let destination = disk(1, 1000, 512);
    assert_eq!(
        build_plan(&source, &destination, &SEED),
        Err(PlanError::PartitionsOverlap {
            first: 1,
            second: 2
        })
    );
}

#[test]
fn t_plan_04_gpt_reservations() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    assert_eq!(plan.first_usable_lba, 34);
    assert_eq!(plan.last_usable_lba, plan.destination_sectors - 34);
    for partition in &plan.partitions {
        assert!(partition.first_lba >= 34);
        assert!(partition.last_lba <= plan.destination_sectors - 34);
    }
    let ranges = plan.writable_ranges();
    assert_eq!(ranges[0], (0, 512));
    let backup_start = plan.destination_sectors - 33;
    assert!(ranges.iter().any(|range| range.0 == backup_start * 512));
}

#[test]
fn t_plan_05_text_and_json_agree() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    let text = plan.render_text();
    let json = plan.render_json();
    for partition in &plan.partitions {
        assert!(text.contains(&partition.type_guid.to_string()));
        assert!(text.contains(&partition.first_lba.to_string()));
        assert!(json.contains(&partition.type_guid.to_string()));
        assert!(json.contains(&partition.new_unique_guid.to_string()));
        assert!(json.contains(&format!("\"first_lba\":{}", partition.first_lba)));
    }
    assert!(json.contains(&format!("\"disk_guid\":\"{}\"", plan.disk_guid)));
    let text_rows = text
        .lines()
        .filter(|line| line.trim_start().starts_with(char::is_numeric))
        .count();
    assert_eq!(text_rows, plan.partitions.len());
    let mut text_cursor = 0;
    let mut json_cursor = 0;
    for partition in &plan.partitions {
        let in_text = text[text_cursor..]
            .find(&partition.first_lba.to_string())
            .expect("text order");
        text_cursor += in_text + 1;
        let in_json = json[json_cursor..]
            .find(&format!("\"first_lba\":{}", partition.first_lba))
            .expect("json order");
        json_cursor += in_json + 1;
    }
}

#[test]
fn t_plan_06_new_uuids_are_unique() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (position, partition) in plan.partitions.iter().enumerate() {
        assert!(seen
            .insert(partition.new_unique_guid.to_string(), position)
            .is_none());
        for origin in &source.partitions {
            assert_ne!(partition.new_unique_guid, origin.unique_guid);
        }
    }
    assert!(!plan.disk_guid.is_zero());
    assert_ne!(plan.disk_guid, Guid::ZERO);
}

#[test]
fn t_plan_07_out_of_bounds_one_sector_smaller() {
    let mut source = win11_source();
    source.disk = disk(0, 1000, 512);
    let sectors = source.disk.capacity_bytes / 512;
    let recovery = source.partitions.last_mut().unwrap();
    recovery.first_lba = 974_000_128;
    recovery.last_lba = sectors - 34;
    let mut destination = disk(1, 1000, 512);
    destination.capacity_bytes = (sectors - 1) * 512;
    assert_eq!(
        build_plan(&source, &destination, &SEED),
        Err(PlanError::OutOfBounds {
            partition: 3,
            last_lba: sectors - 34,
            last_usable: sectors - 35
        })
    );
}

#[test]
fn u_plan_capacity_one_sector_short() {
    let source = win11_source();
    let needed = (source.last_used_lba() + 1) * 512;
    let mut destination = disk(1, 1, 512);
    destination.capacity_bytes = needed - 512;
    let result = build_plan(&source, &destination, &SEED);
    assert_eq!(
        result,
        Err(PlanError::InsufficientCapacity {
            required: needed,
            available: needed - 512
        })
    );
}

#[test]
fn u_plan_equal_size_destination_accepts_end_at_last_usable() {
    let mut source = win11_source();
    source.disk = disk(0, 1000, 512);
    let destination = disk(1, 1000, 512);
    let sectors = destination.capacity_bytes / 512;
    let recovery = source.partitions.last_mut().unwrap();
    recovery.first_lba = 974_000_128;
    recovery.last_lba = sectors - 34;
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    assert_eq!(plan.destination_sectors, sectors);
    assert_eq!(plan.last_usable_lba, sectors - 34);
    assert_eq!(plan.partitions.last().unwrap().last_lba, sectors - 34);
    source.partitions.last_mut().unwrap().last_lba = sectors - 33;
    assert!(matches!(
        build_plan(&source, &destination, &SEED),
        Err(PlanError::OutOfBounds { .. })
    ));
}

#[test]
fn t_plan_08_required_and_trailing() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    assert_eq!(
        plan.required_extent_bytes,
        (source.last_used_lba() + 1) * 512
    );
    assert!(plan.trailing_free_bytes > 0);
    assert_eq!(plan.source_last_used_lba, source.last_used_lba());
    let end = plan.partitions.last().unwrap().last_lba;
    assert_eq!(
        plan.trailing_free_bytes,
        destination.capacity_bytes - (end + 1) * 512
    );
}

#[test]
fn t_plan_10_sector_size_mismatch() {
    let source = win11_source();
    let destination = disk(1, 1000, 4096);
    assert_eq!(
        build_plan(&source, &destination, &SEED),
        Err(PlanError::SectorSizeMismatch {
            source: 512,
            destination: 4096
        })
    );
    let request = Request {
        source_index: 0,
        destination_index: 1,
        destination_serial_expected: destination.serial.clone(),
        evidence_on_source_or_destination: false,
        run_lock_held: false,
    };
    let decision = evaluate(&source, &destination, &request, None);
    assert!(decision.has(Code::R10));
    assert!(!decision.allowed);
}

#[test]
fn t_plan_09_deterministic_guid_derivation() {
    let seed = [7u8; 32];
    let first: Vec<Guid> = (0..10_000u32)
        .map(|counter| Guid::derive(&seed, counter))
        .collect();
    let second: Vec<Guid> = (0..10_000u32)
        .map(|counter| Guid::derive(&seed, counter))
        .collect();
    assert_eq!(first, second);
    let mut unique = first.clone();
    unique.sort_by_key(|guid| guid.0);
    unique.dedup();
    assert_eq!(unique.len(), first.len());
    for guid in &first {
        assert_eq!(guid.to_canonical()[6] & 0xF0, 0x80, "version nibble");
        assert_eq!(guid.to_canonical()[8] & 0xC0, 0x80, "variant bits");
    }
    assert_ne!(Guid::derive(&seed, 0), Guid::derive(&[8u8; 32], 0));
}

#[test]
fn u_plan_sector_size_unsupported() {
    let mut source = win11_source();
    source.disk.sector_size = 2048;
    let mut destination = disk(1, 1000, 2048);
    destination.sector_size = 2048;
    assert_eq!(
        build_plan(&source, &destination, &SEED),
        Err(PlanError::SectorSizeUnsupported(2048))
    );
}

#[test]
fn t_plan_11_unsorted_partitions_produce_same_geometry() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let sorted_plan = build_plan(&source, &destination, &SEED).unwrap();
    let mut shuffled = source.clone();
    shuffled.partitions.reverse();
    let shuffled_plan = build_plan(&shuffled, &destination, &SEED).unwrap();
    assert_eq!(sorted_plan.partitions.len(), shuffled_plan.partitions.len());
    let mut left: Vec<(u64, u64)> = sorted_plan
        .partitions
        .iter()
        .map(|p| (p.first_lba, p.last_lba))
        .collect();
    let mut right: Vec<(u64, u64)> = shuffled_plan
        .partitions
        .iter()
        .map(|p| (p.first_lba, p.last_lba))
        .collect();
    left.sort();
    right.sort();
    assert_eq!(left, right);
    assert_eq!(sorted_plan, shuffled_plan);
}

#[test]
fn u_plan_mbr_partitions_are_copied() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    let msr = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Msr)
        .unwrap();
    assert_eq!(msr.copy_bytes, 0);
    assert_eq!(msr.action, graft_core::layout::TargetAction::CreateEmpty);
    let esp = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Esp)
        .unwrap();
    assert_eq!(esp.action, graft_core::layout::TargetAction::Copy);
    assert!(esp.copy_bytes > 0);
}

#[test]
fn u_plan_alignment() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    for partition in &plan.partitions {
        assert_eq!(
            partition.first_lba % 2048,
            0,
            "partition {} not 1 MiB aligned",
            partition.source_index
        );
    }
}

#[test]
fn u_plan_empty_partition_rejected() {
    let mut source = win11_source();
    source.partitions[3].last_lba = source.partitions[3].first_lba - 1;
    let destination = disk(1, 1000, 512);
    assert_eq!(
        build_plan(&source, &destination, &SEED),
        Err(PlanError::EmptyPartition { index: 3 })
    );
}

#[test]
fn u_plan_validate_source_no_esp_is_separate() {
    let mut source = win11_source();
    source
        .partitions
        .retain(|partition| partition.kind != PartitionKind::Esp);
    assert_eq!(validate_source(&source), Ok(()));
}

#[test]
fn u_plan_segments_cover_exactly() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    let windows = plan
        .partitions
        .iter()
        .find(|p| p.kind == PartitionKind::Windows)
        .unwrap();
    let chunk = 1024 * 1024;
    let segments = plan.segments_for(windows, chunk);
    let total: u64 = segments.iter().map(|(_, len)| len).sum();
    assert_eq!(total, windows.copy_bytes);
    let mut cursor = 0u64;
    for (offset, len) in &segments {
        assert_eq!(*offset, cursor);
        assert!(len % 512 == 0);
        assert!(*len <= chunk);
        cursor += len;
    }
    assert_eq!(
        segments.last().unwrap().0 + segments.last().unwrap().1,
        windows.copy_bytes
    );
}

#[test]
fn u_plan_two_plans_same_seed_identical() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let first = build_plan(&source, &destination, &SEED).unwrap();
    let second = build_plan(&source, &destination, &SEED).unwrap();
    assert_eq!(first, second);
    let other = build_plan(&source, &destination, &[0x11u8; 32]).unwrap();
    assert_ne!(first.disk_guid, other.disk_guid);
    assert_eq!(first.partitions[0].first_lba, other.partitions[0].first_lba);
}

#[test]
fn u_plan_writable_ranges_cover_all_partitions() {
    let source = win11_source();
    let destination = disk(1, 1000, 512);
    let plan: LayoutPlan = build_plan(&source, &destination, &SEED).unwrap();
    let ranges = plan.writable_ranges();
    for partition in &plan.partitions {
        let start = partition.first_lba * 512;
        let end = (partition.last_lba + 1) * 512;
        let covered = ranges.iter().any(|(range_start, range_len)| {
            *range_start <= start && range_start + range_len >= end
        });
        assert!(
            covered,
            "partition {} not covered by writable ranges",
            partition.source_index
        );
    }
}

#[test]
fn u_plan_volume_helpers() {
    let mut facts = disk(1, 1000, 512);
    assert!(!facts.has_mounted_volume());
    assert!(!facts.hosts_page_file());
    facts.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{abc}\\".to_string(),
        mount_point: Some("F:\\".to_string()),
        label: "data".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        disk_index: 1,
        offset_bytes: 1024,
        len_bytes: 4096,
    });
    assert!(facts.has_mounted_volume());
    assert_eq!(facts.sectors(), 1000 * 1_000_000_000 / 512);
    assert!(facts.describe().contains("SN0001"));
}

#[test]
fn u_plan_windows_used_ratio() {
    let mut source = win11_source();
    source.partitions[2].used_bytes = 0;
    assert!(source.windows_used_ratio_percent().is_none());
    source.partitions[2].used_bytes = source.partitions[2].byte_len(512) / 2;
    assert_eq!(source.windows_used_ratio_percent(), Some(50));
    source.partitions[2].used_bytes = source.partitions[2].byte_len(512);
    assert_eq!(source.windows_used_ratio_percent(), Some(100));
}

fn read_vector(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/vectors")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap();
    let digits: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    (0..digits.len() / 2)
        .map(|index| u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).unwrap())
        .collect()
}

#[test]
fn u_plan_gpt_geometry_by_sector_size() {
    assert_eq!(gpt_entry_sectors(512), 32);
    assert_eq!(gpt_entry_sectors(4096), 4);
    assert_eq!(gpt_reserved_sectors(512), 34);
    assert_eq!(gpt_reserved_sectors(4096), 6);
    assert_eq!(backup_entries_lba(262144, 512), 262111);
    assert_eq!(backup_entries_lba(32768, 4096), 32763);
}

#[test]
fn u_plan_4096_geometry_matches_sgdisk_vector() {
    let vector = GptHeader::parse(&read_vector("gpt_header_4096.hex")).unwrap();
    let mut source = win11_source();
    source.disk = disk(0, 1, 4096);
    source.disk.capacity_bytes = 32768 * 4096;
    source.partitions = vec![
        partition(
            0,
            PartitionKind::Esp,
            256,
            511,
            "EFI System Partition",
            "FAT32",
        ),
        partition(
            1,
            PartitionKind::Msr,
            512,
            767,
            "Microsoft reserved partition",
            "",
        ),
        partition(
            2,
            PartitionKind::Windows,
            768,
            2047,
            "Basic data partition",
            "NTFS",
        ),
    ];
    source.windows_partition_index = 2;
    let mut destination = disk(1, 1, 4096);
    destination.capacity_bytes = 32768 * 4096;
    let plan = build_plan(&source, &destination, &SEED).unwrap();
    assert_eq!(plan.destination_sectors, 32768);
    assert_eq!(plan.first_usable_lba, vector.first_usable_lba);
    assert_eq!(plan.first_usable_lba, 6);
    assert_eq!(plan.last_usable_lba, vector.last_usable_lba);
    assert_eq!(plan.last_usable_lba, 32762);
    assert_eq!(backup_entries_lba(32768, 4096), 32763);
    assert_eq!(vector.backup_lba, 32767);
    let ranges = plan.writable_ranges();
    assert!(ranges.contains(&(4096, 5 * 4096)));
    assert!(ranges.contains(&(32763 * 4096, 5 * 4096)));
}
