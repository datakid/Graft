use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
};
use graft_core::fat32::parse_layout;
use graft_core::guid::{BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::{backup_entries_lba, build_plan, gpt_reserved_sectors, PlanError};
use graft_core::mbr::Mbr;
use graft_core::{GptEntry, GptHeader, GptTable, Guid};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root")
        .join("fixtures")
        .join(name)
}

struct Vector {
    kind: String,
    label: String,
    provenance: String,
    sha256: String,
}

fn load() -> Vec<Vector> {
    let text =
        fs::read_to_string(fixture("reference-vectors.tsv")).expect("reference vector fixture");
    let mut lines = text.lines();
    let header = lines.next().expect("header line");
    let columns: Vec<&str> = header.split('\t').collect();
    assert_eq!(
        columns,
        vec!["kind", "label", "provenance", "sha256"],
        "fixture header changed"
    );
    let mut vectors = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 4, "row `{}` does not have four columns", line);
        vectors.push(Vector {
            kind: fields[0].to_string(),
            label: fields[1].to_string(),
            provenance: fields[2].to_string(),
            sha256: fields[3].to_string(),
        });
    }
    vectors
}

#[test]
fn vector_gate_structure() {
    let vectors = load();
    assert!(
        vectors.len() >= 8,
        "expected at least 8 vector rows, found {}",
        vectors.len()
    );
    let mut kinds: Vec<&str> = vectors.iter().map(|vector| vector.kind.as_str()).collect();
    kinds.sort_unstable();
    let before = kinds.len();
    kinds.dedup();
    assert_eq!(before, kinds.len(), "vector kinds must be unique");
    for vector in &vectors {
        assert!(
            !vector.kind.trim().is_empty(),
            "a vector row has an empty kind"
        );
        assert!(
            !vector.label.trim().is_empty(),
            "{} has an empty label",
            vector.kind
        );
        assert!(
            !vector.provenance.trim().is_empty(),
            "{} has empty provenance",
            vector.kind
        );
        assert!(
            !vector.sha256.trim().is_empty(),
            "{} has empty sha256",
            vector.kind
        );
    }
    let meta = fs::read_to_string(fixture("reference-vectors.meta")).expect("vector meta file");
    assert!(
        meta.contains("pending_expected"),
        "meta must record the expected pending count"
    );
    assert!(
        meta.contains("vectors_locked"),
        "meta must record the lock state"
    );
}

#[test]
fn vector_gate_complete() {
    let vectors = load();
    let pending: Vec<&Vector> = vectors
        .iter()
        .filter(|vector| vector.provenance == "PENDING")
        .collect();
    let labels: Vec<&str> = pending.iter().map(|vector| vector.kind.as_str()).collect();
    assert!(
        pending.is_empty(),
        "{} of {} reference vectors are still uncaptured: {:?}. Capture each one from a real disk with the tool named in docs/CONTINUATION-GUIDE.md Phase 3, then record the tool and version in the provenance column. Do not hand-construct these bytes.",
        pending.len(),
        vectors.len(),
        labels
    );
    let meta = fs::read_to_string(fixture("reference-vectors.meta")).expect("vector meta file");
    assert!(
        meta.contains("vectors_locked\tyes"),
        "meta must record that vectors are locked before this gate opens"
    );
    for vector in &vectors {
        let digest = vector.sha256.trim();
        assert_eq!(
            digest.len(),
            64,
            "{} does not hold a sha256 digest",
            vector.kind
        );
        assert!(
            digest
                .chars()
                .all(|character| character.is_ascii_hexdigit()),
            "{} digest is not hexadecimal",
            vector.kind
        );
        assert_ne!(
            vector.provenance.trim(),
            "PENDING",
            "{} provenance is still pending",
            vector.kind
        );
    }
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_hex(data: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 64];
        for (index, word) in block.chunks(4).enumerate() {
            w[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let mut v = state;
        for index in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let choice = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(SHA256_K[index])
                .wrapping_add(w[index]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let majority = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(majority);
            v[7] = v[6];
            v[6] = v[5];
            v[5] = v[4];
            v[4] = v[3].wrapping_add(t1);
            v[3] = v[2];
            v[2] = v[1];
            v[1] = v[0];
            v[0] = t1.wrapping_add(t2);
        }
        for index in 0..8 {
            state[index] = state[index].wrapping_add(v[index]);
        }
    }
    state.iter().fold(String::new(), |mut text, word| {
        write!(text, "{word:08x}").expect("write to a string");
        text
    })
}

fn vector_bytes(kind: &str) -> Vec<u8> {
    let path = fixture("vectors").join(format!("{kind}.hex"));
    let text =
        fs::read_to_string(&path).unwrap_or_else(|_| panic!("vector file {}", path.display()));
    let digits: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    assert_eq!(
        digits.len() % 2,
        0,
        "{kind} has an odd number of hex digits"
    );
    digits
        .chunks(2)
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16).expect("hex digit");
            let low = (pair[1] as char).to_digit(16).expect("hex digit");
            (high * 16 + low) as u8
        })
        .collect()
}

fn guid(text: &str) -> Guid {
    Guid::parse(text).expect("guid text")
}

#[test]
fn u_vec_sha256_known_answers() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(&[b'a'; 1000]),
        "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
    );
}

#[test]
fn u_vec_every_captured_row_matches_its_recorded_sha256() {
    let mut captured = 0;
    for vector in load() {
        if vector.provenance == "PENDING" {
            continue;
        }
        let bytes = if vector.kind == "guid_pairs" {
            fs::read(fixture("vectors").join("guid_pairs.txt")).expect("guid_pairs.txt")
        } else {
            vector_bytes(&vector.kind)
        };
        assert_eq!(
            sha256_hex(&bytes),
            vector.sha256,
            "{} bytes do not match the recorded digest",
            vector.kind
        );
        captured += 1;
    }
    assert_eq!(captured, 8);
}

#[test]
fn u_vec_windows_gpt_header_512_parses_to_the_recorded_geometry() {
    let bytes = vector_bytes("gpt_header_512");
    assert_eq!(bytes.len(), 512);
    let header = GptHeader::parse(&bytes).expect("windows header parses");
    assert_eq!(header.revision, 0x0001_0000);
    assert_eq!(header.header_size, 92);
    assert_eq!(header.current_lba, 1);
    assert_eq!(header.backup_lba, 262_143);
    assert_eq!(header.first_usable_lba, 34);
    assert_eq!(header.last_usable_lba, 262_110);
    assert_eq!(header.entries_lba, 2);
    assert_eq!(header.entry_count, 128);
    assert_eq!(header.entry_size, 128);
    assert_eq!(header.encode(512).expect("encode"), bytes);
}

#[test]
fn u_vec_windows_gpt_entries_parse_and_reencode_byte_for_byte() {
    let header_bytes = vector_bytes("gpt_header_512");
    let entries_bytes = vector_bytes("gpt_entries_512");
    assert_eq!(entries_bytes.len(), 16384);
    let table = GptTable::parse(&header_bytes, &entries_bytes).expect("table parses");
    let used = table.used_entries();
    assert_eq!(used.len(), 3);
    let esp = &used[0].1;
    assert_eq!(esp.type_guid, guid("C12A7328-F81F-11D2-BA4B-00A0C93EC93B"));
    assert_eq!((esp.first_lba, esp.last_lba), (128, 204_927));
    assert_eq!(esp.name, "EFI system partition");
    let reserved = &used[1].1;
    assert_eq!(
        reserved.type_guid,
        guid("E3C9E316-0B5C-4DB8-817D-F92DF00215AE")
    );
    assert_eq!((reserved.first_lba, reserved.last_lba), (204_928, 237_695));
    assert_eq!(reserved.name, "Microsoft reserved partition");
    let basic = &used[2].1;
    assert_eq!(
        basic.type_guid,
        guid("EBD0A0A2-B9E5-4433-87C0-68B6B72699C7")
    );
    assert_eq!((basic.first_lba, basic.last_lba), (237_696, 262_015));
    assert_eq!(basic.name, "Basic data partition");
    let (encoded_header, encoded_entries) = table.encode(512).expect("encode");
    assert_eq!(encoded_header, header_bytes);
    assert_eq!(encoded_entries, entries_bytes);
    table
        .verify_backup_relationship(262_144)
        .expect("backup relationship");
}

#[test]
fn u_vec_windows_backup_header_mirrors_the_primary() {
    let primary = GptHeader::parse(&vector_bytes("gpt_header_512")).expect("primary");
    let bytes = vector_bytes("backup_header");
    let backup = GptHeader::parse(&bytes).expect("backup parses");
    assert_eq!(backup.current_lba, 262_143);
    assert_eq!(backup.backup_lba, 1);
    assert_eq!(backup.entries_lba, 262_111);
    assert_eq!(backup.disk_guid, primary.disk_guid);
    assert_eq!(backup.entries_crc, primary.entries_crc);
    assert_eq!(backup.first_usable_lba, primary.first_usable_lba);
    assert_eq!(backup.last_usable_lba, primary.last_usable_lba);
    assert_eq!(backup.encode(512).expect("encode"), bytes);
    let table = GptTable {
        header: backup,
        entries: GptTable::decode_entries(&vector_bytes("gpt_entries_512")).expect("entries"),
    };
    table
        .verify_backup_relationship(262_144)
        .expect("backup relationship");
}

#[test]
fn u_vec_sgdisk_gpt_header_4096_parses_and_reencodes_byte_for_byte() {
    let bytes = vector_bytes("gpt_header_4096");
    assert_eq!(bytes.len(), 4096);
    let header = GptHeader::parse(&bytes).expect("4096 header parses");
    assert_eq!(header.current_lba, 1);
    assert_eq!(header.backup_lba, 32_767);
    assert_eq!(header.first_usable_lba, 6);
    assert_eq!(header.last_usable_lba, 32_762);
    assert_eq!(header.entries_lba, 2);
    assert_eq!(header.entry_count, 128);
    assert_eq!(header.entry_size, 128);
    assert_eq!(header.encode(4096).expect("encode"), bytes);
}

#[test]
fn u_vec_sgdisk_utf16_name_decodes_and_reencodes_byte_for_byte() {
    let bytes = vector_bytes("utf16_name");
    assert_eq!(bytes.len(), 128);
    let entry = GptEntry::decode(&bytes).expect("entry decodes");
    assert_eq!(entry.name, "Données Ünïcode 数据");
    assert_eq!(
        entry.type_guid,
        guid("0FC63DAF-8483-4772-8E79-3D69D8477DE4")
    );
    assert_eq!((entry.first_lba, entry.last_lba), (2048, 34_815));
    assert_eq!(entry.encode(), bytes);
}

#[test]
fn u_vec_windows_protective_mbr_parses_as_protective() {
    let bytes = vector_bytes("protective_mbr");
    assert_eq!(bytes.len(), 512);
    let mbr = Mbr::parse(&bytes).expect("mbr parses");
    assert!(mbr.is_protective());
    assert!(!mbr.has_extended());
    assert_eq!(mbr.used_count(), 1);
    assert_eq!(mbr.entries[0].partition_type, 0xEE);
    assert_eq!(mbr.entries[0].start_lba, 1);
    assert_eq!(mbr.entries[0].sector_count, u32::MAX);
}

#[test]
fn u_vec_windows_fat32_boot_sector_parses_to_the_recorded_layout() {
    let bytes = vector_bytes("fat32_esp_boot");
    let mut source: &[u8] = &bytes;
    let layout = parse_layout(&mut source).expect("layout parses");
    assert_eq!(layout.bytes_per_sector, 512);
    assert_eq!(layout.sectors_per_cluster, 2);
    assert_eq!(layout.reserved_sectors, 6654);
    assert_eq!(layout.fat_count, 2);
    assert_eq!(layout.fat_size_sectors, 769);
    assert_eq!(layout.root_cluster, 2);
    assert_eq!(layout.total_sectors, 204_800);
}

#[test]
fn u_vec_guid_text_matches_what_windows_printed_for_the_same_bytes() {
    let header = GptHeader::parse(&vector_bytes("gpt_header_512")).expect("header");
    assert_eq!(
        header.disk_guid.to_braced_string(),
        "{7EF2DBAE-F306-4234-964F-D9F3F8012991}"
    );
    let entries = GptTable::decode_entries(&vector_bytes("gpt_entries_512")).expect("entries");
    let expected = [
        (
            "{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}",
            "{7695e065-7181-46a5-b221-1869e2704817}",
        ),
        (
            "{e3c9e316-0b5c-4db8-817d-f92df00215ae}",
            "{95d6f3b2-73d0-46ed-8d1f-0d7e2ea9d506}",
        ),
        (
            "{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}",
            "{196827ac-1f81-459c-b20d-a378981efcb1}",
        ),
    ];
    for (index, (type_text, unique_text)) in expected.iter().enumerate() {
        assert_eq!(
            entries[index].type_guid.to_braced_string().to_lowercase(),
            *type_text
        );
        assert_eq!(
            entries[index].unique_guid.to_braced_string().to_lowercase(),
            *unique_text
        );
    }
}

#[test]
fn u_vec_fifty_diskpart_disk_guids_match_graft_text_for_the_same_bytes() {
    let text = fs::read_to_string(fixture("vectors").join("guid_pairs.txt")).expect("pairs file");
    let mut seen = std::collections::BTreeSet::new();
    for line in text.lines() {
        let (wire_hex, printed) = line.split_once('\t').expect("tab separated pair");
        assert_eq!(wire_hex.len(), 32);
        let mut wire = [0u8; 16];
        for (index, byte) in wire.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&wire_hex[index * 2..index * 2 + 2], 16).expect("hex");
        }
        let parsed = Guid::from_bytes(wire);
        assert_eq!(parsed.to_braced_string(), printed);
        assert_eq!(Guid::parse(printed).expect("diskpart text parses"), parsed);
        seen.insert(printed.to_string());
    }
    assert_eq!(seen.len(), 50);
}

struct RealLayout {
    total_sectors: u64,
    partitions: Vec<(u32, u64, u64)>,
    head: Vec<u8>,
    tail: Vec<u8>,
}

fn real_layout() -> RealLayout {
    let text = fs::read_to_string(fixture("layouts/runner-system-layout.txt")).unwrap();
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
