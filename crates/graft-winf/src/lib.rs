#![deny(unsafe_op_in_unsafe_fn)]

pub mod align;
pub mod assemble;
pub mod automount;
pub mod bcd;
#[cfg(windows)]
pub mod boot;
pub mod destination;
#[cfg(windows)]
pub mod device;
#[cfg(windows)]
mod dialog;
#[cfg(windows)]
pub mod disk;
#[cfg(windows)]
pub mod enumerate;
pub mod error;
#[cfg(windows)]
mod ffi;
#[cfg(windows)]
pub mod handle;
#[cfg(windows)]
pub mod interrupt;
pub mod liveness;
#[cfg(windows)]
mod mount;
pub mod mounted_devices;
pub mod parse;
#[cfg(windows)]
mod power;
#[cfg(windows)]
pub mod privilege;
pub mod probe;
#[cfg(windows)]
pub mod process;
#[cfg(windows)]
pub mod random;
#[cfg(windows)]
pub mod snapshot;
pub mod source_bcd;
pub mod source_facts;
pub mod transfer;
#[cfg(windows)]
pub mod volume;
pub mod vss_abi;
pub mod winre;

pub use align::{
    check_whole_sectors, round_up_to_sector, AlignError, AlignedBuf, BUFFER_ALIGNMENT,
};
pub use automount::{automount_is_owed, forget_note, note_before_disabling, AUTOMOUNT_RECORD};
#[cfg(windows)]
pub use boot::WinBootWriter;
#[cfg(all(windows, feature = "live-vhd"))]
pub use device::open_destination_vhd;
#[cfg(windows)]
pub use device::{device_length, open_destination, open_source, WinDisk, IO_CHUNK_BYTES};
#[cfg(windows)]
pub use dialog::error_dialog;
#[cfg(windows)]
pub use disk::{enumerate_disk_identities, read_disk_identity, DiskIdentity, MAX_DISK_INDEX};
#[cfg(windows)]
pub use enumerate::{disk_mount_points, enumerate_disk_facts};
pub use error::{check_serial, OpenError, PrivilegeError, WinError};
#[cfg(windows)]
pub use handle::Handle;
#[cfg(windows)]
pub use interrupt::{cancel_on_interrupt, session_end_window};
#[cfg(windows)]
pub use mount::wait_for_root;
#[cfg(windows)]
pub use power::KeepAwake;
#[cfg(windows)]
pub use privilege::{enable_manage_volume, is_elevated, PrivilegeGuard};
#[cfg(windows)]
pub use process::{boot_id, process_is_alive, system_process_creation_time};
#[cfg(windows)]
pub use random::os_random;
#[cfg(windows)]
pub use snapshot::WinSnapshotProvider;
#[cfg(windows)]
pub use source_bcd::read_system_store;
pub use source_bcd::{canonical_bytes, SourceStore, StoreKey, StoreValue};
#[cfg(windows)]
pub use source_facts::read_source_facts;
#[cfg(all(windows, feature = "live-vhd"))]
pub use source_facts::read_vhd_source_facts;
#[cfg(windows)]
pub use volume::{
    auto_mount_enabled, enumerate_volume_paths, lock_and_dismount, lock_for_reading,
    read_volume_flags, restore_left_off, restore_owed_automount, AutoMountGuard, VolumeFlags,
    VolumeLock,
};
