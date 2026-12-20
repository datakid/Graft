use crate::crc32::crc32;
use crate::error::GraftError;
use crate::guid::Guid;
use crate::{GPT_ENTRY_COUNT, GPT_ENTRY_SIZE, GPT_HEADER_SIZE};

pub const GPT_SIGNATURE: &[u8; 8] = b"EFI PART";
pub const GPT_REVISION: u32 = 0x0001_0000;
pub const GPT_MAX_ENTRY_SIZE: u32 = 4096;
pub const GPT_NAME_UNITS: usize = 36;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptHeader {
    pub revision: u32,
    pub header_size: u32,
    pub header_crc: u32,
    pub reserved: u32,
    pub current_lba: u64,
    pub backup_lba: u64,
    pub first_usable_lba: u64,
    pub last_usable_lba: u64,
    pub disk_guid: Guid,
    pub entries_lba: u64,
    pub entry_count: u32,
    pub entry_size: u32,
    pub entries_crc: u32,
}

impl GptHeader {
    pub fn new(
        current_lba: u64,
        backup_lba: u64,
        first_usable_lba: u64,
        last_usable_lba: u64,
        disk_guid: Guid,
        entries_lba: u64,
        entries_crc: u32,
    ) -> GptHeader {
        GptHeader {
            revision: GPT_REVISION,
            header_size: GPT_HEADER_SIZE,
            header_crc: 0,
            reserved: 0,
            current_lba,
            backup_lba,
            first_usable_lba,
            last_usable_lba,
            disk_guid,
            entries_lba,
            entry_count: GPT_ENTRY_COUNT,
            entry_size: GPT_ENTRY_SIZE,
            entries_crc,
        }
    }

    pub fn encode(&self, sector_size: u32) -> Result<Vec<u8>, GraftError> {
        if self.header_size < GPT_HEADER_SIZE || self.header_size > sector_size {
            return Err(GraftError::InvalidHeaderSize(self.header_size));
        }
        let mut buffer = vec![0u8; sector_size as usize];
        buffer[0..8].copy_from_slice(GPT_SIGNATURE);
        buffer[8..12].copy_from_slice(&self.revision.to_le_bytes());
        buffer[12..16].copy_from_slice(&self.header_size.to_le_bytes());
        buffer[16..20].copy_from_slice(&0u32.to_le_bytes());
        buffer[20..24].copy_from_slice(&self.reserved.to_le_bytes());
        buffer[24..32].copy_from_slice(&self.current_lba.to_le_bytes());
        buffer[32..40].copy_from_slice(&self.backup_lba.to_le_bytes());
        buffer[40..48].copy_from_slice(&self.first_usable_lba.to_le_bytes());
        buffer[48..56].copy_from_slice(&self.last_usable_lba.to_le_bytes());
        buffer[56..72].copy_from_slice(&self.disk_guid.0);
        buffer[72..80].copy_from_slice(&self.entries_lba.to_le_bytes());
        buffer[80..84].copy_from_slice(&self.entry_count.to_le_bytes());
        buffer[84..88].copy_from_slice(&self.entry_size.to_le_bytes());
        buffer[88..92].copy_from_slice(&self.entries_crc.to_le_bytes());
        let size = self.header_size as usize;
        let crc = crc32(&buffer[0..size]);
        buffer[16..20].copy_from_slice(&crc.to_le_bytes());
        Ok(buffer)
    }

    pub fn parse(buffer: &[u8]) -> Result<GptHeader, GraftError> {
        if buffer.len() < GPT_HEADER_SIZE as usize {
            return Err(GraftError::TooShort {
                needed: GPT_HEADER_SIZE as usize,
                got: buffer.len(),
            });
        }
        if &buffer[0..8] != GPT_SIGNATURE {
            return Err(GraftError::BadSignature);
        }
        let revision = read_u32(buffer, 8);
        if revision != GPT_REVISION {
            return Err(GraftError::UnsupportedRevision(revision));
        }
        let header_size = read_u32(buffer, 12);
        if header_size < GPT_HEADER_SIZE || header_size as usize > buffer.len() {
            return Err(GraftError::InvalidHeaderSize(header_size));
        }
        let stored = read_u32(buffer, 16);
        let mut copy = buffer[0..header_size as usize].to_vec();
        copy[16..20].copy_from_slice(&0u32.to_le_bytes());
        let computed = crc32(&copy);
        if stored != computed {
            return Err(GraftError::HeaderCrc { stored, computed });
        }
        let entry_count = read_u32(buffer, 80);
        let entry_size = read_u32(buffer, 84);
        if !(GPT_ENTRY_SIZE..=GPT_MAX_ENTRY_SIZE).contains(&entry_size) {
            return Err(GraftError::EntrySizeUnsupported(entry_size));
        }
        if entry_count == 0 || entry_count > 1024 {
            return Err(GraftError::EntryCountUnsupported(entry_count));
        }
        let header = GptHeader {
            revision,
            header_size,
            header_crc: stored,
            reserved: read_u32(buffer, 20),
            current_lba: read_u64(buffer, 24),
            backup_lba: read_u64(buffer, 32),
            first_usable_lba: read_u64(buffer, 40),
            last_usable_lba: read_u64(buffer, 48),
            disk_guid: Guid(read_guid(buffer, 56)),
            entries_lba: read_u64(buffer, 72),
            entry_count,
            entry_size,
            entries_crc: read_u32(buffer, 88),
        };
        if header.first_usable_lba > header.last_usable_lba {
            return Err(GraftError::InvalidBounds {
                first_usable: header.first_usable_lba,
                last_usable: header.last_usable_lba,
            });
        }
        Ok(header)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptEntry {
    pub type_guid: Guid,
    pub unique_guid: Guid,
    pub first_lba: u64,
    pub last_lba: u64,
    pub attributes: u64,
    pub name: String,
}

impl GptEntry {
    pub fn unused() -> GptEntry {
        GptEntry {
            type_guid: Guid::ZERO,
            unique_guid: Guid::ZERO,
            first_lba: 0,
            last_lba: 0,
            attributes: 0,
            name: String::new(),
        }
    }

    pub fn is_used(&self) -> bool {
        !self.type_guid.is_zero()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut buffer = vec![0u8; GPT_ENTRY_SIZE as usize];
        buffer[0..16].copy_from_slice(&self.type_guid.0);
        buffer[16..32].copy_from_slice(&self.unique_guid.0);
        buffer[32..40].copy_from_slice(&self.first_lba.to_le_bytes());
        buffer[40..48].copy_from_slice(&self.last_lba.to_le_bytes());
        buffer[48..56].copy_from_slice(&self.attributes.to_le_bytes());
        let units: Vec<u16> = self.name.encode_utf16().take(GPT_NAME_UNITS).collect();
        for (index, unit) in units.iter().enumerate() {
            let offset = 56 + index * 2;
            buffer[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
        }
        buffer
    }

    pub fn encode_checked(&self) -> Result<Vec<u8>, GraftError> {
        let length = self.name.encode_utf16().count();
        if length > GPT_NAME_UNITS {
            return Err(GraftError::NameTooLong(length));
        }
        Ok(self.encode())
    }

    pub fn decode(buffer: &[u8]) -> Result<GptEntry, GraftError> {
        if buffer.len() < GPT_ENTRY_SIZE as usize {
            return Err(GraftError::TooShort {
                needed: GPT_ENTRY_SIZE as usize,
                got: buffer.len(),
            });
        }
        let mut units = Vec::with_capacity(36);
        let mut index = 0usize;
        while index < 36 {
            let offset = 56 + index * 2;
            units.push(u16::from_le_bytes([buffer[offset], buffer[offset + 1]]));
            index += 1;
        }
        while let Some(last) = units.last() {
            if *last == 0 {
                units.pop();
            } else {
                break;
            }
        }
        let name = String::from_utf16(&units).map_err(|_| GraftError::InvalidName)?;
        Ok(GptEntry {
            type_guid: Guid(read_guid(buffer, 0)),
            unique_guid: Guid(read_guid(buffer, 16)),
            first_lba: read_u64(buffer, 32),
            last_lba: read_u64(buffer, 40),
            attributes: read_u64(buffer, 48),
            name,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptTable {
    pub header: GptHeader,
    pub entries: Vec<GptEntry>,
}

impl GptTable {
    pub fn encode_entries(entries: &[GptEntry]) -> Vec<u8> {
        let mut buffer = vec![0u8; (GPT_ENTRY_COUNT * GPT_ENTRY_SIZE) as usize];
        for (index, entry) in entries.iter().enumerate().take(GPT_ENTRY_COUNT as usize) {
            let encoded = entry.encode();
            let offset = index * GPT_ENTRY_SIZE as usize;
            buffer[offset..offset + GPT_ENTRY_SIZE as usize].copy_from_slice(&encoded);
        }
        buffer
    }

    pub fn decode_entries(buffer: &[u8]) -> Result<Vec<GptEntry>, GraftError> {
        let needed = (GPT_ENTRY_COUNT * GPT_ENTRY_SIZE) as usize;
        if buffer.len() < needed {
            return Err(GraftError::TooShort {
                needed,
                got: buffer.len(),
            });
        }
        let mut entries = Vec::with_capacity(GPT_ENTRY_COUNT as usize);
        let mut index = 0usize;
        while index < GPT_ENTRY_COUNT as usize {
            let offset = index * GPT_ENTRY_SIZE as usize;
            entries.push(GptEntry::decode(
                &buffer[offset..offset + GPT_ENTRY_SIZE as usize],
            )?);
            index += 1;
        }
        Ok(entries)
    }

    pub fn parse(header_buffer: &[u8], entries_buffer: &[u8]) -> Result<GptTable, GraftError> {
        let header = GptHeader::parse(header_buffer)?;
        let needed = (header.entry_count as usize)
            .checked_mul(header.entry_size as usize)
            .ok_or(GraftError::EntrySizeUnsupported(header.entry_size))?;
        if entries_buffer.len() < needed {
            return Err(GraftError::TooShort {
                needed,
                got: entries_buffer.len(),
            });
        }
        let computed = crc32(&entries_buffer[0..needed]);
        if computed != header.entries_crc {
            return Err(GraftError::EntriesCrc {
                stored: header.entries_crc,
                computed,
            });
        }
        let mut entries = Vec::with_capacity(header.entry_count as usize);
        for index in 0..header.entry_count as usize {
            let offset = index * header.entry_size as usize;
            entries.push(GptEntry::decode(
                &entries_buffer[offset..offset + header.entry_size as usize],
            )?);
        }
        Ok(GptTable { header, entries })
    }

    pub fn used_entries(&self) -> Vec<(usize, GptEntry)> {
        self.entries
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, entry)| entry.is_used())
            .collect()
    }

    pub fn encode(&self, sector_size: u32) -> Result<(Vec<u8>, Vec<u8>), GraftError> {
        let entries = GptTable::encode_entries(&self.entries);
        let mut header = self.header.clone();
        let needed = (header.entry_count as usize)
            .checked_mul(header.entry_size as usize)
            .ok_or(GraftError::EntrySizeUnsupported(header.entry_size))?;
        if needed != entries.len() {
            return Err(GraftError::EntryCountUnsupported(header.entry_count));
        }
        header.entries_crc = crc32(&entries);
        let header_bytes = header.encode(sector_size)?;
        Ok((header_bytes, entries))
    }

    pub fn verify_backup_relationship(&self, device_sectors: u64) -> Result<(), GraftError> {
        let expected_backup = device_sectors.saturating_sub(1);
        if self.header.current_lba == 1 {
            if self.header.backup_lba != expected_backup {
                return Err(GraftError::BackupMismatch {
                    expected: expected_backup,
                    found: self.header.backup_lba,
                });
            }
        } else {
            if self.header.backup_lba != 1 {
                return Err(GraftError::BackupMismatch {
                    expected: 1,
                    found: self.header.backup_lba,
                });
            }
            if self.header.current_lba != expected_backup {
                return Err(GraftError::BackupMismatch {
                    expected: expected_backup,
                    found: self.header.current_lba,
                });
            }
        }
        if self.header.last_usable_lba >= device_sectors {
            return Err(GraftError::InvalidBounds {
                first_usable: self.header.first_usable_lba,
                last_usable: self.header.last_usable_lba,
            });
        }
        Ok(())
    }
}

fn read_u32(buffer: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buffer[offset],
        buffer[offset + 1],
        buffer[offset + 2],
        buffer[offset + 3],
    ])
}

fn read_u64(buffer: &[u8], offset: usize) -> u64 {
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&buffer[offset..offset + 8]);
    u64::from_le_bytes(raw)
}

fn read_guid(buffer: &[u8], offset: usize) -> [u8; 16] {
    let mut raw = [0u8; 16];
    raw.copy_from_slice(&buffer[offset..offset + 16]);
    raw
}
