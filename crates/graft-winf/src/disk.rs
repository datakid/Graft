use crate::assemble::disk_has_no_media;
use crate::error::{WinError, ERROR_WRITE_PROTECT};
use crate::ffi::last_error;
use crate::handle::Handle;
use crate::parse::{
    bus_is_storage_spaces, bus_type_from_raw, layout_has_storage_spaces_member, layout_is_dynamic,
    parse_device_descriptor, parse_disk_partition_style, parse_drive_layout, parse_geometry,
    parse_gpt_disk_id, parse_length_info, parse_predict_failure, smart_report_unsupported,
    DeviceDescriptor, DriveLayout, ParseError,
};
use crate::volume::open_device;
use graft_core::facts::{BusType, DiskFacts, PartitionStyle};
use graft_core::guid::Guid;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA, ERROR_PATH_NOT_FOUND,
    GENERIC_READ,
};
use windows_sys::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
    IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_DISK_GET_LENGTH_INFO, IOCTL_DISK_GET_PARTITION_INFO_EX,
    IOCTL_DISK_IS_WRITABLE, IOCTL_DISK_UPDATE_PROPERTIES, IOCTL_STORAGE_PREDICT_FAILURE,
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

pub const MAX_DISK_INDEX: u32 = 255;

const SMALL_BUFFER: usize = 4096;
const LAYOUT_BUFFER_LIMIT: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskIdentity {
    pub index: u32,
    pub model: String,
    pub serial: String,
    pub bus: BusType,
    pub bus_raw: u32,
    pub capacity_bytes: u64,
    pub sector_size: u32,
    pub partition_style: PartitionStyle,
    pub removable: bool,
    pub read_only: bool,
    pub dynamic: bool,
    pub storage_spaces: bool,
    pub smart_flagged: bool,
}

impl DiskIdentity {
    pub fn facts(&self) -> DiskFacts {
        DiskFacts {
            index: self.index,
            model: self.model.clone(),
            serial: self.serial.clone(),
            bus: self.bus,
            capacity_bytes: self.capacity_bytes,
            sector_size: self.sector_size,
            partition_style: self.partition_style,
            removable: self.removable,
            read_only: self.read_only,
            dynamic: self.dynamic,
            storage_spaces: self.storage_spaces,
            system_flag: false,
            boot_flag: false,
            smart_flagged: self.smart_flagged,
            volumes: Vec::new(),
        }
    }
}

pub(crate) fn physical_drive_path(index: u32) -> String {
    format!(r"\\.\PhysicalDrive{index}")
}

pub(crate) fn query<I>(
    handle: &Handle,
    code: u32,
    input: Option<&I>,
    capacity: usize,
    context: &'static str,
) -> Result<Vec<u8>, WinError> {
    let (in_ptr, in_len) = match input {
        Some(value) => ((value as *const I).cast::<c_void>(), size_of::<I>() as u32),
        None => (ptr::null(), 0),
    };
    let mut output = vec![0u8; capacity];
    let mut returned = 0u32;
    let done = unsafe {
        DeviceIoControl(
            handle.raw(),
            code,
            in_ptr,
            in_len,
            output.as_mut_ptr().cast::<c_void>(),
            capacity as u32,
            &mut returned,
            ptr::null_mut(),
        )
    };
    if done == 0 {
        return Err(WinError::new("DeviceIoControl", last_error(), context));
    }
    output.truncate(returned as usize);
    Ok(output)
}

fn query_growing(handle: &Handle, code: u32, context: &'static str) -> Result<Vec<u8>, WinError> {
    let mut capacity = SMALL_BUFFER;
    loop {
        match query::<()>(handle, code, None, capacity, context) {
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER => {
                if capacity >= LAYOUT_BUFFER_LIMIT {
                    return Err(error);
                }
                capacity *= 2;
            }
            other => return other,
        }
    }
}

pub(crate) fn parsed<T>(
    context: &'static str,
    outcome: Result<T, ParseError>,
) -> Result<T, WinError> {
    outcome.map_err(|error| {
        WinError::new(
            "DeviceIoControl",
            ERROR_INVALID_DATA,
            format!("{context}: {error}"),
        )
    })
}

pub fn read_disk_identity(index: u32) -> Result<DiskIdentity, WinError> {
    let handle = open_device(&physical_drive_path(index), GENERIC_READ)
        .map_err(|error| error.on(&format!("disk {index}")))?;
    identity_from_handle(index, &handle)
}

pub(crate) fn update_disk_properties(index: u32) -> Result<(), WinError> {
    let handle = open_device(&physical_drive_path(index), GENERIC_READ)?;
    query::<()>(
        &handle,
        IOCTL_DISK_UPDATE_PROPERTIES,
        None,
        0,
        "IOCTL_DISK_UPDATE_PROPERTIES",
    )?;
    Ok(())
}

pub(crate) fn read_layout_buffer(index: u32) -> Result<Vec<u8>, WinError> {
    let handle = open_device(&physical_drive_path(index), GENERIC_READ)?;
    query_growing(
        &handle,
        IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
        "IOCTL_DISK_GET_DRIVE_LAYOUT_EX",
    )
}

pub(crate) fn read_gpt_ids(index: u32) -> Result<(Guid, DriveLayout), WinError> {
    let handle = open_device(&physical_drive_path(index), GENERIC_READ)?;
    let buffer = query_growing(
        &handle,
        IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
        "IOCTL_DISK_GET_DRIVE_LAYOUT_EX",
    )?;
    let disk_id = parsed("IOCTL_DISK_GET_DRIVE_LAYOUT_EX", parse_gpt_disk_id(&buffer))?;
    let layout = parsed(
        "IOCTL_DISK_GET_DRIVE_LAYOUT_EX",
        parse_drive_layout(&buffer),
    )?;
    Ok((disk_id, layout))
}

pub(crate) fn sector_size_from_handle(handle: &Handle) -> Result<u32, WinError> {
    let geometry = parsed(
        "IOCTL_DISK_GET_DRIVE_GEOMETRY_EX",
        parse_geometry(&query::<()>(
            handle,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            None,
            SMALL_BUFFER,
            "IOCTL_DISK_GET_DRIVE_GEOMETRY_EX",
        )?),
    )?;
    Ok(geometry.bytes_per_sector)
}

pub(crate) fn length_from_handle(handle: &Handle) -> Result<u64, WinError> {
    parsed(
        "IOCTL_DISK_GET_LENGTH_INFO",
        parse_length_info(&query::<()>(
            handle,
            IOCTL_DISK_GET_LENGTH_INFO,
            None,
            size_of::<i64>(),
            "IOCTL_DISK_GET_LENGTH_INFO",
        )?),
    )
}

pub(crate) fn size_and_sector_from_handle(handle: &Handle) -> Result<(u64, u32), WinError> {
    Ok((
        length_from_handle(handle)?,
        sector_size_from_handle(handle)?,
    ))
}

pub(crate) fn identity_from_handle(index: u32, handle: &Handle) -> Result<DiskIdentity, WinError> {
    let (descriptor, model) =
        described(handle).map_err(|error| error.on(&format!("disk {index}")))?;
    let named = format!("disk {index} ({model})");
    measured(index, handle, descriptor, model).map_err(|error| error.on(&named))
}

fn described(handle: &Handle) -> Result<(DeviceDescriptor, String), WinError> {
    let property = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let descriptor = parsed(
        "IOCTL_STORAGE_QUERY_PROPERTY",
        parse_device_descriptor(&query(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&property),
            SMALL_BUFFER,
            "IOCTL_STORAGE_QUERY_PROPERTY",
        )?),
    )?;
    let model = descriptor.model().ok_or_else(|| {
        WinError::new(
            "DeviceIoControl",
            ERROR_INVALID_DATA,
            "IOCTL_STORAGE_QUERY_PROPERTY: device reports neither vendor nor product id",
        )
    })?;
    Ok((descriptor, model))
}

fn measured(
    index: u32,
    handle: &Handle,
    descriptor: DeviceDescriptor,
    model: String,
) -> Result<DiskIdentity, WinError> {
    let (capacity_bytes, sector_size) = size_and_sector_from_handle(handle)?;
    let partition_style = parsed(
        "IOCTL_DISK_GET_PARTITION_INFO_EX",
        parse_disk_partition_style(&query::<()>(
            handle,
            IOCTL_DISK_GET_PARTITION_INFO_EX,
            None,
            SMALL_BUFFER,
            "IOCTL_DISK_GET_PARTITION_INFO_EX",
        )?),
    )?;

    let (dynamic, storage_spaces_member) = if partition_style == PartitionStyle::Unknown {
        (false, false)
    } else {
        let layout = parsed(
            "IOCTL_DISK_GET_DRIVE_LAYOUT_EX",
            parse_drive_layout(&query_growing(
                handle,
                IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
                "IOCTL_DISK_GET_DRIVE_LAYOUT_EX",
            )?),
        )?;
        (
            layout_is_dynamic(&layout),
            layout_has_storage_spaces_member(&layout),
        )
    };

    let read_only = match query::<()>(
        handle,
        IOCTL_DISK_IS_WRITABLE,
        None,
        0,
        "IOCTL_DISK_IS_WRITABLE",
    ) {
        Ok(_) => false,
        Err(error) if error.code() == ERROR_WRITE_PROTECT => true,
        Err(error) => return Err(error),
    };

    let smart_flagged = match query::<()>(
        handle,
        IOCTL_STORAGE_PREDICT_FAILURE,
        None,
        SMALL_BUFFER,
        "IOCTL_STORAGE_PREDICT_FAILURE",
    ) {
        Ok(buffer) => parsed(
            "IOCTL_STORAGE_PREDICT_FAILURE",
            parse_predict_failure(&buffer),
        )?,
        Err(error) if smart_report_unsupported(error.code()) => false,
        Err(error) => return Err(error),
    };

    Ok(DiskIdentity {
        index,
        model,
        serial: descriptor.serial.clone().unwrap_or_default(),
        bus: bus_type_from_raw(descriptor.bus_type),
        bus_raw: descriptor.bus_type,
        capacity_bytes,
        sector_size,
        partition_style,
        removable: descriptor.removable,
        read_only,
        dynamic,
        storage_spaces: bus_is_storage_spaces(descriptor.bus_type) || storage_spaces_member,
        smart_flagged,
    })
}

pub fn enumerate_disk_identities() -> Result<Vec<DiskIdentity>, WinError> {
    let mut disks = Vec::new();
    for index in 0..=MAX_DISK_INDEX {
        match read_disk_identity(index) {
            Ok(identity) => disks.push(identity),
            Err(error)
                if error.api() == "CreateFileW"
                    && (error.code() == ERROR_FILE_NOT_FOUND
                        || error.code() == ERROR_PATH_NOT_FOUND) => {}
            Err(error) if disk_has_no_media(error.code()) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(disks)
}
