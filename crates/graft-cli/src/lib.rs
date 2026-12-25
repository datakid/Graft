#![forbid(unsafe_code)]

pub mod platform;

use graft_core::error::GraftError;
use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
    VolumeFacts,
};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::{build_plan, LayoutPlan};
use graft_core::policy::{evaluate, Decision, Request};
use graft_engine::boot::BootWriter;
use graft_engine::device::{BlockDevice, CancelToken};
use graft_engine::evidence::{refuse_evidence_on_target, run_id_at, Evidence};
use graft_engine::guarded::check_destroy_confirmation;
use graft_engine::mock::MockDevice;
use graft_engine::runner::{environment_text, write_full_environment, RunConfig, RunReport};
use graft_engine::{resume, run, Resume};
use std::collections::BTreeMap;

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
               --confirm-destroy \"ERASE <serial>\" [--evidence <dir>]
  graft resume --journal <file> --confirm-serial <serial> --confirm-destroy \"ERASE <serial>\"
  graft verify --evidence <run dir>
  graft report --evidence <run dir>
  graft selfcheck

exit codes:
  0 PASS   1 FAIL   2 REFUSED   3 ABORTED   4 usage error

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
    let mut options = Options {
        command,
        source: None,
        destination: None,
        confirm_serial: None,
        confirm_destroy: None,
        evidence: None,
        journal: None,
        seed: None,
    };
    let mut index = 1usize;
    while index < args.len() {
        let flag = args[index].clone();
        let value = match flag.as_str() {
            "--source" | "--destination" | "--confirm-serial" | "--confirm-destroy"
            | "--evidence" | "--journal" | "--seed" => match args.get(index + 1) {
                Some(found) => found.clone(),
                None => return Err(ParseError::new(format!("{flag} requires a value"))),
            },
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
    out.push_str("\ndestination\n");
    out.push_str(&format!("  {}\n", destination.describe()));
    out
}

fn request_for(options: &Options) -> Request {
    Request {
        source_index: options.source.unwrap_or(0),
        destination_index: options.destination.unwrap_or(1),
        destination_serial_expected: options.confirm_serial.clone().unwrap_or_default(),
        evidence_on_source_or_destination: evidence_on_target(options),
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

pub fn evidence_on_target(options: &Options) -> bool {
    match &options.evidence {
        Some(directory) => {
            let path = std::path::Path::new(directory);
            let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            graft_engine::evidence::refuse_evidence_on_target(
                &resolved,
                &source_for(options).disk,
                &destination_for(options),
            )
            .is_err()
        }
        None => false,
    }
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
    let plan = plan_for(options).ok();
    evaluate(
        &source_for(options),
        &destination_for(options),
        &request_for(options),
        plan.as_ref(),
    )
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
        "plan" => match plan_for(options) {
            Ok(plan) => {
                print!("{}", plan.render_text());
                println!();
                print!("{}", decide(options).render_text());
                if decide(options).allowed {
                    EXIT_PASS
                } else {
                    EXIT_REFUSED
                }
            }
            Err(error) => {
                eprintln!("plan refused: {error}");
                EXIT_REFUSED
            }
        },
        "run" => execute_run(options),
        "selfcheck" => {
            print!("{}", selfcheck());
            EXIT_PASS
        }
        "verify" | "report" => report_command(options),
        "resume" => resume_command(options),
        other => {
            eprintln!("unknown command `{other}`\n");
            print!("{HELP}");
            EXIT_USAGE
        }
    }
}

fn report_command(options: &Options) -> i32 {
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

pub fn resume_with<S: BlockDevice, D: BlockDevice>(
    options: &Options,
    machine: &mut Machine<'_, S, D>,
    boot: Option<&mut dyn BootWriter>,
) -> i32 {
    let journal_path = match &options.journal {
        Some(value) => value,
        None => {
            eprintln!("--journal <file> is required");
            return EXIT_USAGE;
        }
    };
    let serial = match &options.confirm_serial {
        Some(value) => value,
        None => {
            eprintln!("--confirm-serial <serial> is required");
            return EXIT_USAGE;
        }
    };
    let destroy = match &options.confirm_destroy {
        Some(value) => value,
        None => {
            eprintln!("--confirm-destroy \"ERASE <serial>\" is required");
            return EXIT_USAGE;
        }
    };
    let destination_serial = machine.destination.info().serial.clone();
    if let Err(error) = check_destroy_confirmation(destroy, &destination_serial) {
        eprintln!("resume {error}");
        return EXIT_REFUSED;
    }
    let text = match std::fs::read_to_string(journal_path) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("cannot read {journal_path}: {error}");
            return EXIT_USAGE;
        }
    };
    let journal = match graft_core::journal::Journal::parse(&text) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("journal unreadable: {error}");
            return EXIT_ABORTED;
        }
    };
    let class = match graft_engine::runner::classify_journal(&journal) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("journal unreadable: {error}");
            return EXIT_ABORTED;
        }
    };
    if class == graft_engine::runner::RunClass::Complete {
        let verdict_path = std::path::Path::new(journal_path).with_file_name("verdict.txt");
        let verdict_text = match std::fs::read_to_string(&verdict_path) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("cannot read {}: {error}", verdict_path.display());
                return EXIT_ABORTED;
            }
        };
        return match graft_engine::runner::recorded_verdict_text(&journal, &verdict_text) {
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
        };
    }
    let lock_path = resume_lock_path(std::path::Path::new(journal_path));
    let _run_lock = match platform::acquire_run_lock(&lock_path) {
        Ok(lock) => lock,
        Err(GraftError::Refused(reasons)) => {
            eprintln!("resume refused: {}", reasons.join("; "));
            return EXIT_REFUSED;
        }
        Err(error) => {
            eprintln!("run lock unusable: {error}");
            return EXIT_ABORTED;
        }
    };
    if !destination_serial.eq_ignore_ascii_case(serial) {
        eprintln!(
            "resume refused: typed serial {serial} does not match destination {destination_serial}"
        );
        return EXIT_REFUSED;
    }
    let earlier =
        match graft_engine::runner::load_earlier_run(std::path::Path::new(journal_path), journal) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("resume refused: {error}");
                return EXIT_REFUSED;
            }
        };
    let request = Resume {
        earlier: &earlier,
        source_partitions: &machine.source_facts.partitions,
    };
    match graft_engine::runner::resume_check(
        request,
        machine.destination,
        &machine.destination_facts.model,
        graft_engine::CHUNK_BYTES,
    ) {
        Ok(phase) => println!("resuming a run interrupted in {}", phase.as_str()),
        Err(GraftError::JournalCorrupt(message)) => {
            eprintln!("journal unreadable: {message}");
            return EXIT_ABORTED;
        }
        Err(error) => {
            eprintln!("resume refused: {error}");
            return EXIT_REFUSED;
        }
    }
    let root = lock_path
        .parent()
        .map_or_else(std::path::PathBuf::new, std::path::Path::to_path_buf);
    if let Err(error) = refuse_evidence_on_target(
        &root,
        &machine.source_facts.disk,
        &machine.destination_facts,
    ) {
        eprintln!("resume refused: {error}");
        return EXIT_REFUSED;
    }
    let decision = evaluate(
        &machine.source_facts,
        &machine.destination_facts,
        &Request {
            source_index: machine.source_facts.disk.index,
            destination_index: machine.destination_facts.index,
            destination_serial_expected: serial.clone(),
            evidence_on_source_or_destination: false,
            run_lock_held: false,
        },
        Some(&earlier.plan),
    );
    if !decision.allowed {
        print!("{}", decision.render_text());
        eprintln!("resume refused: no device was written");
        return EXIT_REFUSED;
    }
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let store = match Evidence::create_new(&root, &run_id_at(started, std::process::id())) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("evidence directory unusable: {error}");
            return EXIT_ABORTED;
        }
    };
    let config = RunConfig {
        run_id: store.run_id().to_string(),
        typed_serial: serial.clone(),
        confirm_destroy: destroy.clone(),
        chunk_bytes: graft_engine::CHUNK_BYTES,
        seed: seed_from(&options.seed),
        evidence_dir: Some(root),
        failpoint: None,
        windows_build: machine.source_facts.windows_build,
        destination_model: machine.destination_facts.model.clone(),
        progress: graft_engine::Progress::default(),
    };
    let cancel = CancelToken::new();
    let outcome = resume(
        request,
        machine.source,
        machine.destination,
        &config,
        Some(&cancel),
        Some(&store),
        boot,
    );
    end_run(
        outcome,
        Some(&store),
        &machine.source_facts.disk,
        &machine.destination_facts,
        config.windows_build,
    )
}

fn execute_run(options: &Options) -> i32 {
    let serial = match &options.confirm_serial {
        Some(value) if !value.trim().is_empty() => value.clone(),
        _ => {
            eprintln!("refused: --confirm-serial <destination serial> is required");
            return EXIT_REFUSED;
        }
    };
    let source_facts = source_for(options);
    let destination_facts = destination_for(options);
    let seed = seed_from(&options.seed);
    let plan = match build_plan(&source_facts, &destination_facts, &seed) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("refused: {error}");
            return EXIT_REFUSED;
        }
    };
    let decision = evaluate(
        &source_facts,
        &destination_facts,
        &request_for(options),
        Some(&plan),
    );
    if !decision.allowed {
        print!("{}", decision.render_text());
        eprintln!("refused: no device was written");
        return EXIT_REFUSED;
    }
    let destroy = options.confirm_destroy.clone().unwrap_or_default();
    if let Err(error) = check_destroy_confirmation(&destroy, &destination_facts.serial) {
        eprintln!("{error}");
        return EXIT_REFUSED;
    }
    let sector = plan.sector_size;
    let source_capacity = (plan.source_last_used_lba + 1) * sector as u64;
    let destination_capacity = plan.destination_sectors * sector as u64;
    let mut source = MockDevice::new("source", &source_facts.disk.serial, source_capacity, sector);
    let mut destination = MockDevice::new(
        "destination",
        &destination_facts.serial,
        destination_capacity,
        sector,
    );
    source.fill(0x9A);
    let _run_lock = match run_lock_path(options) {
        Some(path) => {
            if let Some(Err(error)) = path.parent().map(std::fs::create_dir_all) {
                eprintln!("evidence directory unusable: {error}");
                return EXIT_ABORTED;
            }
            match platform::acquire_run_lock(&path) {
                Ok(lock) => Some(lock),
                Err(GraftError::Refused(reasons)) => {
                    eprintln!("refused: {}", reasons.join("; "));
                    return EXIT_REFUSED;
                }
                Err(error) => {
                    eprintln!("run lock unusable: {error}");
                    return EXIT_ABORTED;
                }
            }
        }
        None => None,
    };
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let run_id = run_id_at(started, std::process::id());
    let evidence_dir = options.evidence.as_ref().map(std::path::PathBuf::from);
    let store = match &evidence_dir {
        Some(root) => match Evidence::create_new(root, &run_id) {
            Ok(value) => Some(value),
            Err(error) => {
                eprintln!("evidence directory unusable: {error}");
                return EXIT_ABORTED;
            }
        },
        None => None,
    };
    let config = RunConfig {
        run_id: store
            .as_ref()
            .map_or(run_id, |store| store.run_id().to_string()),
        typed_serial: serial,
        confirm_destroy: destroy,
        chunk_bytes: graft_engine::CHUNK_BYTES,
        seed,
        evidence_dir,
        failpoint: None,
        windows_build: source_facts.windows_build,
        destination_model: destination_facts.model.clone(),
        progress: graft_engine::Progress::default(),
    };
    let cancel = CancelToken::new();
    let outcome = run(
        &plan,
        &mut source,
        &mut destination,
        &config,
        Some(&cancel),
        store.as_ref(),
        None,
    );
    end_run(
        outcome,
        store.as_ref(),
        &source_facts.disk,
        &destination_facts,
        config.windows_build,
    )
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
            eprintln!("aborted: {error}");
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
    print!("{}", report.outcome.render_text());
    println!();
    println!("{}", environment_text(source, destination, windows_build));
    if let Some(store) = store {
        if let Err(error) =
            write_full_environment(store, source, destination, windows_build, report.verdict)
        {
            eprintln!("environment.txt not written: {error}");
            return EXIT_ABORTED;
        }
    }
    if let Some(root) = &report.evidence_root {
        println!("evidence {root}");
    }
    report.verdict.exit_code()
}

pub fn selfcheck() -> String {
    let mut results: BTreeMap<&str, bool> = BTreeMap::new();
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
            progress: graft_engine::Progress::default(),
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
    let mut out = String::from("GRAFT selfcheck\n\n");
    let mut failures = 0;
    for (name, passed) in &results {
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
    out
}
