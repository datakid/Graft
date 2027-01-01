#![forbid(unsafe_code)]

pub mod boot;
pub mod device;
pub mod evidence;
pub mod guarded;
pub mod lock;
pub mod mock;
pub mod progress;
pub mod recheck;
pub mod retry;
pub mod runner;
pub mod snapshot;
pub mod verify;

pub use boot::{boot_checks_from_read_back, BootError, BootReadBack, BootWriter};
pub use device::{BlockDevice, CancelToken, DeviceError, DeviceInfo};
pub use evidence::Evidence;
pub use guarded::GuardedWriter;
pub use lock::{LockHolder, LockState, RunLock};
pub use mock::{
    MockBootStore, MockBootWriter, MockDevice, MockFault, MockSnapshotFault, MockSnapshotProvider,
};
pub use progress::{Progress, ProgressSnapshot};
pub use runner::{repair_boot, resume, run, EarlierRun, Resume, RunConfig, RunReport};
pub use snapshot::{SnapshotBackedSource, SnapshotError, SnapshotProvider, SnapshotSet};
pub use verify::{SegmentDigest, VerificationReport};

pub const CHUNK_BYTES: u64 = 4 * 1024 * 1024;
