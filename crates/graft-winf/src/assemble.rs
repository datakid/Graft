use crate::error::WinError;
use crate::liveness::ERROR_INVALID_PARAMETER;
use crate::parse::VolumeExtent;
use graft_core::{DiskFacts, VolumeFacts};
use std::fmt;
use std::time::Duration;

pub const ERROR_INVALID_FUNCTION: u32 = 1;
pub const ERROR_ACCESS_DENIED: u32 = 5;
const RETRY_PAUSE: Duration = Duration::from_millis(50);
pub const ERROR_NOT_READY: u32 = 21;
pub const ERROR_UNRECOGNIZED_VOLUME: u32 = 1005;
pub const ERROR_NO_MEDIA_IN_DRIVE: u32 = 1112;

pub fn extents_error_means_no_disk(code: u32) -> bool {
    matches!(
        code,
        ERROR_NOT_READY | ERROR_INVALID_FUNCTION | ERROR_NO_MEDIA_IN_DRIVE
    )
}

pub fn information_error_keeps_volume(code: u32) -> bool {
    matches!(
        code,
        ERROR_UNRECOGNIZED_VOLUME | ERROR_ACCESS_DENIED | ERROR_NOT_READY
    )
}

pub fn encrypted_unless_proven_otherwise(probe: Result<bool, WinError>) -> Result<bool, WinError> {
    match probe {
        Err(error) if error.code() == ERROR_NOT_READY => Ok(true),
        other => other,
    }
}

pub fn disk_has_no_media(code: u32) -> bool {
    matches!(code, ERROR_NOT_READY | ERROR_NO_MEDIA_IN_DRIVE)
}

pub fn skip_volume_without_disk<T>(extents: Result<T, WinError>) -> Result<Option<T>, WinError> {
    match extents {
        Ok(value) => Ok(Some(value)),
        Err(error) if extents_error_means_no_disk(error.code()) => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn keep_volume_without_information(
    information: Result<(String, String), WinError>,
) -> Result<Option<(String, String)>, WinError> {
    match information {
        Ok(pair) => Ok(Some(pair)),
        Err(error) if information_error_keeps_volume(error.code()) => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn volume_information(
    mut query: impl FnMut() -> Result<(String, String), WinError>,
) -> Result<Option<(String, String)>, WinError> {
    let mut information = query();
    if matches!(&information, Err(error) if error.code() == ERROR_INVALID_PARAMETER) {
        std::thread::sleep(RETRY_PAUSE);
        information = query();
    }
    keep_volume_without_information(information)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeRecord {
    pub guid_path: String,
    pub mount_point: Option<String>,
    pub label: String,
    pub fs: String,
    pub encrypted: bool,
    pub page_file: bool,
    pub hibernation_file: bool,
    pub extents: Vec<VolumeExtent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssembleError {
    DuplicateDisk {
        index: u32,
    },
    VolumeWithoutExtents {
        guid_path: String,
    },
    VolumeOnUnknownDisk {
        guid_path: String,
        disk_index: u32,
    },
    DirectoryVolumeNotFound {
        directory: &'static str,
        guid_path: String,
    },
}

impl fmt::Display for AssembleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssembleError::DuplicateDisk { index } => {
                write!(f, "disk {index} was enumerated twice")
            }
            AssembleError::VolumeWithoutExtents { guid_path } => {
                write!(f, "volume {guid_path} reports no disk extents")
            }
            AssembleError::VolumeOnUnknownDisk {
                guid_path,
                disk_index,
            } => write!(
                f,
                "volume {guid_path} lies on disk {disk_index} which was not enumerated"
            ),
            AssembleError::DirectoryVolumeNotFound {
                directory,
                guid_path,
            } => write!(
                f,
                "the {directory} directory is on volume {guid_path} which was not enumerated"
            ),
        }
    }
}

impl std::error::Error for AssembleError {}

fn mark_disks(
    disks: &mut [DiskFacts],
    volumes: &[VolumeRecord],
    volume_path: &str,
    directory: &'static str,
    set: fn(&mut DiskFacts),
) -> Result<(), AssembleError> {
    let mut found = false;
    for volume in volumes
        .iter()
        .filter(|volume| volume.guid_path.eq_ignore_ascii_case(volume_path))
    {
        found = true;
        for extent in &volume.extents {
            if let Some(disk) = disks
                .iter_mut()
                .find(|disk| disk.index == extent.disk_number)
            {
                set(disk);
            }
        }
    }
    if found {
        Ok(())
    } else {
        Err(AssembleError::DirectoryVolumeNotFound {
            directory,
            guid_path: volume_path.to_string(),
        })
    }
}

pub fn assemble_disks(
    mut disks: Vec<DiskFacts>,
    volumes: &[VolumeRecord],
    system_volume: &str,
    windows_volume: &str,
) -> Result<Vec<DiskFacts>, AssembleError> {
    for (position, disk) in disks.iter().enumerate() {
        if disks[..position]
            .iter()
            .any(|seen| seen.index == disk.index)
        {
            return Err(AssembleError::DuplicateDisk { index: disk.index });
        }
    }
    for volume in volumes {
        if volume.extents.is_empty() {
            return Err(AssembleError::VolumeWithoutExtents {
                guid_path: volume.guid_path.clone(),
            });
        }
        for extent in &volume.extents {
            let disk = disks
                .iter_mut()
                .find(|disk| disk.index == extent.disk_number)
                .ok_or_else(|| AssembleError::VolumeOnUnknownDisk {
                    guid_path: volume.guid_path.clone(),
                    disk_index: extent.disk_number,
                })?;
            disk.volumes.push(VolumeFacts {
                guid_path: volume.guid_path.clone(),
                mount_point: volume.mount_point.clone(),
                label: volume.label.clone(),
                fs: volume.fs.clone(),
                encrypted: volume.encrypted,
                page_file: volume.page_file,
                hibernation_file: volume.hibernation_file,
                disk_index: extent.disk_number,
                offset_bytes: extent.offset_bytes,
                len_bytes: extent.len_bytes,
            });
        }
    }
    for disk in &mut disks {
        disk.volumes.sort_by(|left, right| {
            left.offset_bytes
                .cmp(&right.offset_bytes)
                .then_with(|| left.guid_path.cmp(&right.guid_path))
        });
    }
    mark_disks(&mut disks, volumes, system_volume, "system", |disk| {
        disk.system_flag = true
    })?;
    mark_disks(&mut disks, volumes, windows_volume, "windows", |disk| {
        disk.boot_flag = true
    })?;
    Ok(disks)
}
