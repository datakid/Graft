use crate::guid::{BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionStyle {
    Gpt,
    Mbr,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusType {
    Nvme,
    Sata,
    Usb,
    Raid,
    Virtual,
    Other,
}

impl BusType {
    pub fn as_str(&self) -> &'static str {
        match self {
            BusType::Nvme => "NVMe",
            BusType::Sata => "SATA",
            BusType::Usb => "USB",
            BusType::Raid => "RAID",
            BusType::Virtual => "Virtual",
            BusType::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firmware {
    Uefi,
    Bios,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionKind {
    Esp,
    Msr,
    Windows,
    WinRe,
    Basic,
    LdmMeta,
    Other,
}

impl PartitionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            PartitionKind::Esp => "ESP",
            PartitionKind::Msr => "MSR",
            PartitionKind::Windows => "Windows",
            PartitionKind::WinRe => "WinRE",
            PartitionKind::Basic => "Basic",
            PartitionKind::LdmMeta => "LDM",
            PartitionKind::Other => "Other",
        }
    }
}

pub const NO_TABLE: &str = "no partition table Windows can read; it may still hold data";
pub const NO_VOLUMES: &str = "no volumes Windows can see; it may still hold data";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeFacts {
    pub guid_path: String,
    pub mount_point: Option<String>,
    pub label: String,
    pub fs: String,
    pub encrypted: bool,
    pub page_file: bool,
    pub hibernation_file: bool,
    pub disk_index: u32,
    pub offset_bytes: u64,
    pub len_bytes: u64,
}

impl VolumeFacts {
    pub fn describe(&self) -> String {
        let letter = self
            .mount_point
            .as_deref()
            .map_or("no letter", |path| path.trim_end_matches('\\'));
        let label = if self.label.is_empty() {
            "no label"
        } else {
            &self.label
        };
        let file_system = if self.fs.is_empty() {
            "unknown file system"
        } else {
            &self.fs
        };
        let size = match self.len_bytes {
            bytes if bytes >= 1_000_000_000 => format!("{} GB", bytes / 1_000_000_000),
            bytes => format!("{} MB", bytes / 1_000_000),
        };
        format!("{letter} · {label} · {file_system} · {size}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskFacts {
    pub index: u32,
    pub model: String,
    pub serial: String,
    pub bus: BusType,
    pub capacity_bytes: u64,
    pub sector_size: u32,
    pub partition_style: PartitionStyle,
    pub removable: bool,
    pub read_only: bool,
    pub dynamic: bool,
    pub storage_spaces: bool,
    pub system_flag: bool,
    pub boot_flag: bool,
    pub smart_flagged: bool,
    pub volumes: Vec<VolumeFacts>,
}

impl DiskFacts {
    pub fn sectors(&self) -> u64 {
        if self.sector_size == 0 {
            0
        } else {
            self.capacity_bytes / self.sector_size as u64
        }
    }

    pub fn has_mounted_volume(&self) -> bool {
        self.volumes
            .iter()
            .any(|volume| volume.mount_point.is_some())
    }

    pub fn hosts_page_file(&self) -> bool {
        self.volumes
            .iter()
            .any(|volume| volume.page_file || volume.hibernation_file)
    }

    pub fn any_encrypted(&self) -> bool {
        self.volumes.iter().any(|volume| volume.encrypted)
    }

    pub fn content_lines(&self) -> Vec<String> {
        let mut volumes: Vec<&VolumeFacts> = self.volumes.iter().collect();
        if volumes.is_empty() {
            let line = match self.partition_style {
                PartitionStyle::Unknown => NO_TABLE,
                PartitionStyle::Gpt | PartitionStyle::Mbr => NO_VOLUMES,
            };
            return vec![line.to_string()];
        }
        volumes.sort_by_key(|volume| volume.offset_bytes);
        volumes.into_iter().map(VolumeFacts::describe).collect()
    }

    pub fn describe(&self) -> String {
        format!(
            "disk {} · {} · {} · {} GB · {} B sectors · serial {}",
            self.index,
            self.model,
            self.bus.as_str(),
            self.capacity_bytes / 1_000_000_000,
            self.sector_size,
            if self.serial.is_empty() {
                "<unknown>"
            } else {
                &self.serial
            }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePartition {
    pub index: u32,
    pub kind: PartitionKind,
    pub type_guid: crate::guid::Guid,
    pub unique_guid: crate::guid::Guid,
    pub first_lba: u64,
    pub last_lba: u64,
    pub attributes: u64,
    pub name: String,
    pub fs: String,
    pub used_bytes: u64,
}

impl SourcePartition {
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

    pub fn has_required_attribute(&self) -> bool {
        self.attributes & (1u64 << 63) != 0
    }

    pub fn classify(type_guid: &crate::guid::Guid) -> PartitionKind {
        if *type_guid == ESP_TYPE {
            PartitionKind::Esp
        } else if *type_guid == MSR_TYPE {
            PartitionKind::Msr
        } else if *type_guid == WINRE_TYPE {
            PartitionKind::WinRe
        } else if *type_guid == BASIC_DATA_TYPE {
            PartitionKind::Basic
        } else {
            PartitionKind::Other
        }
    }

    pub fn reclassify_as_windows(&mut self, windows_index: u32) {
        if self.index == windows_index && self.kind == PartitionKind::Basic {
            self.kind = PartitionKind::Windows;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFacts {
    pub disk: DiskFacts,
    pub windows_build: u32,
    pub firmware: Firmware,
    pub secure_boot: bool,
    pub elevated: bool,
    pub partitions: Vec<SourcePartition>,
    pub multi_disk: bool,
    pub windows_partition_index: u32,
    pub virtual_machine: bool,
}

impl SourceFacts {
    pub fn esp(&self) -> Option<&SourcePartition> {
        self.partitions
            .iter()
            .find(|partition| partition.kind == PartitionKind::Esp)
    }

    pub fn windows_partition(&self) -> Option<&SourcePartition> {
        self.partitions
            .iter()
            .find(|partition| partition.index == self.windows_partition_index)
    }

    pub fn last_used_lba(&self) -> u64 {
        self.partitions
            .iter()
            .map(|partition| partition.last_lba)
            .max()
            .unwrap_or(0)
    }

    pub fn has_esp(&self) -> bool {
        self.esp().is_some()
    }

    pub fn has_stray_windows_partition(&self) -> bool {
        self.partitions.iter().any(|partition| {
            partition.kind == PartitionKind::Windows
                && partition.index != self.windows_partition_index
        })
    }

    pub fn non_ntfs_windows_partition(&self) -> Option<&SourcePartition> {
        self.partitions.iter().find(|partition| {
            partition.kind == PartitionKind::Windows && !partition.fs.eq_ignore_ascii_case("NTFS")
        })
    }

    pub fn non_ntfs_mounted_volume(&self) -> Option<(&SourcePartition, &VolumeFacts)> {
        let sector = u64::from(self.disk.sector_size);
        self.partitions
            .iter()
            .filter(|partition| partition.kind != PartitionKind::Esp)
            .find_map(|partition| {
                let start = partition.first_lba.checked_mul(sector)?;
                let volume = self.disk.volumes.iter().find(|volume| {
                    volume.offset_bytes == start
                        && volume.mount_point.is_some()
                        && !volume.fs.eq_ignore_ascii_case("NTFS")
                })?;
                Some((partition, volume))
            })
    }

    pub fn windows_used_ratio_percent(&self) -> Option<u32> {
        let partition = self.windows_partition()?;
        if partition.used_bytes == 0 {
            return None;
        }
        let total = partition.byte_len(self.disk.sector_size);
        if total == 0 {
            return None;
        }
        Some(((partition.used_bytes.saturating_mul(100)) / total) as u32)
    }
}
