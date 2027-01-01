use crate::boot::{boot_checks_from_writer, BootWriter};
use crate::device::{BlockDevice, CancelToken, DeviceInfo};
use crate::evidence::Evidence;
use crate::guarded::{check_destroy_confirmation, GuardedWriter};
use crate::progress::Progress;
use crate::retry::RetryLog;
use crate::verify::{DigestAccumulator, SegmentDigest, VerificationReport};
use graft_core::error::GraftError;
use graft_core::facts::SourcePartition;
use graft_core::gpt::{GptEntry, GptHeader, GptTable};
use graft_core::journal::{Event, Journal, Phase};
use graft_core::layout::{LayoutPlan, TargetAction};
use graft_core::manifest::{Manifest, SegmentRecord};
use graft_core::mbr::Mbr;
use graft_core::verdict::{BootCheck, Mismatch, RunOutcome, Verdict};
use graft_core::GPT_ENTRY_COUNT;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RunConfig {
    pub run_id: String,
    pub typed_serial: String,
    pub confirm_destroy: String,
    pub chunk_bytes: u64,
    pub seed: [u8; 32],
    pub evidence_dir: Option<PathBuf>,
    pub failpoint: Option<Failpoint>,
    pub windows_build: u32,
    pub destination_model: String,
    pub source_model: String,
    pub progress: Progress,
    pub clock: fn() -> u64,
}

pub fn monotonic_millis() -> u64 {
    static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let elapsed = STARTED.get_or_init(std::time::Instant::now).elapsed();
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

impl Default for RunConfig {
    fn default() -> RunConfig {
        RunConfig {
            run_id: "run".to_string(),
            typed_serial: String::new(),
            confirm_destroy: String::new(),
            chunk_bytes: crate::CHUNK_BYTES,
            seed: [0u8; 32],
            evidence_dir: None,
            failpoint: None,
            windows_build: 22631,
            destination_model: String::new(),
            source_model: String::new(),
            progress: Progress::default(),
            clock: monotonic_millis,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunReport {
    pub stopped: Option<String>,
    pub verdict: Verdict,
    pub outcome: RunOutcome,
    pub plan: LayoutPlan,
    pub evidence_root: Option<String>,
    pub journal: Journal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boundary {
    Enter,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failpoint {
    pub phase: Phase,
    pub boundary: Boundary,
}

struct RunControl<'a> {
    evidence: Option<&'a Evidence>,
    failpoint: Option<Failpoint>,
    progress: &'a Progress,
}

const CANCELLED: &str = "cancelled";

fn check_cancel(cancel: Option<&CancelToken>) -> Result<(), GraftError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(GraftError::Aborted(CANCELLED.to_string()));
    }
    Ok(())
}

fn is_cancel(error: &GraftError) -> bool {
    matches!(error, GraftError::Aborted(reason) if reason == CANCELLED)
}

impl RunControl<'_> {
    fn persist(&self, journal: &Journal) -> Result<(), GraftError> {
        match self.evidence {
            Some(store) => store.write_journal(journal),
            None => Ok(()),
        }
    }

    fn reached(
        &self,
        journal: &Journal,
        phase: Phase,
        boundary: Boundary,
    ) -> Result<(), GraftError> {
        self.persist(journal)?;
        match self.failpoint {
            Some(point) if point.phase == phase && point.boundary == boundary => Err(
                GraftError::Aborted(format!("failpoint at {:?} of {}", boundary, phase.as_str())),
            ),
            _ => Ok(()),
        }
    }
}

pub struct Stage<'a> {
    journal: &'a mut Journal,
    control: &'a RunControl<'a>,
    phase: Option<Phase>,
}

impl<'a> Stage<'a> {
    fn new(
        journal: &'a mut Journal,
        control: &'a RunControl<'a>,
        phase: Phase,
        detail: &str,
    ) -> Result<Stage<'a>, GraftError> {
        control.progress.enter(phase);
        journal.append(phase, Event::Enter, detail);
        control.reached(journal, phase, Boundary::Enter)?;
        Ok(Stage {
            journal,
            control,
            phase: Some(phase),
        })
    }

    fn note(&mut self, detail: impl Into<String>) {
        if let Some(phase) = self.phase {
            self.journal.append(phase, Event::Note, detail);
        }
    }

    fn destroyed(&mut self, serial: &str) -> Result<(), GraftError> {
        if let Some(phase) = self.phase {
            self.journal.append(
                phase,
                Event::DestinationDestroyed,
                format!("serial={serial}"),
            );
            self.control.persist(self.journal)?;
        }
        Ok(())
    }

    fn cancel(self) {
        if let Some(phase) = self.phase {
            self.journal.append(phase, Event::Failure, CANCELLED);
        }
    }

    fn fail(self, detail: impl Into<String>) {
        if let Some(phase) = self.phase {
            self.journal.append(phase, Event::Failure, detail);
            let _ = self.control.persist(self.journal);
        }
    }

    fn close(mut self, detail: impl Into<String>) -> Result<(), GraftError> {
        if let Some(phase) = self.phase.take() {
            self.journal.append(phase, Event::Exit, detail);
            self.control.reached(self.journal, phase, Boundary::Exit)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRegion {
    pub name: &'static str,
    pub offset: u64,
    pub bytes: Vec<u8>,
}

pub const TABLE_REGION_PARTITION: u32 = u32::MAX;

pub fn table_regions(plan: &LayoutPlan) -> Result<Vec<TableRegion>, GraftError> {
    let sector = plan.sector_size as u64;
    let total_sectors = plan.destination_sectors;

    let mut protective = Mbr::build_protective();
    protective.resize(plan.sector_size as usize, 0);

    let mut entries = vec![GptEntry::unused(); GPT_ENTRY_COUNT as usize];
    for (slot, target) in plan.partitions.iter().enumerate() {
        entries[slot] = GptEntry {
            type_guid: target.type_guid,
            unique_guid: target.new_unique_guid,
            first_lba: target.first_lba,
            last_lba: target.last_lba,
            attributes: target.attributes,
            name: target.name.clone(),
        };
    }

    let entries_bytes = GptTable::encode_entries(&entries);
    let entries_crc = graft_core::crc32::crc32(&entries_bytes);

    let primary = GptHeader::new(
        1,
        total_sectors - 1,
        plan.first_usable_lba,
        plan.last_usable_lba,
        plan.disk_guid,
        2,
        entries_crc,
    );
    let primary_bytes = primary.encode(plan.sector_size)?;

    let backup_entries_lba =
        graft_core::layout::backup_entries_lba(total_sectors, plan.sector_size);
    let backup = GptHeader::new(
        total_sectors - 1,
        1,
        plan.first_usable_lba,
        plan.last_usable_lba,
        plan.disk_guid,
        backup_entries_lba,
        entries_crc,
    );
    let backup_bytes = backup.encode(plan.sector_size)?;

    Ok(vec![
        TableRegion {
            name: "protective MBR",
            offset: 0,
            bytes: protective,
        },
        TableRegion {
            name: "primary header",
            offset: sector,
            bytes: primary_bytes,
        },
        TableRegion {
            name: "primary entries",
            offset: 2 * sector,
            bytes: entries_bytes.clone(),
        },
        TableRegion {
            name: "backup entries",
            offset: backup_entries_lba * sector,
            bytes: entries_bytes,
        },
        TableRegion {
            name: "backup header",
            offset: (total_sectors - 1) * sector,
            bytes: backup_bytes,
        },
    ])
}

const PRIMARY_REGIONS: usize = 3;

pub fn clear_backup_table<D: BlockDevice>(
    writer: &mut GuardedWriter,
    device: &mut D,
    plan: &LayoutPlan,
) -> Result<(), GraftError> {
    for region in table_regions(plan)?.into_iter().skip(PRIMARY_REGIONS) {
        writer.write(device, region.offset, &vec![0u8; region.bytes.len()])?;
    }
    writer.flush(device)
}

pub fn write_primary_table<D: BlockDevice>(
    writer: &mut GuardedWriter,
    device: &mut D,
    plan: &LayoutPlan,
) -> Result<(), GraftError> {
    for region in table_regions(plan)?.into_iter().take(PRIMARY_REGIONS) {
        writer.write(device, region.offset, &region.bytes)?;
    }
    writer.flush(device)
}

pub fn write_backup_table<D: BlockDevice>(
    writer: &mut GuardedWriter,
    device: &mut D,
    plan: &LayoutPlan,
) -> Result<(), GraftError> {
    for region in table_regions(plan)?.into_iter().skip(PRIMARY_REGIONS) {
        writer.write(device, region.offset, &region.bytes)?;
    }
    writer.flush(device)
}

fn table_mismatch(region: &TableRegion, found: &[u8]) -> Mismatch {
    Mismatch {
        partition: TABLE_REGION_PARTITION,
        offset: region.offset,
        len: region.bytes.len() as u64,
        source_digest: graft_core::manifest::digest_bytes(&region.bytes),
        destination_digest: graft_core::manifest::digest_bytes(found),
    }
}

pub fn check_table_regions(
    plan: &LayoutPlan,
    expected: &[TableRegion],
    read_back: &[Vec<u8>],
) -> Vec<Mismatch> {
    let mut mismatches: Vec<Mismatch> = expected
        .iter()
        .zip(read_back)
        .filter(|(region, found)| region.bytes != **found)
        .map(|(region, found)| table_mismatch(region, found))
        .collect();
    if !mismatches.is_empty() {
        return mismatches;
    }
    let parsed = GptHeader::parse(&read_back[1]).and_then(|header| {
        let table = GptTable {
            entries: GptTable::decode_entries(&read_back[2])?,
            header,
        };
        table.verify_backup_relationship(plan.destination_sectors)?;
        compare_table(plan, &table)
    });
    if parsed.is_err() {
        mismatches.push(table_mismatch(&expected[1], &read_back[1]));
    }
    mismatches
}

pub fn verify_table_regions<D: BlockDevice>(
    writer: &mut GuardedWriter,
    device: &mut D,
    plan: &LayoutPlan,
) -> Result<Vec<Mismatch>, GraftError> {
    let expected = table_regions(plan)?;
    let mut read_back = Vec::with_capacity(expected.len());
    for region in &expected {
        let mut buffer = vec![0u8; region.bytes.len()];
        writer.read(device, region.offset, &mut buffer)?;
        read_back.push(buffer);
    }
    Ok(check_table_regions(plan, &expected, &read_back))
}

pub fn read_partition_table<D: BlockDevice>(
    device: &mut D,
    sector_size: u32,
) -> Result<GptTable, GraftError> {
    read_table(device, sector_size, &mut RetryLog::once())
}

fn read_table<D: BlockDevice>(
    device: &mut D,
    sector_size: u32,
    retries: &mut RetryLog,
) -> Result<GptTable, GraftError> {
    let mut sector = vec![0u8; sector_size as usize];
    let at = sector_size as u64;
    retries
        .run("destination read", at, at, || {
            device.read_at(at, &mut sector)
        })
        .map_err(|error| GraftError::Io(error.to_string()))?;
    let header = GptHeader::parse(&sector)?;
    let array_len = (header.entry_count * header.entry_size) as usize;
    let mut entries = vec![0u8; array_len];
    let offset = header.entries_lba * sector_size as u64;
    retries
        .run("destination read", offset, array_len as u64, || {
            device.read_at(offset, &mut entries)
        })
        .map_err(|error| GraftError::Io(error.to_string()))?;
    let computed = graft_core::crc32::crc32(&entries);
    if computed != header.entries_crc {
        return Err(GraftError::EntriesCrc {
            stored: header.entries_crc,
            computed,
        });
    }
    let decoded = GptTable::decode_entries(&entries)?;
    Ok(GptTable {
        header,
        entries: decoded,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct CopyOptions<'a> {
    pub chunk_bytes: u64,
    pub keep_identical: bool,
    pub cancel: Option<&'a CancelToken>,
}

pub fn copy_partition<D: BlockDevice, S: BlockDevice>(
    writer: &mut GuardedWriter,
    destination: &mut D,
    source: &mut S,
    plan: &LayoutPlan,
    options: CopyOptions<'_>,
    completed: &mut dyn FnMut(SegmentRecord) -> Result<(), GraftError>,
) -> Result<(), GraftError> {
    let sector = plan.sector_size as u64;
    let mut buffer = Vec::new();
    let mut present = Vec::new();
    for target in &plan.partitions {
        if target.action != TargetAction::Copy {
            continue;
        }
        for (segment_offset, len) in plan.segments_for(target, options.chunk_bytes) {
            check_cancel(options.cancel)?;
            let source_offset = target.source_first_lba * sector + segment_offset;
            let destination_offset = target.first_lba * sector + segment_offset;
            buffer.resize(len as usize, 0);
            writer
                .retries
                .run("source read", source_offset, len, || {
                    source.read_at(source_offset, &mut buffer)
                })
                .map_err(|error| {
                    GraftError::Io(format!("source read at {source_offset}: {error}"))
                })?;
            let digest = graft_core::manifest::digest_bytes(&buffer);
            let unchanged = options.keep_identical && {
                present.resize(len as usize, 0);
                writer.read(destination, destination_offset, &mut present)?;
                present == buffer
            };
            if !unchanged {
                writer.write(destination, destination_offset, &buffer)?;
            }
            completed(SegmentRecord {
                partition: target.source_index,
                offset: destination_offset,
                len,
                digest,
                verified: false,
            })?;
        }
    }
    writer.flush(destination)
}

pub fn verify_records<D: BlockDevice>(
    writer: &mut GuardedWriter,
    destination: &mut D,
    records: &[SegmentRecord],
    cancel: Option<&CancelToken>,
    progress: &Progress,
) -> Result<VerificationReport, GraftError> {
    let mut report = VerificationReport::new();
    verify_into(&mut report, writer, destination, records, cancel, progress)?;
    Ok(report)
}

fn verify_into<D: BlockDevice>(
    report: &mut VerificationReport,
    writer: &mut GuardedWriter,
    destination: &mut D,
    records: &[SegmentRecord],
    cancel: Option<&CancelToken>,
    progress: &Progress,
) -> Result<(), GraftError> {
    let chunk_limit = 4 * 1024 * 1024u64;
    let mut buffer = Vec::new();
    for record in records {
        check_cancel(cancel)?;
        let mut remaining = record.len;
        let mut cursor = record.offset;
        let mut accumulator = DigestAccumulator::new();
        while remaining > 0 {
            let take = remaining.min(chunk_limit);
            buffer.resize(take as usize, 0);
            writer.read(destination, cursor, &mut buffer)?;
            accumulator.update(&buffer);
            cursor += take;
            remaining -= take;
        }
        let (digest, _bytes) = accumulator.finish();
        report.record(SegmentDigest {
            partition: record.partition,
            offset: record.offset,
            len: record.len,
            source_digest: record.digest.clone(),
            destination_digest: digest,
        });
        progress.add_verified(record.len);
    }
    Ok(())
}

pub fn compare_table(plan: &LayoutPlan, table: &GptTable) -> Result<(), GraftError> {
    let used: Vec<&GptEntry> = table
        .entries
        .iter()
        .filter(|entry| entry.is_used())
        .collect();
    if used.len() != plan.partitions.len() {
        return Err(GraftError::DestinationTableMismatch(format!(
            "expected {} partitions, found {}",
            plan.partitions.len(),
            used.len()
        )));
    }
    for (position, target) in plan.partitions.iter().enumerate() {
        let entry = used[position];
        if entry.type_guid != target.type_guid {
            return Err(GraftError::DestinationTableMismatch(format!(
                "partition {position} type GUID"
            )));
        }
        if entry.unique_guid != target.new_unique_guid {
            return Err(GraftError::DestinationTableMismatch(format!(
                "partition {position} unique GUID"
            )));
        }
        if entry.first_lba != target.first_lba || entry.last_lba != target.last_lba {
            return Err(GraftError::DestinationTableMismatch(format!(
                "partition {position} bounds"
            )));
        }
        if entry.attributes != target.attributes {
            return Err(GraftError::DestinationTableMismatch(format!(
                "partition {position} attributes"
            )));
        }
        if entry.name != target.name {
            return Err(GraftError::DestinationTableMismatch(format!(
                "partition {position} name"
            )));
        }
    }
    Ok(())
}

pub fn check_boot_configuration<D: BlockDevice>(
    destination: &mut D,
    plan: &LayoutPlan,
) -> Result<Vec<(BootCheck, String)>, GraftError> {
    check_boot(destination, plan, &mut RetryLog::once())
}

fn check_boot<D: BlockDevice>(
    destination: &mut D,
    plan: &LayoutPlan,
    retries: &mut RetryLog,
) -> Result<Vec<(BootCheck, String)>, GraftError> {
    let sector = plan.sector_size as u64;
    let esp = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == graft_core::facts::PartitionKind::Esp)
        .ok_or_else(|| GraftError::BootConfigUnverified("no ESP in plan".to_string()))?;
    let windows = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == graft_core::facts::PartitionKind::Windows)
        .ok_or_else(|| GraftError::BootConfigUnverified("no Windows partition".to_string()))?;

    let mut checks = Vec::new();

    let esp_start = esp.first_lba * sector;
    let esp_len = esp.byte_len(plan.sector_size);
    let loader = {
        let mut window = DeviceWindow {
            retries: &mut *retries,
            device: destination,
            base: esp_start,
            limit: esp_len,
        };
        graft_core::fat32::find_boot_loader(&mut window)
    };
    match loader {
        Ok(Some(found)) => checks.push((
            BootCheck::BootLoaderPresent,
            format!(
                "bootmgfw.efi {} bytes at cluster {}",
                found.size_bytes, found.first_cluster
            ),
        )),
        Ok(None) => checks.push((
            BootCheck::Failed,
            "bootmgfw.efi not found on destination ESP".to_string(),
        )),
        Err(error) => checks.push((BootCheck::Unverified, format!("ESP unreadable: {error}"))),
    }

    let table = read_table(destination, plan.sector_size, retries)?;
    match table
        .entries
        .iter()
        .find(|entry| entry.unique_guid == windows.new_unique_guid)
    {
        Some(entry)
            if entry.first_lba == windows.first_lba && entry.last_lba == windows.last_lba =>
        {
            checks.push((
                BootCheck::Unverified,
                format!("BCD store is not parsed by the portable engine; destination partition {} present", entry.unique_guid),
            ));
        }
        _ => checks.push((
            BootCheck::Failed,
            "destination Windows partition absent from destination table".to_string(),
        )),
    }

    Ok(checks)
}

struct DeviceWindow<'a, D: BlockDevice> {
    retries: &'a mut RetryLog,
    device: &'a mut D,
    base: u64,
    limit: u64,
}

impl<D: BlockDevice> graft_core::fat32::ByteSource for DeviceWindow<'_, D> {
    fn total_len(&self) -> u64 {
        self.limit
    }

    fn read_into(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), GraftError> {
        if offset.saturating_add(buffer.len() as u64) > self.limit {
            return Err(GraftError::ShortRead {
                wanted: buffer.len() as u64,
                got: 0,
            });
        }
        let alignment = self.device.sector_size() as u64;
        let absolute = self.base + offset;
        let misalignment = absolute % alignment;
        let aligned = absolute - misalignment;
        let extra = misalignment as usize;
        let span = (extra + buffer.len()) as u64;
        let rounded = span.div_ceil(alignment) * alignment;
        let mut staging = vec![0u8; rounded as usize];
        let device = &mut *self.device;
        self.retries
            .run("destination read", aligned, rounded, || {
                device.read_at(aligned, &mut staging)
            })
            .map_err(|error| GraftError::Io(error.to_string()))?;
        buffer.copy_from_slice(&staging[extra..extra + buffer.len()]);
        Ok(())
    }
}

pub fn environment_text(
    source: &graft_core::facts::DiskFacts,
    destination: &graft_core::facts::DiskFacts,
    windows_build: u32,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("source_index {}\n", source.index));
    out.push_str(&format!("source_model {}\n", source.model));
    out.push_str(&format!("source_serial {}\n", source.serial));
    out.push_str(&format!("source_capacity {}\n", source.capacity_bytes));
    out.push_str(&format!("source_sector {}\n", source.sector_size));
    out.push_str(&format!("source_bus {}\n", source.bus.as_str()));
    out.push_str(&format!("destination_index {}\n", destination.index));
    out.push_str(&format!("destination_model {}\n", destination.model));
    out.push_str(&format!("destination_serial {}\n", destination.serial));
    out.push_str(&format!(
        "destination_capacity {}\n",
        destination.capacity_bytes
    ));
    out.push_str(&format!("destination_sector {}\n", destination.sector_size));
    out.push_str(&format!("destination_bus {}\n", destination.bus.as_str()));
    out.push_str(&format!("windows_build {}\n", windows_build));
    out
}

pub fn write_full_environment(
    store: &Evidence,
    source: &graft_core::facts::DiskFacts,
    destination: &graft_core::facts::DiskFacts,
    windows_build: u32,
    verdict: Verdict,
) -> Result<(), GraftError> {
    let text = format!(
        "{}verdict {}\n",
        environment_text(source, destination, windows_build),
        verdict.as_str()
    );
    store.write_environment(&text)
}

pub fn classify_resume(
    journal: &Journal,
    device_serial: &str,
    recorded_serial: &str,
) -> Result<Phase, GraftError> {
    let state = journal.state()?;
    if state.complete {
        return Err(GraftError::Aborted(
            "run already recorded as complete".to_string(),
        ));
    }
    if !device_serial.eq_ignore_ascii_case(recorded_serial) {
        return Err(GraftError::DestinationChanged {
            expected: recorded_serial.to_string(),
            found: device_serial.to_string(),
        });
    }
    match state.interrupted_phase {
        Some(phase) if phase.is_resumable() => Ok(phase),
        Some(phase) => Err(GraftError::Aborted(format!(
            "phase {} is not resumable; a full re-run is required",
            phase.as_str()
        ))),
        None => Err(GraftError::Aborted(
            "journal holds no open phase".to_string(),
        )),
    }
}

#[derive(Debug, Clone)]
pub struct EarlierRun {
    pub journal: Journal,
    pub plan: LayoutPlan,
    pub manifest: Manifest,
}

#[derive(Debug, Clone, Copy)]
pub struct Resume<'a> {
    pub earlier: &'a EarlierRun,
    pub source_partitions: &'a [SourcePartition],
    pub source_serial: &'a str,
    pub source_model: &'a str,
}

#[derive(Clone, Copy)]
enum Work<'a> {
    Fresh(&'a LayoutPlan),
    Resumed(Resume<'a>),
}

pub fn run<D: BlockDevice, S: BlockDevice>(
    plan: &LayoutPlan,
    source: &mut S,
    destination: &mut D,
    config: &RunConfig,
    cancel: Option<&CancelToken>,
    evidence: Option<&Evidence>,
    boot: Option<&mut dyn BootWriter>,
) -> Result<RunReport, GraftError> {
    execute(
        Work::Fresh(plan),
        source,
        destination,
        config,
        cancel,
        evidence,
        boot,
    )
}

pub fn resume<D: BlockDevice, S: BlockDevice>(
    request: Resume<'_>,
    source: &mut S,
    destination: &mut D,
    config: &RunConfig,
    cancel: Option<&CancelToken>,
    evidence: Option<&Evidence>,
    boot: Option<&mut dyn BootWriter>,
) -> Result<RunReport, GraftError> {
    execute(
        Work::Resumed(request),
        source,
        destination,
        config,
        cancel,
        evidence,
        boot,
    )
}

fn record_refusal(
    journal: &Journal,
    outcome: &RunOutcome,
    evidence: Option<&Evidence>,
    error: &GraftError,
) -> Result<(), GraftError> {
    if let Some(store) = evidence {
        store.write_journal(journal)?;
        store.write_failed_verdict(Verdict::Refused, outcome, &error.to_string())?;
    }
    Ok(())
}

fn identity_text<S: BlockDevice, D: BlockDevice>(
    source: &S,
    destination: &D,
    config: &RunConfig,
) -> String {
    let lines = |role: &str, info: &DeviceInfo, model: &str| {
        format!(
            "{role}_serial {}\n{role}_model {model}\n{role}_capacity {}\n{role}_sector {}\n",
            info.serial, info.capacity_bytes, info.sector_size
        )
    };
    format!(
        "{}{}",
        lines("source", source.info(), &config.source_model),
        lines("destination", destination.info(), &config.destination_model)
    )
}

fn execute<D: BlockDevice, S: BlockDevice>(
    work: Work<'_>,
    source: &mut S,
    destination: &mut D,
    config: &RunConfig,
    cancel: Option<&CancelToken>,
    evidence: Option<&Evidence>,
    boot: Option<&mut dyn BootWriter>,
) -> Result<RunReport, GraftError> {
    let plan = match work {
        Work::Fresh(plan) => plan,
        Work::Resumed(request) => &request.earlier.plan,
    };
    let mut journal = Journal::new();
    let mut manifest = Manifest::new();
    config.progress.begin(plan.total_copy_bytes());
    let mut outcome = RunOutcome::default();
    let mut writer = GuardedWriter::new(plan, &config.typed_serial, &source.info().serial);
    let described =
        evidence.map(|store| store.describing(&identity_text(source, destination, config)));
    let evidence = described.as_ref();
    let control = RunControl {
        evidence,
        failpoint: config.failpoint,
        progress: &config.progress,
    };
    if let Some(store) = evidence {
        writer.retries.record_to(store.clone());
    }

    let result = (|| -> Result<RunReport, GraftError> {
        if let Some(store) = evidence {
            store.ensure_writable()?;
            store.write_plan_text(&plan.render_text())?;
            store.write_plan_json(&plan.render_json())?;
        }

        {
            let mut stage = Stage::new(&mut journal, &control, Phase::Preflight, "engine entry")?;
            if let Err(error) = writer.verify_destination(destination) {
                stage.close(format!("destination verification failed: {error}"))?;
                if let Some(store) = evidence {
                    store.write_journal(&journal)?;
                    store.write_verdict(Verdict::Refused, &outcome)?;
                }
                return Ok(RunReport {
                    verdict: Verdict::Refused,
                    outcome: outcome.clone(),
                    plan: plan.clone(),
                    evidence_root: evidence.map(|store| store.root().display().to_string()),
                    journal: journal.clone(),
                    stopped: None,
                });
            }
            stage.note(format!(
                "identity serial={} capacity={} sector={} model={}",
                destination.info().serial,
                destination.info().capacity_bytes,
                destination.info().sector_size,
                config.destination_model
            ));
            stage.note(format!(
                "source serial={} model={}",
                source.info().serial,
                config.source_model
            ));
            if let Work::Resumed(request) = work {
                let admitted = resume_admit(
                    request,
                    destination.info(),
                    &config.destination_model,
                    config.chunk_bytes,
                );
                if let Err(error) = admitted {
                    stage.close(format!("resume refused: {error}"))?;
                    record_refusal(&journal, &outcome, evidence, &error)?;
                    return Err(error);
                }
            }
            stage.close("destination serial matched")?;
        }

        {
            let mut stage = Stage::new(&mut journal, &control, Phase::Plan, "")?;
            stage.note(format!(
                "partitions={} bytes={}",
                plan.partitions.len(),
                plan.total_copy_bytes()
            ));
            stage.close("plan frozen")?;
        }

        {
            let stage = Stage::new(&mut journal, &control, Phase::Confirm, "")?;
            let confirmed = writer.arm(&config.typed_serial).and_then(|()| {
                check_destroy_confirmation(&config.confirm_destroy, &destination.info().serial)
            });
            if let Err(error) = confirmed {
                stage.close(format!("confirmation rejected: {error}"))?;
                if let Some(store) = evidence {
                    store.write_journal(&journal)?;
                    store.write_verdict(Verdict::Refused, &outcome)?;
                }
                return Ok(RunReport {
                    verdict: Verdict::Refused,
                    outcome: outcome.clone(),
                    plan: plan.clone(),
                    evidence_root: evidence.map(|store| store.root().display().to_string()),
                    journal: journal.clone(),
                    stopped: None,
                });
            }
            stage.close("serial and destroy confirmed")?;
        }

        let verdict = 'phases: {
            let fresh = matches!(work, Work::Fresh(_));
            if fresh && check_cancel(cancel).is_err() {
                journal.append(
                    Phase::Snapshot,
                    Event::Failure,
                    "cancelled before the snapshot",
                );
                break 'phases Verdict::Aborted;
            }

            {
                let stage = Stage::new(&mut journal, &control, Phase::Snapshot, "")?;
                match source.prepare() {
                    Ok(()) => stage.close("source ready")?,
                    Err(GraftError::Refused(reasons)) => {
                        stage.close(format!("source not ready: {}", reasons.join("; ")))?;
                        let error = GraftError::Refused(reasons);
                        record_refusal(&journal, &outcome, evidence, &error)?;
                        return Ok(RunReport {
                            verdict: Verdict::Refused,
                            outcome: outcome.clone(),
                            plan: plan.clone(),
                            evidence_root: evidence.map(|store| store.root().display().to_string()),
                            journal: journal.clone(),
                            stopped: Some(error.to_string()),
                        });
                    }
                    Err(error) => {
                        stage.close(format!("source not ready: {error}"))?;
                        if let Some(store) = evidence {
                            store.write_failed_verdict(
                                Verdict::Aborted,
                                &outcome,
                                &error.to_string(),
                            )?;
                        }
                        return Err(error);
                    }
                }
            }

            if fresh && check_cancel(cancel).is_err() {
                journal.append(
                    Phase::LockDestination,
                    Event::Failure,
                    "cancelled before the destination was touched",
                );
                break 'phases Verdict::Aborted;
            }

            {
                let mut stage = Stage::new(&mut journal, &control, Phase::LockDestination, "")?;
                stage.destroyed(&config.typed_serial)?;
                stage.close("destination marked destroyed")?;
            }

            if check_cancel(cancel).is_err() {
                journal.append(
                    Phase::PartitionTable,
                    Event::Failure,
                    "cancelled before table write",
                );
                break 'phases Verdict::Aborted;
            }

            {
                let stage = Stage::new(&mut journal, &control, Phase::PartitionTable, "")?;
                match work {
                    Work::Fresh(_) => {
                        let written = clear_backup_table(&mut writer, destination, plan)
                            .and_then(|()| write_primary_table(&mut writer, destination, plan));
                        match written {
                            Ok(()) => {
                                stage.close(format!("{} bytes written", writer.bytes_written()))?;
                            }
                            Err(error) => {
                                stage.fail(format!("table write failed: {error}"));
                                return Err(error);
                            }
                        }
                    }
                    Work::Resumed(_) => {
                        match compare_destination(destination, plan, &mut writer.retries) {
                            Ok(()) => stage.close("destination table matches the plan")?,
                            Err(error) => {
                                stage.fail(format!("resume refused: {error}"));
                                record_refusal(&journal, &outcome, evidence, &error)?;
                                return Err(error);
                            }
                        }
                    }
                }
            }

            {
                let stage = Stage::new(&mut journal, &control, Phase::Copy, "")?;
                if let Some(store) = evidence {
                    store.write_manifest(&manifest)?;
                }
                let mut completed = |record: SegmentRecord| -> Result<(), GraftError> {
                    if let Some(store) = evidence {
                        store
                            .append_line("manifest.tsv", record.encode().trim_end_matches('\n'))?;
                    }
                    config.progress.add_written(record.len);
                    manifest.record(record);
                    Ok(())
                };
                let started = (config.clock)();
                let copied = copy_partition(
                    &mut writer,
                    destination,
                    source,
                    plan,
                    CopyOptions {
                        chunk_bytes: config.chunk_bytes,
                        keep_identical: matches!(work, Work::Resumed(_)),
                        cancel,
                    },
                    &mut completed,
                );
                outcome.copy_millis = (config.clock)().saturating_sub(started);
                match copied {
                    Ok(()) => {
                        outcome.bytes_written = writer.bytes_written();
                        stage.close(format!("{} segments", manifest.records().len()))?;
                    }
                    Err(error) if is_cancel(&error) => {
                        stage.cancel();
                        writer.flush(destination)?;
                        outcome.bytes_written = writer.bytes_written();
                        break 'phases Verdict::Aborted;
                    }
                    Err(error) => {
                        stage.fail(format!("copy failed: {error}"));
                        return Err(error);
                    }
                }
            }
            let records = manifest.records().to_vec();

            {
                let stage = Stage::new(&mut journal, &control, Phase::Flush, "")?;
                write_backup_table(&mut writer, destination, plan)?;
                stage.close("backup table written, device flush confirmed")?;
            }

            {
                let stage = Stage::new(&mut journal, &control, Phase::Verify, "")?;
                let started = (config.clock)();
                let mut report = VerificationReport::new();
                let checked = verify_into(
                    &mut report,
                    &mut writer,
                    destination,
                    &records,
                    cancel,
                    &config.progress,
                )
                .and_then(|()| verify_table_regions(&mut writer, destination, plan));
                outcome.verify_millis = (config.clock)().saturating_sub(started);
                outcome.segments_total = records.len() as u64;
                outcome.segments_verified = report
                    .segments
                    .iter()
                    .filter(|segment| segment.matches())
                    .count() as u64;
                outcome.bytes_verified = report.bytes_verified;
                outcome.mismatches = report
                    .mismatches()
                    .iter()
                    .map(|segment| Mismatch {
                        partition: segment.partition,
                        offset: segment.offset,
                        len: segment.len,
                        source_digest: segment.source_digest.clone(),
                        destination_digest: segment.destination_digest.clone(),
                    })
                    .collect();
                for segment in report.segments.iter().filter(|segment| segment.matches()) {
                    manifest.mark_verified(segment.partition, segment.offset);
                }
                let cancelled = match checked {
                    Ok(table_mismatches) => {
                        outcome.mismatches.extend(table_mismatches);
                        outcome.mismatches.is_empty() && check_cancel(cancel).is_err()
                    }
                    Err(error) if is_cancel(&error) => true,
                    Err(error) => {
                        stage.fail(format!("verification failed: {error}"));
                        return Err(error);
                    }
                };
                if cancelled {
                    stage.cancel();
                    break 'phases outcome
                        .mismatches
                        .first()
                        .map_or(Verdict::Aborted, |_| Verdict::Fail);
                }
                if let Some(store) = evidence {
                    store.write_manifest(&manifest)?;
                }
                stage.close(format!("{} mismatches", outcome.mismatches.len()))?;
            }

            {
                let stage = Stage::new(&mut journal, &control, Phase::BootConfig, "")?;
                match boot {
                    Some(_) if !outcome.mismatches.is_empty() => {
                        outcome.boot_checks.push((
                            BootCheck::Unverified,
                            format!(
                                "boot files not written: verification found {} mismatches",
                                outcome.mismatches.len()
                            ),
                        ));
                        stage.close("boot writer skipped after mismatches")?;
                    }
                    Some(boot) => {
                        outcome.boot_checks = boot_checks_from_writer(boot, plan);
                        stage.close("boot writer checks collected")?;
                    }
                    None => match check_boot(destination, plan, &mut writer.retries) {
                        Ok(checks) => {
                            outcome.boot_checks = checks;
                            stage.close("boot checks collected")?;
                        }
                        Err(error) => {
                            outcome
                                .boot_checks
                                .push((BootCheck::Unverified, error.to_string()));
                            stage.close("boot checks unverified")?;
                        }
                    },
                }
            }

            {
                let stage = Stage::new(&mut journal, &control, Phase::Report, "")?;
                writer.flush(destination)?;
                stage.close("evidence prepared")?;
            }

            outcome.verdict()
        };
        if verdict == Verdict::Pass {
            let stage = Stage::new(&mut journal, &control, Phase::Done, "")?;
            stage.close("run complete")?;
        }

        if let Some(store) = evidence {
            store.write_journal(&journal)?;
            store.write_manifest(&manifest)?;
            store.write_verdict(verdict, &outcome)?;
            let environment = format!(
            "source_serial {}\ndestination_serial {}\ndestination_capacity {}\ndestination_sector {}\nwindows_build {}\nverdict {}\n",
            source.info().serial,
            destination.info().serial,
            destination.info().capacity_bytes,
            destination.info().sector_size,
            config.windows_build,
            verdict.as_str()
        );
            store.write_environment(&environment)?;
            store.write_log(&format!(
                "segments {}\nverified {}\nmismatches {}\nbytes {}\n",
                outcome.segments_total,
                outcome.segments_verified,
                outcome.mismatches.len(),
                outcome.bytes_verified
            ))?;
        }

        Ok(RunReport {
            verdict,
            outcome: outcome.clone(),
            plan: plan.clone(),
            evidence_root: evidence.map(|store| store.root().display().to_string()),
            journal: journal.clone(),
            stopped: None,
        })
    })();

    if let (Err(error), Some(store)) = (&result, evidence) {
        if writer.write_attempted() {
            outcome.bytes_written = writer.bytes_written();
            let _ = record_failed_exit(store, &journal, &manifest, &outcome, error);
        }
        let _ = store.write_log(&format!(
            "stopped: {}\n",
            error.to_string().replace(['\r', '\n'], " ")
        ));
    }
    match result {
        Err(error) if !outcome.mismatches.is_empty() => Ok(RunReport {
            verdict: Verdict::Fail,
            outcome,
            plan: plan.clone(),
            evidence_root: evidence.map(|store| store.root().display().to_string()),
            journal,
            stopped: Some(error.to_string()),
        }),
        other => other,
    }
}

fn failed_exit_verdict(journal: &Journal, outcome: &RunOutcome, error: &GraftError) -> Verdict {
    if !outcome.mismatches.is_empty() {
        return Verdict::Fail;
    }
    if matches!(error, GraftError::Aborted(_)) {
        return Verdict::Aborted;
    }
    match journal.entries().last().map(|entry| entry.phase) {
        Some(Phase::Verify | Phase::BootConfig | Phase::Report) => Verdict::Incomplete,
        _ => Verdict::Aborted,
    }
}

fn record_failed_exit(
    store: &Evidence,
    journal: &Journal,
    manifest: &Manifest,
    outcome: &RunOutcome,
    error: &GraftError,
) -> Result<(), GraftError> {
    let _ = store.write_manifest(manifest);
    store.write_failed_verdict(
        failed_exit_verdict(journal, outcome, error),
        outcome,
        &error.to_string(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunClass {
    Restartable,
    Resumable(Phase),
    Unsafe(String),
    Complete,
}

pub fn classify_journal(journal: &Journal) -> Result<RunClass, GraftError> {
    let state = journal.state()?;
    if state.complete {
        return Ok(RunClass::Complete);
    }
    if !state.destroyed {
        return Ok(RunClass::Restartable);
    }
    let candidate = match state.interrupted_phase {
        Some(phase) => phase,
        None => match state.last_completed_phase.next() {
            Some(next) => next,
            None => return Ok(RunClass::Complete),
        },
    };
    if candidate.is_resumable() {
        Ok(RunClass::Resumable(candidate))
    } else {
        Ok(RunClass::Unsafe(format!(
            "destination was destroyed and phase {} is not resumable; a full re-run is required",
            candidate.as_str()
        )))
    }
}

pub fn recorded_identity(journal: &Journal) -> Option<(String, u64, u32, String)> {
    let note = journal
        .entries()
        .iter()
        .find(|entry| entry.phase == Phase::Preflight && entry.detail.starts_with("identity "))?;
    let (fields, model) = note.detail.split_once(" model=")?;
    let mut serial = None;
    let mut capacity = None;
    let mut sector = None;
    for field in fields.split_whitespace().skip(1) {
        match field.split_once('=') {
            Some(("serial", value)) => serial = Some(value.to_string()),
            Some(("capacity", value)) => capacity = value.parse().ok(),
            Some(("sector", value)) => sector = value.parse().ok(),
            _ => {}
        }
    }
    Some((serial?, capacity?, sector?, model.to_string()))
}

fn admit_destination(
    journal: &Journal,
    info: &DeviceInfo,
    model: &str,
) -> Result<Phase, GraftError> {
    let phase = match classify_journal(journal)? {
        RunClass::Resumable(phase) => phase,
        RunClass::Complete => {
            return Err(GraftError::Aborted(
                "run already recorded as complete".to_string(),
            ))
        }
        RunClass::Restartable => {
            return Err(GraftError::Aborted(
                "destination untouched; start a new run".to_string(),
            ))
        }
        RunClass::Unsafe(reason) => return Err(GraftError::Aborted(reason)),
    };
    compare_destination_identity(journal, info, model)?;
    Ok(phase)
}

fn compare_destination_identity(
    journal: &Journal,
    info: &DeviceInfo,
    model: &str,
) -> Result<(), GraftError> {
    let (serial, capacity, sector, recorded_model) =
        recorded_identity(journal).ok_or_else(|| {
            GraftError::JournalCorrupt("no destination identity recorded".to_string())
        })?;
    if !info.serial.eq_ignore_ascii_case(&serial)
        || info.capacity_bytes != capacity
        || info.sector_size != sector
        || model.replace(['\r', '\n'], " ") != recorded_model
    {
        return Err(GraftError::DestinationChanged {
            expected: format!("{serial} {capacity} bytes {sector} sector model {recorded_model}"),
            found: format!(
                "{} {} bytes {} sector model {model}",
                info.serial, info.capacity_bytes, info.sector_size
            ),
        });
    }
    Ok(())
}

fn recorded_source(journal: &Journal) -> Option<(&str, &str)> {
    journal
        .entries()
        .iter()
        .filter(|entry| entry.phase == Phase::Preflight)
        .find_map(|entry| entry.detail.strip_prefix("source serial="))?
        .split_once(" model=")
}

fn compare_source_identity(journal: &Journal, serial: &str, model: &str) -> Result<(), GraftError> {
    let (recorded_serial, recorded_model) = recorded_source(journal)
        .ok_or_else(|| GraftError::JournalCorrupt("no source identity recorded".to_string()))?;
    let flat = |text: &str| text.replace(['\r', '\n', '\t'], " ");
    if !flat(serial)
        .trim()
        .eq_ignore_ascii_case(recorded_serial.trim())
        || flat(model).trim() != recorded_model.trim()
    {
        return Err(GraftError::Refused(vec![format!(
            "source disk is not the one the run read: expected {recorded_serial} model {recorded_model}, found {serial} model {model}"
        )]));
    }
    Ok(())
}

fn compare_source(plan: &LayoutPlan, partitions: &[SourcePartition]) -> Result<(), GraftError> {
    let planned: BTreeSet<(u32, u64, u64)> = plan
        .partitions
        .iter()
        .map(|target| {
            (
                target.source_index,
                target.source_first_lba,
                target.source_last_lba,
            )
        })
        .collect();
    let found: BTreeSet<(u32, u64, u64)> = partitions
        .iter()
        .map(|partition| (partition.index, partition.first_lba, partition.last_lba))
        .collect();
    if planned != found {
        return Err(GraftError::Refused(vec![
            "source partition bounds differ from the frozen plan".to_string(),
        ]));
    }
    Ok(())
}

fn check_manifest(
    plan: &LayoutPlan,
    manifest: &Manifest,
    chunk_bytes: u64,
) -> Result<(), GraftError> {
    let sector = plan.sector_size as u64;
    let mut segments = BTreeSet::new();
    for target in &plan.partitions {
        for (offset, len) in plan.segments_for(target, chunk_bytes) {
            segments.insert((target.source_index, target.first_lba * sector + offset, len));
        }
    }
    match manifest
        .records()
        .iter()
        .find(|record| !segments.contains(&(record.partition, record.offset, record.len)))
    {
        Some(record) => Err(GraftError::ManifestCorrupt(format!(
            "record for partition {} at {} length {} matches no segment of the plan",
            record.partition, record.offset, record.len
        ))),
        None => Ok(()),
    }
}

pub fn resume_admit(
    request: Resume<'_>,
    info: &DeviceInfo,
    model: &str,
    chunk_bytes: u64,
) -> Result<Phase, GraftError> {
    let earlier = request.earlier;
    let phase = admit_destination(&earlier.journal, info, model)?;
    compare_source_identity(
        &earlier.journal,
        request.source_serial,
        request.source_model,
    )?;
    compare_source(&earlier.plan, request.source_partitions)?;
    check_manifest(&earlier.plan, &earlier.manifest, chunk_bytes)?;
    Ok(phase)
}

fn compare_destination<D: BlockDevice>(
    destination: &mut D,
    plan: &LayoutPlan,
    retries: &mut RetryLog,
) -> Result<(), GraftError> {
    let table = read_table(destination, plan.sector_size, retries)
        .map_err(|error| GraftError::DestinationTableMismatch(format!("unreadable: {error}")))?;
    compare_table(plan, &table)
}

pub fn load_earlier_run(journal_path: &Path, journal: Journal) -> Result<EarlierRun, GraftError> {
    let plan_text = std::fs::read_to_string(journal_path.with_file_name("plan.json"))
        .map_err(|error| GraftError::PlanCorrupt(format!("plan.json unreadable: {error}")))?;
    let plan = LayoutPlan::parse_json(&plan_text)?;
    let manifest = match std::fs::read_to_string(journal_path.with_file_name("manifest.tsv")) {
        Ok(text) => Manifest::parse_resumable(&text)?,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && classify_journal(&journal)? == RunClass::Resumable(Phase::Copy) =>
        {
            Manifest::new()
        }
        Err(error) => {
            return Err(GraftError::ManifestCorrupt(format!(
                "manifest.tsv unreadable: {error}"
            )))
        }
    };
    Ok(EarlierRun {
        journal,
        plan,
        manifest,
    })
}

pub fn resume_check<D: BlockDevice>(
    request: Resume<'_>,
    destination: &mut D,
    model: &str,
    chunk_bytes: u64,
) -> Result<Phase, GraftError> {
    let phase = resume_admit(request, destination.info(), model, chunk_bytes)?;
    compare_destination(destination, &request.earlier.plan, &mut RetryLog::once())?;
    Ok(phase)
}

pub fn resume_gate<D: BlockDevice>(
    journal: &Journal,
    destination: &mut D,
    model: &str,
    plan: &LayoutPlan,
) -> Result<Phase, GraftError> {
    let phase = admit_destination(journal, destination.info(), model)?;
    compare_destination(destination, plan, &mut RetryLog::once())?;
    Ok(phase)
}

pub fn recorded_verdict(journal: &Journal, store: &Evidence) -> Result<Verdict, GraftError> {
    recorded_verdict_text(journal, &store.read("verdict.txt")?)
}

pub fn recorded_verdict_text(journal: &Journal, text: &str) -> Result<Verdict, GraftError> {
    if classify_journal(journal)? != RunClass::Complete {
        return Err(GraftError::Aborted("run is not complete".to_string()));
    }
    let token = text.lines().next().unwrap_or("").trim().to_string();
    [
        Verdict::Pass,
        Verdict::Fail,
        Verdict::Aborted,
        Verdict::Refused,
        Verdict::Incomplete,
    ]
    .into_iter()
    .find(|verdict| verdict.as_str() == token)
    .ok_or_else(|| GraftError::Io(format!("verdict.txt holds `{token}`")))
}

const CLEAN_VERIFY: &str = "0 mismatches";

fn through_clean_verify(journal: &Journal) -> Result<Journal, GraftError> {
    let entries = journal.entries();
    let verified = entries
        .iter()
        .rposition(|entry| entry.phase == Phase::Verify)
        .filter(|&last| entries[last].event == Event::Exit && entries[last].detail == CLEAN_VERIFY)
        .ok_or_else(|| {
            GraftError::Refused(vec![
                "the journal records no clean verification; a full re-run is required".to_string(),
            ])
        })?;
    let mut kept = Journal::new();
    for entry in &entries[..=verified] {
        kept.append(entry.phase, entry.event, entry.detail.clone());
    }
    Ok(kept)
}

fn every_segment_verified(
    plan: &LayoutPlan,
    manifest: &Manifest,
    chunk_bytes: u64,
) -> Result<(), GraftError> {
    check_manifest(plan, manifest, chunk_bytes)?;
    let sector = plan.sector_size as u64;
    let mut planned = 0u64;
    let mut unverified = 0u64;
    for target in plan
        .partitions
        .iter()
        .filter(|target| target.action == TargetAction::Copy)
    {
        for (offset, len) in plan.segments_for(target, chunk_bytes) {
            planned += 1;
            if !manifest.is_complete(target.source_index, target.first_lba * sector + offset, len) {
                unverified += 1;
            }
        }
    }
    if planned == 0 || unverified > 0 {
        return Err(GraftError::Refused(vec![format!(
            "manifest.tsv does not mark {unverified} of {planned} planned segments verified; a full re-run is required"
        )]));
    }
    Ok(())
}

pub fn repair_admit(
    request: Resume<'_>,
    info: &DeviceInfo,
    model: &str,
    chunk_bytes: u64,
) -> Result<Journal, GraftError> {
    let earlier = request.earlier;
    match classify_journal(&earlier.journal)? {
        RunClass::Complete => {
            return Err(GraftError::Aborted(
                "run already recorded as complete".to_string(),
            ))
        }
        RunClass::Restartable => {
            return Err(GraftError::Aborted(
                "destination untouched; start a new run".to_string(),
            ))
        }
        RunClass::Resumable(_) | RunClass::Unsafe(_) => {}
    }
    compare_destination_identity(&earlier.journal, info, model)?;
    compare_source_identity(
        &earlier.journal,
        request.source_serial,
        request.source_model,
    )?;
    let kept = through_clean_verify(&earlier.journal)?;
    every_segment_verified(&earlier.plan, &earlier.manifest, chunk_bytes)?;
    Ok(kept)
}

pub fn repair_check<D: BlockDevice>(
    request: Resume<'_>,
    destination: &mut D,
    model: &str,
    chunk_bytes: u64,
) -> Result<Journal, GraftError> {
    let kept = repair_admit(request, destination.info(), model, chunk_bytes)?;
    compare_destination(destination, &request.earlier.plan, &mut RetryLog::once())?;
    Ok(kept)
}

pub fn repair_boot<D: BlockDevice>(
    request: Resume<'_>,
    destination: &mut D,
    config: &RunConfig,
    cancel: Option<&CancelToken>,
    evidence: Option<&Evidence>,
    boot: &mut dyn BootWriter,
) -> Result<RunReport, GraftError> {
    let mut journal = repair_check(
        request,
        destination,
        &config.destination_model,
        config.chunk_bytes,
    )?;
    let plan = &request.earlier.plan;
    let manifest = &request.earlier.manifest;
    let mut writer = GuardedWriter::new(plan, &destination.info().serial, request.source_serial);
    writer.arm(&config.typed_serial)?;
    check_destroy_confirmation(&config.confirm_destroy, &destination.info().serial)?;

    let mut outcome = RunOutcome {
        segments_total: manifest.records().len() as u64,
        segments_verified: manifest
            .records()
            .iter()
            .filter(|record| record.verified)
            .count() as u64,
        bytes_verified: manifest
            .records()
            .iter()
            .filter(|record| record.verified)
            .map(|record| record.len)
            .sum(),
        ..RunOutcome::default()
    };
    if let Some(store) = evidence {
        store.ensure_writable()?;
        store.write_plan_text(&plan.render_text())?;
        store.write_plan_json(&plan.render_json())?;
        store.write_manifest(manifest)?;
    }
    let identity = format!(
        "source_serial {}\nsource_model {}\ndestination_serial {}\ndestination_model {}\ndestination_capacity {}\ndestination_sector {}\n",
        request.source_serial,
        request.source_model,
        destination.info().serial,
        config.destination_model,
        destination.info().capacity_bytes,
        destination.info().sector_size
    );
    let described = evidence.map(|store| store.describing(&identity));
    let evidence = described.as_ref();
    let control = RunControl {
        evidence,
        failpoint: config.failpoint,
        progress: &config.progress,
    };

    let verdict = 'phases: {
        {
            let mut stage = Stage::new(&mut journal, &control, Phase::BootConfig, "")?;
            stage.note("boot repair: the recorded verification stands, the copy was not re-read");
            if check_cancel(cancel).is_err() {
                stage.cancel();
                break 'phases Verdict::Aborted;
            }
            outcome.boot_checks = boot_checks_from_writer(boot, plan);
            stage.close("boot writer checks collected")?;
        }
        {
            let stage = Stage::new(&mut journal, &control, Phase::Report, "")?;
            stage.close("evidence prepared")?;
        }
        outcome.verdict()
    };
    if verdict == Verdict::Pass {
        let stage = Stage::new(&mut journal, &control, Phase::Done, "")?;
        stage.close("run complete")?;
    }

    if let Some(store) = evidence {
        store.write_journal(&journal)?;
        store.write_verdict(verdict, &outcome)?;
        store.write_log(&format!(
            "boot repair\nsegments {}\nverified {}\n",
            outcome.segments_total, outcome.segments_verified
        ))?;
    }

    Ok(RunReport {
        stopped: None,
        verdict,
        outcome,
        plan: plan.clone(),
        evidence_root: evidence.map(|store| store.root().display().to_string()),
        journal,
    })
}
