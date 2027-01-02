use crate::align::AlignedBuf;
use graft_engine::device::DeviceError;
use std::num::NonZeroUsize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Read,
    Write,
}

fn short_transfer(direction: Direction, wanted: u64, moved: u64) -> DeviceError {
    match direction {
        Direction::Read => DeviceError::ShortRead { wanted, got: moved },
        Direction::Write => DeviceError::ShortWrite {
            wanted,
            wrote: moved,
        },
    }
}

pub fn transfer_in_chunks(
    direction: Direction,
    wanted: usize,
    chunk_bytes: NonZeroUsize,
    mut transfer: impl FnMut(usize, usize) -> Result<usize, DeviceError>,
) -> Result<(), DeviceError> {
    let mut done = 0usize;
    while done < wanted {
        let len = (wanted - done).min(chunk_bytes.get());
        let moved = transfer(done, len)?;
        if moved != len {
            return Err(short_transfer(
                direction,
                wanted as u64,
                done.saturating_add(moved) as u64,
            ));
        }
        done += len;
    }
    Ok(())
}

pub fn read_through<E: Into<DeviceError>>(
    scratch: &mut AlignedBuf,
    buffer: &mut [u8],
    mut read: impl FnMut(usize, &mut [u8]) -> Result<usize, E>,
) -> Result<(), DeviceError> {
    let Some(chunk) = NonZeroUsize::new(scratch.len()) else {
        return Err(DeviceError::ShortRead {
            wanted: buffer.len() as u64,
            got: 0,
        });
    };
    transfer_in_chunks(Direction::Read, buffer.len(), chunk, |done, len| {
        let aligned = &mut scratch.as_mut_slice()[..len];
        let got = read(done, &mut *aligned).map_err(Into::into)?;
        if got == len {
            buffer[done..done + len].copy_from_slice(aligned);
        }
        Ok(got)
    })
}

pub fn write_through<E: Into<DeviceError>>(
    scratch: &mut AlignedBuf,
    data: &[u8],
    mut write: impl FnMut(usize, &[u8]) -> Result<usize, E>,
) -> Result<(), DeviceError> {
    let Some(chunk) = NonZeroUsize::new(scratch.len()) else {
        return Err(DeviceError::ShortWrite {
            wanted: data.len() as u64,
            wrote: 0,
        });
    };
    transfer_in_chunks(Direction::Write, data.len(), chunk, |done, len| {
        let aligned = &mut scratch.as_mut_slice()[..len];
        aligned.copy_from_slice(&data[done..done + len]);
        write(done, aligned).map_err(Into::into)
    })
}
