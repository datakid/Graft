use graft_core::fat32::{
    find_boot_loader, find_path, parse_layout, read_file, ByteSource, FoundFile,
};
use graft_core::GraftError;

const SECTOR: usize = 512;
const CLUSTER: usize = 512;
const DATA_START: usize = 1024;

fn put_boot_sector(image: &mut [u8], fat_sectors: u32) {
    image[0] = 0xEB;
    image[1] = 0x58;
    image[2] = 0x90;
    image[11..13].copy_from_slice(&512u16.to_le_bytes());
    image[13] = 1;
    image[14..16].copy_from_slice(&1u16.to_le_bytes());
    image[16] = 1;
    image[17..19].copy_from_slice(&0u16.to_le_bytes());
    image[19..21].copy_from_slice(&0u16.to_le_bytes());
    image[21] = 0xF8;
    image[22..24].copy_from_slice(&0u16.to_le_bytes());
    image[24..26].copy_from_slice(&32u16.to_le_bytes());
    image[26..28].copy_from_slice(&64u16.to_le_bytes());
    let total_clusters = 16u32;
    let total_sectors = 1 + fat_sectors + total_clusters;
    image[32..36].copy_from_slice(&total_sectors.to_le_bytes());
    image[36..40].copy_from_slice(&fat_sectors.to_le_bytes());
    image[44..48].copy_from_slice(&2u32.to_le_bytes());
    image[48..50].copy_from_slice(&0u16.to_le_bytes());
    image[50..52].copy_from_slice(&0u16.to_le_bytes());
    image[510] = 0x55;
    image[511] = 0xAA;
}

fn write_fat_entry(image: &mut [u8], cluster: u32, value: u32) {
    let offset = SECTOR + cluster as usize * 4;
    image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn cluster_offset(cluster: u32) -> usize {
    DATA_START + (cluster as usize - 2) * CLUSTER
}

fn write_dir_entry(
    image: &mut [u8],
    cluster: u32,
    slot: usize,
    name: &[u8; 11],
    attributes: u8,
    first: u32,
    size: u32,
) {
    let base = cluster_offset(cluster) + slot * 32;
    image[base..base + 11].copy_from_slice(name);
    image[base + 11] = attributes;
    image[base + 20..base + 22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    image[base + 26..base + 28].copy_from_slice(&((first & 0xFFFF) as u16).to_le_bytes());
    image[base + 28..base + 32].copy_from_slice(&size.to_le_bytes());
}

fn short_name_checksum(name: &[u8; 11]) -> u8 {
    let mut sum = 0u8;
    for byte in name {
        sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(*byte);
    }
    sum
}

fn write_long_name_entry(
    image: &mut [u8],
    cluster: u32,
    slot: usize,
    text: &str,
    short: &[u8; 11],
) {
    let units: Vec<u16> = text.encode_utf16().collect();
    assert!(units.len() <= 13);
    let mut padded = [0xFFFFu16; 13];
    padded[..units.len()].copy_from_slice(&units);
    if units.len() < 13 {
        padded[units.len()] = 0;
    }
    let base = cluster_offset(cluster) + slot * 32;
    image[base] = 0x41;
    image[base + 11] = 0x0F;
    image[base + 12] = 0;
    image[base + 13] = short_name_checksum(short);
    image[base + 26..base + 28].copy_from_slice(&0u16.to_le_bytes());
    let positions: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
    for (unit, position) in padded.iter().zip(positions) {
        image[base + position..base + position + 2].copy_from_slice(&unit.to_le_bytes());
    }
}

fn image_with_loader() -> Vec<u8> {
    let mut image = vec![0u8; DATA_START + 16 * CLUSTER];
    put_boot_sector(&mut image, 1);

    write_fat_entry(&mut image, 0, 0x0FFF_FFF8);
    write_fat_entry(&mut image, 1, 0x0FFF_FFFF);
    for cluster in 2..7u32 {
        write_fat_entry(&mut image, cluster, 0x0FFF_FFFF);
    }

    write_dir_entry(&mut image, 2, 0, b"EFI        ", 0x10, 3, 0);
    write_dir_entry(&mut image, 2, 1, b"README  TXT", 0x20, 9, 4);
    image[cluster_offset(2) + 64] = 0x00;

    write_long_name_entry(&mut image, 3, 0, "Microsoft", b"MICROS~1   ");
    write_dir_entry(&mut image, 3, 1, b"MICROS~1   ", 0x10, 4, 0);
    write_dir_entry(&mut image, 3, 2, b".          ", 0x10, 3, 0);
    write_dir_entry(&mut image, 3, 3, b"..         ", 0x10, 2, 0);
    image[cluster_offset(3) + 128] = 0x00;

    write_dir_entry(&mut image, 4, 0, b"BOOT       ", 0x10, 5, 0);
    image[cluster_offset(4) + 32] = 0x00;

    write_dir_entry(&mut image, 5, 0, b"BOOTMGFWEFI", 0x20, 6, 1234);
    image[cluster_offset(5) + 32] = 0x00;

    let payload = cluster_offset(6);
    for index in 0..64 {
        image[payload + index] = 0xA5;
    }
    image
}

#[test]
fn u_fat_layout_parsed() {
    let image = image_with_loader();
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert_eq!(layout.bytes_per_sector, 512);
    assert_eq!(layout.sectors_per_cluster, 1);
    assert_eq!(layout.reserved_sectors, 1);
    assert_eq!(layout.fat_count, 1);
    assert_eq!(layout.fat_size_sectors, 1);
    assert_eq!(layout.root_cluster, 2);
    assert_eq!(layout.cluster_bytes(), 512);
    assert_eq!(layout.data_start_sector(), 2);
    assert_eq!(layout.cluster_offset(2), 1024);
    assert_eq!(layout.cluster_offset(6), 1024 + 4 * 512);
}

#[test]
fn u_fat_boot_loader_found() {
    let image = image_with_loader();
    let mut source: &[u8] = &image;
    let found = find_boot_loader(&mut source)
        .unwrap()
        .expect("loader must be found");
    assert_eq!(found.size_bytes, 1234);
    assert_eq!(found.first_cluster, 6);
    assert_eq!(found.short_name, "BOOTMGFW.EFI");
}

#[test]
fn u_fat_missing_loader_returns_none() {
    let mut image = image_with_loader();
    write_dir_entry(&mut image, 5, 0, b"OTHER   BIN", 0x20, 6, 40);
    let mut source: &[u8] = &image;
    assert_eq!(find_boot_loader(&mut source).unwrap(), None);
}

#[test]
fn u_fat_bad_signature_rejected() {
    let mut image = image_with_loader();
    image[510] = 0x00;
    let mut source: &[u8] = &image;
    assert_eq!(parse_layout(&mut source), Err(GraftError::BadSignature));
}

#[test]
fn u_fat_truncated_image_rejected() {
    let image = vec![0u8; 100];
    let mut source: &[u8] = &image;
    assert!(matches!(
        parse_layout(&mut source),
        Err(GraftError::TooShort { .. })
    ));
}

#[test]
fn u_fat_zero_geometry_rejected() {
    let mut image = image_with_loader();
    image[13] = 0;
    let mut source: &[u8] = &image;
    assert!(parse_layout(&mut source).is_err());

    let mut image = image_with_loader();
    image[16] = 0;
    let mut source: &[u8] = &image;
    assert!(parse_layout(&mut source).is_err());

    let mut image = image_with_loader();
    image[44..48].copy_from_slice(&0u32.to_le_bytes());
    let mut source: &[u8] = &image;
    assert!(parse_layout(&mut source).is_err());
}

#[test]
fn u_fat_unsupported_sector_size_rejected() {
    let mut image = image_with_loader();
    image[11..13].copy_from_slice(&777u16.to_le_bytes());
    let mut source: &[u8] = &image;
    assert!(matches!(
        parse_layout(&mut source),
        Err(GraftError::SectorSizeUnsupported(777))
    ));
}

#[test]
fn u_fat_reads_past_end_are_errors() {
    let image = image_with_loader();
    let mut source: &[u8] = &image;
    let mut buffer = vec![0u8; 32];
    assert_eq!(
        source.read_into(image.len() as u64 - 4, &mut buffer),
        Err(GraftError::ShortRead { wanted: 32, got: 4 })
    );
    assert_eq!(
        source.read_vec(image.len() as u64, 512),
        Err(GraftError::ShortRead {
            wanted: 512,
            got: 0
        })
    );
}

#[test]
fn u_fat_cache_of_paths_is_exact() {
    let image = image_with_loader();
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert!(find_path(&mut source, &layout, "EFI").unwrap().is_some());
    assert!(find_path(&mut source, &layout, "EFI\\Microsoft")
        .unwrap()
        .is_some());
    assert!(find_path(&mut source, &layout, "EFI\\Microsoft\\Boot")
        .unwrap()
        .is_some());
    assert!(
        find_path(&mut source, &layout, "EFI\\Microsoft\\Boot\\bootmgfw.efi")
            .unwrap()
            .is_some()
    );
    assert!(
        find_path(&mut source, &layout, "EFI\\Microsoft\\Boot\\absent.efi")
            .unwrap()
            .is_none()
    );
    assert!(find_path(&mut source, &layout, "Microsoft")
        .unwrap()
        .is_none());
    assert!(find_path(&mut source, &layout, "").unwrap().is_none());
}

#[test]
fn u_fat_file_is_not_a_directory() {
    let image = image_with_loader();
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert!(find_path(&mut source, &layout, "README.TXT")
        .unwrap()
        .is_some());
    assert!(find_path(&mut source, &layout, "EFI\\bootmgfw.efi")
        .unwrap()
        .is_none());
}

#[test]
fn u_fat_cluster_chain_followed() {
    let mut image = image_with_loader();
    write_dir_entry(&mut image, 5, 0, b"NOTIT   EFI", 0x20, 6, 40);
    for slot in 1..CLUSTER / 32 {
        write_dir_entry(&mut image, 5, slot, b"FILLER  BIN", 0x20, 8, 1);
    }
    write_fat_entry(&mut image, 5, 7);
    write_fat_entry(&mut image, 7, 0x0FFF_FFFF);
    write_dir_entry(&mut image, 7, 0, b"BOOTMGFWEFI", 0x20, 6, 88);
    image[cluster_offset(7) + 32] = 0x00;
    let mut source: &[u8] = &image;
    let found = find_boot_loader(&mut source)
        .unwrap()
        .expect("second cluster must be scanned");
    assert_eq!(found.size_bytes, 88);
}

#[test]
fn u_fat_vec_byte_source_matches_slice() {
    let image = image_with_loader();
    let mut owned = image.clone();
    let mut borrowed: &[u8] = &image;
    let from_vec = find_boot_loader(&mut owned).unwrap();
    let from_slice = find_boot_loader(&mut borrowed).unwrap();
    assert_eq!(from_vec, from_slice);
}

#[test]
fn u_fat_chain_loop_rejected() {
    let mut image = image_with_loader();
    write_fat_entry(&mut image, 2, 2);
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert_eq!(
        find_path(&mut source, &layout, "EFI"),
        Err(GraftError::Fat32Corrupt(
            "cluster chain loops at 2".to_string()
        ))
    );
}

#[test]
fn u_fat_cluster_outside_fat_rejected() {
    let mut image = image_with_loader();
    write_fat_entry(&mut image, 2, 0x0FFF_FFF0);
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert_eq!(
        find_path(&mut source, &layout, "EFI"),
        Err(GraftError::Fat32Corrupt(format!(
            "cluster {} outside the FAT",
            0x0FFF_FFF0u32
        )))
    );
}

type GeometryCase = (&'static str, Box<dyn Fn(&mut Vec<u8>)>, GraftError);

#[test]
fn u_fat_geometry_classes_rejected() {
    let cases: [GeometryCase; 8] = [
        (
            "zero sectors per cluster",
            Box::new(|image| image[13] = 0),
            GraftError::Fat32Corrupt("sectors per cluster 0".to_string()),
        ),
        (
            "sectors per cluster not a power of two",
            Box::new(|image| image[13] = 3),
            GraftError::Fat32Corrupt("sectors per cluster 3".to_string()),
        ),
        (
            "zero reserved sectors",
            Box::new(|image| image[14..16].copy_from_slice(&0u16.to_le_bytes())),
            GraftError::Fat32Corrupt("reserved, FAT count or FAT size is zero".to_string()),
        ),
        (
            "zero FAT count",
            Box::new(|image| image[16] = 0),
            GraftError::Fat32Corrupt("reserved, FAT count or FAT size is zero".to_string()),
        ),
        (
            "zero FAT size",
            Box::new(|image| image[36..40].copy_from_slice(&0u32.to_le_bytes())),
            GraftError::Fat32Corrupt("reserved, FAT count or FAT size is zero".to_string()),
        ),
        (
            "root cluster below 2",
            Box::new(|image| image[44..48].copy_from_slice(&1u32.to_le_bytes())),
            GraftError::Fat32Corrupt("root cluster 1".to_string()),
        ),
        (
            "FAT region beyond the volume",
            Box::new(|image| image[36..40].copy_from_slice(&1_000_000u32.to_le_bytes())),
            GraftError::Fat32Corrupt(
                "FAT region and first cluster do not fit in the volume".to_string(),
            ),
        ),
        (
            "unsupported sector size",
            Box::new(|image| image[11..13].copy_from_slice(&1000u16.to_le_bytes())),
            GraftError::SectorSizeUnsupported(1000),
        ),
    ];
    for (label, patch, expected) in cases {
        let mut image = image_with_loader();
        patch(&mut image);
        let mut source: &[u8] = &image;
        assert_eq!(parse_layout(&mut source), Err(expected), "{label}");
    }
    let mut unsigned = image_with_loader();
    unsigned[510] = 0;
    let mut source: &[u8] = &unsigned;
    assert_eq!(parse_layout(&mut source), Err(GraftError::BadSignature));
    let short = vec![0u8; 100];
    let mut source: &[u8] = &short;
    assert_eq!(
        parse_layout(&mut source),
        Err(GraftError::TooShort {
            needed: 512,
            got: 100
        })
    );
}

#[test]
fn u_fat_truncated_image_reports_short_read() {
    let mut image = image_with_loader();
    image.truncate(DATA_START + 100);
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert_eq!(
        find_path(&mut source, &layout, "EFI"),
        Err(GraftError::ShortRead {
            wanted: 512,
            got: 100
        })
    );
    image.truncate(600);
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert_eq!(
        find_path(&mut source, &layout, "EFI"),
        Err(GraftError::ShortRead {
            wanted: 512,
            got: 0
        })
    );
}

#[test]
fn u_fat_long_name_checksum_mismatch_ignored() {
    let mut image = image_with_loader();
    image[cluster_offset(3) + 13] ^= 0xFF;
    let mut source: &[u8] = &image;
    let layout = parse_layout(&mut source).unwrap();
    assert!(find_path(&mut source, &layout, "EFI\\Microsoft")
        .unwrap()
        .is_none());
    assert!(find_path(&mut source, &layout, "EFI\\MICROS~1")
        .unwrap()
        .is_some());
}

#[cfg(feature = "live-fat")]
mod live_fat {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn run(program: &str, args: &[&str]) {
        let status = Command::new(program)
            .args(args)
            .env("MTOOLS_SKIP_CHECK", "1")
            .status()
            .unwrap_or_else(|error| panic!("{program} did not start: {error}"));
        assert!(status.success(), "{program} {args:?} failed");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("graft-live-fat-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn path_str(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    fn payload() -> Vec<u8> {
        (0..3000u32).map(|index| (index % 251) as u8).collect()
    }

    fn build_esp(dir: &Path, filler_files: usize) -> PathBuf {
        let image = dir.join("esp.img");
        run(
            "mkfs.fat",
            &[
                "-F",
                "32",
                "-s",
                "1",
                "-n",
                "ESP",
                "-C",
                path_str(&image),
                "65536",
            ],
        );
        let target = path_str(&image).to_string();
        for directory in ["::/EFI", "::/EFI/Microsoft", "::/EFI/Microsoft/Boot"] {
            run("mmd", &["-i", &target, directory]);
        }
        for index in 0..filler_files {
            let name = format!("filler_number_{index:04}.dat");
            let file = dir.join(&name);
            fs::write(&file, b"x").unwrap();
            run(
                "mcopy",
                &[
                    "-i",
                    &target,
                    path_str(&file),
                    &format!("::/EFI/Microsoft/Boot/{name}"),
                ],
            );
        }
        let loader = dir.join("bootmgfw.efi");
        fs::write(&loader, payload()).unwrap();
        run(
            "mcopy",
            &[
                "-i",
                &target,
                path_str(&loader),
                "::/EFI/Microsoft/Boot/bootmgfw.efi",
            ],
        );
        image
    }

    #[test]
    fn u_fat_live_mcopy_esp_reads_loader() {
        let dir = scratch("plain");
        let image = build_esp(&dir, 0);
        let data = fs::read(&image).unwrap();
        let mut source: &[u8] = &data;
        let found = find_boot_loader(&mut source).unwrap().expect("loader");
        assert_eq!(found.size_bytes, 3000);
        assert!(found.short_name.eq_ignore_ascii_case("BOOTMGFW.EFI"));
        let layout = parse_layout(&mut source).unwrap();
        let content = source
            .read_vec(layout.cluster_offset(found.first_cluster), 3000)
            .unwrap();
        assert_eq!(content, payload());
        assert!(find_path(&mut source, &layout, "efi\\microsoft\\boot")
            .unwrap()
            .is_some());
        assert!(
            find_path(&mut source, &layout, "EFI\\Microsoft\\Boot\\missing.efi")
                .unwrap()
                .is_none()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn u_fat_live_mcopy_esp_directory_spans_clusters() {
        let dir = scratch("chain");
        let image = build_esp(&dir, 60);
        let data = fs::read(&image).unwrap();
        let mut source: &[u8] = &data;
        let found = find_boot_loader(&mut source).unwrap().expect("loader");
        assert_eq!(found.size_bytes, 3000);
        let layout = parse_layout(&mut source).unwrap();
        assert!(find_path(
            &mut source,
            &layout,
            "EFI\\Microsoft\\Boot\\filler_number_0059.dat"
        )
        .unwrap()
        .is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn u_fat_total_sectors_boundary() {
    let fit = || {
        GraftError::Fat32Corrupt(
            "FAT region and first cluster do not fit in the volume".to_string(),
        )
    };
    let cases: [(u32, Result<(), GraftError>); 5] = [
        (
            0,
            Err(GraftError::Fat32Corrupt(
                "total sectors is zero".to_string(),
            )),
        ),
        (2, Err(fit())),
        (3, Ok(())),
        (4, Ok(())),
        (17, Ok(())),
    ];
    for (total, expected) in cases {
        let mut image = image_with_loader();
        image[32..36].copy_from_slice(&total.to_le_bytes());
        let mut source: &[u8] = &image;
        assert_eq!(
            parse_layout(&mut source).map(|_| ()),
            expected,
            "total sectors {total}"
        );
    }
}

#[test]
fn u_sweep_fat32_parse_layout_vector() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/vectors/fat32_esp_boot.hex");
    let text = std::fs::read_to_string(path).unwrap();
    let digits: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let vector: Vec<u8> = (0..digits.len() / 2)
        .map(|index| u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).unwrap())
        .collect();
    assert_eq!(vector.len(), 512);
    let mut accepted = 0;
    let mut check = |bytes: &[u8], why: &str| {
        let mut source: &[u8] = bytes;
        if let Ok(layout) = parse_layout(&mut source) {
            accepted += 1;
            assert!(bytes.len() >= 512, "{why}: short image accepted");
            assert!(
                matches!(layout.bytes_per_sector, 512 | 1024 | 2048 | 4096),
                "{why}"
            );
            assert!(layout.sectors_per_cluster.is_power_of_two(), "{why}");
            assert!(layout.root_cluster >= 2, "{why}");
            assert!(layout.total_sectors > 0, "{why}");
            for cluster in [0u32, 1, 2, u32::MAX] {
                let _ = layout.fat_offset(cluster);
                let _ = layout.cluster_offset(cluster);
            }
            let mut again: &[u8] = bytes;
            assert_eq!(parse_layout(&mut again).unwrap(), layout, "{why}");
        }
    };
    for length in 0..=vector.len() {
        check(&vector[..length], &format!("truncated to {length}"));
    }
    for index in 0..128 {
        for bit in 0..8u32 {
            let mut damaged = vector.clone();
            damaged[index] ^= 1u8 << bit;
            check(&damaged, &format!("byte {index} bit {bit}"));
        }
    }
    assert!(accepted >= 1, "the unmodified boot sector must be accepted");
}

fn file(first_cluster: u32, size_bytes: u32) -> FoundFile {
    FoundFile {
        long_name: "BCD".to_string(),
        short_name: "BCD".to_string(),
        first_cluster,
        size_bytes,
    }
}

fn chain_image(links: &[(u32, u32)]) -> Vec<u8> {
    let mut image = vec![0u8; DATA_START + 16 * CLUSTER];
    put_boot_sector(&mut image, 1);
    for &(cluster, value) in links {
        write_fat_entry(&mut image, cluster, value);
    }
    for cluster in 2..18u32 {
        let start = cluster_offset(cluster);
        for (index, byte) in image[start..start + CLUSTER].iter_mut().enumerate() {
            *byte = (cluster as usize * 31 + index) as u8;
        }
    }
    image
}

fn cluster_bytes_of(image: &[u8], cluster: u32) -> &[u8] {
    &image[cluster_offset(cluster)..cluster_offset(cluster) + CLUSTER]
}

fn read(image: &[u8], target: &FoundFile, max_bytes: u64) -> Result<Vec<u8>, GraftError> {
    let mut source = image;
    let layout = parse_layout(&mut source).unwrap();
    read_file(&mut source, &layout, target, max_bytes)
}

fn refusal(image: &[u8], target: &FoundFile) -> String {
    match read(image, target, 1 << 20) {
        Err(GraftError::Fat32Corrupt(message)) => message,
        other => panic!("expected Fat32Corrupt, got {other:?}"),
    }
}

const END: u32 = 0x0FFF_FFFF;

#[test]
fn u_fat_read_file_zero_bytes() {
    let image = chain_image(&[]);
    assert_eq!(read(&image, &file(0, 0), 0), Ok(Vec::new()));
}

#[test]
fn u_fat_read_file_one_cluster() {
    let image = chain_image(&[(5, END)]);
    assert_eq!(
        read(&image, &file(5, 100), 100).unwrap(),
        &cluster_bytes_of(&image, 5)[..100]
    );
}

#[test]
fn u_fat_read_file_follows_a_non_contiguous_chain() {
    let image = chain_image(&[(9, 4), (4, 17), (17, 0x0FFF_FFF8)]);
    let data = read(&image, &file(9, 1030), 4096).unwrap();
    let mut expected = cluster_bytes_of(&image, 9).to_vec();
    expected.extend_from_slice(cluster_bytes_of(&image, 4));
    expected.extend_from_slice(&cluster_bytes_of(&image, 17)[..6]);
    assert_eq!(data, expected);
}

#[test]
fn u_fat_read_file_cluster_boundary() {
    let image = chain_image(&[(2, 3), (3, END)]);
    let one = read(&image, &file(2, 512), 4096).unwrap();
    assert_eq!(one, cluster_bytes_of(&image, 2));
    let two = read(&image, &file(2, 513), 4096).unwrap();
    assert_eq!(two.len(), 513);
    assert_eq!(two[512], cluster_bytes_of(&image, 3)[0]);
    assert_eq!(read(&image, &file(2, 1024), 4096).unwrap().len(), 1024);
    assert_eq!(
        refusal(&image, &file(2, 1025)),
        "cluster chain ends after 2 of 3 clusters"
    );
}

#[test]
fn u_fat_read_file_ignores_clusters_past_the_size() {
    let image = chain_image(&[(2, 3), (3, END)]);
    assert_eq!(
        read(&image, &file(2, 10), 10).unwrap(),
        &cluster_bytes_of(&image, 2)[..10]
    );
}

#[test]
fn u_fat_read_file_limit_is_checked_first() {
    let image = chain_image(&[(5, END)]);
    assert_eq!(read(&image, &file(5, 100), 100).unwrap().len(), 100);
    assert_eq!(
        read(&image, &file(0, u32::MAX), 99),
        Err(GraftError::Fat32Corrupt(
            "file size 4294967295 is over the limit 99".to_string()
        ))
    );
}

#[test]
fn u_fat_read_file_cluster_outside_the_volume() {
    let image = chain_image(&[(17, END)]);
    assert_eq!(read(&image, &file(17, 1), 1).unwrap().len(), 1);
    for first in [0, 1, 18] {
        assert_eq!(
            refusal(&image, &file(first, 1)),
            format!("cluster {first} outside the volume")
        );
    }
    let image = chain_image(&[(2, 18)]);
    assert_eq!(
        refusal(&image, &file(2, 1)),
        "cluster 18 outside the volume"
    );
}

#[test]
fn u_fat_read_file_faulty_fat_entries() {
    for (value, fault) in [
        (0, "free"),
        (1, "reserved"),
        (0x0FFF_FFF0, "reserved"),
        (0x0FFF_FFF6, "reserved"),
        (0x0FFF_FFF7, "bad"),
    ] {
        let image = chain_image(&[(2, 3), (3, value)]);
        for size in [1, 1024] {
            assert_eq!(
                refusal(&image, &file(2, size)),
                format!("{fault} FAT entry in the chain at cluster 3")
            );
        }
    }
}

#[test]
fn u_fat_read_file_chain_loop() {
    for links in [&[(2, 2)][..], &[(2, 3), (3, 2)][..]] {
        let image = chain_image(links);
        assert_eq!(refusal(&image, &file(2, 1)), "cluster chain loops at 2");
    }
}

#[test]
fn u_fat_read_file_truncated_volume() {
    let mut image = chain_image(&[(17, END)]);
    image.truncate(cluster_offset(17) + 10);
    assert_eq!(read(&image, &file(17, 10), 10).unwrap().len(), 10);
    assert!(matches!(
        read(&image, &file(17, 11), 11),
        Err(GraftError::ShortRead { .. })
    ));
}

#[test]
fn u_fat_read_file_after_find_path() {
    let mut image = image_with_loader();
    write_fat_entry(&mut image, 9, END);
    let start = cluster_offset(9);
    image[start..start + 4].copy_from_slice(b"text");
    let mut source = image.as_slice();
    let layout = parse_layout(&mut source).unwrap();
    let found = find_path(&mut source, &layout, "README.TXT")
        .unwrap()
        .unwrap();
    assert_eq!(
        read_file(&mut source, &layout, &found, 16).unwrap(),
        b"text"
    );
}

#[test]
fn u_fat_read_file_longer_than_the_directory_walk_limit() {
    let clusters = 9000u32;
    let fat_sectors = 71u32;
    let data_start = SECTOR * (1 + fat_sectors as usize);
    let mut image = vec![0u8; data_start + clusters as usize * CLUSTER];
    put_boot_sector(&mut image, fat_sectors);
    image[32..36].copy_from_slice(&(1 + fat_sectors + clusters).to_le_bytes());
    for cluster in 2..clusters + 1 {
        write_fat_entry(&mut image, cluster, cluster + 1);
    }
    write_fat_entry(&mut image, clusters + 1, END);
    let size = clusters * CLUSTER as u32;
    assert_eq!(
        read(&image, &file(2, size), u64::from(size)).unwrap().len(),
        size as usize
    );
}

#[test]
fn u_fat_read_file_zero_cluster_size() {
    let image = chain_image(&[(2, END)]);
    let mut source = image.as_slice();
    let mut layout = parse_layout(&mut source).unwrap();
    layout.sectors_per_cluster = 0;
    assert_eq!(
        read_file(&mut source, &layout, &file(2, 1), 1),
        Err(GraftError::Fat32Corrupt("cluster size is zero".to_string()))
    );
}

#[test]
fn u_fat_read_file_does_not_read_clusters_past_the_size() {
    let mut image = chain_image(&[(2, 17), (17, END)]);
    image.truncate(cluster_offset(3));
    assert_eq!(read(&image, &file(2, 10), 10).unwrap().len(), 10);
}

#[test]
fn u_fat_read_file_one_byte_over_the_limit() {
    let image = chain_image(&[(5, END)]);
    assert_eq!(
        read(&image, &file(5, 101), 100),
        Err(GraftError::Fat32Corrupt(
            "file size 101 is over the limit 100".to_string()
        ))
    );
}
