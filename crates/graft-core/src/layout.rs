use crate::error::GraftError;
use crate::facts::{DiskFacts, SourceFacts, SourcePartition};
use crate::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};

pub const ALIGNMENT_BYTES: u64 = 1024 * 1024;

pub fn gpt_entry_sectors(sector_size: u32) -> u64 {
    16384u64.checked_div(sector_size as u64).unwrap_or(0)
}

pub fn gpt_reserved_sectors(sector_size: u32) -> u64 {
    2 + gpt_entry_sectors(sector_size)
}

pub fn backup_entries_lba(total_sectors: u64, sector_size: u32) -> u64 {
    total_sectors.saturating_sub(1 + gpt_entry_sectors(sector_size))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    InsufficientCapacity {
        required: u64,
        available: u64,
    },
    SectorSizeMismatch {
        source: u32,
        destination: u32,
    },
    SectorSizeUnsupported(u32),
    PartitionsOverlap {
        first: u32,
        second: u32,
    },
    PartitionsUnordered {
        previous: u32,
        current: u32,
    },
    OutOfBounds {
        partition: u32,
        last_lba: u64,
        last_usable: u64,
    },
    EmptyPartition {
        index: u32,
    },
    NoEsp,
    SourceEmpty,
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanError::InsufficientCapacity {
                required,
                available,
            } => {
                write!(
                    f,
                    "destination too small: needs {required} bytes, has {available}"
                )
            }
            PlanError::SectorSizeMismatch {
                source,
                destination,
            } => {
                write!(
                    f,
                    "sector size mismatch: source {source}, destination {destination}"
                )
            }
            PlanError::SectorSizeUnsupported(size) => write!(f, "unsupported sector size {size}"),
            PlanError::PartitionsOverlap { first, second } => {
                write!(f, "partitions {first} and {second} overlap")
            }
            PlanError::PartitionsUnordered { previous, current } => {
                write!(
                    f,
                    "partition indices out of order: {previous} then {current}"
                )
            }
            PlanError::OutOfBounds {
                partition,
                last_lba,
                last_usable,
            } => {
                write!(
                    f,
                    "partition {partition} ends at {last_lba}, beyond usable {last_usable}"
                )
            }
            PlanError::EmptyPartition { index } => write!(f, "partition {index} is empty"),
            PlanError::NoEsp => write!(f, "source has no EFI System Partition"),
            PlanError::SourceEmpty => write!(f, "source has no partitions"),
        }
    }
}

impl std::error::Error for PlanError {}

impl From<PlanError> for GraftError {
    fn from(value: PlanError) -> GraftError {
        match value {
            PlanError::InsufficientCapacity {
                required,
                available,
            } => GraftError::InsufficientCapacity {
                required,
                available,
            },
            PlanError::SectorSizeMismatch {
                source,
                destination,
            } => GraftError::SectorSizeMismatch {
                source,
                destination,
            },
            PlanError::SectorSizeUnsupported(size) => GraftError::SectorSizeUnsupported(size),
            PlanError::PartitionsOverlap { first, second } => {
                GraftError::PartitionsOverlap { first, second }
            }
            PlanError::PartitionsUnordered { previous, current } => {
                GraftError::PartitionsUnordered { previous, current }
            }
            PlanError::OutOfBounds {
                partition,
                last_lba,
                last_usable,
            } => GraftError::OutOfBounds {
                partition,
                last_lba,
                last_usable,
            },
            PlanError::EmptyPartition { index } => GraftError::EmptyPartition { index },
            PlanError::NoEsp => GraftError::Io("source has no EFI System Partition".to_string()),
            PlanError::SourceEmpty => GraftError::Io("source has no partitions".to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetAction {
    Copy,
    CreateEmpty,
}

impl TargetAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            TargetAction::Copy => "copy",
            TargetAction::CreateEmpty => "create",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetPartition {
    pub source_index: u32,
    pub kind: crate::facts::PartitionKind,
    pub type_guid: Guid,
    pub new_unique_guid: Guid,
    pub source_first_lba: u64,
    pub source_last_lba: u64,
    pub first_lba: u64,
    pub last_lba: u64,
    pub attributes: u64,
    pub name: String,
    pub action: TargetAction,
    pub copy_bytes: u64,
}

impl TargetPartition {
    pub fn sector_len(&self) -> u64 {
        if self.last_lba < self.first_lba {
            0
        } else {
            self.last_lba - self.first_lba + 1
        }
    }

    pub fn byte_len(&self, sector_size: u32) -> u64 {
        self.sector_len() * sector_size as u64
    }
}

pub const LONG_COPY_BYTES: u64 = 100 << 30;
pub const VERY_LONG_COPY_BYTES: u64 = 500 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationClass {
    Short,
    Long,
    VeryLong,
}

impl DurationClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            DurationClass::Short => "short",
            DurationClass::Long => "long",
            DurationClass::VeryLong => "very long",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutPlan {
    pub disk_guid: Guid,
    pub sector_size: u32,
    pub destination_sectors: u64,
    pub source_last_used_lba: u64,
    pub partitions: Vec<TargetPartition>,
    pub required_extent_bytes: u64,
    pub trailing_free_bytes: u64,
    pub first_usable_lba: u64,
    pub last_usable_lba: u64,
}

impl LayoutPlan {
    pub fn writable_ranges(&self) -> Vec<(u64, u64)> {
        let sector = self.sector_size as u64;
        let mut ranges = Vec::with_capacity(self.partitions.len() + 4);
        ranges.push((0, sector));
        let table_sectors = 1 + gpt_entry_sectors(self.sector_size);
        ranges.push((sector, table_sectors * sector));
        for partition in &self.partitions {
            ranges.push((
                partition.first_lba * sector,
                partition.byte_len(self.sector_size),
            ));
        }
        let backup_start = backup_entries_lba(self.destination_sectors, self.sector_size);
        ranges.push((backup_start * sector, table_sectors * sector));
        ranges.sort_by_key(|range| range.0);
        ranges
    }

    pub fn total_copy_bytes(&self) -> u64 {
        self.partitions
            .iter()
            .map(|partition| partition.copy_bytes)
            .sum()
    }

    pub fn duration_class(&self) -> DurationClass {
        let bytes = self.total_copy_bytes();
        if bytes < LONG_COPY_BYTES {
            DurationClass::Short
        } else if bytes < VERY_LONG_COPY_BYTES {
            DurationClass::Long
        } else {
            DurationClass::VeryLong
        }
    }

    pub fn free_space_delta_bytes(&self) -> u64 {
        self.destination_sectors
            .saturating_mul(u64::from(self.sector_size))
            .saturating_sub(self.required_extent_bytes)
    }

    pub fn render_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("destination disk GUID  {}\n", self.disk_guid));
        out.push_str(&format!(
            "sector size           {} bytes\n",
            self.sector_size
        ));
        out.push_str(&format!(
            "destination sectors   {}\n",
            self.destination_sectors
        ));
        out.push_str(&format!(
            "source last used LBA  {}\n",
            self.source_last_used_lba
        ));
        out.push_str(&format!(
            "required extent bytes {}\n",
            self.required_extent_bytes
        ));
        out.push_str(&format!(
            "first usable LBA      {}\n",
            self.first_usable_lba
        ));
        out.push_str(&format!("last usable LBA       {}\n", self.last_usable_lba));
        out.push_str(&format!(
            "bytes to copy         {}\n",
            self.total_copy_bytes()
        ));
        out.push_str(&format!(
            "duration class        {}\n",
            self.duration_class().as_str()
        ));
        out.push_str(&format!(
            "trailing free bytes   {}\n",
            self.trailing_free_bytes
        ));
        out.push_str(&format!(
            "free space delta      {}\n",
            self.free_space_delta_bytes()
        ));
        out.push('\n');
        out.push_str("  idx  kind     type GUID                             first LBA     last LBA        bytes\n");
        out.push_str("  ---------------------------------------------------------------------------------------\n");
        for partition in &self.partitions {
            out.push_str(&format!(
                "  {:>3}  {:<7}  {}  {:>10}  {:>10}  {:>12}\n",
                partition.source_index,
                partition.kind.as_str(),
                partition.type_guid,
                partition.first_lba,
                partition.last_lba,
                partition.byte_len(self.sector_size)
            ));
            out.push_str(&format!(
                "       unique GUID  {}\n",
                partition.new_unique_guid
            ));
            out.push_str(&format!(
                "       source LBA   {} to {}\n",
                partition.source_first_lba, partition.source_last_lba
            ));
            out.push_str(&format!("       attributes   {}\n", partition.attributes));
            out.push_str(&format!(
                "       name         \"{}\"\n",
                escape(&partition.name)
            ));
            out.push_str(&format!(
                "       action       {}, {} bytes\n",
                partition.action.as_str(),
                partition.copy_bytes
            ));
        }
        out
    }

    pub fn render_json(&self) -> String {
        let parts: Vec<String> = self
            .partitions
            .iter()
            .map(|partition| {
                format!(
                    "    {{\"source_index\":{},\"kind\":\"{}\",\"type_guid\":\"{}\",\"unique_guid\":\"{}\",\"source_first_lba\":{},\"source_last_lba\":{},\"first_lba\":{},\"last_lba\":{},\"attributes\":{},\"name\":\"{}\",\"action\":\"{}\",\"copy_bytes\":{}}}",
                    partition.source_index,
                    partition.kind.as_str(),
                    partition.type_guid,
                    partition.new_unique_guid,
                    partition.source_first_lba,
                    partition.source_last_lba,
                    partition.first_lba,
                    partition.last_lba,
                    partition.attributes,
                    escape(&partition.name),
                    partition.action.as_str(),
                    partition.copy_bytes
                )
            })
            .collect();
        format!(
            "{{\n  \"disk_guid\":\"{}\",\n  \"sector_size\":{},\n  \"destination_sectors\":{},\n  \"source_last_used_lba\":{},\n  \"first_usable_lba\":{},\n  \"last_usable_lba\":{},\n  \"required_extent_bytes\":{},\n  \"trailing_free_bytes\":{},\n  \"total_copy_bytes\":{},\n  \"duration_class\":\"{}\",\n  \"free_space_delta_bytes\":{},\n  \"partitions\":[\n{}\n  ]\n}}\n",
            self.disk_guid,
            self.sector_size,
            self.destination_sectors,
            self.source_last_used_lba,
            self.first_usable_lba,
            self.last_usable_lba,
            self.required_extent_bytes,
            self.trailing_free_bytes,
            self.total_copy_bytes(),
            self.duration_class().as_str(),
            self.free_space_delta_bytes(),
            parts.join(",\n")
        )
    }

    pub fn parse_json(text: &str) -> Result<LayoutPlan, GraftError> {
        let mut reader = JsonReader { rest: text };
        reader.literal("{\n", "plan object")?;
        let disk_guid = reader.guid("  ", "disk_guid")?;
        let sector_size = reader.number(",\n  ", "sector_size")?;
        let destination_sectors = reader.number(",\n  ", "destination_sectors")?;
        let source_last_used_lba = reader.number(",\n  ", "source_last_used_lba")?;
        let first_usable_lba = reader.number(",\n  ", "first_usable_lba")?;
        let last_usable_lba = reader.number(",\n  ", "last_usable_lba")?;
        let required_extent_bytes = reader.number(",\n  ", "required_extent_bytes")?;
        let trailing_free_bytes = reader.number(",\n  ", "trailing_free_bytes")?;
        let total_copy_bytes: u64 = reader.number(",\n  ", "total_copy_bytes")?;
        let derived = if reader.rest.starts_with(",\n  \"duration_class\"") {
            let class = reader.string(",\n  ", "duration_class")?;
            let delta: u64 = reader.number(",\n  ", "free_space_delta_bytes")?;
            Some((class, delta))
        } else {
            None
        };
        reader.literal(",\n  \"partitions\":[\n", "`partitions`")?;
        let mut partitions = Vec::new();
        if !reader.rest.starts_with("\n  ]") {
            loop {
                partitions.push(reader.partition()?);
                if !reader.skip(",\n") {
                    break;
                }
            }
        }
        reader.literal("\n  ]\n}\n", "end of plan")?;
        if !reader.rest.is_empty() {
            return Err(plan_corrupt("text after the end of plan"));
        }
        let copied = partitions
            .iter()
            .try_fold(0u64, |sum, partition: &TargetPartition| {
                sum.checked_add(partition.copy_bytes)
            });
        if copied != Some(total_copy_bytes) {
            return Err(plan_corrupt(
                "`total_copy_bytes` does not match the partitions",
            ));
        }
        let plan = LayoutPlan {
            disk_guid,
            sector_size,
            destination_sectors,
            source_last_used_lba,
            partitions,
            required_extent_bytes,
            trailing_free_bytes,
            first_usable_lba,
            last_usable_lba,
        };
        let disagrees = derived.is_some_and(|(class, delta)| {
            class != plan.duration_class().as_str() || delta != plan.free_space_delta_bytes()
        });
        if disagrees {
            return Err(plan_corrupt(
                "`duration_class` or `free_space_delta_bytes` does not match the plan",
            ));
        }
        Ok(plan)
    }

    pub fn segments_for(&self, partition: &TargetPartition, chunk_bytes: u64) -> Vec<(u64, u64)> {
        let mut segments = Vec::new();
        let mut remaining = partition.copy_bytes;
        let mut offset = 0u64;
        while remaining > 0 {
            let len = remaining.min(chunk_bytes);
            segments.push((offset, len));
            offset += len;
            remaining -= len;
        }
        segments
    }
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for character in value.chars() {
        let code = character as u32;
        if code == 92 {
            out.push_str("\\\\");
        } else if code == 34 {
            out.push_str("\\\"");
        } else if code == 10 {
            out.push_str("\\n");
        } else if code == 13 {
            out.push_str("\\r");
        } else if code == 9 {
            out.push_str("\\t");
        } else {
            out.push(character);
        }
    }
    out
}

fn plan_corrupt(reason: impl Into<String>) -> GraftError {
    GraftError::PlanCorrupt(reason.into())
}

struct JsonReader<'a> {
    rest: &'a str,
}

impl JsonReader<'_> {
    fn skip(&mut self, text: &str) -> bool {
        match self.rest.strip_prefix(text) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn literal(&mut self, text: &str, what: &str) -> Result<(), GraftError> {
        if self.skip(text) {
            Ok(())
        } else {
            Err(plan_corrupt(format!("expected {what}")))
        }
    }

    fn key(&mut self, lead: &str, key: &str) -> Result<(), GraftError> {
        self.literal(&format!("{lead}\"{key}\":"), &format!("`{key}`"))
    }

    fn number<T: std::str::FromStr>(&mut self, lead: &str, key: &str) -> Result<T, GraftError> {
        self.key(lead, key)?;
        let end = self
            .rest
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(self.rest.len());
        let (digits, rest) = self.rest.split_at(end);
        let value = (crate::manifest::canonical_decimal(digits)
            && rest.starts_with([',', '}', '\n']))
        .then(|| digits.parse::<T>().ok())
        .flatten()
        .ok_or_else(|| plan_corrupt(format!("bad value for `{key}`")))?;
        self.rest = rest;
        Ok(value)
    }

    fn string(&mut self, lead: &str, key: &str) -> Result<String, GraftError> {
        self.key(lead, key)?;
        let bad = || plan_corrupt(format!("bad value for `{key}`"));
        let mut characters = self.rest.strip_prefix('"').ok_or_else(bad)?.chars();
        let mut out = String::new();
        loop {
            match characters.next().ok_or_else(bad)? {
                '"' => break,
                '\\' => out.push(match characters.next().ok_or_else(bad)? {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    escaped @ ('"' | '\\') => escaped,
                    _ => return Err(bad()),
                }),
                '\n' | '\r' | '\t' => return Err(bad()),
                other => out.push(other),
            }
        }
        self.rest = characters.as_str();
        Ok(out)
    }

    fn guid(&mut self, lead: &str, key: &str) -> Result<Guid, GraftError> {
        let text = self.string(lead, key)?;
        Guid::parse(&text)
            .ok()
            .filter(|guid| guid.to_upper_string() == text)
            .ok_or_else(|| plan_corrupt(format!("bad value for `{key}`")))
    }

    fn partition(&mut self) -> Result<TargetPartition, GraftError> {
        use crate::facts::PartitionKind;
        self.literal("    {", "partition object")?;
        let source_index = self.number("", "source_index")?;
        let kind = match self.string(",", "kind")?.as_str() {
            "ESP" => PartitionKind::Esp,
            "MSR" => PartitionKind::Msr,
            "Windows" => PartitionKind::Windows,
            "WinRE" => PartitionKind::WinRe,
            "Basic" => PartitionKind::Basic,
            "LDM" => PartitionKind::LdmMeta,
            "Other" => PartitionKind::Other,
            _ => return Err(plan_corrupt("bad value for `kind`")),
        };
        let type_guid = self.guid(",", "type_guid")?;
        let new_unique_guid = self.guid(",", "unique_guid")?;
        let source_first_lba = self.number(",", "source_first_lba")?;
        let source_last_lba = self.number(",", "source_last_lba")?;
        let first_lba = self.number(",", "first_lba")?;
        let last_lba = self.number(",", "last_lba")?;
        let attributes = self.number(",", "attributes")?;
        let name = self.string(",", "name")?;
        let action = match self.string(",", "action")?.as_str() {
            "copy" => TargetAction::Copy,
            "create" => TargetAction::CreateEmpty,
            _ => return Err(plan_corrupt("bad value for `action`")),
        };
        let copy_bytes = self.number(",", "copy_bytes")?;
        self.literal("}", "end of partition object")?;
        Ok(TargetPartition {
            source_index,
            kind,
            type_guid,
            new_unique_guid,
            source_first_lba,
            source_last_lba,
            first_lba,
            last_lba,
            attributes,
            name,
            action,
            copy_bytes,
        })
    }
}

fn align_up(value: u64, alignment: u64) -> u64 {
    if alignment == 0 {
        return value;
    }
    let remainder = value % alignment;
    if remainder == 0 {
        value
    } else {
        value + (alignment - remainder)
    }
}

pub fn validate_source(source: &SourceFacts) -> Result<(), PlanError> {
    if source.partitions.is_empty() {
        return Err(PlanError::SourceEmpty);
    }
    let mut ordered = source.partitions.clone();
    ordered.sort_by_key(|partition| partition.first_lba);
    let sector_size = source.disk.sector_size;
    let bounds = matches!(sector_size, 512 | 4096).then(|| {
        let reserved = gpt_reserved_sectors(sector_size);
        let sectors = source.disk.capacity_bytes / u64::from(sector_size);
        (reserved, sectors.saturating_sub(reserved))
    });
    let mut previous: Option<&SourcePartition> = None;
    for partition in &ordered {
        if let Some((reserved, last_usable)) = bounds {
            if partition.first_lba < reserved || partition.last_lba > last_usable {
                return Err(PlanError::OutOfBounds {
                    partition: partition.index,
                    last_lba: partition.last_lba,
                    last_usable,
                });
            }
        }
        if partition.sector_len() == 0 {
            return Err(PlanError::EmptyPartition {
                index: partition.index,
            });
        }
        if let Some(prior) = previous {
            if partition.first_lba <= prior.last_lba {
                return Err(PlanError::PartitionsOverlap {
                    first: prior.index,
                    second: partition.index,
                });
            }
            if partition.index <= prior.index {
                return Err(PlanError::PartitionsUnordered {
                    previous: prior.index,
                    current: partition.index,
                });
            }
        }
        previous = Some(partition);
    }
    Ok(())
}

fn guid_base(seed: &[u8; 32], source: &[SourcePartition]) -> u32 {
    let taken: std::collections::BTreeSet<Guid> = source
        .iter()
        .map(|partition| partition.unique_guid)
        .collect();
    let block = source.len() as u32 + 1;
    let mut base = 0;
    while (base..base + block).any(|counter| taken.contains(&Guid::derive(seed, counter))) {
        base += block;
    }
    base
}

pub fn build_plan(
    source: &SourceFacts,
    destination: &DiskFacts,
    seed: &[u8; 32],
) -> Result<LayoutPlan, PlanError> {
    validate_source(source)?;
    if destination.sector_size != source.disk.sector_size {
        return Err(PlanError::SectorSizeMismatch {
            source: source.disk.sector_size,
            destination: destination.sector_size,
        });
    }
    if !matches!(destination.sector_size, 512 | 4096) {
        return Err(PlanError::SectorSizeUnsupported(destination.sector_size));
    }
    let sector_size = destination.sector_size as u64;
    let destination_sectors = destination.capacity_bytes / sector_size;
    let reserved_sectors = gpt_reserved_sectors(destination.sector_size);
    if destination_sectors <= reserved_sectors * 2 {
        return Err(PlanError::InsufficientCapacity {
            required: reserved_sectors * 2,
            available: destination_sectors,
        });
    }
    let last_usable_lba = destination_sectors - reserved_sectors;
    let required_extent_bytes = (source.last_used_lba() + 1) * sector_size;
    if required_extent_bytes > destination.capacity_bytes {
        return Err(PlanError::InsufficientCapacity {
            required: required_extent_bytes,
            available: destination.capacity_bytes,
        });
    }
    let alignment_sectors = ALIGNMENT_BYTES / sector_size;
    let first_usable_lba = reserved_sectors;
    let guids = guid_base(seed, &source.partitions);
    let disk_guid = Guid::derive(seed, guids);
    let mut partitions = Vec::with_capacity(source.partitions.len());
    let mut cursor = align_up(first_usable_lba, alignment_sectors.max(1));
    let mut ordered = source.partitions.clone();
    ordered.sort_by_key(|partition| partition.first_lba);
    for (sequence, partition) in ordered.iter().enumerate() {
        let length = partition.sector_len();
        if length == 0 {
            return Err(PlanError::EmptyPartition {
                index: partition.index,
            });
        }
        let first_lba = align_up(cursor, alignment_sectors.max(1));
        let last_lba = first_lba + length - 1;
        if last_lba > last_usable_lba {
            return Err(PlanError::OutOfBounds {
                partition: partition.index,
                last_lba,
                last_usable: last_usable_lba,
            });
        }
        let action = if partition.kind == crate::facts::PartitionKind::Msr {
            TargetAction::CreateEmpty
        } else {
            TargetAction::Copy
        };
        let copy_bytes = match action {
            TargetAction::Copy => length * sector_size,
            TargetAction::CreateEmpty => 0,
        };
        partitions.push(TargetPartition {
            source_index: partition.index,
            kind: partition.kind,
            type_guid: partition.type_guid,
            new_unique_guid: Guid::derive(seed, guids + sequence as u32 + 1),
            source_first_lba: partition.first_lba,
            source_last_lba: partition.last_lba,
            first_lba,
            last_lba,
            attributes: partition.attributes,
            name: partition.name.clone(),
            action,
            copy_bytes,
        });
        cursor = last_lba + 1;
    }
    let used_bytes = cursor * sector_size;
    let trailing_free_bytes = destination.capacity_bytes.saturating_sub(used_bytes);
    Ok(LayoutPlan {
        disk_guid,
        sector_size: destination.sector_size,
        destination_sectors,
        source_last_used_lba: source.last_used_lba(),
        partitions,
        required_extent_bytes,
        trailing_free_bytes,
        first_usable_lba,
        last_usable_lba,
    })
}

pub fn expected_type_guid(kind: crate::facts::PartitionKind, actual: Guid) -> Guid {
    match kind {
        crate::facts::PartitionKind::Esp => ESP_TYPE,
        crate::facts::PartitionKind::Msr => MSR_TYPE,
        crate::facts::PartitionKind::WinRe => WINRE_TYPE,
        crate::facts::PartitionKind::Windows => actual,
        _ => actual,
    }
}

pub fn is_basic_data(guid: &Guid) -> bool {
    *guid == BASIC_DATA_TYPE
}
