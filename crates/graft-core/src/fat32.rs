use std::collections::BTreeSet;

use crate::error::GraftError;

pub trait ByteSource {
    fn total_len(&self) -> u64;
    fn read_into(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), GraftError>;

    fn read_vec(&mut self, offset: u64, len: u64) -> Result<Vec<u8>, GraftError> {
        if offset.saturating_add(len) > self.total_len() {
            return Err(GraftError::ShortRead {
                wanted: len,
                got: self.total_len().saturating_sub(offset),
            });
        }
        let mut buffer = vec![0u8; len as usize];
        self.read_into(offset, &mut buffer)?;
        Ok(buffer)
    }
}

impl ByteSource for &[u8] {
    fn total_len(&self) -> u64 {
        (**self).len() as u64
    }

    fn read_into(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), GraftError> {
        let start = offset as usize;
        let slice: &[u8] = self;
        let end = start
            .checked_add(buffer.len())
            .ok_or(GraftError::ShortRead {
                wanted: buffer.len() as u64,
                got: 0,
            })?;
        if end > slice.len() {
            return Err(GraftError::ShortRead {
                wanted: buffer.len() as u64,
                got: slice.len().saturating_sub(start) as u64,
            });
        }
        buffer.copy_from_slice(&slice[start..end]);
        Ok(())
    }
}

impl ByteSource for Vec<u8> {
    fn total_len(&self) -> u64 {
        self.len() as u64
    }

    fn read_into(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), GraftError> {
        let start = offset as usize;
        let end = start
            .checked_add(buffer.len())
            .ok_or(GraftError::ShortRead {
                wanted: buffer.len() as u64,
                got: 0,
            })?;
        if end > self.len() {
            return Err(GraftError::ShortRead {
                wanted: buffer.len() as u64,
                got: self.len().saturating_sub(start) as u64,
            });
        }
        buffer.copy_from_slice(&self[start..end]);
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fat32Layout {
    pub bytes_per_sector: u32,
    pub sectors_per_cluster: u32,
    pub reserved_sectors: u32,
    pub fat_count: u32,
    pub fat_size_sectors: u32,
    pub root_cluster: u32,
    pub total_sectors: u64,
}

impl Fat32Layout {
    pub fn cluster_bytes(&self) -> u64 {
        self.bytes_per_sector as u64 * self.sectors_per_cluster as u64
    }

    pub fn data_start_sector(&self) -> u64 {
        self.reserved_sectors as u64 + (self.fat_count as u64 * self.fat_size_sectors as u64)
    }

    pub fn cluster_offset(&self, cluster: u32) -> u64 {
        let index = cluster.saturating_sub(2) as u64;
        (self.data_start_sector() * self.bytes_per_sector as u64) + index * self.cluster_bytes()
    }

    pub fn fat_offset(&self, cluster: u32) -> u64 {
        (self.reserved_sectors as u64 * self.bytes_per_sector as u64) + cluster as u64 * 4
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFile {
    pub long_name: String,
    pub short_name: String,
    pub first_cluster: u32,
    pub size_bytes: u32,
}

pub const FAT_ATTR_VOLUME_ID: u8 = 0x08;
pub const FAT_ATTR_DIRECTORY: u8 = 0x10;
pub const FAT_ATTR_LONG_NAME: u8 = 0x0F;
const MAX_CLUSTER_WALK: usize = 8192;

pub fn parse_layout(source: &mut dyn ByteSource) -> Result<Fat32Layout, GraftError> {
    if source.total_len() < 512 {
        return Err(GraftError::TooShort {
            needed: 512,
            got: source.total_len() as usize,
        });
    }
    let boot = source.read_vec(0, 512)?;
    if boot[510] != 0x55 || boot[511] != 0xAA {
        return Err(GraftError::BadSignature);
    }
    let bytes_per_sector = u16::from_le_bytes([boot[11], boot[12]]) as u32;
    let sectors_per_cluster = boot[13] as u32;
    let reserved_sectors = u16::from_le_bytes([boot[14], boot[15]]) as u32;
    let fat_count = boot[16] as u32;
    let fat_size_sectors = u32::from_le_bytes([boot[36], boot[37], boot[38], boot[39]]);
    let root_cluster = u32::from_le_bytes([boot[44], boot[45], boot[46], boot[47]]);
    let total16 = u16::from_le_bytes([boot[19], boot[20]]) as u64;
    let total32 = u32::from_le_bytes([boot[32], boot[33], boot[34], boot[35]]) as u64;
    let total_sectors = if total16 != 0 { total16 } else { total32 };
    if !matches!(bytes_per_sector, 512 | 1024 | 2048 | 4096) {
        return Err(GraftError::SectorSizeUnsupported(bytes_per_sector));
    }
    if sectors_per_cluster == 0 || !sectors_per_cluster.is_power_of_two() {
        return Err(GraftError::Fat32Corrupt(format!(
            "sectors per cluster {sectors_per_cluster}"
        )));
    }
    if reserved_sectors == 0 || fat_count == 0 || fat_size_sectors == 0 {
        return Err(GraftError::Fat32Corrupt(
            "reserved, FAT count or FAT size is zero".to_string(),
        ));
    }
    if root_cluster < 2 {
        return Err(GraftError::Fat32Corrupt(format!(
            "root cluster {root_cluster}"
        )));
    }
    let fat_region_sectors = reserved_sectors as u64 + fat_count as u64 * fat_size_sectors as u64;
    if total_sectors == 0 {
        return Err(GraftError::Fat32Corrupt(
            "total sectors is zero".to_string(),
        ));
    }
    if fat_region_sectors + sectors_per_cluster as u64 > total_sectors {
        return Err(GraftError::Fat32Corrupt(
            "FAT region and first cluster do not fit in the volume".to_string(),
        ));
    }
    Ok(Fat32Layout {
        bytes_per_sector,
        sectors_per_cluster,
        reserved_sectors,
        fat_count,
        fat_size_sectors,
        root_cluster,
        total_sectors,
    })
}

const FAT_END_OF_CHAIN: u32 = 0x0FFF_FFF8;
const FAT_BAD_CLUSTER: u32 = 0x0FFF_FFF7;
const FAT_RESERVED_START: u32 = 0x0FFF_FFF0;

fn fat_entry(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    cluster: u32,
) -> Result<u32, GraftError> {
    let fat_entries = layout.fat_size_sectors as u64 * layout.bytes_per_sector as u64 / 4;
    if cluster as u64 >= fat_entries {
        return Err(GraftError::Fat32Corrupt(format!(
            "cluster {cluster} outside the FAT"
        )));
    }
    let entry = source.read_vec(layout.fat_offset(cluster), 4)?;
    Ok(u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) & 0x0FFF_FFFF)
}

fn next_cluster(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    cluster: u32,
) -> Result<Option<u32>, GraftError> {
    let raw = fat_entry(source, layout, cluster)?;
    if !(2..FAT_END_OF_CHAIN).contains(&raw) {
        Ok(None)
    } else {
        Ok(Some(raw))
    }
}

fn cluster_chain(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    start: u32,
) -> Result<Vec<u32>, GraftError> {
    let mut chain = Vec::new();
    let mut current = start;
    loop {
        if chain.contains(&current) {
            return Err(GraftError::Fat32Corrupt(format!(
                "cluster chain loops at {current}"
            )));
        }
        if chain.len() >= MAX_CLUSTER_WALK {
            return Err(GraftError::Fat32Corrupt(
                "cluster chain too long".to_string(),
            ));
        }
        chain.push(current);
        match next_cluster(source, layout, current)? {
            Some(next) => current = next,
            None => break,
        }
    }
    Ok(chain)
}

fn short_name(entry: &[u8]) -> String {
    let base: Vec<u8> = entry[0..8]
        .iter()
        .copied()
        .filter(|byte| *byte != b' ')
        .collect();
    let extension: Vec<u8> = entry[8..11]
        .iter()
        .copied()
        .filter(|byte| *byte != b' ')
        .collect();
    let base = String::from_utf8_lossy(&base).to_string();
    let extension = String::from_utf8_lossy(&extension).to_string();
    if extension.is_empty() {
        base
    } else {
        format!("{base}.{extension}")
    }
}

struct DirEntry {
    long_name: String,
    short_name: String,
    attributes: u8,
    first_cluster: u32,
    size_bytes: u32,
}

fn read_directory(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    start_cluster: u32,
) -> Result<Vec<DirEntry>, GraftError> {
    let mut entries = Vec::new();
    let mut long_units: Vec<u16> = Vec::new();
    let mut long_checksum: Option<u8> = None;
    let cluster_bytes = layout.cluster_bytes();
    for cluster in cluster_chain(source, layout, start_cluster)? {
        let bytes = source.read_vec(layout.cluster_offset(cluster), cluster_bytes)?;
        let mut cursor = 0usize;
        while cursor + 32 <= bytes.len() {
            let entry = &bytes[cursor..cursor + 32];
            if entry[0] == 0x00 {
                return Ok(entries);
            }
            if entry[0] == 0xE5 {
                long_units.clear();
                cursor += 32;
                continue;
            }
            let attributes = entry[11];
            if attributes & FAT_ATTR_LONG_NAME == FAT_ATTR_LONG_NAME {
                let mut chunk: Vec<u16> = Vec::with_capacity(13);
                for range in [1usize..11, 14..26, 28..32] {
                    let mut index = range.start;
                    while index < range.end {
                        let unit = u16::from_le_bytes([entry[index], entry[index + 1]]);
                        if unit != 0 && unit != 0xFFFF {
                            chunk.push(unit);
                        }
                        index += 2;
                    }
                }
                let is_last = entry[0] & 0x40 != 0;
                if is_last {
                    long_units = chunk;
                    long_checksum = Some(entry[13]);
                } else if long_checksum != Some(entry[13]) {
                    long_units.clear();
                    long_checksum = None;
                } else {
                    let mut merged = chunk;
                    merged.extend_from_slice(&long_units);
                    long_units = merged;
                }
                cursor += 32;
                continue;
            }
            if attributes & FAT_ATTR_VOLUME_ID != 0 {
                long_units.clear();
                cursor += 32;
                continue;
            }
            let high = u16::from_le_bytes([entry[20], entry[21]]) as u32;
            let low = u16::from_le_bytes([entry[26], entry[27]]) as u32;
            let first_cluster = (high << 16) | low;
            let size_bytes = u32::from_le_bytes([entry[28], entry[29], entry[30], entry[31]]);
            let mut sum = 0u8;
            for byte in &entry[0..11] {
                sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(*byte);
            }
            if long_checksum != Some(sum) {
                long_units.clear();
            }
            long_checksum = None;
            let long_name = if long_units.is_empty() {
                String::new()
            } else {
                String::from_utf16_lossy(&long_units)
            };
            entries.push(DirEntry {
                long_name,
                short_name: short_name(entry),
                attributes,
                first_cluster,
                size_bytes,
            });
            long_units.clear();
            cursor += 32;
        }
    }
    Ok(entries)
}

pub fn find_path(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    path: &str,
) -> Result<Option<FoundFile>, GraftError> {
    let components: Vec<&str> = path
        .split(['\\', '/'])
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect();
    if components.is_empty() {
        return Ok(None);
    }
    let mut current_cluster = layout.root_cluster;
    let mut position = 0usize;
    while position < components.len() {
        let component = components[position];
        let is_last = position + 1 == components.len();
        let entries = read_directory(source, layout, current_cluster)?;
        let mut matched: Option<DirEntry> = None;
        for entry in entries {
            let long_match =
                !entry.long_name.is_empty() && entry.long_name.eq_ignore_ascii_case(component);
            let short_match = entry.short_name.eq_ignore_ascii_case(component);
            if long_match || short_match {
                matched = Some(entry);
                break;
            }
        }
        let entry = match matched {
            Some(value) => value,
            None => return Ok(None),
        };
        if is_last {
            return Ok(Some(FoundFile {
                long_name: if entry.long_name.is_empty() {
                    entry.short_name.clone()
                } else {
                    entry.long_name
                },
                short_name: entry.short_name,
                first_cluster: entry.first_cluster,
                size_bytes: entry.size_bytes,
            }));
        }
        if entry.attributes & FAT_ATTR_DIRECTORY == 0 || entry.first_cluster < 2 {
            return Ok(None);
        }
        current_cluster = entry.first_cluster;
        position += 1;
    }
    Ok(None)
}

fn file_chain(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    first_cluster: u32,
) -> Result<Vec<u32>, GraftError> {
    let data_sectors = layout
        .total_sectors
        .saturating_sub(layout.data_start_sector());
    let end = data_sectors / u64::from(layout.sectors_per_cluster) + 2;
    let mut seen = BTreeSet::new();
    let mut chain = Vec::new();
    let mut current = first_cluster;
    loop {
        if current < 2 || u64::from(current) >= end {
            return Err(GraftError::Fat32Corrupt(format!(
                "cluster {current} outside the volume"
            )));
        }
        if !seen.insert(current) {
            return Err(GraftError::Fat32Corrupt(format!(
                "cluster chain loops at {current}"
            )));
        }
        chain.push(current);
        let fault = match fat_entry(source, layout, current)? {
            0 => "free",
            FAT_BAD_CLUSTER => "bad",
            1 | FAT_RESERVED_START..=0x0FFF_FFF6 => "reserved",
            FAT_END_OF_CHAIN.. => return Ok(chain),
            next => {
                current = next;
                continue;
            }
        };
        return Err(GraftError::Fat32Corrupt(format!(
            "{fault} FAT entry in the chain at cluster {current}"
        )));
    }
}

pub fn read_file(
    source: &mut dyn ByteSource,
    layout: &Fat32Layout,
    file: &FoundFile,
    max_bytes: u64,
) -> Result<Vec<u8>, GraftError> {
    let size = u64::from(file.size_bytes);
    if size > max_bytes {
        return Err(GraftError::Fat32Corrupt(format!(
            "file size {size} is over the limit {max_bytes}"
        )));
    }
    if size == 0 {
        return Ok(Vec::new());
    }
    let cluster_bytes = layout.cluster_bytes();
    if cluster_bytes == 0 {
        return Err(GraftError::Fat32Corrupt("cluster size is zero".to_string()));
    }
    let chain = file_chain(source, layout, file.first_cluster)?;
    let needed = size.div_ceil(cluster_bytes);
    if (chain.len() as u64) < needed {
        return Err(GraftError::Fat32Corrupt(format!(
            "cluster chain ends after {} of {needed} clusters",
            chain.len()
        )));
    }
    let mut data = Vec::with_capacity(size as usize);
    for cluster in chain.into_iter().take(needed as usize) {
        let wanted = cluster_bytes.min(size - data.len() as u64);
        data.extend_from_slice(&source.read_vec(layout.cluster_offset(cluster), wanted)?);
    }
    Ok(data)
}

pub fn find_boot_loader(source: &mut dyn ByteSource) -> Result<Option<FoundFile>, GraftError> {
    let layout = parse_layout(&mut *source)?;
    find_path(&mut *source, &layout, "EFI\\Microsoft\\Boot\\bootmgfw.efi")
}
