#![cfg(windows)]

use core::mem::{offset_of, size_of};
use graft_winf::parse::*;
use windows_sys::Win32::Storage::FileSystem as fs;
use windows_sys::Win32::System::Ioctl as io;

#[test]
fn u_parse_descriptor_layout_equals_the_sdk_structure() {
    type D = io::STORAGE_DEVICE_DESCRIPTOR;
    assert_eq!(DESCRIPTOR_SIZE, size_of::<D>());
    assert_eq!(DESCRIPTOR_OFFSET_SIZE, offset_of!(D, Size));
    assert_eq!(DESCRIPTOR_OFFSET_REMOVABLE, offset_of!(D, RemovableMedia));
    assert_eq!(DESCRIPTOR_OFFSET_VENDOR, offset_of!(D, VendorIdOffset));
    assert_eq!(DESCRIPTOR_OFFSET_PRODUCT, offset_of!(D, ProductIdOffset));
    assert_eq!(
        DESCRIPTOR_OFFSET_REVISION,
        offset_of!(D, ProductRevisionOffset)
    );
    assert_eq!(DESCRIPTOR_OFFSET_SERIAL, offset_of!(D, SerialNumberOffset));
    assert_eq!(DESCRIPTOR_OFFSET_BUS_TYPE, offset_of!(D, BusType));
}

#[test]
fn u_parse_geometry_and_length_layout_equal_the_sdk_structures() {
    type G = io::DISK_GEOMETRY_EX;
    assert_eq!(
        GEOMETRY_OFFSET_BYTES_PER_SECTOR,
        offset_of!(G, Geometry) + offset_of!(io::DISK_GEOMETRY, BytesPerSector)
    );
    assert_eq!(GEOMETRY_OFFSET_DISK_SIZE, offset_of!(G, DiskSize));
    assert_eq!(GEOMETRY_END, offset_of!(G, Data));
    assert_eq!(LENGTH_INFO_SIZE, size_of::<io::GET_LENGTH_INFORMATION>());
    assert_eq!(
        PREDICT_FAILURE_SIZE,
        size_of::<io::STORAGE_PREDICT_FAILURE>()
    );
}

#[test]
fn u_parse_partition_entry_layout_equals_the_sdk_structure() {
    type E = io::PARTITION_INFORMATION_EX;
    let union_at = offset_of!(E, Anonymous);
    assert_eq!(PARTITION_ENTRY_SIZE, size_of::<E>());
    assert_eq!(ENTRY_OFFSET_STYLE, offset_of!(E, PartitionStyle));
    assert_eq!(ENTRY_OFFSET_START, offset_of!(E, StartingOffset));
    assert_eq!(ENTRY_OFFSET_LENGTH, offset_of!(E, PartitionLength));
    assert_eq!(ENTRY_OFFSET_NUMBER, offset_of!(E, PartitionNumber));
    assert_eq!(
        ENTRY_OFFSET_MBR_TYPE,
        union_at + offset_of!(io::PARTITION_INFORMATION_MBR, PartitionType)
    );
    assert_eq!(
        ENTRY_OFFSET_GPT_TYPE,
        union_at + offset_of!(io::PARTITION_INFORMATION_GPT, PartitionType)
    );
    assert_eq!(
        ENTRY_OFFSET_GPT_ID,
        union_at + offset_of!(io::PARTITION_INFORMATION_GPT, PartitionId)
    );
}

#[test]
fn u_parse_drive_layout_offsets_equal_the_sdk_structure() {
    type L = io::DRIVE_LAYOUT_INFORMATION_EX;
    assert_eq!(LAYOUT_OFFSET_STYLE, offset_of!(L, PartitionStyle));
    assert_eq!(LAYOUT_OFFSET_COUNT, offset_of!(L, PartitionCount));
    assert_eq!(LAYOUT_OFFSET_ENTRIES, offset_of!(L, PartitionEntry));
}

#[test]
fn u_parse_enumerated_values_equal_the_sdk_constants() {
    assert_eq!(STYLE_MBR, io::PARTITION_STYLE_MBR as u32);
    assert_eq!(STYLE_GPT, io::PARTITION_STYLE_GPT as u32);
    assert_eq!(STYLE_RAW, io::PARTITION_STYLE_RAW as u32);
    assert_eq!(MBR_TYPE_LDM, io::PARTITION_LDM as u8);
    assert_eq!(
        ERROR_INVALID_FUNCTION,
        windows_sys::Win32::Foundation::ERROR_INVALID_FUNCTION
    );
    assert_eq!(
        ERROR_NOT_SUPPORTED,
        windows_sys::Win32::Foundation::ERROR_NOT_SUPPORTED
    );
    assert_eq!(BUS_ATAPI, fs::BusTypeAtapi as u32);
    assert_eq!(BUS_ATA, fs::BusTypeAta as u32);
    assert_eq!(BUS_USB, fs::BusTypeUsb as u32);
    assert_eq!(BUS_RAID, fs::BusTypeRAID as u32);
    assert_eq!(BUS_SATA, fs::BusTypeSata as u32);
    assert_eq!(BUS_VIRTUAL, fs::BusTypeVirtual as u32);
    assert_eq!(BUS_FILE_BACKED_VIRTUAL, fs::BusTypeFileBackedVirtual as u32);
    assert_eq!(BUS_SPACES, fs::BusTypeSpaces as u32);
    assert_eq!(BUS_NVME, fs::BusTypeNvme as u32);
}

#[test]
fn u_parse_volume_extent_layout_equals_the_sdk_structure() {
    assert_eq!(DISK_EXTENT_BYTES, size_of::<io::DISK_EXTENT>());
    assert_eq!(
        DISK_EXTENT_START_OFFSET,
        offset_of!(io::DISK_EXTENT, StartingOffset)
    );
    assert_eq!(
        DISK_EXTENT_LENGTH_OFFSET,
        offset_of!(io::DISK_EXTENT, ExtentLength)
    );
    assert_eq!(
        VOLUME_DISK_EXTENTS_HEADER_BYTES,
        offset_of!(io::VOLUME_DISK_EXTENTS, Extents)
    );
    assert_eq!(0, offset_of!(io::VOLUME_DISK_EXTENTS, NumberOfDiskExtents));
}
