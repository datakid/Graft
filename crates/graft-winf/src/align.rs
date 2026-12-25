use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::fmt;
use std::ptr::NonNull;

pub const BUFFER_ALIGNMENT: usize = 4096;
pub const MIN_SECTOR_SIZE: u32 = 512;
pub const MAX_SECTOR_SIZE: u32 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignError {
    ZeroSectorSize,
    InvalidSectorSize(u32),
    ZeroLength,
    NotWholeSectors { len: usize, sector_size: u32 },
    LengthOverflow { len: usize },
    AllocationFailed { len: usize },
}

impl fmt::Display for AlignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AlignError::ZeroSectorSize => write!(f, "device reports a zero sector size"),
            AlignError::InvalidSectorSize(size) => write!(f, "unsupported sector size {size}"),
            AlignError::ZeroLength => write!(f, "zero length buffer"),
            AlignError::NotWholeSectors { len, sector_size } => {
                write!(
                    f,
                    "length {len} is not a whole number of {sector_size} byte sectors"
                )
            }
            AlignError::LengthOverflow { len } => write!(f, "length {len} overflows"),
            AlignError::AllocationFailed { len } => {
                write!(f, "allocation of {len} aligned bytes failed")
            }
        }
    }
}

impl std::error::Error for AlignError {}

fn check_sector_size(sector_size: u32) -> Result<usize, AlignError> {
    if sector_size == 0 {
        return Err(AlignError::ZeroSectorSize);
    }
    if !sector_size.is_power_of_two() || !(MIN_SECTOR_SIZE..=MAX_SECTOR_SIZE).contains(&sector_size)
    {
        return Err(AlignError::InvalidSectorSize(sector_size));
    }
    Ok(sector_size as usize)
}

pub fn check_whole_sectors(len: usize, sector_size: u32) -> Result<usize, AlignError> {
    let sector = check_sector_size(sector_size)?;
    if len == 0 {
        return Err(AlignError::ZeroLength);
    }
    if len % sector != 0 {
        return Err(AlignError::NotWholeSectors { len, sector_size });
    }
    Ok(len / sector)
}

pub fn round_up_to_sector(len: usize, sector_size: u32) -> Result<usize, AlignError> {
    let sector = check_sector_size(sector_size)?;
    if len == 0 {
        return Err(AlignError::ZeroLength);
    }
    let remainder = len % sector;
    if remainder == 0 {
        return Ok(len);
    }
    len.checked_add(sector - remainder)
        .ok_or(AlignError::LengthOverflow { len })
}

#[derive(Debug)]
pub struct AlignedBuf {
    ptr: NonNull<u8>,
    len: usize,
    layout: Layout,
}

impl AlignedBuf {
    pub fn zeroed(len: usize, sector_size: u32) -> Result<AlignedBuf, AlignError> {
        check_whole_sectors(len, sector_size)?;
        let layout = Layout::from_size_align(len, BUFFER_ALIGNMENT)
            .map_err(|_| AlignError::LengthOverflow { len })?;
        let raw = unsafe { alloc_zeroed(layout) };
        let ptr = NonNull::new(raw).ok_or(AlignError::AllocationFailed { len })?;
        Ok(AlignedBuf { ptr, len, layout })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr.as_ptr(), self.layout) }
    }
}

pub fn head_length(position: u64, len: usize, tail_from: u64) -> usize {
    tail_from.saturating_sub(position).min(len as u64) as usize
}
