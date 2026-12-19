#![deny(unsafe_op_in_unsafe_fn)]

pub mod align;
pub mod error;
#[cfg(windows)]
mod ffi;
#[cfg(windows)]
pub mod handle;
#[cfg(windows)]
pub mod privilege;
#[cfg(windows)]
pub mod volume;

pub use align::{
    check_whole_sectors, round_up_to_sector, AlignError, AlignedBuf, BUFFER_ALIGNMENT,
};
pub use error::{PrivilegeError, WinError};
#[cfg(windows)]
pub use handle::Handle;
#[cfg(windows)]
pub use privilege::{enable_manage_volume, is_elevated, PrivilegeGuard};
#[cfg(windows)]
pub use volume::{
    auto_mount_enabled, enumerate_volume_paths, lock_and_dismount, AutoMountGuard, VolumeLock,
};
