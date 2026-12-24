use crate::align::{head_length, AlignedBuf};
use crate::disk::{
    identity_from_handle, length_from_handle, physical_drive_path, sector_size_from_handle,
    DiskIdentity,
};
use crate::enumerate::volume_extents;
#[cfg(feature = "live-vhd")]
use crate::error::check_vhd;
use crate::error::{check_serial, OpenError, WinError};
use crate::ffi::last_error;
use crate::handle::Handle;
use crate::volume::{ntfs_data_end, open_device};
use graft_engine::device::{BlockDevice, DeviceError, DeviceInfo};
use std::ptr;
use windows_sys::Win32::Foundation::{
    ERROR_INVALID_DATA, ERROR_NOT_ENOUGH_MEMORY, GENERIC_READ, GENERIC_WRITE,
};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{OVERLAPPED, OVERLAPPED_0, OVERLAPPED_0_0};

pub const IO_CHUNK_BYTES: usize = 1 << 20;

struct Tail {
    from: u64,
    disk: Handle,
    disk_offset: u64,
}

pub struct WinDisk {
    handle: Handle,
    tail: Option<Tail>,
    info: DeviceInfo,
    scratch: AlignedBuf,
}

fn overlapped_at(position: u64) -> OVERLAPPED {
    OVERLAPPED {
        Internal: 0,
        InternalHigh: 0,
        Anonymous: OVERLAPPED_0 {
            Anonymous: OVERLAPPED_0_0 {
                Offset: position as u32,
                OffsetHigh: (position >> 32) as u32,
            },
        },
        hEvent: ptr::null_mut(),
    }
}

impl WinDisk {
    fn new(handle: Handle, identity: DiskIdentity, writable: bool) -> Result<WinDisk, WinError> {
        WinDisk::assemble(
            handle,
            format!("PhysicalDrive{} {}", identity.index, identity.model),
            identity.serial,
            identity.capacity_bytes,
            identity.sector_size,
            writable,
        )
    }

    pub(crate) fn open_snapshot(
        device_path: &str,
        volume_device_path: &str,
    ) -> Result<WinDisk, WinError> {
        let handle = open_device(device_path, GENERIC_READ)?;
        let volume = open_device(volume_device_path, GENERIC_READ)?;
        let sector_size = sector_size_from_handle(&volume)?;
        let capacity_bytes = match length_from_handle(&handle) {
            Ok(length) => length,
            Err(_) => length_from_handle(&volume)?,
        };
        let data_end = ntfs_data_end(&volume)?;
        let mut snapshot = WinDisk::assemble(
            handle,
            device_path.to_string(),
            String::new(),
            capacity_bytes,
            sector_size,
            false,
        )?;
        if data_end < capacity_bytes {
            snapshot.tail = Some(volume_tail(volume_device_path, data_end)?);
        }
        Ok(snapshot)
    }

    fn assemble(
        handle: Handle,
        name: String,
        serial: String,
        capacity_bytes: u64,
        sector_size: u32,
        writable: bool,
    ) -> Result<WinDisk, WinError> {
        let scratch = AlignedBuf::zeroed(IO_CHUNK_BYTES, sector_size).map_err(|error| {
            WinError::new(
                "AlignedBuf",
                ERROR_NOT_ENOUGH_MEMORY,
                format!("transfer buffer: {error}"),
            )
        })?;
        let info = DeviceInfo {
            name,
            serial,
            capacity_bytes,
            sector_size,
            writable,
        };
        Ok(WinDisk {
            handle,
            tail: None,
            info,
            scratch,
        })
    }

    fn read_chunk(&mut self, position: u64, len: usize) -> Result<usize, WinError> {
        let buffer = &mut self.scratch.as_mut_slice()[..len];
        let Some(tail) = &self.tail else {
            return read_positioned(&self.handle, position, buffer);
        };
        let (head, rest) = buffer.split_at_mut(head_length(position, len, tail.from));
        let mut got = 0;
        if !head.is_empty() {
            got = read_positioned(&self.handle, position, head)?;
            if got != head.len() {
                return Ok(got);
            }
        }
        if !rest.is_empty() {
            let at = tail.disk_offset + position + got as u64;
            got += read_positioned(&tail.disk, at, rest)?;
        }
        Ok(got)
    }

    fn write_chunk(&mut self, position: u64, len: usize) -> Result<usize, WinError> {
        let mut overlapped = overlapped_at(position);
        let mut transferred = 0u32;
        let done = unsafe {
            WriteFile(
                self.handle.raw(),
                self.scratch.as_slice().as_ptr().cast(),
                len as u32,
                &mut transferred,
                &mut overlapped,
            )
        };
        if done == 0 {
            return Err(WinError::new(
                "WriteFile",
                last_error(),
                "physical disk write",
            ));
        }
        Ok(transferred as usize)
    }
}

fn read_positioned(handle: &Handle, position: u64, buffer: &mut [u8]) -> Result<usize, WinError> {
    let mut overlapped = overlapped_at(position);
    let mut transferred = 0u32;
    let done = unsafe {
        ReadFile(
            handle.raw(),
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
            &mut transferred,
            &mut overlapped,
        )
    };
    if done == 0 {
        return Err(WinError::new(
            "ReadFile",
            last_error(),
            "physical disk read",
        ));
    }
    Ok(transferred as usize)
}

fn volume_tail(volume_device_path: &str, data_end: u64) -> Result<Tail, WinError> {
    let extents = volume_extents(volume_device_path)?;
    let [extent] = extents.as_slice() else {
        return Err(WinError::new(
            "IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS",
            ERROR_INVALID_DATA,
            format!("{volume_device_path} is not on exactly one disk extent"),
        ));
    };
    Ok(Tail {
        from: data_end,
        disk: open_device(&physical_drive_path(extent.disk_number), GENERIC_READ)?,
        disk_offset: extent.offset_bytes,
    })
}

pub fn device_length(path: &str) -> Result<u64, WinError> {
    let handle = open_device(path, GENERIC_READ)?;
    length_from_handle(&handle)
}

pub fn open_source(index: u32) -> Result<WinDisk, WinError> {
    let handle = open_device(&physical_drive_path(index), GENERIC_READ)?;
    let identity = identity_from_handle(index, &handle)?;
    WinDisk::new(handle, identity, false)
}

pub fn open_destination(index: u32, expected_serial: &str) -> Result<WinDisk, OpenError> {
    let path = physical_drive_path(index);
    let probe = open_device(&path, GENERIC_READ)?;
    let probed = identity_from_handle(index, &probe)?;
    check_serial(expected_serial, &probed.serial)?;
    drop(probe);
    let handle = open_device(&path, GENERIC_READ | GENERIC_WRITE)?;
    let identity = identity_from_handle(index, &handle)?;
    check_serial(expected_serial, &identity.serial)?;
    Ok(WinDisk::new(handle, identity, true)?)
}

#[cfg(feature = "live-vhd")]
pub fn open_destination_vhd(index: u32, expected_bytes: u64) -> Result<WinDisk, OpenError> {
    let path = physical_drive_path(index);
    let probe = open_device(&path, GENERIC_READ)?;
    let probed = identity_from_handle(index, &probe)?;
    check_vhd(probed.bus_raw, probed.capacity_bytes, expected_bytes)?;
    drop(probe);
    let handle = open_device(&path, GENERIC_READ | GENERIC_WRITE)?;
    let identity = identity_from_handle(index, &handle)?;
    check_vhd(identity.bus_raw, identity.capacity_bytes, expected_bytes)?;
    Ok(WinDisk::new(handle, identity, true)?)
}

impl BlockDevice for WinDisk {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        let wanted = buffer.len() as u64;
        self.check_alignment(offset, wanted)?;
        self.check_bounds(offset, wanted)?;
        let mut done = 0usize;
        while done < buffer.len() {
            let chunk = (buffer.len() - done).min(IO_CHUNK_BYTES);
            let got = self.read_chunk(offset + done as u64, chunk)?;
            if got != chunk {
                return Err(DeviceError::ShortRead {
                    wanted,
                    got: (done + got) as u64,
                });
            }
            buffer[done..done + chunk].copy_from_slice(&self.scratch.as_slice()[..chunk]);
            done += chunk;
        }
        Ok(())
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        if !self.info.writable {
            return Err(DeviceError::ReadOnly);
        }
        let wanted = data.len() as u64;
        self.check_alignment(offset, wanted)?;
        self.check_bounds(offset, wanted)?;
        let mut done = 0usize;
        while done < data.len() {
            let chunk = (data.len() - done).min(IO_CHUNK_BYTES);
            self.scratch.as_mut_slice()[..chunk].copy_from_slice(&data[done..done + chunk]);
            let wrote = self.write_chunk(offset + done as u64, chunk)?;
            if wrote != chunk {
                return Err(DeviceError::ShortWrite {
                    wanted,
                    wrote: (done + wrote) as u64,
                });
            }
            done += chunk;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        if !self.info.writable {
            return Ok(());
        }
        let flushed = unsafe { FlushFileBuffers(self.handle.raw()) };
        if flushed == 0 {
            return Err(
                WinError::new("FlushFileBuffers", last_error(), "physical disk flush").into(),
            );
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "live-vhd"))]
mod live_tests {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

    fn index() -> u32 {
        std::env::var("GRAFT_LIVE_VHD_DISK")
            .expect("GRAFT_LIVE_VHD_DISK must be set by the live job")
            .parse()
            .expect("GRAFT_LIVE_VHD_DISK must be a disk index")
    }

    #[test]
    fn u_src_01_the_source_handle_carries_no_write_access() {
        let mut disk = open_source(index()).expect("open the source");
        assert!(!disk.info().writable);
        let sector = disk.info().sector_size as usize;
        let buffer = AlignedBuf::zeroed(sector, disk.info().sector_size).expect("buffer");
        let mut overlapped = overlapped_at(0);
        let mut written = 0u32;
        let done = unsafe {
            WriteFile(
                disk.handle.raw(),
                buffer.as_slice().as_ptr().cast(),
                sector as u32,
                &mut written,
                &mut overlapped,
            )
        };
        assert_eq!(done, 0);
        assert_eq!(last_error(), ERROR_ACCESS_DENIED);
        assert_eq!(
            disk.write_at(0, &vec![0u8; sector]),
            Err(DeviceError::ReadOnly)
        );
    }
}
