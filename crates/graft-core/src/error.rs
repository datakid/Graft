#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraftError {
    TooShort {
        needed: usize,
        got: usize,
    },
    BadSignature,
    UnsupportedRevision(u32),
    InvalidHeaderSize(u32),
    HeaderCrc {
        stored: u32,
        computed: u32,
    },
    EntriesCrc {
        stored: u32,
        computed: u32,
    },
    InvalidBounds {
        first_usable: u64,
        last_usable: u64,
    },
    BackupMismatch {
        expected: u64,
        found: u64,
    },
    NameTooLong(usize),
    EntrySizeUnsupported(u32),
    EntryCountUnsupported(u32),
    Unaligned {
        requested: u64,
        alignment: u32,
    },
    OutOfPlan {
        offset: u64,
        len: u64,
    },
    SourceExtent {
        offset: u64,
        len: u64,
    },
    ShortWrite {
        wanted: u64,
        wrote: u64,
    },
    ShortRead {
        wanted: u64,
        got: u64,
    },
    EmptyPartition {
        index: u32,
    },
    PartitionsOverlap {
        first: u32,
        second: u32,
    },
    PartitionsUnordered {
        previous: u32,
        current: u32,
    },
    InsufficientCapacity {
        required: u64,
        available: u64,
    },
    OutOfBounds {
        partition: u32,
        last_lba: u64,
        last_usable: u64,
    },
    SectorSizeMismatch {
        source: u32,
        destination: u32,
    },
    SectorSizeUnsupported(u32),
    JournalCorrupt(String),
    ManifestCorrupt(String),
    PlanCorrupt(String),
    Fat32Corrupt(String),
    InvalidName,
    DestinationChanged {
        expected: String,
        found: String,
    },
    DestinationTableMismatch(String),
    SegmentMismatch {
        offset: u64,
        len: u64,
        source_digest: String,
        destination_digest: String,
    },
    Io(String),
    Refused(Vec<String>),
    Aborted(String),
    VerificationFailed(String),
    BootConfigUnverified(String),
    LockHeld(String),
}

impl std::fmt::Display for GraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraftError::TooShort { needed, got } => write!(f, "buffer too short: needed {needed}, got {got}"),
            GraftError::BadSignature => write!(f, "bad signature: not the expected GPT, MBR or FAT32 structure"),
            GraftError::UnsupportedRevision(r) => write!(f, "unsupported GPT revision 0x{r:08X}"),
            GraftError::InvalidHeaderSize(s) => write!(f, "invalid GPT header size {s}"),
            GraftError::HeaderCrc { stored, computed } => write!(f, "GPT header CRC mismatch: stored {stored:08X}, computed {computed:08X}"),
            GraftError::EntriesCrc { stored, computed } => write!(f, "GPT entry array CRC mismatch: stored {stored:08X}, computed {computed:08X}"),
            GraftError::InvalidBounds { first_usable, last_usable } => write!(f, "invalid GPT bounds: first usable {first_usable}, last usable {last_usable}"),
            GraftError::BackupMismatch { expected, found } => write!(f, "backup GPT mismatch: expected {expected}, found {found}"),
            GraftError::NameTooLong(n) => write!(f, "partition name too long: {n} UTF-16 units"),
            GraftError::EntrySizeUnsupported(s) => write!(f, "unsupported GPT entry size {s}"),
            GraftError::EntryCountUnsupported(c) => write!(f, "unsupported GPT entry count {c}"),
            GraftError::Unaligned { requested, alignment } => write!(f, "unaligned request: {requested} against {alignment}"),
            GraftError::OutOfPlan { offset, len } => write!(f, "write outside confirmed plan at {offset} length {len}"),
            GraftError::SourceExtent { offset, len } => write!(f, "write overlaps source extent at {offset} length {len}"),
            GraftError::ShortWrite { wanted, wrote } => write!(f, "short write: wanted {wanted}, wrote {wrote}"),
            GraftError::ShortRead { wanted, got } => write!(f, "short read: wanted {wanted}, got {got}"),
            GraftError::EmptyPartition { index } => write!(f, "partition {index} is empty"),
            GraftError::PartitionsOverlap { first, second } => write!(f, "partitions {first} and {second} overlap"),
            GraftError::PartitionsUnordered { previous, current } => write!(f, "partition order invalid: {previous} then {current}"),
            GraftError::InsufficientCapacity { required, available } => write!(f, "insufficient capacity: required {required}, available {available}"),
            GraftError::OutOfBounds { partition, last_lba, last_usable } => write!(f, "partition {partition} ends at LBA {last_lba} beyond usable {last_usable}"),
            GraftError::SectorSizeMismatch { source, destination } => write!(f, "sector size mismatch: source {source}, destination {destination}"),
            GraftError::SectorSizeUnsupported(s) => write!(f, "unsupported sector size {s}"),
            GraftError::JournalCorrupt(d) => write!(f, "journal corrupt: {d}"),
            GraftError::ManifestCorrupt(d) => write!(f, "manifest corrupt: {d}"),
            GraftError::PlanCorrupt(d) => write!(f, "plan corrupt: {d}"),
            GraftError::Fat32Corrupt(d) => write!(f, "fat32 corrupt: {d}"),
            GraftError::InvalidName => write!(f, "gpt entry name is not valid UTF-16"),
            GraftError::DestinationChanged { expected, found } => write!(f, "destination changed: expected serial {expected}, found {found}"),
            GraftError::DestinationTableMismatch(d) => write!(f, "destination table mismatch: {d}"),
            GraftError::SegmentMismatch { offset, len, source_digest, destination_digest } => write!(f, "segment mismatch at {offset} length {len}: source {source_digest}, destination {destination_digest}"),
            GraftError::Io(d) => write!(f, "io error: {d}"),
            GraftError::Refused(codes) => write!(f, "refused: {}", codes.join(", ")),
            GraftError::Aborted(d) => write!(f, "aborted: {d}"),
            GraftError::VerificationFailed(d) => write!(f, "verification failed: {d}"),
            GraftError::BootConfigUnverified(d) => write!(f, "boot configuration unverified: {d}"),
            GraftError::LockHeld(d) => write!(f, "run lock held: {d}"),
        }
    }
}

impl std::error::Error for GraftError {}
