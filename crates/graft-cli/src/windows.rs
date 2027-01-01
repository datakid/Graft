use crate::platform::inspect_run_lock;
use crate::{
    after_resume_preflight, automount_notice, completed_resume, detected, disks_report, end_run,
    evidence_allowed, load_run_record, plan_command, preflight, print_selfcheck, probe_report,
    repair_noting, repair_preflight, report_command, resume_arguments, resume_lock_path,
    resume_noting, run_lock_path, source_report, transfer, verify_destination, version, warn,
    warnings, while_awake, Machine, Named, Options, RestoreOnDrop, ResumeChecked, Stop,
    Transferred, UnlockedForBoot, AUTOMOUNT_RESTORE_COMMAND, EXIT_ABORTED, EXIT_PASS, EXIT_USAGE,
};
use graft_core::error::GraftError;
use graft_core::facts::{DiskFacts, PartitionKind, SourceFacts, VolumeFacts};
use graft_core::policy::serial_is_shared;
use graft_engine::device::CancelToken;
use graft_engine::lock::LockState;
use graft_engine::snapshot::SnapshotBackedSource;
use graft_engine::{BootWriter, Progress};
use graft_winf::{
    auto_mount_enabled, cancel_on_interrupt, enable_manage_volume, enumerate_disk_facts,
    is_elevated, lock_and_dismount, lock_for_reading, open_destination, open_source,
    read_source_facts, restore_left_off, AutoMountGuard, KeepAwake, SourceStore, VolumeLock,
    WinBootWriter, WinDisk, WinSnapshotProvider,
};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(300);
const PROGRESS_EVERY: Duration = Duration::from_secs(5);

pub const AUTOMOUNT_TURNED_BACK_ON: &str = "an earlier run was stopped before it could turn automatic mounting of new volumes back on; it is on again now";

pub const HELP: &str = "\
GRAFT - migrate an installed Windows 11 system to another physical disk.

usage:
  graft probe  [--source <n>] [--destination <n>]
  graft plan   --destination <n> [--source <n>] [--seed <text>]
  graft run    --destination <n> --confirm-serial <serial>
               --confirm-destroy \"ERASE <serial>\" --evidence <dir>
               [--accept-warnings <serial>] [--source <n>] [--seed <text>]
  graft resume --journal <file> --destination <n> --confirm-serial <serial>
               --confirm-destroy \"ERASE <serial>\" [--accept-warnings <serial>] [--source <n>]
  graft repair-boot --journal <file> --destination <n> --confirm-serial <serial>
               --confirm-destroy \"ERASE <serial>\" [--accept-warnings <serial>] [--source <n>]
  graft verify --evidence <run dir> [--destination <n>]
  graft report --evidence <run dir>
  graft selfcheck
  graft --help | --version

exit codes:
  0 PASS   1 FAIL   2 REFUSED   3 ABORTED or INCOMPLETE   4 usage error

Run from an administrator prompt. `run` and `resume` erase the destination disk.
The source disk is the one Windows is running from unless --source names another.
Keep the evidence directory on a third disk. Keep the source disk until the
destination has started Windows on its own.
";

type Disk = Named<WinDisk>;

#[cfg(feature = "live-vhd")]
mod live {
    use graft_core::facts::{BusType, DiskFacts};
    use std::env::var;

    fn number(name: &str) -> Option<u64> {
        var(name).ok()?.parse().ok()
    }

    pub fn stands_in(disk: &DiskFacts) -> bool {
        disk.serial.trim().is_empty()
            && disk.bus == BusType::Virtual
            && number("GRAFT_LIVE_VHD_DISK") == Some(u64::from(disk.index))
            && number("GRAFT_LIVE_VHD_BYTES") == Some(disk.capacity_bytes)
    }

    pub fn source_root(index: u32) -> Option<String> {
        if number("GRAFT_LIVE_SOURCE_DISK") != Some(u64::from(index)) {
            return None;
        }
        var("GRAFT_LIVE_SOURCE_ROOT").ok()
    }
}

fn aborted(error: impl std::fmt::Display) -> Stop {
    Stop::aborted(format!("aborted: {error}"))
}

fn engine_stop(error: GraftError) -> Stop {
    match error {
        GraftError::Refused(reasons) => Stop::refused(format!("refused: {}", reasons.join("; "))),
        other => aborted(other),
    }
}

fn elevated() -> Result<(), Stop> {
    if detected(is_elevated())? {
        Ok(())
    } else {
        Err(Stop::refused(
            "refused: run GRAFT from an administrator prompt",
        ))
    }
}

fn disks() -> Result<Vec<DiskFacts>, Stop> {
    let mut found = detected(enumerate_disk_facts())?;
    for disk in &mut found {
        name_for_live(disk);
    }
    Ok(found)
}

#[cfg(feature = "live-vhd")]
fn name_for_live(disk: &mut DiskFacts) {
    if live::stands_in(disk) {
        disk.serial = format!("LIVEVHD{}", disk.index);
    }
}

#[cfg(not(feature = "live-vhd"))]
fn name_for_live(_: &mut DiskFacts) {}

fn source_index(options: &Options, disks: &[DiskFacts]) -> Result<u32, Stop> {
    options
        .source
        .or_else(|| {
            disks
                .iter()
                .find(|disk| disk.system_flag)
                .map(|disk| disk.index)
        })
        .ok_or_else(|| Stop::refused("refused: no system disk found, name one with --source"))
}

fn source_facts(index: u32) -> Result<SourceFacts, Stop> {
    #[cfg(feature = "live-vhd")]
    if let Some(root) = live::source_root(index) {
        return detected(graft_winf::read_vhd_source_facts(index, &root));
    }
    let mut facts = detected(read_source_facts(index))?;
    name_for_live(&mut facts.disk);
    Ok(facts)
}

fn destination_facts(options: &Options, disks: &[DiskFacts]) -> Result<DiskFacts, Stop> {
    let index = options.destination.ok_or_else(|| {
        Stop::refused("refused: --destination <n> is required, `graft probe` lists the disks")
    })?;
    disks
        .iter()
        .find(|disk| disk.index == index)
        .cloned()
        .ok_or_else(|| Stop::refused(format!("refused: there is no disk {index}")))
}

fn turn_automount_back_on(options: &Options) -> Option<String> {
    let lock = run_lock_path(options).or_else(|| {
        let journal = options.journal.as_ref()?;
        Some(resume_lock_path(Path::new(journal)))
    })?;
    if matches!(inspect_run_lock(&lock), Ok(LockState::Held(_))) {
        return None;
    }
    let line = match restore_left_off(lock.parent()?) {
        Ok(false) => return None,
        Ok(true) => AUTOMOUNT_TURNED_BACK_ON.to_string(),
        Err(error) => format!(
            "an earlier run left automatic mounting of new volumes off and it could not be turned back on: {error}. Run `{AUTOMOUNT_RESTORE_COMMAND}` from an administrator prompt."
        ),
    };
    warn(&line);
    Some(line)
}

pub fn machine_facts(options: &Options) -> Result<(SourceFacts, DiskFacts), Stop> {
    elevated()?;
    turn_automount_back_on(options);
    let found = disks()?;
    let destination = destination_facts(options, &found)?;
    if serial_is_shared(&found, destination.index) {
        return Err(Stop::refused(format!(
            "refused: R18 another disk also reports the serial `{}`, so the destination cannot be confirmed; unplug that disk. No device was written",
            destination.serial
        )));
    }
    let source = source_facts(source_index(options, &found)?)?;
    if let Some(directory) = &options.evidence {
        let directory = Path::new(directory);
        evidence_allowed(
            directory,
            directory,
            &found,
            source.disk.index,
            destination.index,
        )?;
    }
    Ok((source, destination))
}

fn mounted_copies(source: &SourceFacts) -> Vec<&VolumeFacts> {
    let sector = u64::from(source.disk.sector_size);
    source
        .disk
        .volumes
        .iter()
        .filter(|volume| volume.mount_point.is_some())
        .filter(|volume| {
            source.partitions.iter().any(|partition| {
                partition.first_lba * sector == volume.offset_bytes
                    && !matches!(partition.kind, PartitionKind::Esp | PartitionKind::Msr)
            })
        })
        .collect()
}

fn read_from_the_disk(source: &SourceFacts) -> impl Iterator<Item = &VolumeFacts> {
    let sector = u64::from(source.disk.sector_size);
    source.disk.volumes.iter().filter(move |volume| {
        volume.mount_point.is_none()
            && !volume.guid_path.is_empty()
            && source.partitions.iter().any(|partition| {
                partition.first_lba * sector == volume.offset_bytes
                    && !matches!(partition.kind, PartitionKind::Esp | PartitionKind::Msr)
            })
    })
}

fn hold_still(source: &SourceFacts) -> Vec<VolumeLock> {
    read_from_the_disk(source)
        .filter_map(|volume| match lock_for_reading(&volume.guid_path) {
            Ok(lock) => Some(lock),
            Err(error) => {
                warn(&format!(
                    "{} is in use and is copied as it stands: {error}",
                    volume.describe()
                ));
                None
            }
        })
        .collect()
}

#[cfg(feature = "live-vhd")]
fn stand_in(index: u32, serial: &str) -> bool {
    serial == format!("LIVEVHD{index}")
}

#[cfg(not(feature = "live-vhd"))]
fn stand_in(_: u32, _: &str) -> bool {
    false
}

fn open_reading(index: u32, serial: &str) -> Result<Disk, Stop> {
    Named::new(
        open_source(index).map_err(aborted)?,
        serial,
        stand_in(index, serial),
    )
}

#[cfg(feature = "live-vhd")]
fn open_writing(destination: &DiskFacts) -> Result<Disk, Stop> {
    let stands_in = stand_in(destination.index, &destination.serial);
    let opened = if stands_in {
        graft_winf::open_destination_vhd(destination.index, destination.capacity_bytes)
    } else {
        open_destination(destination.index, &destination.serial)
    };
    let disk = opened.map_err(|error| Stop::refused(format!("refused: {error}")))?;
    Named::new(disk, &destination.serial, stands_in)
}

#[cfg(not(feature = "live-vhd"))]
fn open_writing(destination: &DiskFacts) -> Result<Disk, Stop> {
    let disk = open_destination(destination.index, &destination.serial)
        .map_err(|error| Stop::refused(format!("refused: {error}")))?;
    Named::new(disk, &destination.serial, false)
}

fn lock_volumes(destination: &DiskFacts) -> Result<Vec<VolumeLock>, Stop> {
    let paths: BTreeSet<&str> = destination
        .volumes
        .iter()
        .map(|volume| volume.guid_path.as_str())
        .filter(|path| !path.is_empty())
        .collect();
    paths
        .into_iter()
        .map(|path| {
            lock_and_dismount(path)
                .map_err(|error| Stop::refused(format!("refused: cannot lock {path}: {error}")))
        })
        .collect()
}

fn refuse_in_use(destination: &DiskFacts) -> Result<(), Stop> {
    if destination.has_mounted_volume() || destination.system_flag || destination.boot_flag {
        return Err(Stop::refused(
            "refused: the destination is in use, no device was written",
        ));
    }
    Ok(())
}

type AutomountOff = RestoreOnDrop<Box<dyn FnOnce() -> Result<(), String>>, fn(&str)>;

fn disable_automount(evidence: &Path) -> Result<AutomountOff, GraftError> {
    let automount = AutoMountGuard::disable_recorded(evidence)
        .map_err(|error| GraftError::Io(error.to_string()))?;
    Ok(RestoreOnDrop::new(
        Box::new(move || automount.restore().map_err(|error| error.to_string())),
        |message: &str| warn(message),
    ))
}

fn with_devices<T, F>(
    source: &SourceFacts,
    destination: &DiskFacts,
    evidence: &Path,
    work: F,
) -> Result<T, Stop>
where
    F: FnOnce(
        &mut SnapshotBackedSource<WinSnapshotProvider, Disk>,
        &mut Disk,
        &mut dyn BootWriter,
    ) -> Result<T, Stop>,
{
    refuse_in_use(destination)?;
    let _privilege = enable_manage_volume().map_err(aborted)?;
    let mut automount_off = None;
    let volumes = mounted_copies(source);
    if volumes.is_empty() {
        return Err(aborted("no mounted source volume to snapshot"));
    }
    let extents: Vec<(u64, u64)> = volumes
        .iter()
        .map(|volume| (volume.offset_bytes, volume.len_bytes))
        .collect();
    let names: Vec<&str> = volumes
        .iter()
        .map(|volume| volume.guid_path.as_str())
        .collect();
    let mut provider = WinSnapshotProvider::new(&names).map_err(aborted)?;
    let held = hold_still(source);
    let mut raw = open_reading(source.disk.index, &source.disk.serial)?;
    let mut reader = SnapshotBackedSource::deferred(
        &mut provider,
        &mut raw,
        &extents,
        SNAPSHOT_TIMEOUT,
        Box::new(|| {
            automount_off = Some(disable_automount(evidence)?);
            Ok(())
        }),
    )
    .map_err(engine_stop)?;
    let mut locks = Some(lock_volumes(destination)?);
    let mut writer = open_writing(destination)?;
    let mut boot = UnlockedForBoot::new(
        &mut locks,
        WinBootWriter::for_destination(destination.index, SourceStore::System)
            .keeping_letters_of(source.disk.index),
    );
    let result = work(&mut reader, &mut writer, &mut boot);
    drop(boot);
    drop(writer);
    if let Err(error) = reader.release() {
        warn(&format!("the snapshot was not released: {error}"));
    }
    drop(locks);
    drop(held);
    result
}

fn run_folders(root: &Path) -> BTreeSet<PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

fn log_warnings(log: &Path, said: usize) {
    let lines: String = warnings()
        .into_iter()
        .skip(said)
        .map(|line| line + "\n")
        .collect();
    if lines.is_empty() {
        return;
    }
    let written = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(log)
        .and_then(|mut file| {
            file.write_all(lines.as_bytes())?;
            file.sync_all()
        });
    if let Err(error) = written {
        warn(&format!(
            "the warnings were not added to {}: {error}",
            log.display()
        ));
    }
}

pub struct MachineRun {
    pub done: Transferred,
    pub source: SourceFacts,
    pub destination: DiskFacts,
}

fn automount_warning(restored: Option<String>) -> Result<Option<String>, Stop> {
    let notice = automount_notice(auto_mount_enabled())?;
    if let Some(line) = &notice {
        warn(line);
    }
    Ok(restored
        .into_iter()
        .chain(notice)
        .reduce(|first, second| first + "\n" + &second))
}

fn awake<T>(work: impl FnOnce() -> T) -> T {
    while_awake(KeepAwake::request, warn, work)
}

pub fn run_on_this_machine(
    options: &Options,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<MachineRun, Stop> {
    awake(|| run_awake(options, cancel, progress))
}

fn run_awake(
    options: &Options,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<MachineRun, Stop> {
    elevated()?;
    let restored = turn_automount_back_on(options);
    let (source, destination) = machine_facts(options)?;
    let mut checked = preflight(options, &source, &destination)?;
    checked.notice = automount_warning(restored)?;
    let Some(evidence) = &options.evidence else {
        return Err(Stop::refused("refused: --evidence <dir> is required"));
    };
    let said = warnings().len();
    let done = with_devices(
        &source,
        &destination,
        Path::new(evidence),
        |reader, writer, boot| {
            let mut machine = Machine {
                source_facts: source.clone(),
                destination_facts: destination.clone(),
                source: reader,
                destination: writer,
            };
            transfer(
                options,
                &checked,
                &mut machine,
                cancel,
                progress,
                Some(boot),
            )
        },
    )?;
    log_warnings(&done.store.path("log.txt"), said);
    Ok(MachineRun {
        done,
        source,
        destination,
    })
}

pub fn resume_on_this_machine(
    options: &Options,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<i32, Stop> {
    awake(|| resume_awake(options, cancel, progress))
}

fn resume_awake(options: &Options, cancel: &CancelToken, progress: &Progress) -> Result<i32, Stop> {
    let (journal, _, _) = resume_arguments(options)?;
    elevated()?;
    let restored = turn_automount_back_on(options);
    let (source, destination) = machine_facts(options)?;
    let journal = Path::new(journal);
    let run_root = resume_lock_path(journal);
    evidence_allowed(
        journal,
        run_root.parent().unwrap_or(&run_root),
        &disks()?,
        source.disk.index,
        destination.index,
    )?;
    after_resume_preflight(
        options,
        &source,
        &destination,
        || completed_resume(options).unwrap_or(EXIT_ABORTED),
        || {
            let notice = automount_warning(restored)?;
            let evidence = run_root.parent().unwrap_or(&run_root);
            let earlier = run_folders(evidence);
            let said = warnings().len();
            let ended = with_devices(&source, &destination, evidence, |reader, writer, boot| {
                let mut machine = Machine {
                    source_facts: source.clone(),
                    destination_facts: destination.clone(),
                    source: reader,
                    destination: writer,
                };
                Ok(resume_noting(
                    options,
                    &mut machine,
                    cancel,
                    progress,
                    Some(boot),
                    notice.as_deref(),
                ))
            });
            if let Some(folder) = run_folders(evidence).difference(&earlier).max() {
                log_warnings(&folder.join("log.txt"), said);
            }
            ended
        },
    )
}

pub fn repair_on_this_machine(options: &Options, cancel: &CancelToken) -> Result<i32, Stop> {
    awake(|| repair_awake(options, cancel))
}

fn repair_awake(options: &Options, cancel: &CancelToken) -> Result<i32, Stop> {
    let (journal, _, _) = resume_arguments(options)?;
    elevated()?;
    let restored = turn_automount_back_on(options);
    let (source, destination) = machine_facts(options)?;
    let journal = Path::new(journal);
    let run_root = resume_lock_path(journal);
    let evidence = run_root.parent().unwrap_or(&run_root);
    evidence_allowed(
        journal,
        evidence,
        &disks()?,
        source.disk.index,
        destination.index,
    )?;
    if let ResumeChecked::Complete = repair_preflight(options, &source, &destination)? {
        return Ok(completed_resume(options).unwrap_or(EXIT_ABORTED));
    }
    let notice = automount_warning(restored)?;
    refuse_in_use(&destination)?;
    let _privilege = enable_manage_volume().map_err(aborted)?;
    let _automount_off = disable_automount(evidence).map_err(engine_stop)?;
    let mut locks = Some(lock_volumes(&destination)?);
    let mut reader = open_reading(destination.index, &destination.serial)?;
    let mut boot = UnlockedForBoot::new(
        &mut locks,
        WinBootWriter::for_destination(destination.index, SourceStore::System)
            .keeping_letters_of(source.disk.index),
    );
    let earlier = run_folders(evidence);
    let said = warnings().len();
    let ended = repair_noting(
        options,
        &source,
        &destination,
        &mut reader,
        cancel,
        &mut boot,
        notice.as_deref(),
    );
    if let Some(folder) = run_folders(evidence).difference(&earlier).max() {
        log_warnings(&folder.join("log.txt"), said);
    }
    Ok(ended)
}

fn with_progress<T>(work: impl FnOnce(&CancelToken, &Progress) -> T) -> Result<T, Stop> {
    let cancel = cancel_on_interrupt().map_err(aborted)?;
    let progress = Progress::default();
    let finished = Arc::new(AtomicBool::new(false));
    let reporter = {
        let progress = progress.clone();
        let finished = Arc::clone(&finished);
        std::thread::spawn(move || {
            let mut last = None;
            while !finished.load(Ordering::SeqCst) {
                std::thread::park_timeout(PROGRESS_EVERY);
                let now = progress.read();
                if now.total_bytes > 0 && last != Some(now) {
                    eprintln!(
                        "{}: written {} of {} bytes, verified {}",
                        now.phase.as_str(),
                        now.written_bytes,
                        now.total_bytes,
                        now.verified_bytes
                    );
                    last = Some(now);
                }
            }
        })
    };
    let result = work(&cancel, &progress);
    finished.store(true, Ordering::SeqCst);
    reporter.thread().unpark();
    let _ = reporter.join();
    Ok(result)
}

fn run(options: &Options) -> Result<i32, Stop> {
    let run = with_progress(|cancel, progress| run_on_this_machine(options, cancel, progress))??;
    let code = end_run(
        run.done.outcome,
        Some(&run.done.store),
        &run.source.disk,
        &run.destination,
        run.source.windows_build,
    );
    drop(run.done.lock);
    Ok(code)
}

fn resume(options: &Options) -> Result<i32, Stop> {
    if let Some(code) = completed_resume(options) {
        return Ok(code);
    }
    with_progress(|cancel, progress| resume_on_this_machine(options, cancel, progress))?
}

fn repair(options: &Options) -> Result<i32, Stop> {
    if let Some(code) = completed_resume(options) {
        return Ok(code);
    }
    with_progress(|cancel, _| repair_on_this_machine(options, cancel))?
}

fn probe(options: &Options) -> Result<i32, Stop> {
    elevated()?;
    turn_automount_back_on(options);
    let found = disks()?;
    let source = source_facts(source_index(options, &found)?)?;
    if options.destination.is_some() {
        print!(
            "{}",
            probe_report(&source, &destination_facts(options, &found)?)
        );
    } else {
        print!("{}", source_report(&source));
        print!("{}", disks_report(&source, &found));
    }
    Ok(EXIT_PASS)
}

fn verify(options: &Options) -> Result<i32, Stop> {
    awake(|| verify_awake(options))
}

fn verify_awake(options: &Options) -> Result<i32, Stop> {
    let Some(directory) = &options.evidence else {
        eprintln!("--evidence <run dir> is required");
        return Ok(EXIT_USAGE);
    };
    let unmade = |reason: String| Stop::aborted(format!("verify cannot be made: {reason}"));
    let record = load_run_record(Path::new(directory)).map_err(unmade)?;
    elevated()?;
    let found = disks()?;
    let destination = match options.destination {
        Some(_) => destination_facts(options, &found)?,
        None => found
            .into_iter()
            .find(|disk| disk.serial.eq_ignore_ascii_case(&record.destination_serial))
            .ok_or_else(|| {
                unmade(format!(
                    "no disk has the serial {}",
                    record.destination_serial
                ))
            })?,
    };
    let mut disk = open_reading(destination.index, &destination.serial)?;
    Ok(verify_destination(&record, &mut disk))
}

pub fn execute(options: &Options) -> i32 {
    let result = match options.command.as_str() {
        "help" => {
            print!("{HELP}");
            Ok(EXIT_PASS)
        }
        "probe" => probe(options),
        "plan" => machine_facts(options)
            .map(|(source, destination)| plan_command(options, &source, &destination)),
        "run" => run(options),
        "resume" => resume(options),
        "repair-boot" => repair(options),
        "verify" => verify(options),
        "report" => Ok(report_command(options)),
        "version" => {
            println!("{}", version());
            Ok(EXIT_PASS)
        }
        "selfcheck" => Ok(print_selfcheck()),
        other => {
            eprintln!("unknown command `{other}`\n");
            print!("{HELP}");
            Ok(EXIT_USAGE)
        }
    };
    result.unwrap_or_else(|stop| stop.report())
}
