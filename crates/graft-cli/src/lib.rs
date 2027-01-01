#![forbid(unsafe_code)]

pub mod platform;
#[cfg(windows)]
pub mod windows;

use graft_core::error::GraftError;
use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
    VolumeFacts,
};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::{build_plan, LayoutPlan};
use graft_core::manifest::Manifest;
use graft_core::policy::{
    destination_refusals, evaluate, serial_is_shared, source_refusals, Decision, Finding, Request,
};
use graft_engine::boot::{BootError, BootReadBack, BootWriter};
use graft_engine::device::{BlockDevice, CancelToken, DeviceError, DeviceInfo};
use graft_engine::evidence::{
    outcome_text, refuse_evidence_off_list, refuse_evidence_on_target, run_id_at, Evidence,
};
use graft_engine::guarded::check_destroy_confirmation;
use graft_engine::lock::RunLock;
use graft_engine::mock::{MockBootWriter, MockDevice};
use graft_engine::recheck::{recheck, Outcome};
use graft_engine::retry::RETRY_LOG;
use graft_engine::runner::{
    environment_text, repair_admit, repair_check, write_full_environment, RunConfig, RunReport,
};
use graft_engine::{repair_boot, resume, run, Progress, Resume};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub const RUN_LOCK: &str = "run.lock";

pub const EXIT_PASS: i32 = 0;
pub const EXIT_FAIL: i32 = 1;
pub const EXIT_REFUSED: i32 = 2;
pub const EXIT_ABORTED: i32 = 3;
pub const EXIT_USAGE: i32 = 4;

pub const SOURCE_SECTORS: u64 = 2_097_152;
pub const DESTINATION_SECTORS: u64 = 4_194_304;

pub const HELP: &str = "\
GRAFT - migrate an installed Windows 11 system to another physical disk.

usage:
  graft probe
  graft plan   [--source <n>] [--destination <n>] [--seed <text>]
  graft run    [--source <n>] [--destination <n>] --confirm-serial <serial>
               --confirm-destroy \"ERASE <serial>\" --evidence <dir>
               [--accept-warnings <serial>] [--seed <text>]
  graft resume --journal <file> --confirm-serial <serial> --confirm-destroy \"ERASE <serial>\"
               [--accept-warnings <serial>]
  graft repair-boot --journal <file> --confirm-serial <serial>
               --confirm-destroy \"ERASE <serial>\" [--accept-warnings <serial>]
  graft verify --evidence <run dir> [--destination <n>]
  graft report --evidence <run dir>
  graft selfcheck
  graft --help | --version

exit codes:
  0 PASS   1 FAIL   2 REFUSED   3 ABORTED or INCOMPLETE   4 usage error

This build performs no device access. It exercises the engine against in-memory
devices and reports the portable verdict. A real migration requires the Windows
device layer described in docs/WINF-CONTRACT.md, which this binary does not
contain. Do not present a mock run as a migration.
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub command: String,
    pub source: Option<u32>,
    pub destination: Option<u32>,
    pub confirm_serial: Option<String>,
    pub confirm_destroy: Option<String>,
    pub evidence: Option<String>,
    pub journal: Option<String>,
    pub seed: Option<String>,
    pub accept_warnings: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub code: i32,
    pub message: String,
}

impl Stop {
    pub fn refused(message: impl Into<String>) -> Stop {
        Stop {
            code: EXIT_REFUSED,
            message: message.into(),
        }
    }

    pub fn aborted(message: impl Into<String>) -> Stop {
        Stop {
            code: EXIT_ABORTED,
            message: message.into(),
        }
    }

    pub fn report(&self) -> i32 {
        warn(&self.message);
        self.code
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
}

impl ParseError {
    fn new(message: impl Into<String>) -> ParseError {
        ParseError {
            message: message.into(),
        }
    }
}

pub fn parse(args: &[String]) -> Result<Options, ParseError> {
    let command = match args.first() {
        Some(value) => value.clone(),
        None => return Err(ParseError::new("no command given")),
    };
    let command = match command.as_str() {
        "--help" | "-h" => "help".to_string(),
        "--version" => "version".to_string(),
        _ => command,
    };
    let answered = command == "help" || command == "version";
    let mut options = Options {
        command,
        source: None,
        destination: None,
        confirm_serial: None,
        confirm_destroy: None,
        evidence: None,
        journal: None,
        seed: None,
        accept_warnings: None,
    };
    let mut index = if answered { args.len() } else { 1 };
    while index < args.len() {
        let flag = args[index].clone();
        let value = match flag.as_str() {
            "--source" | "--destination" | "--confirm-serial" | "--confirm-destroy"
            | "--evidence" | "--journal" | "--seed" | "--accept-warnings" => {
                match args.get(index + 1) {
                    Some(found) => found.clone(),
                    None => return Err(ParseError::new(format!("{flag} requires a value"))),
                }
            }
            _ => String::new(),
        };
        match flag.as_str() {
            "--source" => {
                options.source =
                    Some(value.parse::<u32>().map_err(|_| {
                        ParseError::new(format!("--source `{value}` is not a number"))
                    })?);
                index += 2;
            }
            "--destination" => {
                options.destination = Some(value.parse::<u32>().map_err(|_| {
                    ParseError::new(format!("--destination `{value}` is not a number"))
                })?);
                index += 2;
            }
            "--confirm-serial" => {
                options.confirm_serial = Some(value);
                index += 2;
            }
            "--confirm-destroy" => {
                options.confirm_destroy = Some(value);
                index += 2;
            }
            "--evidence" => {
                options.evidence = Some(value);
                index += 2;
            }
            "--journal" => {
                options.journal = Some(value);
                index += 2;
            }
            "--seed" => {
                options.seed = Some(value);
                index += 2;
            }
            "--accept-warnings" => {
                options.accept_warnings = Some(value);
                index += 2;
            }
            "--help" | "-h" => {
                options.command = "help".to_string();
                index += 1;
            }
            other => return Err(ParseError::new(format!("unknown flag `{other}`"))),
        }
    }
    Ok(options)
}

pub fn seed_from(text: &Option<String>) -> [u8; 32] {
    match text {
        Some(value) => *blake3::hash(value.as_bytes()).as_bytes(),
        None => [0u8; 32],
    }
}

#[cfg(windows)]
fn os_random(buffer: &mut [u8]) -> Result<(), String> {
    graft_winf::os_random(buffer).map_err(|error| error.to_string())
}

#[cfg(not(windows))]
fn os_random(buffer: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(buffer))
        .map_err(|error| format!("/dev/urandom: {error}"))
}

pub fn run_seed(options: &Options) -> Result<[u8; 32], String> {
    if options.seed.is_some() {
        return Ok(seed_from(&options.seed));
    }
    let mut seed = [0u8; 32];
    os_random(&mut seed)?;
    Ok(seed)
}

pub fn demo_disk(index: u32, model: &str, serial: &str, capacity: u64, bus: BusType) -> DiskFacts {
    DiskFacts {
        index,
        model: model.to_string(),
        serial: serial.to_string(),
        bus,
        capacity_bytes: capacity,
        sector_size: 512,
        partition_style: PartitionStyle::Gpt,
        removable: false,
        read_only: false,
        dynamic: false,
        storage_spaces: false,
        system_flag: false,
        boot_flag: false,
        smart_flagged: false,
        volumes: Vec::new(),
    }
}

fn demo_partition(
    index: u32,
    kind: PartitionKind,
    first_lba: u64,
    last_lba: u64,
    name: &str,
) -> SourcePartition {
    SourcePartition {
        index,
        kind,
        type_guid: match kind {
            PartitionKind::Esp => ESP_TYPE,
            PartitionKind::Msr => MSR_TYPE,
            PartitionKind::WinRe => WINRE_TYPE,
            _ => BASIC_DATA_TYPE,
        },
        unique_guid: Guid::derive(&[1u8; 32], index),
        first_lba,
        last_lba,
        attributes: 0,
        name: name.to_string(),
        fs: if kind == PartitionKind::Esp {
            "FAT32".to_string()
        } else {
            "NTFS".to_string()
        },
        used_bytes: 0,
    }
}

pub fn demo_source() -> SourceFacts {
    let mut disk = demo_disk(
        0,
        "synthetic-source",
        "SRC-SYNTH-001",
        SOURCE_SECTORS * 512,
        BusType::Nvme,
    );
    disk.system_flag = true;
    disk.boot_flag = true;
    disk.volumes.push(VolumeFacts {
        guid_path: "\\\\?\\Volume{00000000-0000-0000-0000-000000000001}\\".to_string(),
        mount_point: Some("C:\\".to_string()),
        label: "Windows".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: true,
        hibernation_file: true,
        disk_index: 0,
        offset_bytes: 239_616 * 512,
        len_bytes: 1_560_384u64 * 512,
    });
    SourceFacts {
        disk,
        windows_build: 22631,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions: vec![
            demo_partition(0, PartitionKind::Esp, 2048, 206_847, "EFI System Partition"),
            demo_partition(
                1,
                PartitionKind::Msr,
                206_848,
                239_615,
                "Microsoft reserved partition",
            ),
            demo_partition(
                2,
                PartitionKind::Windows,
                239_616,
                1_800_000,
                "Basic data partition",
            ),
            demo_partition(3, PartitionKind::WinRe, 1_800_001, 1_900_000, "Recovery"),
        ],
        multi_disk: false,
        windows_partition_index: 2,
        virtual_machine: false,
    }
}

pub fn demo_destination() -> DiskFacts {
    let mut disk = demo_disk(
        1,
        "synthetic-destination",
        "DST-SYNTH-001",
        DESTINATION_SECTORS * 512,
        BusType::Nvme,
    );
    disk.partition_style = PartitionStyle::Unknown;
    disk
}

pub fn probe_report(source: &SourceFacts, destination: &DiskFacts) -> String {
    let mut out = source_report(source);
    out.push_str("\ndestination\n");
    out.push_str(&format!("  {}\n", destination.describe()));
    out
}

fn finding_line(finding: &Finding) -> String {
    let mut line = format!("    {} {}", finding.code.as_str(), finding.title);
    if !finding.detail.is_empty() {
        line.push_str(": ");
        line.push_str(&finding.detail);
    }
    line.push('\n');
    line
}

pub fn disks_report(source: &SourceFacts, disks: &[DiskFacts]) -> String {
    let mut out = String::from("\nthis PC\n");
    let blocked = source_refusals(source);
    if blocked.is_empty() {
        out.push_str("    ready to be copied\n");
    }
    for finding in &blocked {
        out.push_str(&finding_line(finding));
    }
    out.push_str("\nother disks\n");
    let others: Vec<&DiskFacts> = disks
        .iter()
        .filter(|disk| disk.index != source.disk.index)
        .collect();
    if others.is_empty() {
        out.push_str("    none found\n");
    }
    for disk in others {
        out.push_str(&format!("  {}\n", disk.describe()));
        for line in disk.content_lines() {
            out.push_str(&format!("    {line}\n"));
        }
        let plan = build_plan(source, disk, &seed_from(&None));
        let mut reasons: Vec<String> = destination_refusals(source, disk, plan.as_ref().ok())
            .iter()
            .map(finding_line)
            .collect();
        if serial_is_shared(disks, disk.index) {
            reasons.push("    R18 another disk reports the same serial\n".to_string());
        }
        match plan {
            _ if !reasons.is_empty() => out.extend(reasons),
            Ok(_) => out.push_str("    can be a destination\n"),
            Err(_) if !blocked.is_empty() => {
                out.push_str("    nothing against this disk, see this PC above\n")
            }
            Err(error) => out.push_str(&format!("    cannot be planned: {error}\n")),
        }
    }
    out
}

pub fn source_report(source: &SourceFacts) -> String {
    let mut out = String::new();
    out.push_str("GRAFT probe\n\nsource\n");
    out.push_str(&format!("  {}\n", source.disk.describe()));
    out.push_str(&format!(
        "  build {} | firmware {} | secure boot {}\n",
        source.windows_build,
        match source.firmware {
            Firmware::Uefi => "UEFI",
            Firmware::Bios => "BIOS",
            Firmware::Unknown => "unknown",
        },
        source.secure_boot
    ));
    for partition in &source.partitions {
        out.push_str(&format!(
            "  [{:>2}] {:<7} {}  LBA {:>10}..{:<10} {}\n",
            partition.index,
            partition.kind.as_str(),
            partition.type_guid,
            partition.first_lba,
            partition.last_lba,
            if partition.name.is_empty() {
                "-"
            } else {
                &partition.name
            }
        ));
    }
    out
}

pub fn request_for(options: &Options, source: &SourceFacts, destination: &DiskFacts) -> Request {
    Request {
        source_index: options.source.unwrap_or(source.disk.index),
        destination_index: options.destination.unwrap_or(destination.index),
        destination_serial_expected: options.confirm_serial.clone().unwrap_or_default(),
        evidence_on_source_or_destination: evidence_on(options, &source.disk, destination),
        run_lock_held: run_lock_is_held(options),
    }
}

pub fn run_lock_path(options: &Options) -> Option<std::path::PathBuf> {
    options
        .evidence
        .as_ref()
        .map(|directory| std::path::Path::new(directory).join(RUN_LOCK))
}

pub fn resume_lock_path(journal: &std::path::Path) -> std::path::PathBuf {
    let journal = std::fs::canonicalize(journal).unwrap_or_else(|_| journal.to_path_buf());
    journal
        .ancestors()
        .take(3)
        .last()
        .unwrap_or(&journal)
        .join(RUN_LOCK)
}

fn run_lock_is_held(options: &Options) -> bool {
    match run_lock_path(options) {
        Some(path) => matches!(
            platform::inspect_run_lock(&path),
            Ok(graft_engine::lock::LockState::Held(_))
        ),
        None => false,
    }
}

fn absolute_path(directory: &Path) -> PathBuf {
    match std::env::current_dir() {
        Ok(current) if cfg!(windows) => current.join(directory),
        _ => directory.to_path_buf(),
    }
}

pub fn detected<T, E: std::fmt::Display>(result: Result<T, E>) -> Result<T, Stop> {
    result.map_err(|error| Stop::refused(format!("refused: {error}")))
}

const AUTOMOUNT_OFF: &str = "warning: automounting is off, the copy will start with automounting off; `mountvol /E` turns it on";

pub fn automount_notice<E: std::fmt::Display>(
    enabled: Result<bool, E>,
) -> Result<Option<String>, Stop> {
    Ok((!detected(enabled)?).then(|| AUTOMOUNT_OFF.to_string()))
}

fn noted(store: Evidence, notice: Option<&str>) -> Result<Evidence, GraftError> {
    let Some(line) = notice else {
        return Ok(store);
    };
    let store = store.noting(line);
    store.write_log("")?;
    Ok(store)
}

pub fn evidence_allowed(
    typed: &Path,
    run_root: &Path,
    disks: &[DiskFacts],
    source: u32,
    destination: u32,
) -> Result<(), Stop> {
    refuse_evidence_off_list(
        &absolute_path(typed),
        &resolved_path(run_root),
        disks,
        source,
        destination,
    )
    .map_err(|error| Stop::refused(format!("refused: {error}")))
}

pub fn resolved_path(directory: &Path) -> PathBuf {
    let absolute = absolute_path(directory);
    for ancestor in absolute.ancestors() {
        if let Ok(found) = std::fs::canonicalize(ancestor) {
            return match absolute.strip_prefix(ancestor) {
                Ok(rest) if !rest.as_os_str().is_empty() => found.join(rest),
                _ => found,
            };
        }
    }
    absolute
}

fn evidence_on(options: &Options, source: &DiskFacts, destination: &DiskFacts) -> bool {
    options.evidence.as_ref().is_some_and(|directory| {
        refuse_evidence_on_target(&resolved_path(Path::new(directory)), source, destination)
            .is_err()
    })
}

pub fn evidence_on_target(options: &Options) -> bool {
    evidence_on(
        options,
        &source_for(options).disk,
        &destination_for(options),
    )
}

pub fn source_for(options: &Options) -> SourceFacts {
    let mut source = demo_source();
    source.disk.index = options.source.unwrap_or(0);
    source
}

pub fn destination_for(options: &Options) -> DiskFacts {
    let mut destination = demo_destination();
    destination.index = options.destination.unwrap_or(1);
    destination
}

pub fn plan_for(options: &Options) -> Result<LayoutPlan, String> {
    build_plan(
        &source_for(options),
        &destination_for(options),
        &seed_from(&options.seed),
    )
    .map_err(|error| error.to_string())
}

pub fn decide(options: &Options) -> Decision {
    check(
        options,
        &source_for(options),
        &destination_for(options),
        &seed_from(&options.seed),
    )
    .1
}

pub fn check(
    options: &Options,
    source: &SourceFacts,
    destination: &DiskFacts,
    seed: &[u8; 32],
) -> (Result<LayoutPlan, String>, Decision) {
    let plan = build_plan(source, destination, seed).map_err(|error| error.to_string());
    let decision = evaluate(
        source,
        destination,
        &request_for(options, source, destination),
        plan.as_ref().ok(),
    );
    (plan, decision)
}

pub fn warnings_accepted(
    decision: &Decision,
    accepted: Option<&str>,
    destination_serial: &str,
) -> Result<(), String> {
    let codes: Vec<&str> = decision
        .warnings()
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    if codes.is_empty() {
        return Ok(());
    }
    match accepted {
        Some(typed) if typed.eq_ignore_ascii_case(destination_serial) => Ok(()),
        _ => Err(format!(
            "warnings {} need --accept-warnings <destination serial>",
            codes.join(", ")
        )),
    }
}

pub fn record_accepted_warnings(
    store: &Evidence,
    decision: &Decision,
    typed_serial: &str,
) -> Result<(), GraftError> {
    for finding in decision.warnings() {
        store.append_line(
            "warnings.txt",
            &format!(
                "accepted {} by typing {typed_serial}: {}",
                finding.code.as_str(),
                finding.title
            ),
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Preflight {
    pub plan: LayoutPlan,
    pub decision: Decision,
    pub seed: [u8; 32],
    pub serial: String,
    pub destroy: String,
    pub notice: Option<String>,
}

pub fn preflight(
    options: &Options,
    source: &SourceFacts,
    destination: &DiskFacts,
) -> Result<Preflight, Stop> {
    let serial = match &options.confirm_serial {
        Some(value) if !value.trim().is_empty() => value.clone(),
        _ => {
            return Err(Stop::refused(
                "refused: --confirm-serial <destination serial> is required",
            ))
        }
    };
    let seed = run_seed(options)
        .map_err(|error| Stop::refused(format!("refused: no random seed: {error}")))?;
    let (plan, decision) = check(options, source, destination, &seed);
    if let Ok(plan) = &plan {
        print!("{}", plan.render_text());
        println!();
    }
    print!("{}", decision.render_text());
    let plan = plan.map_err(|error| {
        Stop::refused(format!("refused: {error}\nrefused: no device was written"))
    })?;
    if !decision.allowed {
        return Err(Stop::refused("refused: no device was written"));
    }
    let destroy = options.confirm_destroy.clone().unwrap_or_default();
    check_destroy_confirmation(&destroy, &destination.serial)
        .map_err(|error| Stop::refused(error.to_string()))?;
    if options.evidence.is_none() {
        return Err(Stop::refused(
            "refused: --evidence <dir> is required, without it no journal reaches disk",
        ));
    }
    warnings_accepted(
        &decision,
        options.accept_warnings.as_deref(),
        &destination.serial,
    )
    .map_err(|message| Stop::refused(format!("refused: {message}")))?;
    Ok(Preflight {
        notice: None,
        plan,
        decision,
        seed,
        serial,
        destroy,
    })
}

pub struct Transferred {
    pub outcome: Result<RunReport, GraftError>,
    pub store: Evidence,
    pub lock: RunLock,
}

fn locked(path: &Path, refused: &str) -> Result<RunLock, Stop> {
    match platform::take_run_lock(path) {
        Ok((lock, left)) => {
            if let Some(holder) = left {
                warn(&format!(
                    "warning: process {} stopped without releasing the run lock, taking it over",
                    holder.pid
                ));
            }
            Ok(lock)
        }
        Err(GraftError::Refused(reasons)) => {
            Err(Stop::refused(format!("{refused}: {}", reasons.join("; "))))
        }
        Err(error) => Err(Stop::aborted(format!("run lock unusable: {error}"))),
    }
}

fn run_id_now() -> String {
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    run_id_at(started, std::process::id())
}

pub fn transfer<S: BlockDevice, D: BlockDevice>(
    options: &Options,
    checked: &Preflight,
    machine: &mut Machine<'_, S, D>,
    cancel: &CancelToken,
    progress: &Progress,
    boot: Option<&mut dyn BootWriter>,
) -> Result<Transferred, Stop> {
    let (Some(root), Some(lock_path)) = (&options.evidence, run_lock_path(options)) else {
        return Err(Stop::refused("refused: --evidence <dir> is required"));
    };
    let root = PathBuf::from(root);
    let unusable = |error: &dyn std::fmt::Display| {
        Stop::aborted(format!("evidence directory unusable: {error}"))
    };
    std::fs::create_dir_all(&root).map_err(|error| unusable(&error))?;
    let lock = locked(&lock_path, "refused")?;
    let store = Evidence::create_new(&root, &run_id_now())
        .and_then(|store| noted(store, checked.notice.as_deref()))
        .map_err(|error| unusable(&error))?;
    let typed = options.accept_warnings.clone().unwrap_or_default();
    record_accepted_warnings(&store, &checked.decision, &typed)
        .map_err(|error| Stop::aborted(format!("warnings not recorded: {error}")))?;
    store
        .write_environment(&environment_text(
            &machine.source_facts.disk,
            &machine.destination_facts,
            machine.source_facts.windows_build,
        ))
        .map_err(|error| unusable(&error))?;
    let config = RunConfig {
        run_id: store.run_id().to_string(),
        typed_serial: checked.serial.clone(),
        confirm_destroy: checked.destroy.clone(),
        chunk_bytes: graft_engine::CHUNK_BYTES,
        seed: checked.seed,
        evidence_dir: Some(root),
        failpoint: None,
        windows_build: machine.source_facts.windows_build,
        destination_model: machine.destination_facts.model.clone(),
        source_model: machine.source_facts.disk.model.clone(),
        progress: progress.clone(),
        clock: graft_engine::runner::monotonic_millis,
    };
    let outcome = run(
        &checked.plan,
        machine.source,
        machine.destination,
        &config,
        Some(cancel),
        Some(&store),
        boot,
    );
    say_retries(&store);
    Ok(Transferred {
        outcome,
        store,
        lock,
    })
}

#[derive(Debug, Clone)]
pub struct RunRecord {
    pub plan: LayoutPlan,
    pub manifest: Manifest,
    pub destination_serial: String,
}

pub fn load_run_record(directory: &Path) -> Result<RunRecord, String> {
    let read = |name: &str| {
        std::fs::read_to_string(directory.join(name)).map_err(|error| format!("{name}: {error}"))
    };
    let plan = LayoutPlan::parse_json(&read("plan.json")?).map_err(|error| error.to_string())?;
    let manifest = Manifest::parse(&read("manifest.tsv")?).map_err(|error| error.to_string())?;
    let destination_serial = read("environment.txt")?
        .lines()
        .find_map(|line| line.strip_prefix("destination_serial "))
        .map(str::to_string)
        .filter(|serial| !serial.trim().is_empty())
        .ok_or("environment.txt names no destination serial")?;
    Ok(RunRecord {
        plan,
        manifest,
        destination_serial,
    })
}

fn cannot_verify(reason: &str) -> i32 {
    eprintln!("verify cannot be made: {reason}");
    EXIT_ABORTED
}

pub fn verify_destination<D: BlockDevice>(record: &RunRecord, destination: &mut D) -> i32 {
    let info = destination.info().clone();
    if !info.serial.eq_ignore_ascii_case(&record.destination_serial) {
        return cannot_verify(&format!(
            "disk serial {} is not {} that the run wrote",
            info.serial, record.destination_serial
        ));
    }
    let needed = record.plan.destination_sectors * u64::from(record.plan.sector_size);
    if info.sector_size != record.plan.sector_size || info.capacity_bytes < needed {
        return cannot_verify("the disk does not have the size the plan was made for");
    }
    let checks = recheck(
        destination,
        &record.plan,
        &record.manifest,
        graft_engine::CHUNK_BYTES,
    );
    let mut failed = false;
    let mut not_made = false;
    let mut partly = false;
    for check in &checks {
        let word = match check.outcome {
            Outcome::Holds => "ok",
            Outcome::Partly => "partly",
            Outcome::Fails => "FAILED",
            Outcome::NotMade => "not made",
        };
        failed |= check.outcome == Outcome::Fails;
        not_made |= check.outcome == Outcome::NotMade;
        partly |= check.outcome == Outcome::Partly;
        println!("{word:<8}  {}: {}", check.name, check.detail);
    }
    let (summary, code) = if failed {
        ("a check failed", EXIT_FAIL)
    } else if not_made {
        ("a check could not be made", EXIT_ABORTED)
    } else if partly {
        (
            "partly checked, not every copied partition was re-read",
            EXIT_ABORTED,
        )
    } else {
        ("all checks hold", EXIT_PASS)
    };
    println!("verify: {summary}");
    code
}

pub fn execute(options: &Options) -> i32 {
    match options.command.as_str() {
        "help" => {
            print!("{HELP}");
            EXIT_PASS
        }
        "probe" => {
            print!("{}", probe_report(&demo_source(), &demo_destination()));
            EXIT_PASS
        }
        "plan" => plan_command(options, &source_for(options), &destination_for(options)),
        "run" => execute_run(options),
        "version" => {
            println!("{}", version());
            EXIT_PASS
        }
        "selfcheck" => print_selfcheck(),
        "verify" => verify_command(options),
        "report" => report_command(options),
        "resume" => resume_command(options),
        "repair-boot" => repair_command(options),
        other => {
            eprintln!("unknown command `{other}`\n");
            print!("{HELP}");
            EXIT_USAGE
        }
    }
}

pub fn plan_command(options: &Options, source: &SourceFacts, destination: &DiskFacts) -> i32 {
    let seed = match run_seed(options) {
        Ok(seed) => seed,
        Err(error) => return Stop::refused(format!("refused: no random seed: {error}")).report(),
    };
    let (plan, decision) = check(options, source, destination, &seed);
    if let Ok(plan) = &plan {
        print!("{}", plan.render_text());
        println!();
    }
    print!("{}", decision.render_text());
    match plan {
        Ok(_) if decision.allowed => EXIT_PASS,
        Ok(_) => EXIT_REFUSED,
        Err(error) => Stop::refused(format!("plan refused: {error}")).report(),
    }
}

fn verify_command(options: &Options) -> i32 {
    let Some(directory) = &options.evidence else {
        eprintln!("--evidence <run dir> is required");
        return EXIT_USAGE;
    };
    match load_run_record(Path::new(directory)) {
        Ok(_) => {
            cannot_verify("this build has no device access, so it cannot read the destination")
        }
        Err(reason) => cannot_verify(&reason),
    }
}

pub fn report_command(options: &Options) -> i32 {
    let directory = match &options.evidence {
        Some(value) => value,
        None => {
            eprintln!("--evidence <dir> is required");
            return EXIT_USAGE;
        }
    };
    let path = std::path::Path::new(directory).join("verdict.txt");
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            print!("{text}");
            match text.lines().next().unwrap_or("").trim() {
                "PASS" => EXIT_PASS,
                "FAIL" => EXIT_FAIL,
                "REFUSED" => EXIT_REFUSED,
                "ABORTED" | "INCOMPLETE" => EXIT_ABORTED,
                _ => EXIT_USAGE,
            }
        }
        Err(error) => {
            eprintln!("cannot read {}: {error}", path.display());
            EXIT_USAGE
        }
    }
}

pub struct Machine<'a, S, D> {
    pub source_facts: SourceFacts,
    pub destination_facts: DiskFacts,
    pub source: &'a mut S,
    pub destination: &'a mut D,
}

pub fn completed_resume(options: &Options) -> Option<i32> {
    let journal_path = options.journal.as_ref()?;
    let text = std::fs::read_to_string(journal_path).ok()?;
    let journal = graft_core::journal::Journal::parse(&text).ok()?;
    if graft_engine::runner::classify_journal(&journal).ok()?
        != graft_engine::runner::RunClass::Complete
    {
        return None;
    }
    let verdict_path = Path::new(journal_path).with_file_name("verdict.txt");
    let verdict_text = match std::fs::read_to_string(&verdict_path) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("cannot read {}: {error}", verdict_path.display());
            return Some(EXIT_ABORTED);
        }
    };
    Some(
        match graft_engine::runner::recorded_verdict_text(&journal, &verdict_text) {
            Ok(verdict) => {
                println!(
                    "run already complete; recorded verdict {}",
                    verdict.as_str()
                );
                verdict.exit_code()
            }
            Err(error) => {
                eprintln!("recorded verdict unreadable: {error}");
                EXIT_ABORTED
            }
        },
    )
}

fn resume_command(options: &Options) -> i32 {
    let source_facts = source_for(options);
    let destination_facts = destination_for(options);
    let mut source = MockDevice::new(
        "source",
        &source_facts.disk.serial,
        source_facts.disk.capacity_bytes,
        source_facts.disk.sector_size,
    );
    source.fill(0x9A);
    let mut destination = MockDevice::new(
        "destination",
        &destination_facts.serial,
        destination_facts.capacity_bytes,
        destination_facts.sector_size,
    );
    let mut machine = Machine {
        source_facts,
        destination_facts,
        source: &mut source,
        destination: &mut destination,
    };
    resume_with(options, &mut machine, None)
}

pub fn resume_arguments(options: &Options) -> Result<(&str, &str, &str), Stop> {
    let usage = |message: &str| Stop {
        code: EXIT_USAGE,
        message: message.to_string(),
    };
    let journal = options
        .journal
        .as_deref()
        .ok_or_else(|| usage("--journal <file> is required"))?;
    let serial = options
        .confirm_serial
        .as_deref()
        .ok_or_else(|| usage("--confirm-serial <serial> is required"))?;
    let destroy = options
        .confirm_destroy
        .as_deref()
        .ok_or_else(|| usage("--confirm-destroy \"ERASE <serial>\" is required"))?;
    Ok((journal, serial, destroy))
}

pub fn resume_with<S: BlockDevice, D: BlockDevice>(
    options: &Options,
    machine: &mut Machine<'_, S, D>,
    boot: Option<&mut dyn BootWriter>,
) -> i32 {
    resume_cancellable(
        options,
        machine,
        &CancelToken::new(),
        &Progress::default(),
        boot,
    )
}

pub struct ResumeReady {
    pub earlier: graft_engine::runner::EarlierRun,
    pub decision: Decision,
    pub root: PathBuf,
    pub lock_path: PathBuf,
}

pub enum ResumeChecked {
    Complete,
    Ready(Box<ResumeReady>),
}

pub fn resume_preflight(
    options: &Options,
    source: &SourceFacts,
    destination: &DiskFacts,
) -> Result<ResumeChecked, Stop> {
    earlier_preflight("resume", options, source, destination, |request, info| {
        graft_engine::runner::resume_admit(
            request,
            info,
            &destination.model,
            graft_engine::CHUNK_BYTES,
        )
        .map(|_| ())
        .map_err(|error| {
            let mut stop = refusal_stop("resume", error);
            if repair_admit(request, info, &destination.model, graft_engine::CHUNK_BYTES).is_ok() {
                stop.message
                    .push_str("\nthe copy verified, `graft repair-boot` runs the boot step alone");
            }
            stop
        })
    })
}

pub fn repair_preflight(
    options: &Options,
    source: &SourceFacts,
    destination: &DiskFacts,
) -> Result<ResumeChecked, Stop> {
    earlier_preflight(
        "repair-boot",
        options,
        source,
        destination,
        |request, info| {
            repair_admit(request, info, &destination.model, graft_engine::CHUNK_BYTES)
                .map(|_| ())
                .map_err(|error| refusal_stop("repair-boot", error))
        },
    )
}

fn earlier_preflight(
    command: &str,
    options: &Options,
    source: &SourceFacts,
    destination: &DiskFacts,
    admit: impl FnOnce(Resume<'_>, &DeviceInfo) -> Result<(), Stop>,
) -> Result<ResumeChecked, Stop> {
    let (journal_path, serial, destroy) = resume_arguments(options)?;
    check_destroy_confirmation(destroy, &destination.serial)
        .map_err(|error| Stop::refused(format!("{command} {error}")))?;
    let text = std::fs::read_to_string(journal_path).map_err(|error| Stop {
        code: EXIT_USAGE,
        message: format!("cannot read {journal_path}: {error}"),
    })?;
    let unreadable =
        |error: &dyn std::fmt::Display| Stop::aborted(format!("journal unreadable: {error}"));
    let journal = graft_core::journal::Journal::parse(&text).map_err(|error| unreadable(&error))?;
    let class =
        graft_engine::runner::classify_journal(&journal).map_err(|error| unreadable(&error))?;
    if class == graft_engine::runner::RunClass::Complete {
        return Ok(ResumeChecked::Complete);
    }
    let lock_path = resume_lock_path(Path::new(journal_path));
    match platform::inspect_run_lock(&lock_path) {
        Ok(graft_engine::lock::LockState::Held(holder)) => {
            return Err(Stop::refused(format!(
                "{command} refused: run lock held by process {}",
                holder.pid
            )))
        }
        Ok(_) => {}
        Err(error) => return Err(Stop::aborted(format!("run lock unusable: {error}"))),
    }
    if !destination.serial.eq_ignore_ascii_case(serial) {
        return Err(Stop::refused(format!(
            "{command} refused: typed serial {serial} does not match destination {}",
            destination.serial
        )));
    }
    let earlier = graft_engine::runner::load_earlier_run(Path::new(journal_path), journal)
        .map_err(|error| Stop::refused(format!("{command} refused: {error}")))?;
    let request = Resume {
        earlier: &earlier,
        source_partitions: &source.partitions,
        source_serial: &source.disk.serial,
        source_model: &source.disk.model,
    };
    let info = DeviceInfo {
        name: String::new(),
        serial: destination.serial.clone(),
        capacity_bytes: destination.capacity_bytes,
        sector_size: destination.sector_size,
        writable: false,
    };
    admit(request, &info)?;
    let root = lock_path
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    refuse_evidence_on_target(&root, &source.disk, destination)
        .map_err(|error| Stop::refused(format!("{command} refused: {error}")))?;
    let decision = evaluate(
        source,
        destination,
        &Request {
            source_index: source.disk.index,
            destination_index: destination.index,
            destination_serial_expected: serial.to_string(),
            evidence_on_source_or_destination: false,
            run_lock_held: false,
        },
        Some(&earlier.plan),
    );
    let refused = |message: String| {
        print!("{}", decision.render_text());
        Stop::refused(message)
    };
    if !decision.allowed {
        return Err(refused(format!("{command} refused: no device was written")));
    }
    warnings_accepted(
        &decision,
        options.accept_warnings.as_deref(),
        &destination.serial,
    )
    .map_err(|message| refused(format!("{command} refused: {message}")))?;
    Ok(ResumeChecked::Ready(Box::new(ResumeReady {
        earlier,
        decision,
        root,
        lock_path,
    })))
}

pub fn after_resume_preflight<T>(
    options: &Options,
    source: &SourceFacts,
    destination: &DiskFacts,
    already_complete: impl FnOnce() -> T,
    open_devices: impl FnOnce() -> Result<T, Stop>,
) -> Result<T, Stop> {
    match resume_preflight(options, source, destination)? {
        ResumeChecked::Complete => Ok(already_complete()),
        ResumeChecked::Ready(_) => open_devices(),
    }
}

pub struct Named<D> {
    inner: D,
    info: DeviceInfo,
}

impl<D: BlockDevice> Named<D> {
    pub fn new(inner: D, enumerated: &str, stand_in: bool) -> Result<Named<D>, Stop> {
        let own = inner.info().serial.trim();
        let excepted = stand_in && own.is_empty();
        if !excepted && !own.eq_ignore_ascii_case(enumerated.trim()) {
            return Err(Stop::refused(format!(
                "refused: the disk opened has serial \"{own}\", not \"{enumerated}\", no device was written"
            )));
        }
        let mut info = inner.info().clone();
        info.serial = enumerated.to_string();
        Ok(Named { inner, info })
    }
}

impl<D: BlockDevice> BlockDevice for Named<D> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.inner.flush()
    }
}

pub fn while_awake<G, E: std::fmt::Display, T>(
    request: impl FnOnce() -> Result<G, E>,
    warn: impl FnOnce(&str),
    work: impl FnOnce() -> T,
) -> T {
    let _awake = match request() {
        Ok(guard) => Some(guard),
        Err(error) => {
            warn(&format!(
                "warning: Windows may go to sleep while Graft works: {error}"
            ));
            None
        }
    };
    work()
}

pub struct UnlockedForBoot<'a, L, B: BootWriter> {
    locks: &'a mut Option<L>,
    boot: B,
}

impl<'a, L, B: BootWriter> UnlockedForBoot<'a, L, B> {
    pub fn new(locks: &'a mut Option<L>, boot: B) -> Self {
        UnlockedForBoot { locks, boot }
    }
}

impl<L, B: BootWriter> BootWriter for UnlockedForBoot<'_, L, B> {
    fn install_boot_files(&mut self, plan: &LayoutPlan) -> Result<(), BootError> {
        drop(self.locks.take());
        self.boot.install_boot_files(plan)
    }

    fn ensure_fallback_loader(&mut self, plan: &LayoutPlan) -> Result<(), BootError> {
        self.boot.ensure_fallback_loader(plan)
    }

    fn read_back(&mut self) -> Result<BootReadBack, BootError> {
        self.boot.read_back()
    }
}

static WARNINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn held() -> MutexGuard<'static, Vec<String>> {
    WARNINGS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn warn(line: &str) {
    eprintln!("{line}");
    held().push(line.to_string());
}

pub fn warnings() -> Vec<String> {
    held().clone()
}

pub fn take_warnings() -> Vec<String> {
    std::mem::take(&mut *held())
}

pub const AUTOMOUNT_RESTORE_COMMAND: &str = "mountvol /E";

pub struct RestoreOnDrop<R: FnOnce() -> Result<(), String>, W: FnMut(&str)> {
    restore: Option<R>,
    report: W,
}

impl<R: FnOnce() -> Result<(), String>, W: FnMut(&str)> RestoreOnDrop<R, W> {
    pub fn new(restore: R, report: W) -> Self {
        RestoreOnDrop {
            restore: Some(restore),
            report,
        }
    }
}

impl<R: FnOnce() -> Result<(), String>, W: FnMut(&str)> Drop for RestoreOnDrop<R, W> {
    fn drop(&mut self) {
        let Some(restore) = self.restore.take() else {
            return;
        };
        if let Err(error) = restore() {
            (self.report)(&format!(
                "automatic mounting of new volumes was not turned back on: {error}. Run `{AUTOMOUNT_RESTORE_COMMAND}` from an administrator prompt."
            ));
        }
    }
}

fn refusal_stop(command: &str, error: GraftError) -> Stop {
    match error {
        GraftError::JournalCorrupt(message) => {
            Stop::aborted(format!("journal unreadable: {message}"))
        }
        other => Stop::refused(format!("{command} refused: {other}")),
    }
}

pub fn resume_cancellable<S: BlockDevice, D: BlockDevice>(
    options: &Options,
    machine: &mut Machine<'_, S, D>,
    cancel: &CancelToken,
    progress: &Progress,
    boot: Option<&mut dyn BootWriter>,
) -> i32 {
    resume_noting(options, machine, cancel, progress, boot, None)
}

pub fn resume_noting<S: BlockDevice, D: BlockDevice>(
    options: &Options,
    machine: &mut Machine<'_, S, D>,
    cancel: &CancelToken,
    progress: &Progress,
    boot: Option<&mut dyn BootWriter>,
    notice: Option<&str>,
) -> i32 {
    let (_, serial, destroy) = match resume_arguments(options) {
        Ok(value) => value,
        Err(stop) => return stop.report(),
    };
    let checked = match resume_preflight(options, &machine.source_facts, &machine.destination_facts)
    {
        Ok(ResumeChecked::Complete) => return completed_resume(options).unwrap_or(EXIT_ABORTED),
        Ok(ResumeChecked::Ready(value)) => value,
        Err(stop) => return stop.report(),
    };
    let ResumeReady {
        earlier,
        decision,
        root,
        lock_path,
    } = *checked;
    print!("{}", decision.render_text());
    let _run_lock = match locked(&lock_path, "resume refused") {
        Ok(lock) => lock,
        Err(stop) => return stop.report(),
    };
    let request = Resume {
        earlier: &earlier,
        source_partitions: &machine.source_facts.partitions,
        source_serial: &machine.source_facts.disk.serial,
        source_model: &machine.source_facts.disk.model,
    };
    match graft_engine::runner::resume_check(
        request,
        machine.destination,
        &machine.destination_facts.model,
        graft_engine::CHUNK_BYTES,
    ) {
        Ok(phase) => println!("resuming a run interrupted in {}", phase.as_str()),
        Err(error) => return refusal_stop("resume", error).report(),
    }
    let store =
        match Evidence::create_new(&root, &run_id_now()).and_then(|store| noted(store, notice)) {
            Ok(value) => value,
            Err(error) => {
                warn(&format!("evidence directory unusable: {error}"));
                return EXIT_ABORTED;
            }
        };
    let typed = options.accept_warnings.clone().unwrap_or_default();
    if let Err(error) = record_accepted_warnings(&store, &decision, &typed) {
        warn(&format!("warnings not recorded: {error}"));
        return EXIT_ABORTED;
    }
    if let Err(error) = store.write_environment(&environment_text(
        &machine.source_facts.disk,
        &machine.destination_facts,
        machine.source_facts.windows_build,
    )) {
        warn(&format!("evidence directory unusable: {error}"));
        return EXIT_ABORTED;
    }
    let config = RunConfig {
        run_id: store.run_id().to_string(),
        typed_serial: serial.to_string(),
        confirm_destroy: destroy.to_string(),
        chunk_bytes: graft_engine::CHUNK_BYTES,
        seed: seed_from(&options.seed),
        evidence_dir: Some(root),
        failpoint: None,
        windows_build: machine.source_facts.windows_build,
        destination_model: machine.destination_facts.model.clone(),
        source_model: machine.source_facts.disk.model.clone(),
        progress: progress.clone(),
        clock: graft_engine::runner::monotonic_millis,
    };
    let outcome = resume(
        request,
        machine.source,
        machine.destination,
        &config,
        Some(cancel),
        Some(&store),
        boot,
    );
    say_retries(&store);
    end_run(
        outcome,
        Some(&store),
        &machine.source_facts.disk,
        &machine.destination_facts,
        config.windows_build,
    )
}

pub fn repair_noting<D: BlockDevice>(
    options: &Options,
    source: &SourceFacts,
    destination_facts: &DiskFacts,
    destination: &mut D,
    cancel: &CancelToken,
    boot: &mut dyn BootWriter,
    notice: Option<&str>,
) -> i32 {
    let (_, serial, destroy) = match resume_arguments(options) {
        Ok(value) => value,
        Err(stop) => return stop.report(),
    };
    let checked = match repair_preflight(options, source, destination_facts) {
        Ok(ResumeChecked::Complete) => return completed_resume(options).unwrap_or(EXIT_ABORTED),
        Ok(ResumeChecked::Ready(value)) => value,
        Err(stop) => return stop.report(),
    };
    let ResumeReady {
        earlier,
        decision,
        root,
        lock_path,
    } = *checked;
    print!("{}", decision.render_text());
    let _run_lock = match locked(&lock_path, "repair-boot refused") {
        Ok(lock) => lock,
        Err(stop) => return stop.report(),
    };
    let request = Resume {
        earlier: &earlier,
        source_partitions: &source.partitions,
        source_serial: &source.disk.serial,
        source_model: &source.disk.model,
    };
    if let Err(error) = repair_check(
        request,
        destination,
        &destination_facts.model,
        graft_engine::CHUNK_BYTES,
    ) {
        return refusal_stop("repair-boot", error).report();
    }
    println!("running the boot step alone, the copy is not read again");
    let store = match repair_store(options, source, destination_facts, &decision, &root, notice) {
        Ok(value) => value,
        Err(error) => {
            warn(&format!("evidence directory unusable: {error}"));
            return EXIT_ABORTED;
        }
    };
    let config = RunConfig {
        run_id: store.run_id().to_string(),
        typed_serial: serial.to_string(),
        confirm_destroy: destroy.to_string(),
        evidence_dir: Some(root),
        windows_build: source.windows_build,
        destination_model: destination_facts.model.clone(),
        source_model: source.disk.model.clone(),
        ..RunConfig::default()
    };
    let outcome = repair_boot(
        request,
        destination,
        &config,
        Some(cancel),
        Some(&store),
        boot,
    );
    say_retries(&store);
    end_run(
        outcome,
        Some(&store),
        &source.disk,
        destination_facts,
        source.windows_build,
    )
}

fn repair_store(
    options: &Options,
    source: &SourceFacts,
    destination: &DiskFacts,
    decision: &Decision,
    root: &Path,
    notice: Option<&str>,
) -> Result<Evidence, GraftError> {
    let store = Evidence::create_new(root, &run_id_now()).and_then(|store| noted(store, notice))?;
    let typed = options.accept_warnings.clone().unwrap_or_default();
    record_accepted_warnings(&store, decision, &typed)?;
    store.write_environment(&environment_text(
        &source.disk,
        destination,
        source.windows_build,
    ))?;
    Ok(store)
}

fn repair_command(options: &Options) -> i32 {
    if let Some(code) = completed_resume(options) {
        return code;
    }
    let source_facts = source_for(options);
    let destination_facts = destination_for(options);
    let mut destination = MockDevice::new(
        "destination",
        &destination_facts.serial,
        destination_facts.capacity_bytes,
        destination_facts.sector_size,
    );
    repair_noting(
        options,
        &source_facts,
        &destination_facts,
        &mut destination,
        &CancelToken::new(),
        &mut MockBootWriter::new(),
        None,
    )
}

fn execute_run(options: &Options) -> i32 {
    let source_facts = source_for(options);
    let destination_facts = destination_for(options);
    let checked = match preflight(options, &source_facts, &destination_facts) {
        Ok(value) => value,
        Err(stop) => return stop.report(),
    };
    let sector = checked.plan.sector_size;
    let source_capacity = (checked.plan.source_last_used_lba + 1) * sector as u64;
    let destination_capacity = checked.plan.destination_sectors * sector as u64;
    let mut source = MockDevice::new("source", &source_facts.disk.serial, source_capacity, sector);
    let mut destination = MockDevice::new(
        "destination",
        &destination_facts.serial,
        destination_capacity,
        sector,
    );
    source.fill(0x9A);
    let mut machine = Machine {
        source_facts,
        destination_facts,
        source: &mut source,
        destination: &mut destination,
    };
    let done = match transfer(
        options,
        &checked,
        &mut machine,
        &CancelToken::new(),
        &Progress::default(),
        None,
    ) {
        Ok(value) => value,
        Err(stop) => return stop.report(),
    };
    let code = end_run(
        done.outcome,
        Some(&done.store),
        &machine.source_facts.disk,
        &machine.destination_facts,
        machine.source_facts.windows_build,
    );
    drop(done.lock);
    code
}

fn say_retries(store: &Evidence) {
    let Ok(log) = store.read(RETRY_LOG) else {
        return;
    };
    let (mut reads, mut writes) = (0u64, 0u64);
    for line in log.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            [operation, _, _, "1", ..] if operation.ends_with("write") => writes += 1,
            [_, _, _, "1", ..] => reads += 1,
            _ => {}
        }
    }
    if reads + writes > 0 {
        warn(&format!(
            "warning: retried reads: {reads}, retried writes: {writes}. A disk may be failing, see {}",
            store.path(RETRY_LOG).display()
        ));
    }
}

pub fn end_run(
    outcome: Result<RunReport, GraftError>,
    store: Option<&Evidence>,
    source: &DiskFacts,
    destination: &DiskFacts,
    windows_build: u32,
) -> i32 {
    match outcome {
        Ok(report) => finish_run(&report, store, source, destination, windows_build),
        Err(error) => {
            warn(&format!("aborted: {error}"));
            if let Some(store) = store {
                eprintln!("evidence {}", store.root().display());
            }
            EXIT_ABORTED
        }
    }
}

pub fn finish_run(
    report: &RunReport,
    store: Option<&Evidence>,
    source: &DiskFacts,
    destination: &DiskFacts,
    windows_build: u32,
) -> i32 {
    print!("{}", outcome_text(report.verdict, &report.outcome));
    if let Some(error) = &report.stopped {
        println!("stopped                {error}");
    }
    println!();
    println!("{}", environment_text(source, destination, windows_build));
    if let Some(store) = store {
        if let Err(error) =
            write_full_environment(store, source, destination, windows_build, report.verdict)
        {
            eprintln!("environment.txt not written: {error}");
            if report.verdict != graft_core::verdict::Verdict::Fail {
                return EXIT_ABORTED;
            }
        }
    }
    if let Some(root) = &report.evidence_root {
        println!("evidence {root}");
    }
    report.verdict.exit_code()
}

pub fn version() -> String {
    format!(
        "graft {} {}",
        env!("CARGO_PKG_VERSION"),
        env!("GRAFT_COMMIT")
    )
}

pub fn print_selfcheck() -> i32 {
    let (text, code) = selfcheck_summary(&selfcheck_results());
    print!("{text}");
    code
}

pub fn selfcheck() -> String {
    selfcheck_summary(&selfcheck_results()).0
}

fn selfcheck_results() -> BTreeMap<&'static str, bool> {
    let mut results: BTreeMap<&'static str, bool> = BTreeMap::new();
    results.insert(
        "crc32 reference vector",
        graft_core::crc32::crc32(b"123456789") == 0xCBF4_3926,
    );
    results.insert(
        "guid wire order",
        Guid::parse("C12A7328-F81F-11D2-BA4B-00A0C93EC93B")
            .map(|guid| guid.0[0] == 0x28)
            .unwrap_or(false),
    );
    let source = demo_source();
    let destination = demo_destination();
    let seed = [7u8; 32];
    let plan = build_plan(&source, &destination, &seed);
    results.insert("plan built", plan.is_ok());
    let request = Request {
        source_index: 0,
        destination_index: 1,
        destination_serial_expected: destination.serial.clone(),
        evidence_on_source_or_destination: false,
        run_lock_held: false,
    };
    results.insert(
        "baseline allowed",
        evaluate(&source, &destination, &request, plan.as_ref().ok()).allowed,
    );
    if let Ok(plan) = plan {
        let sector = plan.sector_size;
        let mut mock_source = MockDevice::new(
            "source",
            &source.disk.serial,
            (plan.source_last_used_lba + 1) * sector as u64,
            sector,
        );
        let mut mock_destination = MockDevice::new(
            "destination",
            &destination.serial,
            plan.destination_sectors * sector as u64,
            sector,
        );
        mock_source.fill(0x5C);
        let config = RunConfig {
            run_id: "selfcheck".to_string(),
            typed_serial: destination.serial.clone(),
            confirm_destroy: format!("ERASE {}", destination.serial),
            chunk_bytes: graft_engine::CHUNK_BYTES,
            seed,
            evidence_dir: None,
            failpoint: None,
            windows_build: source.windows_build,
            destination_model: destination.model.clone(),
            source_model: source.disk.model.clone(),
            progress: graft_engine::Progress::default(),
            clock: graft_engine::runner::monotonic_millis,
        };
        match run(
            &plan,
            &mut mock_source,
            &mut mock_destination,
            &config,
            None,
            None,
            None,
        ) {
            Ok(report) => {
                results.insert("verification clean", report.outcome.mismatches.is_empty());
                results.insert(
                    "unproven boot means not PASS",
                    report.verdict != graft_core::verdict::Verdict::Pass,
                );
                results.insert(
                    "verdict recorded",
                    matches!(
                        report.verdict,
                        graft_core::verdict::Verdict::Incomplete
                            | graft_core::verdict::Verdict::Fail
                            | graft_core::verdict::Verdict::Aborted
                    ),
                );
            }
            Err(_) => {
                results.insert("verification clean", false);
                results.insert("unproven boot means not PASS", false);
                results.insert("verdict recorded", false);
            }
        }
    }
    results
}

pub fn selfcheck_summary(results: &BTreeMap<&str, bool>) -> (String, i32) {
    let mut out = String::from("GRAFT selfcheck\n\n");
    let mut failures = 0;
    for (name, passed) in results {
        out.push_str(&format!(
            "  {:<30} {}\n",
            name,
            if *passed { "ok" } else { "FAILED" }
        ));
        if !*passed {
            failures += 1;
        }
    }
    out.push_str(&format!("\n{} failure(s)\n", failures));
    let code = if failures == 0 { EXIT_PASS } else { EXIT_FAIL };
    (out, code)
}
