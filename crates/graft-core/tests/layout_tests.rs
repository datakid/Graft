use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
    VolumeFacts,
};
use graft_core::gpt::{GptHeader, GptTable};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::{
    backup_entries_lba, build_plan, gpt_entry_sectors, gpt_reserved_sectors, validate_source,
    LayoutPlan, PlanError,
};
use graft_core::mbr::Mbr;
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
    for (index, previous, current) in [(0, 1, 0), (1, 1, 1)] {
        let mut source = win11_source();
        source.partitions[2].index = index;
        assert_eq!(
            build_plan(&source, &destination, &SEED),
            Err(PlanError::PartitionsUnordered { previous, current })
        );
    }
    let mut source = win11_source();
    let sectors = source.disk.capacity_bytes / 512;
    let last = source.partitions.len() - 1;
    source.partitions[last].last_lba = sectors - 34;
    assert!(validate_source(&source).is_ok());
    for past in [sectors - 33, sectors] {
        source.partitions[last].last_lba = past;
        assert_eq!(
            build_plan(&source, &destination, &SEED),
            Err(PlanError::OutOfBounds {
                partition: source.partitions[last].index,
                last_lba: past,
                last_usable: sectors - 34
            })
        );
    }
    let mut source = win11_source();
    source.disk = disk(0, 4096, 4096);
    let sectors = source.disk.capacity_bytes / 4096;
    source.partitions[last].last_lba = sectors;
    assert!(matches!(
        validate_source(&source),
        Err(PlanError::OutOfBounds { .. })
    ));
    for partition in [1, 2] {
        let mut broken = win11_source();
        broken.partitions[partition].last_lba = u64::MAX;
        assert!(matches!(
            validate_source(&broken),
            Err(PlanError::OutOfBounds { .. })
        ));
    }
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
    assert_every_json_value_is_in_the_text();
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
    assert!(json.contains(&format!(
        "\"duration_class\":\"{}\"",
        plan.duration_class().as_str()
    )));
    assert!(json.contains(&format!(
        "\"free_space_delta_bytes\":{}",
        plan.free_space_delta_bytes()
    )));
    assert_eq!(LayoutPlan::parse_json(&json).unwrap(), plan);
    let from = json.find(",\n  \"duration_class\"").unwrap();
    let to = json.find(",\n  \"partitions\"").unwrap();
    let older = format!("{}{}", &json[..from], &json[to..]);
    assert_eq!(LayoutPlan::parse_json(&older).unwrap(), plan);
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
fn t_plan_06_a_copy_made_with_the_same_seed_is_not_given_its_own_guids() {
    let mut source = win11_source();
    for (position, partition) in source.partitions.iter_mut().enumerate() {
        partition.unique_guid = Guid::derive(&SEED, position as u32 + 1);
    }
    let plan = build_plan(&source, &disk(1, 1000, 512), &SEED).unwrap();
    let source_disk = Guid::derive(&SEED, 0);
    assert_ne!(plan.disk_guid, source_disk);
    for partition in &plan.partitions {
        assert!(source
            .partitions
            .iter()
            .all(|origin| origin.unique_guid != partition.new_unique_guid));
    }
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
    assert_eq!(
        plan.free_space_delta_bytes(),
        destination.capacity_bytes / 512 * 512 - plan.required_extent_bytes
    );
    let text = plan.render_text();
    for line in [
        format!("bytes to copy         {}\n", plan.total_copy_bytes()),
        "duration class        long\n".to_string(),
        format!("free space delta      {}\n", plan.free_space_delta_bytes()),
    ] {
        assert!(text.contains(&line), "{line}");
    }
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

struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit.max(1)
    }
}

struct SweepCase {
    source: SourceFacts,
    destination: DiskFacts,
    plan: Result<LayoutPlan, PlanError>,
}

fn sweep_align_up(value: u64, alignment: u64) -> u64 {
    value.div_ceil(alignment) * alignment
}

fn push_sweep_partition(
    partitions: &mut Vec<SourcePartition>,
    kind: PartitionKind,
    random: &mut XorShift,
    cursor: &mut u64,
    sector_size: u32,
    case_index: u64,
) {
    let index = partitions.len() as u32;
    let length = 1 + random.below(2_000_000);
    let first = *cursor;
    let last = first + length - 1;
    let mut built = partition(index, kind, first, last, "sweep", "");
    if matches!(
        kind,
        PartitionKind::Windows | PartitionKind::Basic | PartitionKind::Other
    ) {
        built.type_guid = Guid::derive(&[0x11u8; 32], (case_index * 8 + index as u64) as u32);
    }
    built.used_bytes = random.below(length * sector_size as u64 + 1);
    partitions.push(built);
    *cursor = last + 1 + random.below(5000);
}

fn sweep_cases() -> Vec<SweepCase> {
    let mut random = XorShift(0x9E37_79B9_7F4A_7C15);
    let mut cases = Vec::with_capacity(2000);
    for case_index in 0..2000u64 {
        let sector_size: u32 = if random.below(2) == 0 { 512 } else { 4096 };
        let reserved = 2 + 16384 / sector_size as u64;
        let mut source = win11_source();
        let mut partitions = Vec::new();
        let mut cursor = reserved + random.below(4000);
        let count = 1 + random.below(6) as u32;
        if random.below(10) < 7 {
            push_sweep_partition(
                &mut partitions,
                PartitionKind::Esp,
                &mut random,
                &mut cursor,
                sector_size,
                case_index,
            );
        }
        if random.below(10) < 7 {
            push_sweep_partition(
                &mut partitions,
                PartitionKind::Msr,
                &mut random,
                &mut cursor,
                sector_size,
                case_index,
            );
        }
        while (partitions.len() as u32) < count {
            let kind = [
                PartitionKind::Windows,
                PartitionKind::WinRe,
                PartitionKind::Basic,
                PartitionKind::Other,
            ][random.below(4) as usize];
            push_sweep_partition(
                &mut partitions,
                kind,
                &mut random,
                &mut cursor,
                sector_size,
                case_index,
            );
        }
        source.windows_partition_index = partitions
            .iter()
            .find(|candidate| candidate.kind == PartitionKind::Windows)
            .map(|candidate| candidate.index)
            .unwrap_or(0);
        source.partitions = partitions;
        let last_end = source.last_used_lba();
        source.disk.sector_size = sector_size;
        source.disk.capacity_bytes = (last_end + 1 + reserved) * sector_size as u64;
        let required = (last_end + 1) * sector_size as u64;
        let mut destination = disk(1, 1, sector_size);
        let alignment = 1024 * 1024 / sector_size as u64;
        let mut ordered: Vec<&SourcePartition> = source.partitions.iter().collect();
        ordered.sort_by_key(|candidate| candidate.first_lba);
        let mut cursor_lba = sweep_align_up(reserved, alignment);
        let mut placed_last = 0;
        for candidate in ordered {
            let first = sweep_align_up(cursor_lba, alignment);
            placed_last = first + candidate.sector_len() - 1;
            cursor_lba = placed_last + 1;
        }
        let sectors = sector_size as i64;
        let capacity = match random.below(8) {
            0 => required as i64 - (random.below(4 * 1024 * 1024) as i64),
            1 => required as i64,
            2 => required as i64 + random.below(64 * 1024 * 1024) as i64,
            3 => required as i64 + random.below(20 * 1024 * 1024 * 1024) as i64,
            4 => required as i64 - sectors,
            5 => (placed_last + reserved) as i64 * sectors,
            6 => (placed_last + reserved) as i64 * sectors - sectors,
            _ => (placed_last + reserved) as i64 * sectors + sectors,
        };
        destination.capacity_bytes = capacity.max(1024 * 1024) as u64;
        destination.sector_size = sector_size;
        let plan = build_plan(&source, &destination, &SEED);
        cases.push(SweepCase {
            source,
            destination,
            plan,
        });
    }
    cases
}

fn sweep_expected_fit(case: &SweepCase) -> bool {
    let sector = case.destination.sector_size as u64;
    let total = case.destination.capacity_bytes / sector;
    let reserved = 2 + 16384 / sector;
    if total <= reserved * 2 {
        return false;
    }
    if (case.source.last_used_lba() + 1) * sector > case.destination.capacity_bytes {
        return false;
    }
    let alignment = 1024 * 1024 / sector;
    let mut ordered: Vec<&SourcePartition> = case.source.partitions.iter().collect();
    ordered.sort_by_key(|candidate| candidate.first_lba);
    let mut cursor = sweep_align_up(reserved, alignment);
    for candidate in ordered {
        let first = sweep_align_up(cursor, alignment);
        let last = first + candidate.sector_len() - 1;
        if last > total - reserved {
            return false;
        }
        cursor = last + 1;
    }
    true
}

#[test]
fn u_plan_sweep_refusal_matches_fit_oracle() {
    let mut fits = 0;
    let mut refused = 0;
    for (number, case) in sweep_cases().iter().enumerate() {
        let expected = sweep_expected_fit(case);
        assert_eq!(
            case.plan.is_ok(),
            expected,
            "case {number}: {:?}",
            case.plan
        );
        if expected {
            fits += 1;
        } else {
            refused += 1;
        }
    }
    assert!(fits > 300 && refused > 300, "fits {fits} refused {refused}");
}

#[test]
fn u_plan_sweep_partitions_ordered_disjoint_in_usable_range() {
    let mut checked = 0;
    for (number, case) in sweep_cases().iter().enumerate() {
        let Ok(plan) = &case.plan else { continue };
        let reserved = gpt_reserved_sectors(plan.sector_size);
        assert_eq!(plan.first_usable_lba, reserved, "case {number}");
        assert_eq!(plan.last_usable_lba, plan.destination_sectors - reserved);
        assert_eq!(plan.partitions.len(), case.source.partitions.len());
        let mut previous_end: Option<u64> = None;
        for target in &plan.partitions {
            assert!(target.first_lba >= plan.first_usable_lba, "case {number}");
            assert!(target.last_lba <= plan.last_usable_lba, "case {number}");
            assert!(target.first_lba <= target.last_lba, "case {number}");
            if let Some(end) = previous_end {
                assert!(target.first_lba > end, "case {number} overlaps");
            }
            previous_end = Some(target.last_lba);
        }
        checked += 1;
    }
    assert!(checked > 300);
}

#[test]
fn u_plan_sweep_alignment_one_mib() {
    let mut checked = 0;
    for (number, case) in sweep_cases().iter().enumerate() {
        let Ok(plan) = &case.plan else { continue };
        let alignment = 1024 * 1024 / plan.sector_size as u64;
        for target in &plan.partitions {
            assert_eq!(target.first_lba % alignment, 0, "case {number}");
        }
        checked += 1;
    }
    assert!(checked > 300);
}

#[test]
fn u_plan_sweep_type_guids_preserved() {
    let mut checked = 0;
    for (number, case) in sweep_cases().iter().enumerate() {
        let Ok(plan) = &case.plan else { continue };
        for target in &plan.partitions {
            let origin = case
                .source
                .partitions
                .iter()
                .find(|candidate| candidate.index == target.source_index)
                .expect("source partition");
            assert_eq!(target.type_guid, origin.type_guid, "case {number}");
            assert_eq!(target.kind, origin.kind, "case {number}");
            assert_eq!(target.attributes, origin.attributes, "case {number}");
            assert_eq!(target.name, origin.name, "case {number}");
            assert_eq!(target.sector_len(), origin.sector_len(), "case {number}");
        }
        checked += 1;
    }
    assert!(checked > 300);
}

#[test]
fn u_plan_sweep_writable_ranges_exact() {
    let mut checked = 0;
    for (number, case) in sweep_cases().iter().enumerate() {
        let Ok(plan) = &case.plan else { continue };
        let sector = plan.sector_size as u64;
        let table = (1 + gpt_entry_sectors(plan.sector_size)) * sector;
        let mut expected = vec![(0, sector), (sector, table)];
        for target in &plan.partitions {
            expected.push((target.first_lba * sector, target.sector_len() * sector));
        }
        expected.push((
            backup_entries_lba(plan.destination_sectors, plan.sector_size) * sector,
            table,
        ));
        expected.sort();
        let ranges = plan.writable_ranges();
        assert_eq!(ranges, expected, "case {number}");
        for pair in ranges.windows(2) {
            assert!(pair[0].0 + pair[0].1 <= pair[1].0, "case {number} overlap");
        }
        let last = ranges.last().unwrap();
        assert_eq!(
            last.0 + last.1,
            plan.destination_sectors * sector,
            "case {number} backup reaches the end"
        );
        checked += 1;
    }
    assert!(checked > 300);
}

#[test]
fn u_plan_sweep_source_lbas_map_once() {
    let mut checked = 0;
    for (number, case) in sweep_cases().iter().enumerate() {
        let Ok(plan) = &case.plan else { continue };
        let sector = plan.sector_size as u64;
        let mut images: Vec<(u64, u64)> = Vec::new();
        let mut sources: Vec<(u64, u64)> = Vec::new();
        for target in &plan.partitions {
            let origin = case
                .source
                .partitions
                .iter()
                .find(|candidate| candidate.index == target.source_index)
                .unwrap();
            assert_eq!(target.copy_bytes % sector, 0, "case {number}");
            match target.action {
                graft_core::layout::TargetAction::Copy => {
                    assert_eq!(
                        target.copy_bytes,
                        origin.sector_len() * sector,
                        "case {number}"
                    );
                    assert!(target.copy_bytes >= origin.used_bytes, "case {number}");
                }
                graft_core::layout::TargetAction::CreateEmpty => {
                    assert_eq!(target.copy_bytes, 0, "case {number}");
                }
            }
            let sectors = target.copy_bytes / sector;
            if sectors == 0 {
                continue;
            }
            assert!(sectors <= target.sector_len(), "case {number}");
            sources.push((origin.first_lba, origin.first_lba + sectors - 1));
            images.push((target.first_lba, target.first_lba + sectors - 1));
        }
        sources.sort();
        images.sort();
        for pair in sources.windows(2) {
            assert!(pair[0].1 < pair[1].0, "case {number} source ranges overlap");
        }
        for pair in images.windows(2) {
            assert!(
                pair[0].1 < pair[1].0,
                "case {number} destination ranges overlap"
            );
        }
        assert_eq!(sources.len(), images.len());
        let total: u64 = images.iter().map(|range| range.1 - range.0 + 1).sum();
        assert_eq!(total * sector, plan.total_copy_bytes(), "case {number}");
        checked += 1;
    }
    assert!(checked > 300);
}

fn real_layout_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/layouts/runner-system-layout.txt")
}

struct RealLayout {
    total_sectors: u64,
    partitions: Vec<(u32, u64, u64)>,
    head: Vec<u8>,
    tail: Vec<u8>,
}

fn real_layout() -> RealLayout {
    let text = std::fs::read_to_string(real_layout_path()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let total_sectors = lines
        .iter()
        .find_map(|line| line.strip_prefix("total_sectors "))
        .unwrap()
        .trim()
        .parse::<u64>()
        .unwrap();
    let start = lines.iter().position(|line| *line == "partitions").unwrap() + 1;
    let partitions: Vec<(u32, u64, u64)> = lines[start..]
        .iter()
        .take_while(|line| !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            (
                fields[0].parse().unwrap(),
                fields[1].parse::<u64>().unwrap() / 512,
                fields[2].parse::<u64>().unwrap() / 512,
            )
        })
        .collect();
    let section = |name: &str| -> Vec<u8> {
        let start = lines.iter().position(|line| *line == name).unwrap() + 1;
        let digits: String = lines[start..]
            .iter()
            .take_while(|line| {
                line.len() == 64 && line.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .copied()
            .collect();
        (0..digits.len() / 2)
            .map(|index| u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).unwrap())
            .collect()
    };
    let head = section("head_lba0_to_33");
    let tail = section("tail_last_33_sectors");
    assert_eq!(head.len(), 34 * 512);
    assert_eq!(tail.len(), 33 * 512);
    RealLayout {
        total_sectors,
        partitions,
        head,
        tail,
    }
}

#[test]
fn u_real_runner_layout_primary_header_and_entries_parse_with_both_crcs() {
    let layout = real_layout();
    let header = GptHeader::parse(&layout.head[512..1024]).unwrap();
    assert_eq!(header.current_lba, 1);
    assert_eq!(header.entries_lba, 2);
    assert_eq!(header.entry_count, 128);
    assert_eq!(header.entry_size, 128);
    let entries = &layout.head[1024..1024 + 16384];
    assert_eq!(graft_core::crc32::crc32(entries), header.entries_crc);
    let table = GptTable::parse(&layout.head[512..1024], entries).unwrap();
    assert_eq!(table.used_entries().len(), 4);
    assert_eq!(header.header_crc, {
        let mut zeroed = layout.head[512..512 + 92].to_vec();
        zeroed[16..20].copy_from_slice(&[0u8; 4]);
        graft_core::crc32::crc32(&zeroed)
    });
}

#[test]
fn u_real_runner_layout_backup_header_mirrors_the_primary() {
    let layout = real_layout();
    let primary = GptHeader::parse(&layout.head[512..1024]).unwrap();
    let backup = GptHeader::parse(&layout.tail[32 * 512..33 * 512]).unwrap();
    assert_eq!(backup.current_lba, layout.total_sectors - 1);
    assert_eq!(primary.backup_lba, layout.total_sectors - 1);
    assert_eq!(backup.backup_lba, primary.current_lba);
    assert_eq!(backup.entries_lba, layout.total_sectors - 33);
    assert_eq!(
        backup.entries_lba,
        backup_entries_lba(layout.total_sectors, 512)
    );
    assert_eq!(backup.entries_crc, primary.entries_crc);
    assert_eq!(backup.disk_guid, primary.disk_guid);
    assert_eq!(backup.first_usable_lba, primary.first_usable_lba);
    assert_eq!(backup.last_usable_lba, primary.last_usable_lba);
    assert_ne!(backup.header_crc, primary.header_crc);
    assert_eq!(layout.tail[..16384], layout.head[1024..1024 + 16384]);
}

#[test]
fn u_real_runner_layout_entry_type_guids_classify() {
    let layout = real_layout();
    let table = GptTable::parse(&layout.head[512..1024], &layout.head[1024..1024 + 16384]).unwrap();
    let used = table.used_entries();
    let types: Vec<Guid> = used.iter().map(|(_, entry)| entry.type_guid).collect();
    assert_eq!(types, vec![MSR_TYPE, WINRE_TYPE, ESP_TYPE, BASIC_DATA_TYPE]);
    for ((slot, entry), (index, offset, length)) in used.iter().zip(&layout.partitions) {
        assert_eq!(*slot as u32 + 1, *index);
        assert_eq!(entry.first_lba, *offset);
        assert_eq!(entry.last_lba, offset + length - 1);
    }
}

#[test]
fn u_real_runner_layout_usable_range_matches_the_geometry_functions() {
    let layout = real_layout();
    let primary = GptHeader::parse(&layout.head[512..1024]).unwrap();
    assert_eq!(primary.first_usable_lba, gpt_reserved_sectors(512));
    assert_eq!(
        primary.last_usable_lba,
        layout.total_sectors - gpt_reserved_sectors(512)
    );
    assert_eq!(primary.backup_lba, layout.total_sectors - 1);
    let last = layout.partitions.last().unwrap();
    assert_eq!(last.1 + last.2 - 1, primary.last_usable_lba);
}

#[test]
fn u_real_runner_layout_protective_mbr_is_the_ffffffff_form() {
    let layout = real_layout();
    let mbr = Mbr::parse(&layout.head[..512]).unwrap();
    assert!(mbr.is_protective());
    assert_eq!(mbr.entries[0].start_lba, 1);
    assert_eq!(mbr.entries[0].sector_count, u32::MAX);
    assert_eq!(mbr.used_count(), 1);
    let built = Mbr::build_protective();
    for range in [446..450, 450..451, 454..462, 510..512] {
        assert_eq!(
            built[range.clone()],
            layout.head[range.clone()],
            "{range:?}"
        );
    }
}

fn real_layout_source(layout: &RealLayout) -> SourceFacts {
    let used_bytes = [0u64, 400 << 20, 40 << 20, 30 << 30];
    let kinds = [
        PartitionKind::Msr,
        PartitionKind::WinRe,
        PartitionKind::Esp,
        PartitionKind::Windows,
    ];
    let types = [MSR_TYPE, WINRE_TYPE, ESP_TYPE, BASIC_DATA_TYPE];
    let partitions = layout
        .partitions
        .iter()
        .enumerate()
        .map(|(position, (index, offset, length))| SourcePartition {
            index: *index,
            kind: kinds[position],
            type_guid: types[position],
            unique_guid: Guid::derive(&[4u8; 32], position as u32),
            first_lba: *offset,
            last_lba: offset + length - 1,
            attributes: 0,
            name: format!("real {position}"),
            fs: String::new(),
            used_bytes: used_bytes[position],
        })
        .collect();
    SourceFacts {
        disk: real_disk(0, layout.total_sectors * 512),
        windows_build: 20348,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions,
        multi_disk: false,
        windows_partition_index: 4,
        virtual_machine: false,
    }
}

fn real_disk(index: u32, capacity_bytes: u64) -> DiskFacts {
    DiskFacts {
        index,
        model: "Msft Virtual Disk".to_string(),
        serial: format!("REAL{index}"),
        bus: BusType::Other,
        capacity_bytes,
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

#[test]
fn u_real_runner_layout_source_layout_plans_onto_three_sizes() {
    let layout = real_layout();
    let source = real_layout_source(&layout);
    let sum_of_used: u64 = source.partitions.iter().map(|p| p.used_bytes).sum();
    assert_eq!(sum_of_used, (400 << 20) + (40 << 20) + (30u64 << 30));
    let seed = [0x77u8; 32];
    let too_small = real_disk(1, sum_of_used - (1 << 20));
    assert!(matches!(
        build_plan(&source, &too_small, &seed),
        Err(PlanError::InsufficientCapacity { .. })
    ));
    let one_sector_short = real_disk(1, (layout.total_sectors - 1) * 512);
    assert_eq!(
        build_plan(&source, &one_sector_short, &seed),
        Err(PlanError::OutOfBounds {
            partition: 4,
            last_lba: layout.total_sectors - 34,
            last_usable: layout.total_sectors - 35
        })
    );
    for (label, capacity) in [
        ("just enough", layout.total_sectors * 512),
        ("much larger", layout.total_sectors * 512 * 4),
    ] {
        let plan = build_plan(&source, &real_disk(1, capacity), &seed).unwrap();
        let sectors = capacity / 512;
        assert_eq!(plan.first_usable_lba, gpt_reserved_sectors(512), "{label}");
        assert_eq!(
            plan.last_usable_lba,
            sectors - gpt_reserved_sectors(512),
            "{label}"
        );
        assert_eq!(plan.partitions.len(), 4, "{label}");
        let kinds: Vec<PartitionKind> = plan.partitions.iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            vec![
                PartitionKind::Msr,
                PartitionKind::WinRe,
                PartitionKind::Esp,
                PartitionKind::Windows
            ],
            "{label}"
        );
        let mut previous_end = None;
        for target in &plan.partitions {
            assert!(target.first_lba >= plan.first_usable_lba, "{label}");
            assert!(target.last_lba <= plan.last_usable_lba, "{label}");
            assert_eq!(target.first_lba % 2048, 0, "{label}");
            if let Some(end) = previous_end {
                assert!(target.first_lba > end, "{label}");
            }
            previous_end = Some(target.last_lba);
        }
        if label == "just enough" {
            assert_eq!(plan.partitions[3].last_lba, plan.last_usable_lba);
            assert_eq!(plan.partitions[3].first_lba, layout.partitions[3].1);
        } else {
            assert!(plan.partitions[3].last_lba < plan.last_usable_lba);
        }
    }
}

fn sample_plan() -> LayoutPlan {
    build_plan(&win11_source(), &disk(1, 1000, 512), &SEED).unwrap()
}

fn rejection(text: &str) -> String {
    match LayoutPlan::parse_json(text) {
        Err(graft_core::GraftError::PlanCorrupt(reason)) => reason,
        other => panic!("expected PlanCorrupt, got {other:?}"),
    }
}

const PLAN_NUMBERS: [&str; 8] = [
    "sector_size",
    "destination_sectors",
    "source_last_used_lba",
    "first_usable_lba",
    "last_usable_lba",
    "required_extent_bytes",
    "trailing_free_bytes",
    "total_copy_bytes",
];

const PARTITION_NUMBERS: [&str; 7] = [
    "source_index",
    "source_first_lba",
    "source_last_lba",
    "first_lba",
    "last_lba",
    "attributes",
    "copy_bytes",
];

const PLAN_STRINGS: [&str; 6] = [
    "disk_guid",
    "kind",
    "type_guid",
    "unique_guid",
    "name",
    "action",
];

fn all_keys() -> impl Iterator<Item = &'static str> {
    PLAN_NUMBERS
        .into_iter()
        .chain(PARTITION_NUMBERS)
        .chain(PLAN_STRINGS)
}

fn with_value(json: &str, key: &str, value: &str) -> String {
    let label = format!("\"{key}\":");
    let start = json.find(&label).unwrap() + label.len();
    let tail = &json[start..];
    let end = if let Some(quoted) = tail.strip_prefix('"') {
        quoted.find('"').unwrap() + 2
    } else {
        tail.find([',', '}', '\n']).unwrap()
    };
    format!("{}{value}{}", &json[..start], &tail[end..])
}

#[test]
fn u_plan_json_round_trips_every_field() {
    let mut plan = sample_plan();
    plan.partitions[0].name = "a\"b\\c\nd\re\tf\u{1}g \u{e9}\u{4e2d} },{\\n".to_string();
    plan.partitions[1].name = String::new();
    for (partition, kind) in plan.partitions.iter_mut().zip([
        PartitionKind::Esp,
        PartitionKind::Msr,
        PartitionKind::Windows,
        PartitionKind::WinRe,
    ]) {
        partition.kind = kind;
        partition.attributes = u64::MAX;
    }
    let json = plan.render_json();
    assert_eq!(LayoutPlan::parse_json(&json), Ok(plan.clone()));
    for kind in [
        PartitionKind::Basic,
        PartitionKind::LdmMeta,
        PartitionKind::Other,
    ] {
        plan.partitions[0].kind = kind;
        assert_eq!(
            LayoutPlan::parse_json(&plan.render_json()),
            Ok(plan.clone())
        );
    }
    plan.partitions.clear();
    assert_eq!(LayoutPlan::parse_json(&plan.render_json()), Ok(plan));
}

#[test]
fn u_plan_json_carries_the_source_bounds() {
    let plan = sample_plan();
    let json = plan.render_json();
    for partition in &plan.partitions {
        assert!(json.contains(&format!(
            "\"source_first_lba\":{},\"source_last_lba\":{},",
            partition.source_first_lba, partition.source_last_lba
        )));
    }
}

#[test]
fn u_plan_json_rejects_each_missing_field() {
    let json = sample_plan().render_json();
    for key in all_keys().chain(["partitions"]) {
        let broken = json.replacen(&format!("\"{key}\":"), "\"gone\":", 1);
        assert!(rejection(&broken).contains(&format!("`{key}`")), "{key}");
    }
}

#[test]
fn u_plan_json_rejects_each_malformed_field() {
    let json = sample_plan().render_json();
    let expected = |key: &str| format!("bad value for `{key}`");
    for key in PLAN_NUMBERS.into_iter().chain(PARTITION_NUMBERS) {
        for value in ["-1", "", "01", "1x", "\"1\"", "99999999999999999999"] {
            let broken = with_value(&json, key, value);
            assert_eq!(rejection(&broken), expected(key), "{key} {value}");
        }
    }
    for key in PLAN_STRINGS {
        for value in ["7", "\"\\q\"", "\"a\tb\"", "\"a\nb\"", "\"a\rb\""] {
            let broken = with_value(&json, key, value);
            assert_eq!(rejection(&broken), expected(key), "{key} {value}");
        }
    }
    for key in ["disk_guid", "kind", "type_guid", "unique_guid", "action"] {
        let broken = with_value(&json, key, "\"nope\"");
        assert_eq!(rejection(&broken), expected(key), "{key}");
    }
    let guid = sample_plan().disk_guid.to_string();
    let lower = json.replacen(&guid, &guid.to_lowercase(), 1);
    assert_eq!(rejection(&lower), expected("disk_guid"));
}

#[test]
fn u_plan_json_rejects_a_damaged_document() {
    let plan = sample_plan();
    let json = plan.render_json();
    for cut in 0..json.len() {
        assert!(LayoutPlan::parse_json(&json[..cut]).is_err(), "{cut}");
    }
    assert_eq!(rejection(&format!("{json} ")), "text after the end of plan");
    let total = plan.total_copy_bytes();
    let wrong = with_value(&json, "total_copy_bytes", &(total + 1).to_string());
    assert_eq!(
        rejection(&wrong),
        "`total_copy_bytes` does not match the partitions"
    );
    let overflow = with_value(&json, "copy_bytes", &u64::MAX.to_string());
    assert_eq!(
        rejection(&overflow),
        "`total_copy_bytes` does not match the partitions"
    );
}

fn json_pairs(json: &str) -> Vec<(&str, &str)> {
    json.split([',', '{', '}', '[', '\n'])
        .filter_map(|piece| piece.trim().strip_prefix('"')?.split_once("\":"))
        .filter(|(key, _)| *key != "partitions")
        .map(|(key, value)| (key, value.trim_matches('"')))
        .collect()
}

fn assert_every_json_value_is_in_the_text() {
    let mut plan = build_plan(&win11_source(), &disk(1, 1000, 512), &SEED).unwrap();
    plan.sector_size = 4096;
    plan.destination_sectors = 9_100_001;
    plan.source_last_used_lba = 9_100_002;
    plan.first_usable_lba = 9_100_003;
    plan.last_usable_lba = 9_100_004;
    plan.required_extent_bytes = 9_100_005;
    plan.trailing_free_bytes = 9_100_006;
    for (number, partition) in (1u64..).zip(plan.partitions.iter_mut()) {
        let base = 9_200_000 + number * 100;
        partition.source_index = base as u32 + 1;
        partition.source_first_lba = base + 2;
        partition.source_last_lba = base + 3;
        partition.first_lba = base + 4;
        partition.last_lba = base + 5;
        partition.attributes = base + 6;
        partition.copy_bytes = base + 7;
        partition.name = format!("label {number} \"quoted\"");
    }
    plan.partitions[0].name = "two\nlines".to_string();
    let json = plan.render_json();
    let text = plan.render_text();
    let (head, tail) = json.split_once("\"partitions\"").unwrap();
    let head_text = text.split("  idx  ").next().unwrap();
    let pairs = json_pairs(head);
    assert_eq!(pairs.len(), 11);
    for (key, value) in pairs {
        assert!(head_text.contains(value), "{key} {value}");
    }
    let starts: Vec<usize> = plan
        .partitions
        .iter()
        .map(|partition| {
            text.find(&format!("\n  {}  ", partition.source_index))
                .unwrap()
        })
        .chain([text.len()])
        .collect();
    let objects: Vec<&str> = tail.lines().filter(|line| line.contains('{')).collect();
    assert_eq!(objects.len(), plan.partitions.len());
    for (index, object) in objects.iter().enumerate() {
        let block = &text[starts[index]..starts[index + 1]];
        let name = object.split_once("\"name\":\"").unwrap().1;
        let name = name.split_once("\",\"action\"").unwrap().0;
        for (key, value) in json_pairs(object) {
            let value = if key == "name" { name } else { value };
            assert!(block.contains(value), "{index} {key} {value}");
        }
        assert_eq!(json_pairs(object).len(), 12);
    }
}

#[test]
fn u_plan_duration_class_boundaries() {
    let mut plan = build_plan(&win11_source(), &disk(1, 1000, 512), &SEED).unwrap();
    plan.partitions.truncate(1);
    for (bytes, class) in [
        (0, "short"),
        ((100u64 << 30) - 1, "short"),
        (100 << 30, "long"),
        ((500 << 30) - 1, "long"),
        (500 << 30, "very long"),
        (u64::MAX, "very long"),
    ] {
        plan.partitions[0].copy_bytes = bytes;
        assert_eq!(plan.duration_class().as_str(), class, "{bytes}");
        assert!(plan
            .render_text()
            .contains(&format!("duration class        {class}\n")));
    }
}

const OWNER_SECTORS: u64 = 1_953_525_168;

fn owner_source() -> SourceFacts {
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/layouts/user-win11-layout.txt"),
    )
    .unwrap();
    let digits: String = text
        .lines()
        .skip_while(|line| *line != "head_lba0_to_33")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .collect();
    let head: Vec<u8> = (0..digits.len() / 2)
        .map(|index| u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).unwrap())
        .collect();
    let table = graft_core::gpt::GptTable::parse(&head[512..1024], &head[1024..]).unwrap();
    let partitions = table
        .used_entries()
        .iter()
        .enumerate()
        .map(|(position, (_, entry))| {
            let mut partition = SourcePartition {
                index: position as u32 + 1,
                kind: SourcePartition::classify(&entry.type_guid),
                type_guid: entry.type_guid,
                unique_guid: entry.unique_guid,
                first_lba: entry.first_lba,
                last_lba: entry.last_lba,
                attributes: entry.attributes,
                name: entry.name.clone(),
                fs: "NTFS".to_string(),
                used_bytes: 0,
            };
            partition.reclassify_as_windows(3);
            partition
        })
        .collect();
    SourceFacts {
        disk: real_disk(0, OWNER_SECTORS * 512),
        windows_build: 26100,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions,
        multi_disk: false,
        windows_partition_index: 3,
        virtual_machine: false,
    }
}

#[test]
fn u_owner_layout_has_one_windows_and_one_data_partition() {
    let source = owner_source();
    let kinds: Vec<PartitionKind> = source.partitions.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [
            PartitionKind::Esp,
            PartitionKind::Msr,
            PartitionKind::Windows,
            PartitionKind::WinRe,
            PartitionKind::Basic,
        ]
    );
    assert_eq!(graft_core::layout::validate_source(&source), Ok(()));
}

#[test]
fn u_owner_layout_plans_every_partition_unchanged_onto_two_sizes() {
    let source = owner_source();
    for sectors in [OWNER_SECTORS, OWNER_SECTORS * 4] {
        let plan = build_plan(&source, &real_disk(1, sectors * 512), &[0x31u8; 32]).unwrap();
        assert_eq!(plan.partitions.len(), 5);
        for (planned, original) in plan.partitions.iter().zip(&source.partitions) {
            assert_eq!(
                (
                    planned.kind,
                    planned.type_guid,
                    planned.sector_len(),
                    planned.attributes,
                    planned.name.as_str(),
                ),
                (
                    original.kind,
                    original.type_guid,
                    original.sector_len(),
                    original.attributes,
                    original.name.as_str(),
                )
            );
        }
        let data = &plan.partitions[4];
        assert_eq!(data.action, graft_core::layout::TargetAction::Copy);
        assert_eq!(data.copy_bytes, data.sector_len() * 512);
        let decision = graft_core::policy::evaluate(
            &source,
            &real_disk(1, sectors * 512),
            &graft_core::policy::Request {
                source_index: 0,
                destination_index: 1,
                destination_serial_expected: "REAL1".to_string(),
                evidence_on_source_or_destination: false,
                run_lock_held: false,
            },
            Some(&plan),
        );
        assert!(decision
            .findings
            .iter()
            .all(|finding| finding.code != graft_core::policy::Code::R15));
    }
}

#[test]
fn u_owner_layout_refuses_a_destination_below_the_used_extent() {
    let source = owner_source();
    let short = real_disk(1, source.last_used_lba() * 512);
    assert!(matches!(
        build_plan(&source, &short, &[0x31u8; 32]),
        Err(PlanError::InsufficientCapacity { .. })
    ));
}

#[test]
fn u_plan_source_partitions_stay_outside_both_gpt_reserves() {
    for (sector_size, reserved) in [(512u32, 34u64), (4096, 6)] {
        let total = 1u64 << 20;
        let bounds = |first: u64, last: u64| {
            let mut source = owner_source();
            source.disk.sector_size = sector_size;
            source.disk.capacity_bytes = total * u64::from(sector_size);
            source.partitions.truncate(1);
            source.partitions[0].first_lba = first;
            source.partitions[0].last_lba = last;
            graft_core::layout::validate_source(&source)
        };
        assert_eq!(bounds(reserved, total - reserved), Ok(()));
        for (first, last) in [
            (reserved - 1, total - reserved),
            (reserved, total - reserved + 1),
        ] {
            assert_eq!(
                bounds(first, last),
                Err(PlanError::OutOfBounds {
                    partition: 1,
                    last_lba: last,
                    last_usable: total - reserved,
                })
            );
        }
    }
}
