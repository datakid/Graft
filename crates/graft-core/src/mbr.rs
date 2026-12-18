use crate::error::GraftError;

pub const MBR_SIGNATURE: [u8; 2] = [0x55, 0xAA];
pub const MBR_PARTITION_TABLE_OFFSET: usize = 0x1BE;
pub const MBR_ENTRY_SIZE: usize = 16;
pub const MBR_MAX_PRIMARY: usize = 4;
pub const PROTECTIVE_TYPE: u8 = 0xEE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MbrEntry {
    pub boot_indicator: u8,
    pub partition_type: u8,
    pub start_lba: u32,
    pub sector_count: u32,
}

impl MbrEntry {
    pub fn empty() -> MbrEntry {
        MbrEntry {
            boot_indicator: 0,
            partition_type: 0,
            start_lba: 0,
            sector_count: 0,
        }
    }

    pub fn is_used(&self) -> bool {
        self.partition_type != 0
    }

    pub fn is_extended(&self) -> bool {
        matches!(self.partition_type, 0x05 | 0x0F | 0x85)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mbr {
    pub entries: [MbrEntry; MBR_MAX_PRIMARY],
    pub disk_signature: u32,
}

impl Mbr {
    pub fn parse(buffer: &[u8]) -> Result<Mbr, GraftError> {
        if buffer.len() < 512 {
            return Err(GraftError::TooShort {
                needed: 512,
                got: buffer.len(),
            });
        }
        if buffer[510] != MBR_SIGNATURE[0] || buffer[511] != MBR_SIGNATURE[1] {
            return Err(GraftError::BadSignature);
        }
        let mut entries = [MbrEntry::empty(); MBR_MAX_PRIMARY];
        let mut index = 0usize;
        while index < MBR_MAX_PRIMARY {
            let offset = MBR_PARTITION_TABLE_OFFSET + index * MBR_ENTRY_SIZE;
            entries[index] = MbrEntry {
                boot_indicator: buffer[offset],
                partition_type: buffer[offset + 4],
                start_lba: u32::from_le_bytes([
                    buffer[offset + 8],
                    buffer[offset + 9],
                    buffer[offset + 10],
                    buffer[offset + 11],
                ]),
                sector_count: u32::from_le_bytes([
                    buffer[offset + 12],
                    buffer[offset + 13],
                    buffer[offset + 14],
                    buffer[offset + 15],
                ]),
            };
            index += 1;
        }
        let disk_signature =
            u32::from_le_bytes([buffer[440], buffer[441], buffer[442], buffer[443]]);
        Ok(Mbr {
            entries,
            disk_signature,
        })
    }

    pub fn is_protective(&self) -> bool {
        self.entries[0].partition_type == PROTECTIVE_TYPE
    }

    pub fn has_extended(&self) -> bool {
        self.entries.iter().any(|entry| entry.is_extended())
    }

    pub fn used_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_used()).count()
    }

    pub fn build_protective(total_sectors: u64) -> Vec<u8> {
        let mut buffer = vec![0u8; 512];
        let offset = MBR_PARTITION_TABLE_OFFSET;
        buffer[offset] = 0x00;
        buffer[offset + 1] = 0x00;
        buffer[offset + 2] = 0x02;
        buffer[offset + 3] = 0x00;
        buffer[offset + 4] = PROTECTIVE_TYPE;
        buffer[offset + 5] = 0xFF;
        buffer[offset + 6] = 0xFF;
        buffer[offset + 7] = 0xFF;
        buffer[offset + 8] = 0x01;
        buffer[offset + 9] = 0x00;
        buffer[offset + 10] = 0x00;
        buffer[offset + 11] = 0x00;
        let size = if total_sectors > u32::MAX as u64 {
            u32::MAX
        } else {
            total_sectors as u32
        };
        buffer[offset + 12..offset + 16].copy_from_slice(&size.to_le_bytes());
        buffer[510] = MBR_SIGNATURE[0];
        buffer[511] = MBR_SIGNATURE[1];
        buffer
    }
}
