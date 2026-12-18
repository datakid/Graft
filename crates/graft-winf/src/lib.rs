#![deny(unsafe_op_in_unsafe_fn)]

pub mod align;
pub mod error;
#[cfg(windows)]
mod ffi;
#[cfg(windows)]
pub mod handle;

pub use align::{
    check_whole_sectors, round_up_to_sector, AlignError, AlignedBuf, BUFFER_ALIGNMENT,
};
pub use error::WinError;
#[cfg(windows)]
pub use handle::Handle;
