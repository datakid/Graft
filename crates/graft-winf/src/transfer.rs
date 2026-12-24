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
