use crate::assemble::{
    assemble_disks, keep_volume_without_information, skip_volume_without_disk, VolumeRecord,
};
use crate::disk::{enumerate_disk_identities, parsed, query};
use crate::error::WinError;
use crate::ffi::last_error;
use crate::parse::{
    drive_root, parse_multi_sz, parse_volume_extents, wide_returned, wide_until_nul, ParseError,
    VolumeExtent,
};
use crate::volume::{
    enumerate_volume_paths, normalise_volume_path, open_device, read_encryption_only,
    read_volume_flags,
};
use graft_core::{DiskFacts, VolumeFacts};
use std::ptr;
use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::Storage::FileSystem::{
    GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, GetVolumePathNamesForVolumeNameW,
    QueryDosDeviceW, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};

const DIRECTORY_CHARS: usize = 1024;
const VOLUME_NAME_CHARS: usize = 64;
const VOLUME_TEXT_CHARS: usize = 261;
const PATH_NAMES_CHARS: usize = 1024;
const EXTENTS_CAPACITY: usize = 65536;
const SETUP_KEY: &str = r"SYSTEM\Setup";
const SYSTEM_PARTITION_VALUE: &str = "SystemPartition";

fn invalid(api: &'static str, error: ParseError) -> WinError {
    WinError::new(api, ERROR_INVALID_DATA, error.to_string())
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn volume_root(guid_path: &str) -> String {
    format!("{}\\", guid_path.trim_end_matches('\\'))
}

pub(crate) fn system_directory() -> Result<String, WinError> {
    let mut buffer = [0u16; DIRECTORY_CHARS];
    let returned = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), DIRECTORY_CHARS as u32) };
    if returned == 0 {
        return Err(WinError::new(
            "GetSystemDirectoryW",
            last_error(),
            "system directory",
        ));
    }
    wide_returned(&buffer, returned, "system directory")
        .map_err(|error| invalid("GetSystemDirectoryW", error))
}

fn windows_directory() -> Result<String, WinError> {
    let mut buffer = [0u16; DIRECTORY_CHARS];
    let returned = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), DIRECTORY_CHARS as u32) };
    if returned == 0 {
        return Err(WinError::new(
            "GetWindowsDirectoryW",
            last_error(),
            "windows directory",
        ));
    }
    wide_returned(&buffer, returned, "windows directory")
        .map_err(|error| invalid("GetWindowsDirectoryW", error))
}

fn volume_of_directory(directory: &str) -> Result<String, WinError> {
    let root = drive_root(directory)
        .map_err(|error| invalid("GetVolumeNameForVolumeMountPointW", error))?;
    let wide_root = to_wide(&root);
    let mut buffer = [0u16; VOLUME_NAME_CHARS];
    let done = unsafe {
        GetVolumeNameForVolumeMountPointW(
            wide_root.as_ptr(),
            buffer.as_mut_ptr(),
            VOLUME_NAME_CHARS as u32,
        )
    };
    if done == 0 {
        return Err(WinError::new(
            "GetVolumeNameForVolumeMountPointW",
            last_error(),
            root,
        ));
    }
    wide_until_nul(&buffer, "volume name")
        .map_err(|error| invalid("GetVolumeNameForVolumeMountPointW", error))
}

fn label_and_file_system(guid_path: &str) -> Result<(String, String), WinError> {
    let root = to_wide(&volume_root(guid_path));
    let mut label = [0u16; VOLUME_TEXT_CHARS];
    let mut file_system = [0u16; VOLUME_TEXT_CHARS];
    let done = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            label.as_mut_ptr(),
            VOLUME_TEXT_CHARS as u32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            file_system.as_mut_ptr(),
            VOLUME_TEXT_CHARS as u32,
        )
    };
    if done == 0 {
        let first = last_error();
        if first == 87 {
            let start = std::time::Instant::now();
            let mut previous = first;
            for attempt in 0..200 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let again = unsafe {
                    GetVolumeInformationW(
                        root.as_ptr(),
                        label.as_mut_ptr(),
                        VOLUME_TEXT_CHARS as u32,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        ptr::null_mut(),
                        file_system.as_mut_ptr(),
                        VOLUME_TEXT_CHARS as u32,
                    )
                };
                let now = if again == 0 { last_error() } else { 0 };
                if attempt % 20 == 0 || now != previous {
                    eprintln!(
                        "PROBE87 {guid_path} attempt {attempt} ms {} code {now} fs {:?} mounts {:?} extents {:?}",
                        start.elapsed().as_millis(),
                        wide_until_nul(&file_system, "fs").ok(),
                        mount_points(guid_path),
                        volume_extents(guid_path)
                    );
                }
                previous = now;
                if now == 0 {
                    break;
                }
            }
        }
        return Err(WinError::new("GetVolumeInformationW", first, guid_path));
    }
    Ok((
        wide_until_nul(&label, "volume label")
            .map_err(|error| invalid("GetVolumeInformationW", error))?,
        wide_until_nul(&file_system, "file system name")
            .map_err(|error| invalid("GetVolumeInformationW", error))?,
    ))
}

pub(crate) fn mount_points(guid_path: &str) -> Result<Vec<String>, WinError> {
    let name = to_wide(&volume_root(guid_path));
    let mut capacity = PATH_NAMES_CHARS;
    for _ in 0..2 {
        let mut buffer = vec![0u16; capacity];
        let mut needed = 0u32;
        let done = unsafe {
            GetVolumePathNamesForVolumeNameW(
                name.as_ptr(),
                buffer.as_mut_ptr(),
                capacity as u32,
                &mut needed,
            )
        };
        if done != 0 {
            let names = parse_multi_sz(&buffer)
                .map_err(|error| invalid("GetVolumePathNamesForVolumeNameW", error))?;
            return Ok(names);
        }
        let code = last_error();
        if code != ERROR_MORE_DATA || needed as usize <= capacity {
            return Err(WinError::new(
                "GetVolumePathNamesForVolumeNameW",
                code,
                guid_path,
            ));
        }
        capacity = needed as usize;
    }
    Err(WinError::new(
        "GetVolumePathNamesForVolumeNameW",
        ERROR_MORE_DATA,
        guid_path,
    ))
}

pub(crate) fn volume_extents(guid_path: &str) -> Result<Vec<VolumeExtent>, WinError> {
    let device = normalise_volume_path(guid_path)?;
    let handle = open_device(&device, 0)?;
    let raw = query::<()>(
        &handle,
        IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
        None,
        EXTENTS_CAPACITY,
        "IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS",
    )?;
    parsed(
        "IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS",
        parse_volume_extents(&raw),
    )
}

pub(crate) fn volume_layouts() -> Result<Vec<(String, Vec<VolumeExtent>)>, WinError> {
    let mut layouts = Vec::new();
    for path in enumerate_volume_paths()? {
        if let Some(extents) = skip_volume_without_disk(volume_extents(&path))? {
            layouts.push((path, extents));
        }
    }
    Ok(layouts)
}

pub fn disk_mount_points(disk_index: u32) -> Result<Vec<String>, WinError> {
    let mut roots = Vec::new();
    for (path, extents) in volume_layouts()? {
        if extents
            .iter()
            .any(|extent| extent.disk_number == disk_index)
        {
            roots.extend(mount_points(&path)?);
        }
    }
    Ok(roots)
}

pub(crate) fn volumes_of_letter(letter: char) -> Result<Vec<(u32, VolumeFacts)>, WinError> {
    let root = format!("{letter}:\\");
    let extents = volume_extents(&format!(r"\\.\{letter}:"))?;
    Ok(extents
        .into_iter()
        .map(|extent| {
            let facts = VolumeFacts {
                guid_path: String::new(),
                mount_point: Some(root.clone()),
                label: String::new(),
                fs: String::new(),
                encrypted: false,
                page_file: false,
                hibernation_file: false,
                disk_index: extent.disk_number,
                offset_bytes: extent.offset_bytes,
                len_bytes: extent.len_bytes,
            };
            (extent.disk_number, facts)
        })
        .collect())
}

pub(crate) fn windows_volume_extents() -> Result<Vec<VolumeExtent>, WinError> {
    volume_extents(&volume_of_directory(&windows_directory()?)?)
}

fn device_name(guid_path: &str) -> Result<String, WinError> {
    let name = guid_path.trim_start_matches(r"\\?\").trim_end_matches('\\');
    let wide = to_wide(name);
    let mut buffer = [0u16; DIRECTORY_CHARS];
    let returned =
        unsafe { QueryDosDeviceW(wide.as_ptr(), buffer.as_mut_ptr(), DIRECTORY_CHARS as u32) };
    if returned == 0 {
        return Err(WinError::new("QueryDosDeviceW", last_error(), guid_path));
    }
    wide_until_nul(&buffer, "device name").map_err(|error| invalid("QueryDosDeviceW", error))
}

fn system_partition_device() -> Result<String, WinError> {
    let key = to_wide(SETUP_KEY);
    let value = to_wide(SYSTEM_PARTITION_VALUE);
    let mut buffer = [0u16; DIRECTORY_CHARS];
    let mut size = (DIRECTORY_CHARS * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(WinError::new(
            "RegGetValueW",
            status,
            format!(r"HKLM\{SETUP_KEY}\{SYSTEM_PARTITION_VALUE}"),
        ));
    }
    wide_until_nul(&buffer, "system partition").map_err(|error| invalid("RegGetValueW", error))
}

pub(crate) fn system_volume_extents() -> Result<Vec<VolumeExtent>, WinError> {
    let wanted = system_partition_device()?;
    for path in enumerate_volume_paths()? {
        if device_name(&path)?.eq_ignore_ascii_case(&wanted) {
            return volume_extents(&path);
        }
    }
    Err(WinError::new(
        "QueryDosDeviceW",
        ERROR_INVALID_DATA,
        format!("no volume is the system partition {wanted}"),
    ))
}

fn volume_record(guid_path: &str) -> Result<Option<VolumeRecord>, WinError> {
    let Some(extents) = skip_volume_without_disk(volume_extents(guid_path))? else {
        return Ok(None);
    };
    let information = keep_volume_without_information(label_and_file_system(guid_path))?;
    let flags = if information.is_some() {
        read_volume_flags(guid_path)?
    } else {
        read_encryption_only(guid_path)?
    };
    let (label, fs) = information.unwrap_or_default();
    Ok(Some(VolumeRecord {
        guid_path: guid_path.to_string(),
        mount_point: mount_points(guid_path)?.into_iter().next(),
        label,
        fs,
        encrypted: flags.encrypted,
        page_file: flags.page_file,
        hibernation_file: flags.hibernation_file,
        extents,
    }))
}

pub fn enumerate_disk_facts() -> Result<Vec<DiskFacts>, WinError> {
    let disks: Vec<DiskFacts> = enumerate_disk_identities()?
        .iter()
        .map(|identity| identity.facts())
        .collect();
    let mut volumes = Vec::new();
    for path in enumerate_volume_paths()? {
        if let Some(record) = volume_record(&path)? {
            volumes.push(record);
        }
    }
    let system = volume_of_directory(&system_directory()?)?;
    let windows = volume_of_directory(&windows_directory()?)?;
    assemble_disks(disks, &volumes, &system, &windows)
        .map_err(|error| WinError::new("assemble_disks", ERROR_INVALID_DATA, error.to_string()))
}
