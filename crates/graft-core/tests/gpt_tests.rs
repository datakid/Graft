use graft_core::crc32::crc32;
use graft_core::gpt::{GptEntry, GptHeader, GptTable, GPT_NAME_UNITS};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::mbr::Mbr;
use graft_core::GraftError;

fn sample_entries() -> Vec<GptEntry> {
    vec![
        GptEntry {
            type_guid: ESP_TYPE,
            unique_guid: Guid::parse("A1B2C3D4-0001-4000-8000-111122223333").unwrap(),
            first_lba: 2048,
            last_lba: 206847,
            attributes: 0,
            name: "EFI System Partition".to_string(),
        },
        GptEntry {
            type_guid: MSR_TYPE,
            unique_guid: Guid::parse("A1B2C3D4-0002-4000-8000-111122223333").unwrap(),
            first_lba: 206848,
            last_lba: 239615,
            attributes: 1,
            name: "Microsoft reserved partition".to_string(),
        },
        GptEntry {
            type_guid: BASIC_DATA_TYPE,
            unique_guid: Guid::parse("A1B2C3D4-0003-4000-8000-111122223333").unwrap(),
            first_lba: 239616,
            last_lba: 999999999,
            attributes: 0,
            name: "Basic data partition".to_string(),
        },
        GptEntry {
            type_guid: WINRE_TYPE,
            unique_guid: Guid::parse("A1B2C3D4-0004-4000-8000-111122223333").unwrap(),
            first_lba: 1000000000,
            last_lba: 1001000000,
            attributes: 1,
            name: "Recovery".to_string(),
        },
    ]
}

fn build_header(entries_crc: u32) -> GptHeader {
    GptHeader::new(
        1,
        2047,
        34,
        1983,
        Guid::parse("5E1C2F3A-9B4D-4C8E-8F11-223344556677").unwrap(),
        2,
        entries_crc,
    )
}

#[test]
fn u_gpt_header_roundtrip_512() {
    let (header_bytes, _entries) = {
        let entries = GptTable::encode_entries(&sample_entries());
        let crc = crc32(&entries);
        let header = build_header(crc);
        (header.encode(512).unwrap(), entries)
    };
    assert_eq!(header_bytes.len(), 512);
    let parsed = GptHeader::parse(&header_bytes).unwrap();
    assert_eq!(parsed.header_size, 92);
    assert_eq!(parsed.current_lba, 1);
    assert_eq!(parsed.backup_lba, 2047);
    assert_eq!(parsed.first_usable_lba, 34);
    assert_eq!(parsed.last_usable_lba, 1983);
    assert_eq!(parsed.entry_count, 128);
    assert_eq!(parsed.entry_size, 128);
    let reencoded = parsed.encode(512).unwrap();
    assert_eq!(reencoded, header_bytes);
}

#[test]
fn t_gpt_02_header_roundtrip_4096() {
    let entries = GptTable::encode_entries(&sample_entries());
    let header = build_header(crc32(&entries));
    let bytes = header.encode(4096).unwrap();
    assert_eq!(bytes.len(), 4096);
    let parsed = GptHeader::parse(&bytes[0..92]).unwrap();
    assert_eq!(parsed.header_size, 92);
    assert_eq!(parsed.encode(4096).unwrap(), bytes);
    let mut trailing_zero = true;
    for byte in &bytes[92..] {
        if *byte != 0 {
            trailing_zero = false;
        }
    }
    assert!(trailing_zero);
}

fn crc_error_for(damaged: &[u8], size: usize) -> GraftError {
    let mut zeroed = damaged[..size].to_vec();
    zeroed[16..20].copy_from_slice(&[0u8; 4]);
    GraftError::HeaderCrc {
        stored: u32::from_le_bytes([damaged[16], damaged[17], damaged[18], damaged[19]]),
        computed: crc32(&zeroed),
    }
}

fn expected_flip_error(damaged: &[u8], index: usize) -> GraftError {
    match index {
        0..=7 => GraftError::BadSignature,
        8..=11 => GraftError::UnsupportedRevision(u32::from_le_bytes([
            damaged[8],
            damaged[9],
            damaged[10],
            damaged[11],
        ])),
        12..=15 => {
            let size = u32::from_le_bytes([damaged[12], damaged[13], damaged[14], damaged[15]]);
            if (92..=512).contains(&size) {
                crc_error_for(damaged, size as usize)
            } else {
                GraftError::InvalidHeaderSize(size)
            }
        }
        _ => crc_error_for(damaged, 92),
    }
}

#[test]
fn t_gpt_03_crc_rejects_every_single_bit_flip() {
    let entries = GptTable::encode_entries(&sample_entries());
    let bytes = build_header(crc32(&entries)).encode(512).unwrap();
    let mut rejected = 0;
    for index in 0..92usize {
        for bit in 0..8u32 {
            let mut damaged = bytes.clone();
            damaged[index] ^= 1u8 << bit;
            assert_eq!(
                GptHeader::parse(&damaged),
                Err(expected_flip_error(&damaged, index)),
                "byte {index} bit {bit}"
            );
            rejected += 1;
        }
    }
    assert_eq!(rejected, 92 * 8);
}

#[test]
fn t_gpt_04_signature_rejection() {
    let entries = GptTable::encode_entries(&sample_entries());
    let mut bytes = build_header(crc32(&entries)).encode(512).unwrap();
    bytes[0..8].copy_from_slice(b"NOT GPT ");
    assert_eq!(GptHeader::parse(&bytes), Err(GraftError::BadSignature));
}

#[test]
fn t_gpt_05_revision_rejection() {
    let entries = GptTable::encode_entries(&sample_entries());
    let mut bytes = build_header(crc32(&entries)).encode(512).unwrap();
    bytes[8..12].copy_from_slice(&0x0002_0000u32.to_le_bytes());
    assert_eq!(
        GptHeader::parse(&bytes),
        Err(GraftError::UnsupportedRevision(0x0002_0000))
    );
}

fn header_with_size(size: u32) -> Vec<u8> {
    let mut bytes = build_header(0).encode(512).unwrap();
    bytes[12..16].copy_from_slice(&size.to_le_bytes());
    bytes[16..20].copy_from_slice(&0u32.to_le_bytes());
    let end = (size as usize).min(bytes.len());
    let crc = crc32(&bytes[..end]);
    bytes[16..20].copy_from_slice(&crc.to_le_bytes());
    bytes
}

#[test]
fn t_gpt_06_header_size_bounds() {
    for rejected in [91u32, 0, 513] {
        assert_eq!(
            GptHeader::parse(&header_with_size(rejected)),
            Err(GraftError::InvalidHeaderSize(rejected))
        );
    }
    for accepted in [92u32, 93, 512] {
        let parsed = GptHeader::parse(&header_with_size(accepted)).unwrap();
        assert_eq!(parsed.header_size, accepted);
    }
}

#[test]
fn t_gpt_07_truncated_buffer() {
    for length in [0usize, 1, 8, 91] {
        let buffer = vec![0u8; length];
        assert!(matches!(
            GptHeader::parse(&buffer),
            Err(GraftError::TooShort { .. })
        ));
    }
}

#[test]
fn t_gpt_08_entry_array_roundtrip() {
    let names = [
        "Basic data partition",
        "\u{7CFB}\u{7EDF}\u{5206}\u{533A}",
        "\u{0416}\u{0443}\u{0440}\u{043D}\u{0430}\u{043B} \u{03A9}\u{03A3}",
        "",
    ];
    let entries: Vec<GptEntry> = (0..128u64)
        .map(|index| GptEntry {
            type_guid: if index % 2 == 0 {
                BASIC_DATA_TYPE
            } else {
                MSR_TYPE
            },
            unique_guid: Guid::derive(&[9u8; 32], index as u32),
            first_lba: 2048 + index * 1000,
            last_lba: 2048 + index * 1000 + 999,
            attributes: if index % 3 == 0 { u64::MAX } else { index },
            name: names[(index % 4) as usize].to_string(),
        })
        .collect();
    let encoded = GptTable::encode_entries(&entries);
    assert_eq!(encoded.len(), 128 * 128);
    for (index, entry) in entries.iter().enumerate() {
        let name_field = &encoded[index * 128 + 56..index * 128 + 128];
        let used = entry.name.encode_utf16().count() * 2;
        assert!(
            name_field[used..].iter().all(|byte| *byte == 0),
            "entry {index} name padding"
        );
    }
    let header = build_header(crc32(&encoded));
    let table = GptTable::parse(&header.encode(512).unwrap(), &encoded).unwrap();
    assert_eq!(table.entries, entries);
    assert_eq!(GptTable::encode_entries(&table.entries), encoded);
}

#[test]
fn t_gpt_09_entry_name_length() {
    let exact: String = "A".repeat(GPT_NAME_UNITS);
    let mut entry = GptEntry::unused();
    entry.type_guid = BASIC_DATA_TYPE;
    entry.name = exact.clone();
    assert!(entry.encode_checked().is_ok());
    let decoded = GptEntry::decode(&entry.encode_checked().unwrap()).unwrap();
    assert_eq!(decoded.name, exact);

    entry.name = "A".repeat(GPT_NAME_UNITS + 1);
    assert_eq!(
        entry.encode_checked(),
        Err(GraftError::NameTooLong(GPT_NAME_UNITS + 1))
    );
}

#[test]
fn t_gpt_10_entries_crc() {
    let entries = GptTable::encode_entries(&sample_entries());
    let mut entries_bytes = entries.clone();
    entries_bytes[5] ^= 0xFF;
    let header_bytes = build_header(crc32(&entries)).encode(512).unwrap();
    let result = GptTable::parse(&header_bytes, &entries_bytes);
    assert!(matches!(result, Err(GraftError::EntriesCrc { .. })));
}

#[test]
fn t_gpt_11_guid_wire_order() {
    let parsed = Guid::parse("C12A7328-F81F-11D2-BA4B-00A0C93EC93B").unwrap();
    let expected = [
        0x28u8, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9,
        0x3B,
    ];
    assert_eq!(parsed.0, expected);
    assert_eq!(ESP_TYPE.0, expected);
    assert_eq!(
        parsed.to_canonical(),
        [
            0xC1, 0x2A, 0x73, 0x28, 0xF8, 0x1F, 0x11, 0xD2, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E,
            0xC9, 0x3B
        ]
    );
}

#[test]
fn u_gpt_guid_text_forms() {
    let cases = [
        (
            "C12A7328-F81F-11D2-BA4B-00A0C93EC93B",
            "C12A7328-F81F-11D2-BA4B-00A0C93EC93B",
        ),
        (
            "{E3C9E316-0B5C-4DB8-817D-F92DF00215AE}",
            "E3C9E316-0B5C-4DB8-817D-F92DF00215AE",
        ),
        (
            "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7",
            "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7",
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(Guid::parse(input).unwrap().to_upper_string(), expected);
        assert_eq!(
            Guid::parse(expected).unwrap().to_braced_string(),
            format!("{{{expected}}}")
        );
    }
    assert!(Guid::parse("not-a-guid").is_err());
    assert!(Guid::parse("C12A7328F81F11D2BA4B00A0C93EC93B").is_err());
}

#[test]
fn t_gpt_13_usable_bounds() {
    let entries = GptTable::encode_entries(&sample_entries());
    let mut header = build_header(crc32(&entries));
    header.first_usable_lba = 5000;
    header.last_usable_lba = 4000;
    let bytes = header.encode(512).unwrap();
    assert_eq!(
        GptHeader::parse(&bytes),
        Err(GraftError::InvalidBounds {
            first_usable: 5000,
            last_usable: 4000
        })
    );
    let mut beyond = build_header(crc32(&entries));
    beyond.last_usable_lba = 2048;
    let table = GptTable {
        header: beyond,
        entries: sample_entries(),
    };
    assert_eq!(
        table.verify_backup_relationship(2048),
        Err(GraftError::InvalidBounds {
            first_usable: 34,
            last_usable: 2048
        })
    );
}

#[test]
fn t_gpt_14_backup_relationship() {
    let entries = GptTable::encode_entries(&sample_entries());
    let entries_crc = crc32(&entries);
    let device_sectors = 2048u64;
    let primary = GptTable {
        header: build_header(entries_crc),
        entries: sample_entries(),
    };
    assert!(primary.verify_backup_relationship(device_sectors).is_ok());

    let mut wrong = primary.clone();
    wrong.header.backup_lba = 1900;
    assert_eq!(
        wrong.verify_backup_relationship(device_sectors),
        Err(GraftError::BackupMismatch {
            expected: 2047,
            found: 1900
        })
    );

    let backup_header = GptHeader::new(
        2047,
        1,
        34,
        1983,
        primary.header.disk_guid,
        1985,
        entries_crc,
    );
    let backup = GptTable {
        header: backup_header,
        entries: sample_entries(),
    };
    assert!(backup.verify_backup_relationship(device_sectors).is_ok());

    let mut bad_backup = backup.clone();
    bad_backup.header.current_lba = 2046;
    assert_eq!(
        bad_backup.verify_backup_relationship(device_sectors),
        Err(GraftError::BackupMismatch {
            expected: 2047,
            found: 2046
        })
    );
}

#[test]
fn t_gpt_15_protective_mbr() {
    let buffer = Mbr::build_protective();
    assert_eq!(buffer.len(), 512);
    assert_eq!(buffer[510], 0x55);
    assert_eq!(buffer[511], 0xAA);
    let mbr = Mbr::parse(&buffer).unwrap();
    assert!(mbr.is_protective());
    assert_eq!(mbr.entries[0].boot_indicator, 0x00);
    assert_eq!(mbr.entries[0].start_lba, 1);
    assert_eq!(mbr.entries[0].sector_count, u32::MAX);
    assert_eq!(mbr.used_count(), 1);
    assert!(!mbr.has_extended());
}

#[test]
fn u_gpt_mbr_parse_rejects_no_signature() {
    let buffer = vec![0u8; 512];
    assert_eq!(Mbr::parse(&buffer), Err(GraftError::BadSignature));
    assert!(matches!(
        Mbr::parse(&[0u8; 100]),
        Err(GraftError::TooShort { .. })
    ));
}

#[test]
fn u_gpt_crc32_reference_vectors() {
    assert_eq!(crc32(b""), 0x0000_0000);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(
        crc32(b"The quick brown fox jumps over the lazy dog"),
        0x414F_A339
    );
}

fn reseal(bytes: &mut [u8]) {
    let size = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    bytes[16..20].copy_from_slice(&[0u8; 4]);
    let crc = crc32(&bytes[..size]);
    bytes[16..20].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn u_gpt_entry_count_bounds() {
    for rejected in [0u32, 1025, u32::MAX] {
        let mut bytes = build_header(0).encode(512).unwrap();
        bytes[80..84].copy_from_slice(&rejected.to_le_bytes());
        reseal(&mut bytes);
        assert_eq!(
            GptHeader::parse(&bytes),
            Err(GraftError::EntryCountUnsupported(rejected))
        );
    }
    for accepted in [1u32, 128, 1024] {
        let mut bytes = build_header(0).encode(512).unwrap();
        bytes[80..84].copy_from_slice(&accepted.to_le_bytes());
        reseal(&mut bytes);
        assert_eq!(GptHeader::parse(&bytes).unwrap().entry_count, accepted);
    }
}

#[test]
fn u_gpt_entry_size_bounds() {
    for rejected in [0u32, 127, 4097, u32::MAX] {
        let mut bytes = build_header(0).encode(512).unwrap();
        bytes[84..88].copy_from_slice(&rejected.to_le_bytes());
        reseal(&mut bytes);
        assert_eq!(
            GptHeader::parse(&bytes),
            Err(GraftError::EntrySizeUnsupported(rejected))
        );
    }
    for accepted in [128u32, 256, 4096] {
        let mut bytes = build_header(0).encode(512).unwrap();
        bytes[84..88].copy_from_slice(&accepted.to_le_bytes());
        reseal(&mut bytes);
        assert_eq!(GptHeader::parse(&bytes).unwrap().entry_size, accepted);
    }
}

#[test]
fn u_gpt_table_truncated_entries() {
    let entries = GptTable::encode_entries(&sample_entries());
    let header = build_header(crc32(&entries)).encode(512).unwrap();
    assert_eq!(
        GptTable::parse(&header, &entries[..entries.len() - 1]),
        Err(GraftError::TooShort {
            needed: 16384,
            got: 16383
        })
    );
    assert_eq!(
        GptTable::parse(&header, &[]),
        Err(GraftError::TooShort {
            needed: 16384,
            got: 0
        })
    );
    assert_eq!(
        GptTable::decode_entries(&[0u8; 100]),
        Err(GraftError::TooShort {
            needed: 16384,
            got: 100
        })
    );
    assert_eq!(
        GptEntry::decode(&[0u8; 127]),
        Err(GraftError::TooShort {
            needed: 128,
            got: 127
        })
    );
}

#[test]
fn u_gpt_table_stride_follows_header() {
    let used: Vec<GptEntry> = sample_entries();
    let mut buffer = Vec::new();
    for entry in &used {
        let mut slot = entry.encode();
        slot.resize(256, 0);
        buffer.extend_from_slice(&slot);
    }
    let mut header = build_header(crc32(&buffer));
    header.entry_count = used.len() as u32;
    header.entry_size = 256;
    let table = GptTable::parse(&header.encode(512).unwrap(), &buffer).unwrap();
    assert_eq!(table.entries, used);
}

#[test]
fn u_gpt_encode_rejects_mismatched_header() {
    let mut header = build_header(0);
    header.entry_count = 1024;
    let table = GptTable {
        header,
        entries: sample_entries(),
    };
    assert_eq!(
        table.encode(512),
        Err(GraftError::EntryCountUnsupported(1024))
    );
}

fn sweep_entry(index: usize, type_guid: Guid) -> GptEntry {
    GptEntry {
        type_guid,
        unique_guid: Guid::derive(&[3u8; 32], index as u32),
        first_lba: 2048 + index as u64 * 100,
        last_lba: 2048 + index as u64 * 100 + 99,
        attributes: index as u64,
        name: format!("partition {index}"),
    }
}

fn sweep_table(entries: Vec<GptEntry>) -> GptTable {
    let mut slots = entries;
    slots.resize(128, GptEntry::unused());
    GptTable {
        header: build_header(0),
        entries: slots,
    }
}

#[test]
fn u_gpt_sweep_type_guids_counts_and_sector_sizes() {
    let guids = [
        ESP_TYPE,
        MSR_TYPE,
        BASIC_DATA_TYPE,
        graft_core::guid::WINRE_TYPE,
    ];
    for sector_size in [512u32, 4096] {
        for type_guid in guids {
            for count in 1..=8usize {
                let used: Vec<GptEntry> = (0..count).map(|i| sweep_entry(i, type_guid)).collect();
                let table = sweep_table(used.clone());
                let (header_bytes, entry_bytes) = table.encode(sector_size).unwrap();
                assert_eq!(header_bytes.len(), sector_size as usize);
                let parsed = GptTable::parse(&header_bytes, &entry_bytes).unwrap();
                assert_eq!(
                    parsed.used_entries().len(),
                    count,
                    "sector {sector_size} guid {type_guid} count {count}"
                );
                for (slot, entry) in parsed.used_entries() {
                    assert_eq!(entry, used[slot]);
                    assert_eq!(entry.type_guid, type_guid);
                }
                assert!(parsed.entries[count..].iter().all(|e| !e.is_used()));
                assert_eq!(parsed.header.entries_crc, crc32(&entry_bytes));
                assert_eq!(parsed.encode(sector_size).unwrap().0, header_bytes);
            }
        }
    }
}

#[test]
fn u_gpt_sweep_header_padding_by_sector_size() {
    for sector_size in [512u32, 4096] {
        let bytes = build_header(7).encode(sector_size).unwrap();
        assert_eq!(bytes.len(), sector_size as usize);
        assert!(bytes[92..].iter().all(|byte| *byte == 0));
        let parsed = GptHeader::parse(&bytes).unwrap();
        assert_eq!(parsed.encode(sector_size).unwrap(), bytes);
    }
}

#[test]
fn u_gpt_protective_mbr_is_constant_and_parses() {
    let bytes = graft_core::mbr::Mbr::build_protective();
    assert_eq!(bytes, graft_core::mbr::Mbr::build_protective());
    let parsed = graft_core::mbr::Mbr::parse(&bytes).unwrap();
    assert!(parsed.is_protective());
    let entry = parsed.entries[0];
    assert_eq!(entry.start_lba, 1);
    assert_eq!(entry.sector_count, u32::MAX);
    assert!(parsed.entries[1..].iter().all(|e| e.partition_type == 0));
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
fn u_gpt_protective_mbr_matches_windows_vector() {
    let vector = read_vector("protective_mbr.hex");
    assert_eq!(vector.len(), 512);
    let built = Mbr::build_protective();
    for range in [446..450, 450..451, 454..462, 510..512] {
        assert_eq!(
            built[range.clone()],
            vector[range.clone()],
            "bytes {range:?}"
        );
    }
}

#[test]
fn t_gpt_01_header_matches_windows_vector() {
    let vector = read_vector("gpt_header_512.hex");
    let header = GptHeader::new(
        1,
        262143,
        34,
        262110,
        Guid::parse("{7EF2DBAE-F306-4234-964F-D9F3F8012991}").unwrap(),
        2,
        3_397_312_560,
    );
    let encoded = header.encode(512).unwrap();
    assert_eq!(&encoded[16..20], &0xD03D_EE7Du32.to_le_bytes());
    assert_eq!(&encoded[88..92], &0xCA7E_E030u32.to_le_bytes());
    assert_eq!(encoded, vector);
}

#[test]
fn t_gpt_12_guid_text_parity() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/vectors/guid_pairs.txt");
    let text = std::fs::read_to_string(path).unwrap();
    let mut checked = 0;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let (wire_hex, printed) = line.split_once('\t').unwrap();
        let wire: Vec<u8> = (0..16)
            .map(|index| u8::from_str_radix(&wire_hex[index * 2..index * 2 + 2], 16).unwrap())
            .collect();
        let guid = Guid(wire.try_into().unwrap());
        assert_eq!(guid.to_braced_string(), printed, "wire {wire_hex}");
        assert_eq!(Guid::parse(printed).unwrap(), guid);
        checked += 1;
    }
    assert_eq!(checked, 50);
}

fn entry_bytes_with_units(units: &[u16]) -> Vec<u8> {
    let mut entry = sample_entries()[0].clone();
    entry.name = String::new();
    let mut bytes = entry.encode();
    for (index, unit) in units.iter().enumerate() {
        bytes[56 + index * 2..58 + index * 2].copy_from_slice(&unit.to_le_bytes());
    }
    bytes
}

#[test]
fn u_gpt_entry_name_rejects_unpaired_surrogates() {
    for units in [
        vec![0xD800u16],
        vec![0x0041, 0xD83D],
        vec![0xDC00],
        vec![0xDE00, 0xD83D],
    ] {
        assert_eq!(
            GptEntry::decode(&entry_bytes_with_units(&units)),
            Err(GraftError::InvalidName),
            "units {units:?}"
        );
    }
    let paired = GptEntry::decode(&entry_bytes_with_units(&[0xD83D, 0xDE00])).unwrap();
    assert_eq!(paired.name, "\u{1F600}");
    let mut entries = sample_entries();
    entries.truncate(1);
    let mut buffer = GptTable::encode_entries(&entries);
    buffer[56..58].copy_from_slice(&0xD800u16.to_le_bytes());
    let header = build_header(crc32(&buffer)).encode(512).unwrap();
    assert_eq!(
        GptTable::parse(&header, &buffer),
        Err(GraftError::InvalidName)
    );
}

type AcceptFn<'a, T> = dyn Fn(&[u8], &T) -> Result<(), String> + 'a;

fn sweep_bytes<T: PartialEq + std::fmt::Debug>(
    name: &str,
    vector: &[u8],
    window: usize,
    parse: &dyn Fn(&[u8]) -> Result<T, GraftError>,
    accept: &AcceptFn<'_, T>,
) -> usize {
    let mut accepted = 0;
    for length in 0..=vector.len() {
        let bytes = &vector[..length];
        if let Ok(value) = parse(bytes) {
            accepted += 1;
            if let Err(why) = accept(bytes, &value) {
                panic!("{name}: truncated to {length} accepted: {why}");
            }
        }
    }
    for index in 0..window.min(vector.len()) {
        for bit in 0..8u32 {
            let mut damaged = vector.to_vec();
            damaged[index] ^= 1u8 << bit;
            if let Ok(value) = parse(&damaged) {
                accepted += 1;
                if let Err(why) = accept(&damaged, &value) {
                    panic!("{name}: byte {index} bit {bit} accepted: {why}");
                }
            }
        }
    }
    accepted
}

#[test]
fn u_sweep_mbr_parse_protective_vector() {
    let vector = read_vector("protective_mbr.hex");
    let accepted = sweep_bytes(
        "mbr",
        &vector,
        512,
        &|bytes| graft_core::mbr::Mbr::parse(bytes),
        &|bytes, value| {
            if bytes.len() < 512 || bytes[510] != 0x55 || bytes[511] != 0xAA {
                return Err("signature missing".to_string());
            }
            if graft_core::mbr::Mbr::parse(bytes).as_ref() != Ok(value) {
                return Err("second read differs".to_string());
            }
            Ok(())
        },
    );
    assert!(accepted >= 1, "the unmodified vector must be accepted");
}
#[test]
fn u_sweep_gpt_header_parse_vector() {
    let vector = read_vector("gpt_header_512.hex");
    let original = GptHeader::parse(&vector).unwrap();
    let accepted = sweep_bytes(
        "gpt header",
        &vector,
        128,
        &|bytes| GptHeader::parse(bytes),
        &|bytes, value| {
            if bytes.len() < 92 {
                return Err("shorter than a header".to_string());
            }
            if *value != original {
                return Err(format!("value changed to {value:?}"));
            }
            Ok(())
        },
    );
    assert!(accepted >= 1, "the unmodified vector must be accepted");
}
#[test]
fn u_sweep_gpt_decode_entries_vector() {
    let vector = read_vector("gpt_entries_512.hex");
    let accepted = sweep_bytes(
        "gpt entries",
        &vector,
        128,
        &|bytes| GptTable::decode_entries(bytes),
        &|bytes, value| {
            if bytes.len() < 16384 {
                return Err("shorter than the entry array".to_string());
            }
            let again = GptTable::decode_entries(&GptTable::encode_entries(value));
            if again.as_ref() != Ok(value) {
                return Err("re-encode differs".to_string());
            }
            Ok(())
        },
    );
    assert!(accepted >= 1, "the unmodified vector must be accepted");
}
#[test]
fn u_sweep_gpt_table_parse_vectors() {
    let header = read_vector("gpt_header_512.hex");
    let entries = read_vector("gpt_entries_512.hex");
    let original = GptTable::parse(&header, &entries).unwrap();
    let accepted = sweep_bytes(
        "gpt table entries",
        &entries,
        128,
        &|bytes| GptTable::parse(&header, bytes),
        &|bytes, value| {
            if bytes.len() < 16384 {
                return Err("shorter than the entry array".to_string());
            }
            if *value != original {
                return Err("value changed".to_string());
            }
            Ok(())
        },
    );
    assert!(accepted >= 1, "the unmodified vector must be accepted");
}

#[test]
fn u_gpt_guid_derive_matches_independent_blake3() {
    assert_eq!(
        Guid::derive(&[7u8; 32], 0x0102_0304).to_upper_string(),
        "DA6CDE01-9526-8FC8-B3D3-45795F89F82B"
    );
}

#[test]
fn u_gpt_crc32_continue_matches_one_pass() {
    let data = b"123456789";
    for split in 0..=data.len() {
        let (head, tail) = data.split_at(split);
        assert_eq!(
            graft_core::crc32::crc32_continue(crc32(head), tail),
            0xCBF4_3926
        );
    }
}

#[test]
fn u_gpt_header_size_may_fill_the_sector() {
    let mut header = build_header(0);
    header.header_size = 512;
    let bytes = header.encode(512).unwrap();
    assert_eq!(GptHeader::parse(&bytes).unwrap().header_size, 512);
}

#[test]
fn u_gpt_header_keeps_the_reserved_field() {
    let mut header = build_header(0);
    header.reserved = 0x1122_3344;
    let bytes = header.encode(512).unwrap();
    assert_eq!(GptHeader::parse(&bytes).unwrap().reserved, 0x1122_3344);
}

#[test]
fn u_gpt_header_accepts_one_usable_sector() {
    let mut header = build_header(0);
    header.last_usable_lba = header.first_usable_lba;
    let bytes = header.encode(512).unwrap();
    let parsed = GptHeader::parse(&bytes).unwrap();
    assert_eq!(parsed.first_usable_lba, parsed.last_usable_lba);
}

#[test]
fn u_gpt_entry_name_keeps_trailing_space() {
    let mut entry = sample_entries().remove(0);
    entry.name = "data ".to_string();
    assert_eq!(GptEntry::decode(&entry.encode()).unwrap(), entry);
}

#[test]
fn u_gpt_decode_entries_reads_the_last_slot() {
    let mut entries = vec![GptEntry::unused(); 128];
    entries[127] = sample_entries().remove(0);
    let decoded = GptTable::decode_entries(&GptTable::encode_entries(&entries)).unwrap();
    assert_eq!(decoded, entries);
}

#[test]
fn u_gpt_table_parse_ignores_bytes_past_the_array() {
    let entries = sample_entries();
    let mut array = GptTable::encode_entries(&entries);
    let header = build_header(crc32(&array)).encode(512).unwrap();
    array.extend_from_slice(&[0xAA; 512]);
    assert_eq!(GptTable::parse(&header, &array).unwrap().entries.len(), 128);
}

#[test]
fn u_gpt_table_encode_rejects_other_array_sizes() {
    for count in [64, 256] {
        let mut header = build_header(0);
        header.entry_count = count;
        let table = GptTable {
            header,
            entries: sample_entries(),
        };
        assert_eq!(
            table.encode(512),
            Err(GraftError::EntryCountUnsupported(count))
        );
    }
}

#[test]
fn u_gpt_backup_relationship_names_the_wrong_field() {
    let table = |current_lba, backup_lba| {
        let mut header = build_header(0);
        header.current_lba = current_lba;
        header.backup_lba = backup_lba;
        header.first_usable_lba = 34;
        header.last_usable_lba = 966;
        GptTable {
            header,
            entries: Vec::new(),
        }
    };
    for (current, backup) in [(0, 999), (999, 2), (999, 0)] {
        assert_eq!(
            table(current, backup).verify_backup_relationship(1000),
            Err(GraftError::BackupMismatch {
                expected: 1,
                found: backup,
            })
        );
    }
    assert_eq!(table(999, 1).verify_backup_relationship(1000), Ok(()));
}

#[test]
fn u_gpt_mbr_parse_reads_every_field_of_every_entry() {
    let mut sector = [0u8; 512];
    for index in 0..4usize {
        let at = 446 + index * 16;
        let id = index as u32 + 1;
        sector[at] = 0x80;
        sector[at + 4] = 0x07;
        sector[at + 8..at + 12].copy_from_slice(&(0x0102_0300 + id).to_le_bytes());
        sector[at + 12..at + 16].copy_from_slice(&(0x0506_0700 + id).to_le_bytes());
    }
    sector[440..444].copy_from_slice(&0xDEE8_EAB5u32.to_le_bytes());
    sector[510] = 0x55;
    sector[511] = 0xAA;
    let mbr = Mbr::parse(&sector).unwrap();
    assert_eq!(mbr.disk_signature, 0xDEE8_EAB5);
    assert_eq!(mbr.used_count(), 4);
    for (id, entry) in (1u32..).zip(mbr.entries) {
        assert_eq!(entry.boot_indicator, 0x80);
        assert_eq!(entry.partition_type, 0x07);
        assert_eq!(entry.start_lba, 0x0102_0300 + id);
        assert_eq!(entry.sector_count, 0x0506_0700 + id);
    }
}

#[test]
fn u_gpt_mbr_extended_types() {
    for partition_type in 0..=u8::MAX {
        let mut mbr = Mbr::parse(&Mbr::build_protective()).unwrap();
        mbr.entries[2].partition_type = partition_type;
        let extended = [0x05, 0x0F, 0x85].contains(&partition_type);
        assert_eq!(mbr.has_extended(), extended, "{partition_type:#04x}");
    }
}

#[test]
fn u_gpt_protective_mbr_entry_bytes_are_exact() {
    let mut expected = vec![0u8; 512];
    expected[446..462].copy_from_slice(&[
        0x00, 0x00, 0x02, 0x00, 0xEE, 0xFF, 0xFF, 0xFF, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF,
        0xFF,
    ]);
    expected[510] = 0x55;
    expected[511] = 0xAA;
    assert_eq!(Mbr::build_protective(), expected);
}
