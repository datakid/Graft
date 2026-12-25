use crate::parse::{GptPartition, ParseError, LDM_METADATA_TYPE};
use graft_core::facts::{Firmware, PartitionKind, SourcePartition};
use graft_core::guid::Guid;

pub const FIRMWARE_TYPE_BIOS: i32 = 1;
pub const FIRMWARE_TYPE_UEFI: i32 = 2;

const VIRTUAL_MARKS: [&str; 10] = [
    "virtual machine",
    "virtualbox",
    "innotek",
    "vmware",
    "qemu",
    "kvm",
    "xen",
    "parallels",
    "google compute engine",
    "amazon ec2",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionVolume {
    pub offset_bytes: u64,
    pub fs: String,
    pub used_bytes: u64,
}

fn invalid(what: &'static str, value: u64) -> ParseError {
    ParseError::Invalid { what, value }
}

pub fn firmware_from_raw(raw: i32) -> Result<Firmware, ParseError> {
    match raw {
        FIRMWARE_TYPE_BIOS => Ok(Firmware::Bios),
        FIRMWARE_TYPE_UEFI => Ok(Firmware::Uefi),
        other => Err(invalid("firmware type", other as u64)),
    }
}

pub fn parse_build_number(text: &str) -> Result<u32, ParseError> {
    match text.parse::<u32>() {
        Ok(build) if build > 0 && text.bytes().all(|byte| byte.is_ascii_digit()) => Ok(build),
        _ => Err(invalid("windows build number", text.len() as u64)),
    }
}

pub fn secure_boot_from_value(value: u32) -> Result<bool, ParseError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(invalid("secure boot state", u64::from(other))),
    }
}

pub fn is_virtual_machine(manufacturer: &str, product: &str) -> bool {
    let manufacturer = manufacturer.to_ascii_lowercase();
    let product = product.to_ascii_lowercase();
    VIRTUAL_MARKS
        .iter()
        .any(|mark| manufacturer.contains(mark) || product.contains(mark))
}

pub fn used_bytes(total: u64, free: u64) -> Result<u64, ParseError> {
    total
        .checked_sub(free)
        .ok_or_else(|| invalid("free space above the volume size", free))
}

pub fn spans_disks(source_disk: u32, system_disks: &[u32], windows_disks: &[u32]) -> bool {
    system_disks
        .iter()
        .chain(windows_disks)
        .any(|&disk| disk != source_disk)
}

pub fn partition_kind(type_guid: &Guid) -> PartitionKind {
    if *type_guid == LDM_METADATA_TYPE {
        PartitionKind::LdmMeta
    } else {
        SourcePartition::classify(type_guid)
    }
}

pub fn source_partitions(
    partitions: &[GptPartition],
    sector_size: u32,
    volumes: &[PartitionVolume],
    windows_offset: u64,
) -> Result<(Vec<SourcePartition>, u32), ParseError> {
    let sector = u64::from(sector_size);
    if sector == 0 {
        return Err(invalid("sector size", 0));
    }
    let mut ordered: Vec<&GptPartition> = partitions.iter().collect();
    ordered.sort_by_key(|partition| partition.offset_bytes);
    let mut windows_index = None;
    let mut facts = Vec::with_capacity(ordered.len());
    for (index, partition) in (1u32..).zip(ordered) {
        if partition.offset_bytes % sector != 0 {
            return Err(invalid("partition start", partition.offset_bytes));
        }
        if partition.len_bytes == 0 || partition.len_bytes % sector != 0 {
            return Err(invalid("partition length", partition.len_bytes));
        }
        let end = partition
            .offset_bytes
            .checked_add(partition.len_bytes)
            .ok_or_else(|| invalid("partition end", partition.offset_bytes))?;
        let holds_windows = partition.offset_bytes == windows_offset;
        if holds_windows {
            windows_index = Some(index);
        }
        let volume = volumes
            .iter()
            .find(|volume| volume.offset_bytes == partition.offset_bytes);
        facts.push(SourcePartition {
            index,
            kind: partition_kind(&partition.type_guid),
            type_guid: partition.type_guid,
            unique_guid: partition.unique_guid,
            first_lba: partition.offset_bytes / sector,
            last_lba: end / sector - 1,
            attributes: partition.attributes,
            name: partition.name.clone(),
            fs: volume.map(|volume| volume.fs.clone()).unwrap_or_default(),
            used_bytes: volume.map(|volume| volume.used_bytes).unwrap_or(0),
        });
    }
    let windows_index = windows_index
        .ok_or_else(|| invalid("no partition at the windows volume", windows_offset))?;
    for partition in &mut facts {
        partition.reclassify_as_windows(windows_index);
    }
    Ok((facts, windows_index))
}

#[cfg(windows)]
pub use live::read_source_facts;
#[cfg(all(windows, feature = "live-vhd"))]
pub use live::read_vhd_source_facts;

#[cfg(windows)]
mod live {
    use super::{
        firmware_from_raw, is_virtual_machine, parse_build_number, secure_boot_from_value,
        source_partitions, spans_disks, used_bytes, PartitionVolume,
    };
    use crate::disk::read_layout_buffer;
    use crate::enumerate::{enumerate_disk_facts, system_volume_extents, windows_volume_extents};
    use crate::error::WinError;
    use crate::ffi::last_error;
    use crate::parse::{parse_gpt_partitions, wide_until_nul, ParseError};
    use crate::privilege::is_elevated;
    #[cfg(feature = "live-vhd")]
    use graft_core::facts::BusType;
    use graft_core::facts::{DiskFacts, Firmware, PartitionStyle, SourceFacts};
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    use windows_sys::Win32::System::SystemInformation::GetFirmwareType;

    const TEXT_CHARS: usize = 512;
    const VERSION_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    const SECURE_BOOT_KEY: &str = r"SYSTEM\CurrentControlSet\Control\SecureBoot\State";
    const BIOS_KEY: &str = r"HARDWARE\DESCRIPTION\System\BIOS";

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn invalid(api: &'static str, error: ParseError) -> WinError {
        WinError::new(api, ERROR_INVALID_DATA, error.to_string())
    }

    fn registry_value(
        key: &str,
        name: &str,
        flags: u32,
        data: *mut c_void,
        bytes: u32,
    ) -> Result<(), WinError> {
        let wide_key = to_wide(key);
        let wide_name = to_wide(name);
        let mut size = bytes;
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                wide_key.as_ptr(),
                wide_name.as_ptr(),
                flags,
                ptr::null_mut(),
                data,
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(WinError::new(
                "RegGetValueW",
                status,
                format!(r"HKLM\{key}\{name}"),
            ));
        }
        Ok(())
    }

    fn registry_text(key: &str, name: &str) -> Result<String, WinError> {
        let mut buffer = [0u16; TEXT_CHARS];
        registry_value(
            key,
            name,
            RRF_RT_REG_SZ,
            buffer.as_mut_ptr().cast::<c_void>(),
            (TEXT_CHARS * size_of::<u16>()) as u32,
        )?;
        wide_until_nul(&buffer, "registry text").map_err(|error| invalid("RegGetValueW", error))
    }

    fn registry_number(key: &str, name: &str) -> Result<u32, WinError> {
        let mut value = 0u32;
        registry_value(
            key,
            name,
            RRF_RT_REG_DWORD,
            (&mut value as *mut u32).cast::<c_void>(),
            size_of::<u32>() as u32,
        )?;
        Ok(value)
    }

    fn firmware() -> Result<Firmware, WinError> {
        let mut raw = 0i32;
        if unsafe { GetFirmwareType(&mut raw) } == 0 {
            return Err(WinError::new(
                "GetFirmwareType",
                last_error(),
                "firmware type",
            ));
        }
        firmware_from_raw(raw).map_err(|error| invalid("GetFirmwareType", error))
    }

    fn secure_boot(firmware: Firmware) -> Result<bool, WinError> {
        if firmware == Firmware::Bios {
            return Ok(false);
        }
        let value = registry_number(SECURE_BOOT_KEY, "UEFISecureBootEnabled")?;
        secure_boot_from_value(value).map_err(|error| invalid("RegGetValueW", error))
    }

    fn volume_used_bytes(guid_path: &str) -> Result<u64, WinError> {
        let root = to_wide(&format!("{}\\", guid_path.trim_end_matches('\\')));
        let mut total = 0u64;
        let mut free = 0u64;
        let done =
            unsafe { GetDiskFreeSpaceExW(root.as_ptr(), ptr::null_mut(), &mut total, &mut free) };
        if done == 0 {
            return Err(WinError::new(
                "GetDiskFreeSpaceExW",
                last_error(),
                guid_path,
            ));
        }
        used_bytes(total, free).map_err(|error| invalid("GetDiskFreeSpaceExW", error))
    }

    fn partition_volumes(disk: &DiskFacts) -> Result<Vec<PartitionVolume>, WinError> {
        disk.volumes
            .iter()
            .map(|volume| {
                Ok(PartitionVolume {
                    offset_bytes: volume.offset_bytes,
                    fs: volume.fs.clone(),
                    used_bytes: if volume.fs.is_empty() {
                        0
                    } else {
                        volume_used_bytes(&volume.guid_path)?
                    },
                })
            })
            .collect()
    }

    pub fn read_source_facts(index: u32) -> Result<SourceFacts, WinError> {
        let failed =
            |context: String| WinError::new("read_source_facts", ERROR_INVALID_DATA, context);
        let disk = enumerate_disk_facts()?
            .into_iter()
            .find(|disk| disk.index == index)
            .ok_or_else(|| failed(format!("there is no disk {index}")))?;
        let windows = windows_volume_extents()?;
        let system = system_volume_extents()?;
        let windows_offset = windows
            .iter()
            .find(|extent| extent.disk_number == index)
            .map(|extent| extent.offset_bytes)
            .ok_or_else(|| {
                failed(format!(
                    "the running Windows installation is not on disk {index}"
                ))
            })?;
        let (partitions, windows_partition_index) = if disk.partition_style == PartitionStyle::Gpt {
            let layout = read_layout_buffer(index)?;
            let entries =
                parse_gpt_partitions(&layout).map_err(|error| invalid("DeviceIoControl", error))?;
            source_partitions(
                &entries,
                disk.sector_size,
                &partition_volumes(&disk)?,
                windows_offset,
            )
            .map_err(|error| invalid("DeviceIoControl", error))?
        } else {
            (Vec::new(), 0)
        };
        let firmware = firmware()?;
        let disks_of = |extents: &[crate::parse::VolumeExtent]| {
            extents
                .iter()
                .map(|extent| extent.disk_number)
                .collect::<Vec<u32>>()
        };
        Ok(SourceFacts {
            multi_disk: spans_disks(index, &disks_of(&system), &disks_of(&windows)),
            windows_build: parse_build_number(&registry_text(VERSION_KEY, "CurrentBuildNumber")?)
                .map_err(|error| invalid("RegGetValueW", error))?,
            secure_boot: secure_boot(firmware)?,
            firmware,
            elevated: is_elevated()?,
            virtual_machine: is_virtual_machine(
                &registry_text(BIOS_KEY, "SystemManufacturer")?,
                &registry_text(BIOS_KEY, "SystemProductName")?,
            ),
            partitions,
            windows_partition_index,
            disk,
        })
    }

    #[cfg(feature = "live-vhd")]
    pub fn read_vhd_source_facts(index: u32, windows_root: &str) -> Result<SourceFacts, WinError> {
        let failed =
            |context: String| WinError::new("read_vhd_source_facts", ERROR_INVALID_DATA, context);
        let mut disk = enumerate_disk_facts()?
            .into_iter()
            .find(|disk| disk.index == index)
            .ok_or_else(|| failed(format!("there is no disk {index}")))?;
        if disk.bus != BusType::Virtual {
            return Err(failed(format!("disk {index} is not a virtual disk file")));
        }
        let windows_offset = disk
            .volumes
            .iter()
            .find(|volume| {
                volume
                    .mount_point
                    .as_deref()
                    .is_some_and(|mount| mount.eq_ignore_ascii_case(windows_root))
            })
            .map(|volume| volume.offset_bytes)
            .ok_or_else(|| failed(format!("{windows_root} is not on disk {index}")))?;
        let layout = read_layout_buffer(index)?;
        let entries =
            parse_gpt_partitions(&layout).map_err(|error| invalid("DeviceIoControl", error))?;
        let (partitions, windows_partition_index) = source_partitions(
            &entries,
            disk.sector_size,
            &partition_volumes(&disk)?,
            windows_offset,
        )
        .map_err(|error| invalid("DeviceIoControl", error))?;
        disk.system_flag = true;
        disk.boot_flag = true;
        Ok(SourceFacts {
            disk,
            windows_build: 22631,
            firmware: Firmware::Uefi,
            secure_boot: false,
            elevated: is_elevated()?,
            partitions,
            multi_disk: false,
            windows_partition_index,
            virtual_machine: true,
        })
    }
}
