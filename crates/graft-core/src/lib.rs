#![forbid(unsafe_code)]

pub mod crc32;
pub mod error;
pub mod facts;
pub mod fat32;
pub mod gpt;
pub mod guid;
pub mod journal;
pub mod layout;
pub mod manifest;
pub mod mbr;
pub mod policy;
pub mod progress;
pub mod verdict;

pub use error::GraftError;
pub use facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
    VolumeFacts,
};
pub use gpt::{GptEntry, GptHeader, GptTable};
pub use guid::Guid;
pub use journal::{Event, JournalEntry, Phase};
pub use layout::{build_plan, LayoutPlan, PlanError, TargetPartition};
pub use manifest::{Manifest, SegmentRecord};
pub use policy::{Code, Decision, Finding, Request, Severity};
pub use progress::Transfer;
pub use verdict::{BootCheck, Verdict};

pub const SECTOR_512: u32 = 512;
pub const SECTOR_4096: u32 = 4096;
pub const GPT_ENTRY_COUNT: u32 = 128;
pub const GPT_ENTRY_SIZE: u32 = 128;
pub const GPT_HEADER_SIZE: u32 = 92;
pub const MIN_WINDOWS_BUILD: u32 = 22621;
pub const MAX_WINDOWS_BUILD: u32 = 26100;
