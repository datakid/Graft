use graft_core::error::GraftError;
use graft_core::fat32::ByteSource;
use graft_winf::volume_file::{read_fat32_file, BlockSource, BLOCK_BYTES, MAX_FILE_BYTES};
use std::io::{Cursor, Read, Seek, SeekFrom};

const SECTOR: usize = 512;
const DATA_START: usize = 2 * SECTOR;
const END: u32 = 0x0FFF_FFFF;
const PATH: &str = r"EFI\Microsoft\Boot\BCD";

fn cluster_offset(cluster: u32) -> usize {
    DATA_START + (cluster as usize - 2) * SECTOR
}

fn dir_entry(image: &mut [u8], cluster: u32, slot: usize, name: &[u8; 11], first: u32, size: u32) {
    let base = cluster_offset(cluster) + slot * 32;
    image[base..base + 11].copy_from_slice(name);
    image[base + 11] = if size == 0 { 0x10 } else { 0x20 };
    image[base + 26..base + 28].copy_from_slice(&(first as u16).to_le_bytes());
    image[base + 28..base + 32].copy_from_slice(&size.to_le_bytes());
}

fn long_name_entry(image: &mut [u8], cluster: u32, slot: usize, text: &str, short: &[u8; 11]) {
    let mut padded = [0xFFFFu16; 13];
    for (target, unit) in padded.iter_mut().zip(text.encode_utf16().chain([0])) {
        *target = unit;
    }
    let base = cluster_offset(cluster) + slot * 32;
    image[base] = 0x41;
    image[base + 11] = 0x0F;
    image[base + 13] = short
        .iter()
        .fold(0u8, |sum, byte| sum.rotate_right(1).wrapping_add(*byte));
    let positions: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
    for (unit, position) in padded.iter().zip(positions) {
        image[base + position..base + position + 2].copy_from_slice(&unit.to_le_bytes());
    }
}

fn set_fat(image: &mut [u8], cluster: u32, value: u32) {
    let offset = SECTOR + cluster as usize * 4;
    image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn content(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index % 251) as u8).collect()
}

fn image_with_store(size: u32) -> Vec<u8> {
    let mut image = vec![0u8; 17 * BLOCK_BYTES as usize];
    let sectors = (image.len() / SECTOR) as u32;
    image[11..13].copy_from_slice(&(SECTOR as u16).to_le_bytes());
    image[13] = 1;
    image[14..16].copy_from_slice(&1u16.to_le_bytes());
    image[16] = 1;
    image[32..36].copy_from_slice(&sectors.to_le_bytes());
    image[36..40].copy_from_slice(&1u32.to_le_bytes());
    image[44..48].copy_from_slice(&2u32.to_le_bytes());
    image[510] = 0x55;
    image[511] = 0xAA;
    for cluster in 2..6 {
        set_fat(&mut image, cluster, END);
    }
    set_fat(&mut image, 6, 127);
    set_fat(&mut image, 127, 7);
    set_fat(&mut image, 7, END);
    dir_entry(&mut image, 2, 0, b"EFI        ", 3, 0);
    long_name_entry(&mut image, 3, 0, "Microsoft", b"MICROS~1   ");
    dir_entry(&mut image, 3, 1, b"MICROS~1   ", 4, 0);
    dir_entry(&mut image, 4, 0, b"BOOT       ", 5, 0);
    dir_entry(&mut image, 5, 0, b"BCD        ", 6, size);
    let data = content(1200);
    for (part, cluster) in data.chunks(SECTOR).zip([6u32, 127, 7]) {
        let base = cluster_offset(cluster);
        image[base..base + part.len()].copy_from_slice(part);
    }
    image
}

struct RawVolume(Cursor<Vec<u8>>);

impl Read for RawVolume {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let block = BLOCK_BYTES as usize;
        if self.0.position() % BLOCK_BYTES != 0 || buffer.len() % block != 0 {
            return Err(std::io::Error::other("unaligned read"));
        }
        self.0.read(buffer)
    }
}

impl Seek for RawVolume {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(position)
    }
}

fn raw(image: Vec<u8>) -> BlockSource<RawVolume> {
    BlockSource::new(RawVolume(Cursor::new(image)))
}

fn read(image: Vec<u8>, path: &str) -> Result<Vec<u8>, GraftError> {
    read_fat32_file(&mut raw(image), path)
}

#[test]
fn u_volfile_a_fragmented_file_is_read_in_chain_order_to_its_exact_size() {
    assert_eq!(read(image_with_store(1200), PATH), Ok(content(1200)));
}

#[test]
fn u_volfile_a_missing_file_is_an_error_naming_it() {
    assert_eq!(
        read(image_with_store(1200), r"EFI\Microsoft\Boot\none"),
        Err(GraftError::Io(
            r"EFI\Microsoft\Boot\none is not on the volume".to_string()
        ))
    );
}

#[test]
fn u_volfile_a_chain_shorter_than_the_size_is_refused() {
    for (value, reached) in [(END, END), (0, 0), (1, 1), (128, 128)] {
        let mut image = image_with_store(1200);
        set_fat(&mut image, 127, value);
        assert_eq!(
            read(image, PATH),
            Err(GraftError::Fat32Corrupt(format!(
                "file chain reaches cluster {reached}"
            ))),
            "{value}"
        );
    }
}

#[test]
fn u_volfile_the_reserved_high_bits_of_a_fat_entry_are_ignored() {
    let mut image = image_with_store(1200);
    set_fat(&mut image, 6, 0xF000_007F);
    assert_eq!(read(image, PATH), Ok(content(1200)));
}

#[test]
fn u_volfile_a_size_above_the_limit_is_refused_before_reading() {
    let size = MAX_FILE_BYTES as u32 + 1;
    assert_eq!(
        read(image_with_store(size), PATH),
        Err(GraftError::Fat32Corrupt(format!(
            "{PATH} claims {size} bytes"
        )))
    );
}

#[test]
fn u_volfile_a_size_at_the_limit_is_followed_down_the_chain() {
    assert_eq!(
        read(image_with_store(MAX_FILE_BYTES as u32), PATH),
        Err(GraftError::Fat32Corrupt(format!(
            "file chain reaches cluster {END}"
        )))
    );
}

#[test]
fn u_volfile_unaligned_reads_cross_block_boundaries_intact() {
    let data = content(3 * BLOCK_BYTES as usize);
    let mut source = raw(data.clone());
    for (offset, length) in [(0, 1), (4095, 2), (100, 8192), (8192, 4096), (5000, 0)] {
        let mut buffer = vec![0u8; length];
        source.read_into(offset, &mut buffer).expect("read");
        let start = offset as usize;
        assert_eq!(buffer, data[start..start + length], "{offset} {length}");
    }
}

#[test]
fn u_volfile_a_read_past_the_volume_or_past_u64_is_an_error() {
    let mut source = raw(content(BLOCK_BYTES as usize));
    let mut buffer = [0u8; 2];
    assert!(matches!(
        source.read_into(BLOCK_BYTES - 1, &mut buffer),
        Err(GraftError::Io(_))
    ));
    assert_eq!(
        source.read_into(u64::MAX - 1, &mut buffer),
        Err(GraftError::ShortRead { wanted: 2, got: 0 })
    );
}
