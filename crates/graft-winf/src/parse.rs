use graft_core::facts::{BusType, PartitionStyle};
use graft_core::guid::Guid;
use std::fmt;

pub const DESCRIPTOR_SIZE: usize = 40;
pub const DESCRIPTOR_OFFSET_SIZE: usize = 4;
pub const DESCRIPTOR_OFFSET_REMOVABLE: usize = 10;
pub const DESCRIPTOR_OFFSET_VENDOR: usize = 12;
pub const DESCRIPTOR_OFFSET_PRODUCT: usize = 16;
pub const DESCRIPTOR_OFFSET_REVISION: usize = 20;
pub const DESCRIPTOR_OFFSET_SERIAL: usize = 24;
pub const DESCRIPTOR_OFFSET_BUS_TYPE: usize = 28;

pub const GEOMETRY_OFFSET_BYTES_PER_SECTOR: usize = 20;
pub const GEOMETRY_OFFSET_DISK_SIZE: usize = 24;
pub const GEOMETRY_END: usize = 32;

pub const LENGTH_INFO_SIZE: usize = 8;

pub const PARTITION_ENTRY_SIZE: usize = 144;
pub const ENTRY_OFFSET_STYLE: usize = 0;
pub const ENTRY_OFFSET_START: usize = 8;
pub const ENTRY_OFFSET_LENGTH: usize = 16;
pub const ENTRY_OFFSET_NUMBER: usize = 24;
pub const ENTRY_OFFSET_MBR_TYPE: usize = 32;
pub const ENTRY_OFFSET_GPT_TYPE: usize = 32;
pub const ENTRY_OFFSET_GPT_ID: usize = 48;

pub const LAYOUT_OFFSET_STYLE: usize = 0;
pub const LAYOUT_OFFSET_COUNT: usize = 4;
pub const LAYOUT_OFFSET_ENTRIES: usize = 48;
pub const LAYOUT_OFFSET_GPT_DISK_ID: usize = 8;
pub const LAYOUT_MAX_PARTITIONS: usize = 1024;

pub const PREDICT_FAILURE_SIZE: usize = 516;

pub const STYLE_MBR: u32 = 0;
pub const STYLE_GPT: u32 = 1;
pub const STYLE_RAW: u32 = 2;

pub const MBR_TYPE_LDM: u8 = 0x42;

pub const ERROR_INVALID_FUNCTION: u32 = 1;
pub const ERROR_NOT_SUPPORTED: u32 = 50;

pub const BUS_ATAPI: u32 = 2;
pub const BUS_ATA: u32 = 3;
pub const BUS_USB: u32 = 7;
pub const BUS_RAID: u32 = 8;
pub const BUS_SATA: u32 = 11;
pub const BUS_VIRTUAL: u32 = 14;
pub const BUS_FILE_BACKED_VIRTUAL: u32 = 15;
pub const BUS_SPACES: u32 = 16;
pub const BUS_NVME: u32 = 17;

pub const LDM_METADATA_TYPE: Guid = Guid::from_bytes([
    0xAA, 0xC8, 0x08, 0x58, 0x8F, 0x7E, 0xE0, 0x42, 0x85, 0xD2, 0xE1, 0xE9, 0x04, 0x34, 0xCF, 0xB3,
]);

pub const LDM_DATA_TYPE: Guid = Guid::from_bytes([
    0xA0, 0x60, 0x9B, 0xAF, 0x31, 0x14, 0x62, 0x4F, 0xBC, 0x68, 0x33, 0x11, 0x71, 0x4A, 0x69, 0xAD,
]);

pub const STORAGE_SPACES_PARTITION_TYPE: Guid = Guid::from_bytes([
    0x8F, 0xAF, 0x5C, 0xE7, 0x80, 0xF6, 0xEE, 0x4C, 0xAF, 0xA3, 0xB0, 0x01, 0xE5, 0x6E, 0xFC, 0x2D,
]);

pub const VOLUME_DISK_EXTENTS_HEADER_BYTES: usize = 8;
pub const DISK_EXTENT_BYTES: usize = 24;
pub const DISK_EXTENT_START_OFFSET: usize = 8;
pub const DISK_EXTENT_LENGTH_OFFSET: usize = 16;

pub const BITLOCKER_SIGNATURE: [u8; 8] = *b"-FVE-FS-";
pub const BITLOCKER_SIGNATURE_OFFSET: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    TooShort {
        what: &'static str,
        needed: usize,
        have: usize,
    },
    OutOfBounds {
        what: &'static str,
        offset: usize,
        limit: usize,
    },
    Unterminated {
        what: &'static str,
    },
    NotText {
        what: &'static str,
    },
    Invalid {
        what: &'static str,
        value: u64,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::TooShort { what, needed, have } => {
                write!(f, "{what}: buffer of {have} bytes, {needed} needed")
            }
            ParseError::OutOfBounds {
                what,
                offset,
                limit,
            } => write!(
                f,
                "{what}: offset {offset} is outside the {limit} byte limit"
            ),
            ParseError::Unterminated { what } => write!(f, "{what}: string is not terminated"),
            ParseError::NotText { what } => write!(f, "{what}: string is not valid text"),
            ParseError::Invalid { what, value } => write!(f, "{what}: invalid value {value}"),
        }
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDescriptor {
    pub removable: bool,
    pub bus_type: u32,
    pub vendor: Option<String>,
    pub product: Option<String>,
    pub revision: Option<String>,
    pub serial: Option<String>,
}

impl DeviceDescriptor {
    pub fn model(&self) -> Option<String> {
        let vendor = self.vendor.as_deref().unwrap_or("");
        let product = self.product.as_deref().unwrap_or("");
        let joined = match (vendor.is_empty(), product.is_empty()) {
            (true, true) => return None,
            (false, true) => vendor.to_string(),
            (true, false) => product.to_string(),
            (false, false) => format!("{vendor} {product}"),
        };
        Some(joined)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub bytes_per_sector: u32,
    pub disk_size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    Gpt { type_guid: Guid, id: Guid },
    Mbr { type_byte: u8 },
    Raw,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionEntry {
    pub starting_offset: u64,
    pub length: u64,
    pub number: u32,
    pub kind: EntryKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveLayout {
    pub style: PartitionStyle,
    pub entries: Vec<PartitionEntry>,
}

fn slice_at<'a>(
    buffer: &'a [u8],
    offset: usize,
    len: usize,
    what: &'static str,
) -> Result<&'a [u8], ParseError> {
    let end = offset.checked_add(len).ok_or(ParseError::TooShort {
        what,
        needed: usize::MAX,
        have: buffer.len(),
    })?;
    buffer.get(offset..end).ok_or(ParseError::TooShort {
        what,
        needed: end,
        have: buffer.len(),
    })
}

fn u32_at(buffer: &[u8], offset: usize, what: &'static str) -> Result<u32, ParseError> {
    let bytes = slice_at(buffer, offset, 4, what)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn i64_at(buffer: &[u8], offset: usize, what: &'static str) -> Result<i64, ParseError> {
    let bytes = slice_at(buffer, offset, 8, what)?;
    let mut raw = [0u8; 8];
    raw.copy_from_slice(bytes);
    Ok(i64::from_le_bytes(raw))
}

fn non_negative(value: i64, what: &'static str) -> Result<u64, ParseError> {
    u64::try_from(value).map_err(|_| ParseError::Invalid {
        what,
        value: value as u64,
    })
}

fn guid_at(buffer: &[u8], offset: usize, what: &'static str) -> Result<Guid, ParseError> {
    let bytes = slice_at(buffer, offset, 16, what)?;
    let mut raw = [0u8; 16];
    raw.copy_from_slice(bytes);
    Ok(Guid::from_bytes(raw))
}

fn string_at(
    buffer: &[u8],
    limit: usize,
    offset_field: usize,
    what: &'static str,
) -> Result<Option<String>, ParseError> {
    let offset = u32_at(buffer, offset_field, what)? as usize;
    if offset == 0 {
        return Ok(None);
    }
    if offset >= limit {
        return Err(ParseError::OutOfBounds {
            what,
            offset,
            limit,
        });
    }
    let region = &buffer[offset..limit];
    let end = region
        .iter()
        .position(|byte| *byte == 0)
        .ok_or(ParseError::Unterminated { what })?;
    let text = std::str::from_utf8(&region[..end]).map_err(|_| ParseError::NotText { what })?;
    Ok(Some(text.trim().to_string()))
}

pub fn parse_device_descriptor(buffer: &[u8]) -> Result<DeviceDescriptor, ParseError> {
    if buffer.len() < DESCRIPTOR_SIZE {
        return Err(ParseError::TooShort {
            what: "storage device descriptor",
            needed: DESCRIPTOR_SIZE,
            have: buffer.len(),
        });
    }
    let declared = u32_at(buffer, DESCRIPTOR_OFFSET_SIZE, "descriptor size")? as usize;
    if declared < DESCRIPTOR_SIZE || declared > buffer.len() {
        return Err(ParseError::Invalid {
            what: "descriptor size",
            value: declared as u64,
        });
    }
    let removable = slice_at(buffer, DESCRIPTOR_OFFSET_REMOVABLE, 1, "removable media")?[0] != 0;
    Ok(DeviceDescriptor {
        removable,
        bus_type: u32_at(buffer, DESCRIPTOR_OFFSET_BUS_TYPE, "bus type")?,
        vendor: string_at(buffer, declared, DESCRIPTOR_OFFSET_VENDOR, "vendor id")?,
        product: string_at(buffer, declared, DESCRIPTOR_OFFSET_PRODUCT, "product id")?,
        revision: string_at(
            buffer,
            declared,
            DESCRIPTOR_OFFSET_REVISION,
            "product revision",
        )?,
        serial: string_at(buffer, declared, DESCRIPTOR_OFFSET_SERIAL, "serial number")?,
    })
}

pub fn parse_geometry(buffer: &[u8]) -> Result<Geometry, ParseError> {
    if buffer.len() < GEOMETRY_END {
        return Err(ParseError::TooShort {
            what: "drive geometry",
            needed: GEOMETRY_END,
            have: buffer.len(),
        });
    }
    let bytes_per_sector = u32_at(buffer, GEOMETRY_OFFSET_BYTES_PER_SECTOR, "bytes per sector")?;
    if bytes_per_sector == 0 {
        return Err(ParseError::Invalid {
            what: "bytes per sector",
            value: 0,
        });
    }
    let disk_size = non_negative(
        i64_at(buffer, GEOMETRY_OFFSET_DISK_SIZE, "disk size")?,
        "disk size",
    )?;
    Ok(Geometry {
        bytes_per_sector,
        disk_size,
    })
}

pub fn parse_length_info(buffer: &[u8]) -> Result<u64, ParseError> {
    non_negative(i64_at(buffer, 0, "disk length")?, "disk length")
}

pub fn parse_partition_style(raw: u32) -> Result<PartitionStyle, ParseError> {
    match raw {
        STYLE_MBR => Ok(PartitionStyle::Mbr),
        STYLE_GPT => Ok(PartitionStyle::Gpt),
        STYLE_RAW => Ok(PartitionStyle::Unknown),
        other => Err(ParseError::Invalid {
            what: "partition style",
            value: other as u64,
        }),
    }
}

pub fn parse_disk_partition_style(buffer: &[u8]) -> Result<PartitionStyle, ParseError> {
    if buffer.len() < PARTITION_ENTRY_SIZE {
        return Err(ParseError::TooShort {
            what: "partition information",
            needed: PARTITION_ENTRY_SIZE,
            have: buffer.len(),
        });
    }
    parse_partition_style(u32_at(buffer, ENTRY_OFFSET_STYLE, "partition style")?)
}

fn parse_entry(buffer: &[u8]) -> Result<PartitionEntry, ParseError> {
    let entry = slice_at(buffer, 0, PARTITION_ENTRY_SIZE, "partition entry")?;
    let style = u32_at(entry, ENTRY_OFFSET_STYLE, "entry style")?;
    let kind = match style {
        STYLE_GPT => EntryKind::Gpt {
            type_guid: guid_at(entry, ENTRY_OFFSET_GPT_TYPE, "gpt type")?,
            id: guid_at(entry, ENTRY_OFFSET_GPT_ID, "gpt id")?,
        },
        STYLE_MBR => EntryKind::Mbr {
            type_byte: slice_at(entry, ENTRY_OFFSET_MBR_TYPE, 1, "mbr type")?[0],
        },
        STYLE_RAW => EntryKind::Raw,
        other => {
            return Err(ParseError::Invalid {
                what: "entry style",
                value: other as u64,
            })
        }
    };
    Ok(PartitionEntry {
        starting_offset: non_negative(
            i64_at(entry, ENTRY_OFFSET_START, "entry start")?,
            "entry start",
        )?,
        length: non_negative(
            i64_at(entry, ENTRY_OFFSET_LENGTH, "entry length")?,
            "entry length",
        )?,
        number: u32_at(entry, ENTRY_OFFSET_NUMBER, "entry number")?,
        kind,
    })
}

pub fn parse_drive_layout(buffer: &[u8]) -> Result<DriveLayout, ParseError> {
    if buffer.len() < LAYOUT_OFFSET_ENTRIES {
        return Err(ParseError::TooShort {
            what: "drive layout",
            needed: LAYOUT_OFFSET_ENTRIES,
            have: buffer.len(),
        });
    }
    let style = parse_partition_style(u32_at(buffer, LAYOUT_OFFSET_STYLE, "layout style")?)?;
    let count = u32_at(buffer, LAYOUT_OFFSET_COUNT, "partition count")? as usize;
    if count > LAYOUT_MAX_PARTITIONS {
        return Err(ParseError::Invalid {
            what: "partition count",
            value: count as u64,
        });
    }
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let offset = LAYOUT_OFFSET_ENTRIES + index * PARTITION_ENTRY_SIZE;
        let region = slice_at(buffer, offset, PARTITION_ENTRY_SIZE, "layout entry")?;
        entries.push(parse_entry(region)?);
    }
    Ok(DriveLayout { style, entries })
}

pub fn parse_gpt_disk_id(buffer: &[u8]) -> Result<Guid, ParseError> {
    let raw = u32_at(buffer, LAYOUT_OFFSET_STYLE, "layout style")?;
    if parse_partition_style(raw)? != PartitionStyle::Gpt {
        return Err(ParseError::Invalid {
            what: "layout style is not GPT",
            value: raw as u64,
        });
    }
    guid_at(buffer, LAYOUT_OFFSET_GPT_DISK_ID, "gpt disk id")
}

pub fn gpt_partition_id_at(layout: &DriveLayout, starting_offset: u64) -> Option<Guid> {
    layout.entries.iter().find_map(|entry| match &entry.kind {
        EntryKind::Gpt { id, .. } if entry.starting_offset == starting_offset => Some(*id),
        _ => None,
    })
}

pub fn layout_is_dynamic(layout: &DriveLayout) -> bool {
    layout.entries.iter().any(|entry| match &entry.kind {
        EntryKind::Gpt { type_guid, .. } => {
            *type_guid == LDM_METADATA_TYPE || *type_guid == LDM_DATA_TYPE
        }
        EntryKind::Mbr { type_byte } => *type_byte == MBR_TYPE_LDM,
        EntryKind::Raw => false,
    })
}

pub fn parse_predict_failure(buffer: &[u8]) -> Result<bool, ParseError> {
    if buffer.len() < PREDICT_FAILURE_SIZE {
        return Err(ParseError::TooShort {
            what: "predict failure",
            needed: PREDICT_FAILURE_SIZE,
            have: buffer.len(),
        });
    }
    Ok(u32_at(buffer, 0, "predict failure")? != 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolumeExtent {
    pub disk_number: u32,
    pub offset_bytes: u64,
    pub len_bytes: u64,
}

pub fn parse_volume_extents(buffer: &[u8]) -> Result<Vec<VolumeExtent>, ParseError> {
    let count = u32_at(buffer, 0, "volume extent count")? as usize;
    let total = count
        .checked_mul(DISK_EXTENT_BYTES)
        .and_then(|bytes| bytes.checked_add(VOLUME_DISK_EXTENTS_HEADER_BYTES))
        .ok_or(ParseError::Invalid {
            what: "volume extent count",
            value: count as u64,
        })?;
    if buffer.len() < total {
        return Err(ParseError::TooShort {
            what: "volume extents",
            needed: total,
            have: buffer.len(),
        });
    }
    let mut extents = Vec::with_capacity(count);
    for position in 0..count {
        let base = VOLUME_DISK_EXTENTS_HEADER_BYTES + position * DISK_EXTENT_BYTES;
        extents.push(VolumeExtent {
            disk_number: u32_at(buffer, base, "extent disk number")?,
            offset_bytes: non_negative(
                i64_at(buffer, base + DISK_EXTENT_START_OFFSET, "extent start")?,
                "extent start",
            )?,
            len_bytes: non_negative(
                i64_at(buffer, base + DISK_EXTENT_LENGTH_OFFSET, "extent length")?,
                "extent length",
            )?,
        });
    }
    Ok(extents)
}

pub fn parse_multi_sz(buffer: &[u16]) -> Result<Vec<String>, ParseError> {
    let mut strings = Vec::new();
    let mut start = 0usize;
    loop {
        let Some(relative) = buffer
            .get(start..)
            .and_then(|rest| rest.iter().position(|&unit| unit == 0))
        else {
            return Err(ParseError::Unterminated {
                what: "multi string",
            });
        };
        if relative == 0 {
            return Ok(strings);
        }
        let end = start + relative;
        let text = String::from_utf16(&buffer[start..end]).map_err(|_| ParseError::NotText {
            what: "multi string",
        })?;
        strings.push(text);
        start = end + 1;
    }
}

pub fn wide_until_nul(buffer: &[u16], what: &'static str) -> Result<String, ParseError> {
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .ok_or(ParseError::Unterminated { what })?;
    String::from_utf16(&buffer[..end]).map_err(|_| ParseError::NotText { what })
}

pub fn wide_returned(
    buffer: &[u16],
    returned: u32,
    what: &'static str,
) -> Result<String, ParseError> {
    let count = returned as usize;
    if count == 0 {
        return Err(ParseError::Invalid { what, value: 0 });
    }
    if count >= buffer.len() {
        return Err(ParseError::TooShort {
            what,
            needed: count.saturating_add(1),
            have: buffer.len(),
        });
    }
    String::from_utf16(&buffer[..count]).map_err(|_| ParseError::NotText { what })
}

pub fn drive_root(path: &str) -> Result<String, ParseError> {
    let bytes = path.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return Err(ParseError::Invalid {
            what: "directory path",
            value: path.len() as u64,
        });
    }
    Ok(format!("{}:\\", bytes[0] as char))
}

pub fn layout_has_storage_spaces_member(layout: &DriveLayout) -> bool {
    layout.entries.iter().any(|entry| match &entry.kind {
        EntryKind::Gpt { type_guid, .. } => *type_guid == STORAGE_SPACES_PARTITION_TYPE,
        EntryKind::Mbr { .. } | EntryKind::Raw => false,
    })
}

pub fn sector_is_bitlocker(sector: &[u8]) -> Result<bool, ParseError> {
    let signature = slice_at(
        sector,
        BITLOCKER_SIGNATURE_OFFSET,
        BITLOCKER_SIGNATURE.len(),
        "volume boot sector",
    )?;
    Ok(signature == BITLOCKER_SIGNATURE)
}

pub fn bus_type_from_raw(raw: u32) -> BusType {
    match raw {
        BUS_NVME => BusType::Nvme,
        BUS_SATA | BUS_ATA | BUS_ATAPI => BusType::Sata,
        BUS_USB => BusType::Usb,
        BUS_RAID => BusType::Raid,
        BUS_VIRTUAL | BUS_FILE_BACKED_VIRTUAL => BusType::Virtual,
        _ => BusType::Other,
    }
}

pub fn bus_is_storage_spaces(raw: u32) -> bool {
    raw == BUS_SPACES
}

pub fn smart_report_unsupported(code: u32) -> bool {
    code == ERROR_INVALID_FUNCTION || code == ERROR_NOT_SUPPORTED
}

pub const ENTRY_OFFSET_GPT_ATTRIBUTES: usize = 64;
pub const ENTRY_OFFSET_GPT_NAME: usize = 72;
pub const GPT_NAME_UNITS: usize = 36;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptPartition {
    pub type_guid: Guid,
    pub unique_guid: Guid,
    pub offset_bytes: u64,
    pub len_bytes: u64,
    pub attributes: u64,
    pub name: String,
}

fn gpt_name(entry: &[u8]) -> Result<String, ParseError> {
    let bytes = slice_at(entry, ENTRY_OFFSET_GPT_NAME, GPT_NAME_UNITS * 2, "gpt name")?;
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16(&units).map_err(|_| ParseError::NotText { what: "gpt name" })
}

pub fn parse_gpt_partitions(buffer: &[u8]) -> Result<Vec<GptPartition>, ParseError> {
    let layout = parse_drive_layout(buffer)?;
    let mut partitions = Vec::new();
    for (index, entry) in layout.entries.iter().enumerate() {
        let EntryKind::Gpt { type_guid, id } = &entry.kind else {
            continue;
        };
        if type_guid.is_zero() {
            continue;
        }
        let raw = slice_at(
            buffer,
            LAYOUT_OFFSET_ENTRIES + index * PARTITION_ENTRY_SIZE,
            PARTITION_ENTRY_SIZE,
            "layout entry",
        )?;
        let attributes = i64_at(raw, ENTRY_OFFSET_GPT_ATTRIBUTES, "gpt attributes")? as u64;
        partitions.push(GptPartition {
            type_guid: *type_guid,
            unique_guid: *id,
            offset_bytes: entry.starting_offset,
            len_bytes: entry.length,
            attributes,
            name: gpt_name(raw)?,
        });
    }
    Ok(partitions)
}

pub const NTFS_DATA_TOTAL_CLUSTERS: usize = 16;
pub const NTFS_DATA_BYTES_PER_CLUSTER: usize = 44;

pub fn parse_ntfs_data_end(buffer: &[u8]) -> Result<u64, ParseError> {
    let clusters = non_negative(
        i64_at(buffer, NTFS_DATA_TOTAL_CLUSTERS, "ntfs cluster count")?,
        "ntfs cluster count",
    )?;
    let cluster = u32_at(buffer, NTFS_DATA_BYTES_PER_CLUSTER, "ntfs cluster size")?;
    clusters
        .checked_mul(u64::from(cluster))
        .filter(|end| *end > 0)
        .ok_or(ParseError::Invalid {
            what: "ntfs data length",
            value: clusters,
        })
}
