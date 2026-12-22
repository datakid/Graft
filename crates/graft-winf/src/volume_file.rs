use graft_core::error::GraftError;
use graft_core::fat32::{find_path, parse_layout, ByteSource, Fat32Layout};
use std::io::{Read, Seek, SeekFrom};

pub const BLOCK_BYTES: u64 = 4096;
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

const FAT_ENTRY_MASK: u32 = 0x0FFF_FFFF;

pub struct BlockSource<R> {
    inner: R,
}

impl<R: Read + Seek> BlockSource<R> {
    pub fn new(inner: R) -> BlockSource<R> {
        BlockSource { inner }
    }
}

impl<R: Read + Seek> ByteSource for BlockSource<R> {
    fn total_len(&self) -> u64 {
        u64::MAX
    }

    fn read_into(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), GraftError> {
        let wanted = buffer.len() as u64;
        let start = offset - offset % BLOCK_BYTES;
        let end = offset
            .checked_add(wanted)
            .and_then(|end| end.checked_next_multiple_of(BLOCK_BYTES))
            .ok_or(GraftError::ShortRead { wanted, got: 0 })?;
        let mut block = vec![0u8; (end - start) as usize];
        self.inner
            .seek(SeekFrom::Start(start))
            .and_then(|_| self.inner.read_exact(&mut block))
            .map_err(|error| GraftError::Io(error.to_string()))?;
        let skip = (offset - start) as usize;
        buffer.copy_from_slice(&block[skip..skip + buffer.len()]);
        Ok(())
    }
}

fn following_cluster(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    cluster: u32,
) -> Result<u32, GraftError> {
    let entries = layout.fat_size_sectors as u64 * layout.bytes_per_sector as u64 / 4;
    if cluster < 2 || cluster as u64 >= entries {
        return Err(GraftError::Fat32Corrupt(format!(
            "file chain reaches cluster {cluster}"
        )));
    }
    let entry = source.read_vec(layout.fat_offset(cluster), 4)?;
    Ok(u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) & FAT_ENTRY_MASK)
}

pub fn read_fat32_file(source: &mut dyn ByteSource, relative: &str) -> Result<Vec<u8>, GraftError> {
    let layout = parse_layout(&mut *source)?;
    let file = find_path(&mut *source, &layout, relative)?
        .ok_or_else(|| GraftError::Io(format!("{relative} is not on the volume")))?;
    let size = u64::from(file.size_bytes);
    if size > MAX_FILE_BYTES {
        return Err(GraftError::Fat32Corrupt(format!(
            "{relative} claims {size} bytes"
        )));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    let mut cluster = file.first_cluster;
    while (bytes.len() as u64) < size {
        let next = following_cluster(source, &layout, cluster)?;
        let take = layout.cluster_bytes().min(size - bytes.len() as u64);
        bytes.extend(source.read_vec(layout.cluster_offset(cluster), take)?);
        cluster = next;
    }
    Ok(bytes)
}
