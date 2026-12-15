#![forbid(unsafe_code)]

pub mod device;
pub mod evidence;
pub mod guarded;
pub mod mock;
pub mod runner;
pub mod verify;

pub use device::{BlockDevice, CancelToken, DeviceError, DeviceInfo};
pub use evidence::Evidence;
pub use guarded::GuardedWriter;
pub use mock::{MockDevice, MockFault};
pub use runner::{run, RunConfig, RunReport};
pub use verify::{SegmentDigest, VerificationReport};

pub const CHUNK_BYTES: u64 = 4 * 1024 * 1024;
