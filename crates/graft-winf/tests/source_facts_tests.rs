use graft_core::facts::{Firmware, PartitionKind};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_winf::parse::{
    parse_gpt_partitions, GptPartition, ParseError, ENTRY_OFFSET_GPT_ATTRIBUTES,
    ENTRY_OFFSET_GPT_ID, ENTRY_OFFSET_GPT_NAME, ENTRY_OFFSET_GPT_TYPE, ENTRY_OFFSET_LENGTH,
    ENTRY_OFFSET_START, ENTRY_OFFSET_STYLE, LAYOUT_OFFSET_COUNT, LAYOUT_OFFSET_ENTRIES,
    LDM_DATA_TYPE, LDM_METADATA_TYPE, PARTITION_ENTRY_SIZE, STYLE_GPT,
};
use graft_winf::source_facts::{
    firmware_from_raw, is_virtual_machine, parse_build_number, partition_kind,
    secure_boot_from_value, source_partitions, spans_disks, used_bytes, PartitionVolume,
};

const MIB: u64 = 1024 * 1024;

fn partition(type_guid: Guid, offset: u64, len: u64) -> GptPartition {
    GptPartition {
        type_guid,
        unique_guid: Guid::from_bytes([((offset / MIB) % 200) as u8 + 1; 16]),
        offset_bytes: offset,
        len_bytes: len,
        attributes: 0,
        name: String::new(),
    }
}

fn volume(offset: u64, fs: &str, used: u64) -> PartitionVolume {
    PartitionVolume {
        offset_bytes: offset,
        fs: fs.to_string(),
        used_bytes: used,
    }
}

fn disk() -> Vec<GptPartition> {
    vec![
        partition(BASIC_DATA_TYPE, 120 * MIB, 500 * MIB),
        partition(ESP_TYPE, MIB, 100 * MIB),
        partition(BASIC_DATA_TYPE, 620 * MIB, 200 * MIB),
        partition(MSR_TYPE, 101 * MIB, 16 * MIB),
        partition(WINRE_TYPE, 820 * MIB, 50 * MIB),
    ]
}

#[test]
fn u_facts_10_partitions_are_numbered_and_sized_in_the_order_they_lie_on_the_disk() {
    let (facts, windows) = source_partitions(&disk(), 512, &[], 120 * MIB).expect("facts");
    let rows: Vec<(u32, PartitionKind, u64, u64)> = facts
        .iter()
        .map(|p| (p.index, p.kind, p.first_lba, p.last_lba))
        .collect();
    assert_eq!(
        rows,
        [
            (1, PartitionKind::Esp, 2048, 206_847),
            (2, PartitionKind::Msr, 206_848, 239_615),
            (3, PartitionKind::Windows, 245_760, 1_269_759),
            (4, PartitionKind::Basic, 1_269_760, 1_679_359),
            (5, PartitionKind::WinRe, 1_679_360, 1_781_759),
        ]
    );
    assert_eq!(windows, 3);
}

#[test]
fn u_facts_10_guids_attributes_and_name_are_carried_over() {
    let mut partitions = disk();
    partitions[0].attributes = 0x8000_0000_0000_0001;
    partitions[0].name = "Basic data partition".to_string();
    let (facts, _) = source_partitions(&partitions, 512, &[], 120 * MIB).expect("facts");
    assert_eq!(facts[2].type_guid, BASIC_DATA_TYPE);
    assert_eq!(facts[2].unique_guid, partitions[0].unique_guid);
    assert_eq!(facts[2].attributes, 0x8000_0000_0000_0001);
    assert_eq!(facts[2].name, "Basic data partition");
}

#[test]
fn u_facts_11_each_partition_takes_the_file_system_and_use_of_the_volume_at_its_start() {
    let volumes = [volume(120 * MIB, "NTFS", 77), volume(MIB, "FAT32", 9)];
    let (facts, _) = source_partitions(&disk(), 512, &volumes, 120 * MIB).expect("facts");
    let rows: Vec<(&str, u64)> = facts
        .iter()
        .map(|p| (p.fs.as_str(), p.used_bytes))
        .collect();
    assert_eq!(
        rows,
        [("FAT32", 9), ("", 0), ("NTFS", 77), ("", 0), ("", 0)]
    );
}

#[test]
fn u_facts_12_sectors_of_4096_bytes_give_the_matching_block_numbers() {
    let (facts, _) = source_partitions(&disk(), 4096, &[], 120 * MIB).expect("facts");
    assert_eq!((facts[0].first_lba, facts[0].last_lba), (256, 25_855));
}

#[test]
fn u_facts_13_a_windows_volume_at_no_partition_start_is_an_error() {
    for offset in [0, 121 * MIB] {
        assert!(source_partitions(&disk(), 512, &[], offset).is_err());
    }
}

#[test]
fn u_facts_14_a_partition_that_is_empty_or_off_a_sector_boundary_is_an_error() {
    for (offset, len) in [
        (MIB + 1, MIB),
        (MIB, MIB + 1),
        (MIB, 0),
        (u64::MAX - 511, 1024),
    ] {
        let partitions = [partition(BASIC_DATA_TYPE, offset, len)];
        assert!(
            source_partitions(&partitions, 512, &[], offset).is_err(),
            "{offset} {len}"
        );
    }
    let partitions = [partition(BASIC_DATA_TYPE, MIB, MIB)];
    assert!(source_partitions(&partitions, 0, &[], MIB).is_err());
}

#[test]
fn u_facts_15_only_a_basic_data_partition_becomes_windows() {
    let cases = [
        (ESP_TYPE, PartitionKind::Esp, PartitionKind::Esp),
        (MSR_TYPE, PartitionKind::Msr, PartitionKind::Msr),
        (WINRE_TYPE, PartitionKind::WinRe, PartitionKind::WinRe),
        (
            LDM_METADATA_TYPE,
            PartitionKind::LdmMeta,
            PartitionKind::LdmMeta,
        ),
        (LDM_DATA_TYPE, PartitionKind::Other, PartitionKind::Other),
        (
            BASIC_DATA_TYPE,
            PartitionKind::Basic,
            PartitionKind::Windows,
        ),
    ];
    for (type_guid, alone, with_windows) in cases {
        assert_eq!(partition_kind(&type_guid), alone);
        let entry = [partition(type_guid, MIB, MIB)];
        let (facts, _) = source_partitions(&entry, 512, &[], MIB).expect("facts");
        assert_eq!(facts[0].kind, with_windows);
    }
}

#[test]
fn u_facts_16_windows_spans_disks_when_either_volume_reaches_another_disk() {
    assert!(!spans_disks(0, &[0], &[0]));
    assert!(!spans_disks(2, &[2], &[2, 2]));
    assert!(spans_disks(0, &[1], &[0]));
    assert!(spans_disks(0, &[0], &[0, 1]));
    assert!(spans_disks(0, &[0, 3], &[0]));
}

#[test]
fn u_facts_17_firmware_and_secure_boot_values() {
    assert_eq!(firmware_from_raw(1), Ok(Firmware::Bios));
    assert_eq!(firmware_from_raw(2), Ok(Firmware::Uefi));
    for raw in [0, 3, -1] {
        assert!(firmware_from_raw(raw).is_err(), "{raw}");
    }
    assert_eq!(secure_boot_from_value(0), Ok(false));
    assert_eq!(secure_boot_from_value(1), Ok(true));
    assert!(secure_boot_from_value(2).is_err());
}

#[test]
fn u_facts_18_the_build_number_is_decimal_digits_only() {
    assert_eq!(parse_build_number("26300"), Ok(26300));
    for text in ["", "0", "+26300", "26300.1", " 26300", "abc", "4294967296"] {
        assert!(parse_build_number(text).is_err(), "{text}");
    }
}

#[test]
fn u_facts_19_virtual_machines_are_told_from_physical_ones() {
    for (manufacturer, product) in [
        ("Microsoft Corporation", "Virtual Machine"),
        ("VMware, Inc.", "VMware7,1"),
        ("innotek GmbH", "VirtualBox"),
        ("QEMU", "Standard PC (Q35 + ICH9, 2009)"),
        ("Red Hat", "KVM"),
        ("Xen", "HVM domU"),
        ("Parallels Software International Inc.", "Parallels ARM"),
        ("Google", "Google Compute Engine"),
        ("Amazon EC2", "t3.large"),
    ] {
        assert!(
            is_virtual_machine(manufacturer, product),
            "{manufacturer} {product}"
        );
    }
    for (manufacturer, product) in [
        ("Microsoft Corporation", "Surface Laptop 5"),
        ("Dell Inc.", "OptiPlex 7090"),
        ("LENOVO", "20XW004AUS"),
        ("To Be Filled By O.E.M.", "To Be Filled By O.E.M."),
    ] {
        assert!(
            !is_virtual_machine(manufacturer, product),
            "{manufacturer} {product}"
        );
    }
}

#[test]
fn u_facts_20_used_space_is_the_size_without_the_free_space() {
    assert_eq!(used_bytes(1000, 400), Ok(600));
    assert_eq!(used_bytes(1000, 1000), Ok(0));
    assert!(used_bytes(1000, 1001).is_err());
}

fn layout(entries: &[(Guid, u64, u64, u64, &str)]) -> Vec<u8> {
    let mut buffer = vec![0u8; LAYOUT_OFFSET_ENTRIES + entries.len() * PARTITION_ENTRY_SIZE];
    buffer[0..4].copy_from_slice(&STYLE_GPT.to_le_bytes());
    buffer[LAYOUT_OFFSET_COUNT..LAYOUT_OFFSET_COUNT + 4]
        .copy_from_slice(&(entries.len() as u32).to_le_bytes());
    for (index, (type_guid, start, len, attributes, name)) in entries.iter().enumerate() {
        let base = LAYOUT_OFFSET_ENTRIES + index * PARTITION_ENTRY_SIZE;
        let entry = &mut buffer[base..base + PARTITION_ENTRY_SIZE];
        let mut put = |offset: usize, bytes: &[u8]| {
            entry[offset..offset + bytes.len()].copy_from_slice(bytes)
        };
        put(ENTRY_OFFSET_STYLE, &STYLE_GPT.to_le_bytes());
        put(ENTRY_OFFSET_START, &start.to_le_bytes());
        put(ENTRY_OFFSET_LENGTH, &len.to_le_bytes());
        put(ENTRY_OFFSET_GPT_TYPE, &type_guid.0);
        put(ENTRY_OFFSET_GPT_ID, &[index as u8 + 1; 16]);
        put(ENTRY_OFFSET_GPT_ATTRIBUTES, &attributes.to_le_bytes());
        for (position, unit) in name.encode_utf16().enumerate() {
            put(ENTRY_OFFSET_GPT_NAME + position * 2, &unit.to_le_bytes());
        }
    }
    buffer
}

#[test]
fn u_parse_gpt_partitions_reads_every_field_and_skips_unused_entries() {
    let buffer = layout(&[
        (
            ESP_TYPE,
            MIB,
            100 * MIB,
            0x8000_0000_0000_0001,
            "EFI system partition",
        ),
        (Guid::ZERO, 0, 0, 0, ""),
        (BASIC_DATA_TYPE, 200 * MIB, MIB, 0, ""),
    ]);
    let partitions = parse_gpt_partitions(&buffer).expect("partitions");
    assert_eq!(
        partitions,
        [
            GptPartition {
                type_guid: ESP_TYPE,
                unique_guid: Guid::from_bytes([1; 16]),
                offset_bytes: MIB,
                len_bytes: 100 * MIB,
                attributes: 0x8000_0000_0000_0001,
                name: "EFI system partition".to_string(),
            },
            GptPartition {
                type_guid: BASIC_DATA_TYPE,
                unique_guid: Guid::from_bytes([3; 16]),
                offset_bytes: 200 * MIB,
                len_bytes: MIB,
                attributes: 0,
                name: String::new(),
            },
        ]
    );
}

#[test]
fn u_parse_gpt_partition_names_may_fill_all_thirty_six_units() {
    let full = "abcdefghijklmnopqrstuvwxyz0123456789";
    let buffer = layout(&[(BASIC_DATA_TYPE, MIB, MIB, 0, full)]);
    assert_eq!(
        parse_gpt_partitions(&buffer).expect("partitions")[0].name,
        full
    );
}

#[test]
fn u_parse_gpt_partition_name_with_a_lone_surrogate_is_an_error() {
    let mut buffer = layout(&[(BASIC_DATA_TYPE, MIB, MIB, 0, "")]);
    let at = LAYOUT_OFFSET_ENTRIES + ENTRY_OFFSET_GPT_NAME;
    buffer[at..at + 2].copy_from_slice(&0xD800u16.to_le_bytes());
    assert_eq!(
        parse_gpt_partitions(&buffer),
        Err(ParseError::NotText { what: "gpt name" })
    );
}
