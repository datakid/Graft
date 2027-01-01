use graft_cli::{decide, execute, parse, seed_from, EXIT_REFUSED, EXIT_USAGE};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|item| item.to_string()).collect()
}

#[test]
fn t_cli_01_every_command_parses() {
    for command in [
        "probe",
        "plan",
        "run",
        "resume",
        "verify",
        "report",
        "selfcheck",
        "help",
    ] {
        let options = parse(&args(&[command])).unwrap();
        assert_eq!(options.command, command);
    }
    let error = parse(&args(&[])).unwrap_err();
    assert_eq!(error.message, "no command given");
}

#[test]
fn t_cli_02_unknown_flag_is_usage_error() {
    let error = parse(&args(&["probe", "--wat"])).unwrap_err();
    assert!(error.message.contains("unknown flag"));
}

#[test]
fn t_cli_03_missing_flag_value_is_usage_error() {
    let error = parse(&args(&["run", "--confirm-serial"])).unwrap_err();
    assert!(error.message.contains("requires a value"));
    let error = parse(&args(&["plan", "--source", "abc"])).unwrap_err();
    assert!(error.message.contains("not a number"));
}

#[test]
fn u_cli_run_without_serial_refuses() {
    let options = parse(&args(&["run"])).unwrap();
    assert_eq!(execute(&options), EXIT_REFUSED);
}

#[test]
fn u_cli_run_with_wrong_serial_refuses() {
    let options = parse(&args(&["run", "--confirm-serial", "NOPE"])).unwrap();
    assert_eq!(execute(&options), EXIT_REFUSED);
}

#[test]
fn u_cli_plan_reports_decision() {
    let options = parse(&args(&["plan"])).unwrap();
    assert_eq!(execute(&options), graft_cli::EXIT_PASS);
    let decision = decide(&options);
    assert!(decision.allowed);
}

#[test]
fn u_cli_same_disk_refused() {
    let options = parse(&args(&["plan", "--source", "1", "--destination", "1"])).unwrap();
    assert_eq!(execute(&options), EXIT_REFUSED);
    assert!(decide(&options).has(graft_core::policy::Code::R01));
}

#[test]
fn u_cli_selfcheck_has_no_failures() {
    let options = parse(&args(&["selfcheck"])).unwrap();
    assert_eq!(execute(&options), graft_cli::EXIT_PASS);
    let text = graft_cli::selfcheck();
    assert!(
        text.contains("0 failure(s)"),
        "selfcheck reported failures:\n{text}"
    );
    assert!(!text.contains("FAILED"));
}

#[test]
fn u_cli_evidence_required_for_report() {
    let options = parse(&args(&["report"])).unwrap();
    assert_eq!(execute(&options), EXIT_USAGE);
}

#[test]
fn u_cli_seed_is_deterministic() {
    let first = seed_from(&Some("abc".to_string()));
    let second = seed_from(&Some("abc".to_string()));
    let third = seed_from(&Some("abd".to_string()));
    assert_eq!(first, second);
    assert_ne!(first, third);
    assert_eq!(seed_from(&None), [0u8; 32]);
}

#[test]
fn u_cli_exit_codes_are_stable() {
    assert_eq!(graft_cli::EXIT_PASS, 0);
    assert_eq!(graft_cli::EXIT_FAIL, 1);
    assert_eq!(graft_cli::EXIT_REFUSED, 2);
    assert_eq!(graft_cli::EXIT_ABORTED, 3);
    assert_eq!(graft_cli::EXIT_USAGE, 4);
}

#[test]
fn u_cli_help_documents_every_command() {
    for command in [
        "probe",
        "plan",
        "run",
        "resume",
        "repair-boot",
        "verify",
        "report",
        "selfcheck",
    ] {
        assert!(graft_cli::HELP.contains(command), "help lacks {command}");
    }
    assert!(graft_cli::HELP.contains("does not"));
}

#[test]
fn u_cli_evidence_on_source_volume_is_refused_before_any_write() {
    let directory = "C:\\graft-evidence-r17";
    let options = parse(&args(&[
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--evidence",
        directory,
    ]))
    .unwrap();
    let _ = std::fs::remove_dir_all(directory);
    let flagged = graft_cli::evidence_on_target(&options);
    let code = execute(&options);
    let created = std::path::Path::new(directory).exists();
    let _ = std::fs::remove_dir_all(directory);
    assert!(flagged);
    assert_eq!(code, EXIT_REFUSED);
    assert!(!created);
}

#[test]
fn u_cli_evidence_on_third_device_is_not_flagged() {
    let options = parse(&args(&[
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--evidence",
        "E:\\graft-evidence-third",
    ]))
    .unwrap();
    assert!(!graft_cli::evidence_on_target(&options));
}

use graft_cli::{EXIT_ABORTED, EXIT_FAIL, EXIT_PASS};
use graft_core::journal::{Event, Journal, Phase};
use graft_core::layout::LayoutPlan;
use graft_core::verdict::{RunOutcome, Verdict};
use graft_engine::device::BlockDevice as _;
use graft_engine::mock::{MockBootWriter, MockDevice, MockFault};
use graft_engine::runner::{run, Boundary, Failpoint, RunConfig};
use graft_engine::Evidence;

struct Interrupted {
    journal_path: String,
    destination: MockDevice,
    plan: LayoutPlan,
    directory: std::path::PathBuf,
}

fn demo_serial() -> String {
    graft_cli::destination_for(&parse(&args(&["resume"])).unwrap()).serial
}

fn erase_demo() -> String {
    format!("ERASE {}", demo_serial())
}

fn interrupted_at(tag: &str, phase: Phase, boundary: Boundary) -> Interrupted {
    let options = parse(&args(&["resume"])).unwrap();
    let plan = graft_cli::plan_for(&options).unwrap();
    let source_facts = graft_cli::source_for(&options);
    let sector = plan.sector_size;
    let mut source = MockDevice::new(
        "source",
        &source_facts.disk.serial,
        (plan.source_last_used_lba + 1) * sector as u64,
        sector,
    );
    source.fill(0x9A);
    let mut destination = MockDevice::new(
        "destination",
        &demo_serial(),
        plan.destination_sectors * sector as u64,
        sector,
    );
    let directory = std::env::temp_dir().join(format!("graft-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let store = Evidence::create(&directory, "run-c").unwrap();
    let config = RunConfig {
        run_id: "run-c".to_string(),
        typed_serial: demo_serial(),
        confirm_destroy: erase_demo(),
        chunk_bytes: graft_engine::CHUNK_BYTES,
        seed: seed_from(&options.seed),
        evidence_dir: None,
        failpoint: Some(Failpoint { phase, boundary }),
        windows_build: source_facts.windows_build,
        destination_model: graft_cli::destination_for(&options).model,
        source_model: source_facts.disk.model.clone(),
        progress: graft_engine::Progress::default(),
        clock: graft_engine::runner::monotonic_millis,
    };
    assert!(run(
        &plan,
        &mut source,
        &mut destination,
        &config,
        None,
        Some(&store),
        None
    )
    .is_err());
    Interrupted {
        journal_path: store.root().join("journal.tsv").display().to_string(),
        destination,
        plan,
        directory,
    }
}

fn demo_facts() -> (graft_core::facts::SourceFacts, graft_core::facts::DiskFacts) {
    let options = parse(&args(&["resume"])).unwrap();
    let mut source = graft_cli::source_for(&options);
    for volume in &mut source.disk.volumes {
        volume.mount_point = None;
    }
    (source, graft_cli::destination_for(&options))
}

fn resume_to<D: graft_engine::device::BlockDevice>(
    journal_path: &str,
    typed: &str,
    destination: &mut D,
    facts: (graft_core::facts::SourceFacts, graft_core::facts::DiskFacts),
    boot: Option<&mut dyn graft_engine::BootWriter>,
) -> i32 {
    let erase = format!("ERASE {}", destination.info().serial);
    let options = parse(&args(&[
        "resume",
        "--journal",
        journal_path,
        "--confirm-serial",
        typed,
        "--confirm-destroy",
        &erase,
        "--accept-warnings",
        typed,
    ]))
    .unwrap();
    let mut source = MockDevice::new(
        "source",
        &facts.0.disk.serial,
        (facts.0.last_used_lba() + 1) * 512,
        512,
    );
    source.fill(0x9A);
    let mut machine = graft_cli::Machine {
        source_facts: facts.0,
        destination_facts: facts.1,
        source: &mut source,
        destination,
    };
    graft_cli::resume_with(&options, &mut machine, boot)
}

fn resume_on<D: graft_engine::device::BlockDevice>(
    journal_path: &str,
    typed: &str,
    destination: &mut D,
) -> i32 {
    resume_to(journal_path, typed, destination, demo_facts(), None)
}

fn resumed_runs(directory: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir() && !path.ends_with("run-c"))
        .collect()
}

#[test]
fn u_cli_resume_exit_code_is_the_verdict_of_the_new_run() {
    for (writer, expected, verdict) in [
        (Some(MockBootWriter::new()), EXIT_PASS, "PASS"),
        (
            Some(MockBootWriter::new().without_loader()),
            EXIT_FAIL,
            "FAIL",
        ),
        (None, EXIT_ABORTED, "INCOMPLETE"),
    ] {
        let mut state = interrupted_at(verdict, Phase::Copy, Boundary::Enter);
        let before = state.destination.stats();
        let mut writer = writer;
        let boot = writer
            .as_mut()
            .map(|writer| writer as &mut dyn graft_engine::BootWriter);
        let code = resume_to(
            &state.journal_path,
            &demo_serial(),
            &mut state.destination,
            demo_facts(),
            boot,
        );
        assert_eq!(code, expected, "{verdict}");
        assert!(state.destination.stats().3 > before.3);
        let runs = resumed_runs(&state.directory);
        assert_eq!(runs.len(), 1);
        let recorded = std::fs::read_to_string(runs[0].join("verdict.txt")).unwrap();
        assert!(recorded.starts_with(&format!("{verdict}\n")), "{recorded}");
        for name in ["journal.tsv", "manifest.tsv", "environment.txt"] {
            assert!(runs[0].join(name).exists(), "{name}");
        }
        let old = std::path::Path::new(&state.journal_path).with_file_name("plan.json");
        assert_eq!(
            std::fs::read(runs[0].join("plan.json")).unwrap(),
            std::fs::read(old).unwrap()
        );
        assert!(!state.directory.join("run.lock").exists());
        let _ = std::fs::remove_dir_all(&state.directory);
    }
}

#[test]
fn u_cli_resume_refusals_write_nothing_and_create_no_run() {
    let mut state = interrupted_at("norun", Phase::Copy, Boundary::Enter);
    let before = state.destination.stats();
    let journal = std::path::PathBuf::from(&state.journal_path);
    let root = graft_cli::resume_lock_path(&journal)
        .parent()
        .unwrap()
        .display()
        .to_string();

    let mut other_model = demo_facts();
    other_model.1.model = "another model".to_string();
    let mut not_elevated = demo_facts();
    not_elevated.0.elevated = false;
    let mut evidence_on_source = demo_facts();
    evidence_on_source.0.disk.volumes[0].mount_point = Some(root);
    let mut other_partitions = demo_facts();
    other_partitions.0.partitions[2].last_lba -= 1;
    for facts in [
        other_model,
        not_elevated,
        evidence_on_source,
        other_partitions,
    ] {
        let code = resume_to(
            &state.journal_path,
            &demo_serial(),
            &mut state.destination,
            facts,
            None,
        );
        assert_eq!(code, EXIT_REFUSED);
    }
    std::fs::write(journal.with_file_name("manifest.tsv"), "garbage\n").unwrap();
    assert_eq!(
        resume_on(&state.journal_path, &demo_serial(), &mut state.destination),
        EXIT_REFUSED
    );
    std::fs::remove_file(journal.with_file_name("manifest.tsv")).unwrap();
    std::fs::remove_file(journal.with_file_name("plan.json")).unwrap();
    assert_eq!(
        resume_on(&state.journal_path, &demo_serial(), &mut state.destination),
        EXIT_REFUSED
    );
    assert_eq!(state.destination.stats().0, before.0);
    assert_eq!(state.destination.stats().3, before.3);
    assert!(resumed_runs(&state.directory).is_empty());
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_copies_into_a_matching_destination() {
    let mut state = interrupted_at("ok", Phase::Copy, Boundary::Enter);
    let windows = state.plan.partitions[2].first_lba * 512;
    assert_eq!(state.destination.peek(windows, 512), vec![0u8; 512]);
    let code = resume_on(&state.journal_path, &demo_serial(), &mut state.destination);
    assert_eq!(code, EXIT_ABORTED);
    let esp = state.plan.partitions[0].first_lba * 512;
    let mut source = MockDevice::new("source", "s", 8 * 1024 * 1024, 512);
    source.fill(0x9A);
    let at = state.plan.partitions[0].source_first_lba * 512;
    assert_eq!(state.destination.peek(esp, 512), source.peek(at, 512));
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_typed_serial_differs() {
    let mut state = interrupted_at("typed", Phase::Copy, Boundary::Enter);
    let before = state.destination.stats();
    let code = resume_on(
        &state.journal_path,
        "SOMETHING-ELSE",
        &mut state.destination,
    );
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(state.destination.stats().0, before.0);
    assert_eq!(state.destination.stats().3, before.3);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_destination_serial_changed() {
    let mut state = interrupted_at("serial", Phase::Copy, Boundary::Enter);
    state.destination.set_serial("OTHER-DISK");
    let mut facts = demo_facts();
    facts.1.serial = "OTHER-DISK".to_string();
    let code = resume_to(
        &state.journal_path,
        "OTHER-DISK",
        &mut state.destination,
        facts,
        None,
    );
    assert_eq!(code, EXIT_REFUSED);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_destination_shrunk() {
    let state = interrupted_at("shrunk", Phase::Copy, Boundary::Enter);
    let mut smaller = MockDevice::new(
        "smaller",
        &demo_serial(),
        state.plan.destination_sectors * state.plan.sector_size as u64 / 2,
        state.plan.sector_size,
    );
    let code = resume_on(&state.journal_path, &demo_serial(), &mut smaller);
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(smaller.stats().0, 0);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_partition_table_corrupt() {
    let mut state = interrupted_at("table", Phase::PartitionTable, Boundary::Exit);
    state.destination.corrupt(1024);
    let before = state.destination.stats();
    let code = resume_on(&state.journal_path, &demo_serial(), &mut state.destination);
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(state.destination.stats().0, before.0);
    assert_eq!(state.destination.stats().3, before.3);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_destination_was_never_touched() {
    let mut state = interrupted_at("fresh", Phase::Confirm, Boundary::Exit);
    let code = resume_on(&state.journal_path, &demo_serial(), &mut state.destination);
    assert_eq!(code, EXIT_REFUSED);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_phase_is_unsafe() {
    let mut state = interrupted_at("unsafe", Phase::Report, Boundary::Exit);
    let code = resume_on(&state.journal_path, &demo_serial(), &mut state.destination);
    assert_eq!(code, EXIT_REFUSED);
    let _ = std::fs::remove_dir_all(&state.directory);
}

fn completed_journal(tag: &str, verdict: Option<Verdict>) -> (String, std::path::PathBuf) {
    let directory = std::env::temp_dir().join(format!("graft-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let store = Evidence::create(&directory, "run-d").unwrap();
    let mut journal = Journal::new();
    for phase in Phase::ORDERED {
        if phase == Phase::Snapshot {
            continue;
        }
        journal.append(phase, Event::Enter, "");
        if phase == Phase::LockDestination {
            journal.append(phase, Event::DestinationDestroyed, "serial=X");
        }
        journal.append(phase, Event::Exit, "");
    }
    store.write_journal(&journal).unwrap();
    if let Some(verdict) = verdict {
        store
            .write_verdict(verdict, &RunOutcome::default())
            .unwrap();
    }
    (
        store.root().join("journal.tsv").display().to_string(),
        directory,
    )
}

#[test]
fn u_cli_resume_after_completion_returns_recorded_verdict_without_writes() {
    let options = parse(&args(&["resume"])).unwrap();
    let plan = graft_cli::plan_for(&options).unwrap();
    for (verdict, expected) in [(Verdict::Pass, EXIT_PASS), (Verdict::Fail, EXIT_FAIL)] {
        let (journal_path, directory) = completed_journal("done", Some(verdict));
        let mut destination = MockDevice::new(
            "destination",
            &demo_serial(),
            plan.destination_sectors * plan.sector_size as u64,
            plan.sector_size,
        );
        let code = resume_on(&journal_path, "UNRELATED", &mut destination);
        assert_eq!(code, expected);
        assert_eq!(destination.stats().0, 0);
        assert_eq!(destination.stats().3, 0);
        let _ = std::fs::remove_dir_all(&directory);
    }
}

#[test]
fn u_cli_resume_after_completion_without_verdict_file_aborts() {
    let options = parse(&args(&["resume"])).unwrap();
    let plan = graft_cli::plan_for(&options).unwrap();
    let (journal_path, directory) = completed_journal("noverdict", None);
    let mut destination = MockDevice::new(
        "destination",
        &demo_serial(),
        plan.destination_sectors * plan.sector_size as u64,
        plan.sector_size,
    );
    assert_eq!(
        resume_on(&journal_path, &demo_serial(), &mut destination),
        EXIT_ABORTED
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_resume_unreadable_journal_aborts_and_missing_journal_is_usage() {
    let options = parse(&args(&["resume"])).unwrap();
    let plan = graft_cli::plan_for(&options).unwrap();
    let directory = std::env::temp_dir().join(format!("graft-cli-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let bad = directory.join("journal.tsv");
    std::fs::write(&bad, "0\tNoSuchPhase\tEnter\t\n").unwrap();
    let mut destination = MockDevice::new(
        "destination",
        &demo_serial(),
        plan.destination_sectors * plan.sector_size as u64,
        plan.sector_size,
    );
    assert_eq!(
        resume_on(bad.to_str().unwrap(), &demo_serial(), &mut destination),
        EXIT_ABORTED
    );
    assert_eq!(
        resume_on(
            directory.join("missing.tsv").to_str().unwrap(),
            &demo_serial(),
            &mut destination
        ),
        EXIT_USAGE
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_resume_command_on_blank_demo_destination_is_refused() {
    let state = interrupted_at("blank", Phase::Copy, Boundary::Enter);
    let options = parse(&args(&[
        "resume",
        "--journal",
        &state.journal_path,
        "--confirm-serial",
        &demo_serial(),
        "--confirm-destroy",
        &erase_demo(),
    ]))
    .unwrap();
    assert_eq!(execute(&options), EXIT_REFUSED);
    let missing = parse(&args(&["resume", "--confirm-serial", "X"])).unwrap();
    assert_eq!(execute(&missing), EXIT_USAGE);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[cfg(not(windows))]
struct Output {
    code: i32,
    stdout: String,
    stderr: String,
}

#[cfg(not(windows))]
fn graft(arguments: &[&str]) -> Output {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_graft"))
        .args(arguments)
        .output()
        .unwrap();
    Output {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

#[cfg(not(windows))]
fn refusal_lines(output: &Output) -> Vec<&str> {
    output
        .stdout
        .lines()
        .filter(|line| line.contains("  REFUSAL  "))
        .collect()
}

#[test]
#[cfg(not(windows))]
fn u_cli_refusal_r01_same_disk_exact_output() {
    let output = graft(&[
        "run",
        "--source",
        "0",
        "--destination",
        "0",
        "--confirm-serial",
        "DST-SYNTH-001",
    ]);
    assert_eq!(output.code, 2);
    assert_eq!(
        refusal_lines(&output),
        vec!["R01  REFUSAL   Same disk selected — source disk 0 and destination disk 0"]
    );
    assert!(output
        .stdout
        .contains("1 refusal(s), 2 warning(s), allowed: false\n"));
    assert_eq!(output.stderr, "refused: no device was written\n");
}

#[test]
#[cfg(not(windows))]
fn u_cli_refusal_r18_wrong_serial_exact_output() {
    let output = graft(&["run", "--confirm-serial", "WRONG"]);
    assert_eq!(output.code, 2);
    assert_eq!(
        refusal_lines(&output),
        vec![
            "R18  REFUSAL   Destination identity changed — expected `WRONG`, found `DST-SYNTH-001`"
        ]
    );
    assert!(output
        .stdout
        .contains("1 refusal(s), 2 warning(s), allowed: false\n"));
    assert_eq!(output.stderr, "refused: no device was written\n");
}

#[test]
#[cfg(not(windows))]
fn u_cli_refusal_r17_evidence_on_source_disk_exact_output() {
    let directory = "C:\\graft-r17-exact";
    let _ = std::fs::remove_dir_all(directory);
    let output = graft(&[
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--evidence",
        directory,
    ]);
    let created = std::path::Path::new(directory).exists();
    let _ = std::fs::remove_dir_all(directory);
    assert_eq!(output.code, 2);
    assert_eq!(
        refusal_lines(&output),
        vec!["R17  REFUSAL   Evidence on a target disk"]
    );
    assert!(output
        .stdout
        .contains("1 refusal(s), 2 warning(s), allowed: false\n"));
    assert_eq!(output.stderr, "refused: no device was written\n");
    assert!(!created);
}

#[test]
#[cfg(not(windows))]
fn u_cli_refusal_missing_serial_exact_message() {
    let output = graft(&["run"]);
    assert_eq!(output.code, 2);
    assert_eq!(output.stdout, "");
    assert_eq!(
        output.stderr,
        "refused: --confirm-serial <destination serial> is required\n"
    );
}

#[test]
#[cfg(not(windows))]
fn u_cli_refusal_sweep_reaches_only_r01_r17_r18() {
    let _ = std::fs::remove_dir_all("C:\\graft-sweep");
    let mut seen = std::collections::BTreeSet::new();
    for source in ["0", "1", "2"] {
        for destination in ["0", "1", "2"] {
            for serial in ["DST-SYNTH-001", "WRONG"] {
                for evidence in [None, Some("C:\\graft-sweep")] {
                    let mut arguments = vec![
                        "plan",
                        "--source",
                        source,
                        "--destination",
                        destination,
                        "--confirm-serial",
                        serial,
                    ];
                    if let Some(path) = evidence {
                        arguments.push("--evidence");
                        arguments.push(path);
                    }
                    let output = graft(&arguments);
                    let _ = std::fs::remove_dir_all("C:\\graft-sweep");
                    let lines = refusal_lines(&output);
                    let expected_code = if lines.is_empty() { 0 } else { 2 };
                    assert_eq!(output.code, expected_code, "{arguments:?}");
                    for line in lines {
                        seen.insert(line[..3].to_string());
                    }
                }
            }
        }
    }
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        vec!["R01".to_string(), "R17".to_string(), "R18".to_string()]
    );
}

fn lock_scratch(tag: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("graft-cli-lock-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

#[cfg(not(windows))]
fn run_directories(evidence: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(evidence)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("run-")
        })
        .collect();
    found.sort();
    found
}

#[cfg(unix)]
fn run_options(directory: &std::path::Path) -> graft_cli::Options {
    parse(&args(&[
        "run",
        "--confirm-serial",
        &demo_serial(),
        "--confirm-destroy",
        &erase_demo(),
        "--evidence",
        directory.to_str().unwrap(),
        "--accept-warnings",
        &demo_serial(),
    ]))
    .unwrap()
}

#[cfg(unix)]
#[test]
fn u_cli_run_takes_the_lock_and_releases_it() {
    let directory = lock_scratch("takes");
    let lock_path = directory.join("run.lock");
    let options = run_options(&directory);
    let worker = std::thread::spawn(move || execute(&options));
    let mut observed = None;
    while !worker.is_finished() {
        let journal = run_directories(&directory)
            .first()
            .and_then(|run| std::fs::read_to_string(run.join("journal.tsv")).ok())
            .unwrap_or_default();
        if journal.contains("Copy") {
            observed = Some(std::fs::read_to_string(&lock_path));
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let code = worker.join().unwrap();
    let text = observed
        .expect("the run never reached the copy phase")
        .expect("the lock was not held while the copy phase ran");
    assert!(
        text.starts_with(&format!("pid {}\n", std::process::id())),
        "{text}"
    );
    assert_ne!(code, graft_cli::EXIT_USAGE);
    assert_ne!(code, EXIT_REFUSED);
    assert!(!lock_path.exists(), "lock not released after the run");
    assert!(run_directories(&directory)[0].join("journal.tsv").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[cfg(unix)]
#[test]
fn u_cli_run_refuses_when_the_lock_is_held() {
    let directory = lock_scratch("held");
    let lock_path = directory.join("run.lock");
    let held = graft_cli::platform::acquire_run_lock(&lock_path).unwrap();
    let before = std::fs::read_to_string(&lock_path).unwrap();
    let options = run_options(&directory);
    assert!(decide(&options).has(graft_core::policy::Code::R19));
    assert_eq!(execute(&options), EXIT_REFUSED);
    assert_eq!(std::fs::read_to_string(&lock_path).unwrap(), before);
    assert!(run_directories(&directory).is_empty());
    drop(held);
    assert!(!lock_path.exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[cfg(unix)]
const STALE_LOCK: &str = "pid 4194303\nboot_id some-other-boot\n";

const TOOK_OVER: &str =
    "warning: process 4194303 stopped without releasing the run lock, taking it over";

fn left_by(pid: u32) -> (String, String) {
    (
        format!("pid {pid}\nboot_id some-other-boot\n"),
        TOOK_OVER.replace("4194303", &pid.to_string()),
    )
}

#[cfg(unix)]
#[test]
fn u_cli_run_goes_on_past_a_stale_lock() {
    let directory = lock_scratch("stale");
    let lock_path = directory.join("run.lock");
    let clean = execute(&run_options(&lock_scratch("stale-clean")));
    std::fs::write(&lock_path, STALE_LOCK).unwrap();
    assert_eq!(execute(&run_options(&directory)), clean);
    assert_eq!(run_directories(&directory).len(), 1);
    assert!(!lock_path.exists());
    assert!(!directory.join("run.lock.takeover").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[cfg(unix)]
#[test]
fn u_cli_run_leaves_a_stale_lock_alone_when_a_confirmation_fails() {
    let directory = lock_scratch("stale-unconfirmed");
    let lock_path = directory.join("run.lock");
    std::fs::write(&lock_path, STALE_LOCK).unwrap();
    let mut options = run_options(&directory);
    options.confirm_destroy = Some("ERASE something-else".to_string());
    assert_eq!(execute(&options), EXIT_REFUSED);
    assert_eq!(std::fs::read_to_string(&lock_path).unwrap(), STALE_LOCK);
    assert!(run_directories(&directory).is_empty());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_resume_goes_on_past_a_stale_lock() {
    let mut clean = interrupted_at("stale-resume-clean", Phase::Copy, Boundary::Enter);
    let expected = resume_on(&clean.journal_path, &demo_serial(), &mut clean.destination);
    let mut state = interrupted_at("stale-resume", Phase::Copy, Boundary::Enter);
    let lock_path = state.directory.join("run.lock");
    let (left, warning) = left_by(4_194_301);
    std::fs::write(&lock_path, left).unwrap();
    let code = resume_on(&state.journal_path, &demo_serial(), &mut state.destination);
    assert_eq!(code, expected);
    assert_eq!(state.destination.stats().0, clean.destination.stats().0);
    assert!(state.destination.stats().0 > 0);
    assert!(!lock_path.exists());
    assert!(graft_cli::warnings().iter().any(|line| line == &warning));
    let _ = std::fs::remove_dir_all(&state.directory);
    let _ = std::fs::remove_dir_all(&clean.directory);
}

#[test]
fn u_cli_repair_boot_goes_on_past_a_stale_lock() {
    let mut case = boot_failed_run("stale-repair");
    let lock_path = case.directory.join("run.lock");
    let (left, warning) = left_by(4_194_302);
    std::fs::write(&lock_path, left).unwrap();
    let mut writer = MockBootWriter::new();
    assert_eq!(repair_to(&mut case, &demo_serial(), &mut writer), EXIT_PASS);
    assert!(!lock_path.exists());
    assert!(graft_cli::warnings().iter().any(|line| line == &warning));
    let _ = std::fs::remove_dir_all(&case.directory);
}

#[test]
fn u_cli_repair_boot_refuses_a_live_lock() {
    let mut case = boot_failed_run("live-repair");
    let held = graft_cli::platform::acquire_run_lock(&case.directory.join("run.lock")).unwrap();
    let mut writer = MockBootWriter::new();
    assert_eq!(
        repair_to(&mut case, &demo_serial(), &mut writer),
        EXIT_REFUSED
    );
    assert_eq!(writer.windows_entry_count(), 0);
    drop(held);
    let _ = std::fs::remove_dir_all(&case.directory);
}

#[test]
fn u_cli_resume_refuses_an_unreadable_lock_and_names_it() {
    let state = interrupted_at("unreadable-lock", Phase::Copy, Boundary::Enter);
    let lock_path = state.directory.join("run.lock");
    std::fs::write(&lock_path, "").unwrap();
    let options = parse(&args(&[
        "resume",
        "--journal",
        &state.journal_path,
        "--confirm-serial",
        &demo_serial(),
        "--confirm-destroy",
        &erase_demo(),
    ]))
    .unwrap();
    let (source, destination) = demo_facts();
    let stop = match graft_cli::resume_preflight(&options, &source, &destination) {
        Err(stop) => stop,
        Ok(_) => panic!("resume was admitted"),
    };
    assert!(
        stop.message.contains("run.lock is unreadable"),
        "{}",
        stop.message
    );
    assert!(lock_path.exists());
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_gate_receives_the_real_lock_state() {
    let mut state = interrupted_at("lockstate", Phase::Copy, Boundary::Enter);
    let lock_path = state.directory.join("run.lock");
    let held = graft_cli::platform::acquire_run_lock(&lock_path).unwrap();
    let before = state.destination.stats();
    let code = resume_on(&state.journal_path, &demo_serial(), &mut state.destination);
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(state.destination.stats(), before);
    assert!(lock_path.exists());
    drop(held);
    assert!(!lock_path.exists());
    let code = resume_on(&state.journal_path, &demo_serial(), &mut state.destination);
    assert_eq!(code, EXIT_ABORTED);
    assert!(!lock_path.exists(), "resume did not release the lock");
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_platform_lock_round_trip_reports_this_process() {
    use graft_engine::lock::LockState;
    let directory = lock_scratch("platform");
    let lock_path = directory.join("run.lock");
    assert_eq!(
        graft_cli::platform::inspect_run_lock(&lock_path).unwrap(),
        LockState::Free
    );
    let lock = graft_cli::platform::acquire_run_lock(&lock_path).unwrap();
    match graft_cli::platform::inspect_run_lock(&lock_path).unwrap() {
        LockState::Held(holder) => assert_eq!(holder.pid, std::process::id()),
        other => panic!("expected Held, got {other:?}"),
    }
    assert!(graft_cli::platform::acquire_run_lock(&lock_path).is_err());
    drop(lock);
    assert_eq!(
        graft_cli::platform::inspect_run_lock(&lock_path).unwrap(),
        LockState::Free
    );
    let _ = std::fs::remove_dir_all(&directory);
}

struct LockProbeDevice {
    inner: MockDevice,
    lock_path: std::path::PathBuf,
    held_at_each_read: std::cell::RefCell<Vec<bool>>,
}

impl graft_engine::device::BlockDevice for LockProbeDevice {
    fn info(&self) -> &graft_engine::device::DeviceInfo {
        self.inner.info()
    }

    fn read_at(
        &mut self,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<(), graft_engine::device::DeviceError> {
        self.held_at_each_read
            .borrow_mut()
            .push(self.lock_path.exists());
        self.inner.read_at(offset, buffer)
    }

    fn write_at(
        &mut self,
        offset: u64,
        data: &[u8],
    ) -> Result<(), graft_engine::device::DeviceError> {
        self.held_at_each_read
            .borrow_mut()
            .push(self.lock_path.exists());
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), graft_engine::device::DeviceError> {
        self.inner.flush()
    }
}

#[test]
fn u_cli_resume_holds_the_lock_during_the_copy() {
    let state = interrupted_at("holds", Phase::Copy, Boundary::Enter);
    let lock_path = state.directory.join("run.lock");
    let mut probe = LockProbeDevice {
        inner: state.destination,
        lock_path: lock_path.clone(),
        held_at_each_read: std::cell::RefCell::new(Vec::new()),
    };
    let code = resume_on(&state.journal_path, &demo_serial(), &mut probe);
    assert_eq!(code, EXIT_ABORTED);
    let observed = probe.held_at_each_read.borrow().clone();
    assert!(
        !observed.is_empty(),
        "the resume never read the destination"
    );
    assert!(
        observed.iter().all(|held| *held),
        "the lock was missing during a destination read: {observed:?}"
    );
    assert!(!lock_path.exists(), "resume did not release the lock");
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_parse_every_value_flag_consumes_exactly_its_value() {
    let options = parse(&args(&[
        "plan",
        "--evidence",
        "E",
        "--seed",
        "S",
        "--journal",
        "J",
        "--confirm-serial",
        "X",
        "--destination",
        "1",
        "--source",
        "2",
        "--help",
    ]))
    .unwrap();
    assert_eq!(options.command, "help");
    assert_eq!(options.evidence.as_deref(), Some("E"));
    assert_eq!(options.seed.as_deref(), Some("S"));
    assert_eq!(options.journal.as_deref(), Some("J"));
    assert_eq!(options.confirm_serial.as_deref(), Some("X"));
    assert_eq!(options.destination, Some(1));
    assert_eq!(options.source, Some(2));
}

#[test]
fn u_cli_demo_source_is_the_running_system_disk() {
    let source = graft_cli::demo_source();
    assert!(source.disk.system_flag);
    assert!(source.disk.boot_flag);
}

fn exit_directory(tag: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("graft-cli-exit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

#[cfg(unix)]
#[cfg(not(windows))]
fn run_into(directory: &std::path::Path) -> Output {
    graft(&[
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--confirm-destroy",
        "ERASE DST-SYNTH-001",
        "--evidence",
        directory.to_str().unwrap(),
        "--accept-warnings",
        "DST-SYNTH-001",
    ])
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_report_every_verdict_line() {
    let directory = exit_directory("report");
    for (text, expected) in [
        ("PASS\n", 0),
        ("FAIL\n", 1),
        ("REFUSED\n", 2),
        ("ABORTED\n", 3),
        ("INCOMPLETE\n", 3),
        ("SOMETHING\n", 4),
        ("", 4),
    ] {
        std::fs::write(directory.join("verdict.txt"), text).unwrap();
        let output = graft(&["report", "--evidence", directory.to_str().unwrap()]);
        assert_eq!(output.code, expected, "{text:?}");
        assert_eq!(output.stdout, text);
    }
    assert_eq!(graft(&["report"]).code, 4);
    let absent = directory.join("absent");
    let output = graft(&["report", "--evidence", absent.to_str().unwrap()]);
    assert_eq!(output.code, 4);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_run_blank_serial_stops_at_the_first_check() {
    let output = graft(&["run", "--confirm-serial", "   "]);
    assert_eq!(output.code, 2);
    assert_eq!(output.stdout, "");
    assert_eq!(
        output.stderr,
        "refused: --confirm-serial <destination serial> is required\n"
    );
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_run_without_evidence_is_refused() {
    let output = graft(&[
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--confirm-destroy",
        "ERASE DST-SYNTH-001",
        "--accept-warnings",
        "DST-SYNTH-001",
    ]);
    assert_eq!(output.code, 2);
    assert_eq!(
        output.stderr,
        "refused: --evidence <dir> is required, without it no journal reaches disk\n"
    );
    assert!(!output.stdout.contains("source_serial"));
}

#[cfg(unix)]
#[test]
#[cfg(not(windows))]
fn u_cli_exit_run_evidence_directory_unusable() {
    let directory = exit_directory("unusable");
    let file = directory.join("file");
    std::fs::write(&file, "x").unwrap();
    let output = run_into(&file.join("evidence"));
    assert_eq!(output.code, 3);
    assert!(
        output.stderr.starts_with("evidence directory unusable: "),
        "{}",
        output.stderr
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[cfg(unix)]
#[test]
#[cfg(not(windows))]
fn u_cli_exit_run_lock_unusable() {
    let directory = exit_directory("lockdir");
    std::fs::create_dir_all(directory.join("run.lock")).unwrap();
    let output = run_into(&directory);
    assert_eq!(output.code, 3);
    assert!(
        output.stderr.starts_with("run lock unusable: "),
        "{}",
        output.stderr
    );
    assert!(run_directories(&directory).is_empty());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_exit_run_engine_error() {
    let options = parse(&args(&["run"])).unwrap();
    let source = graft_cli::source_for(&options).disk;
    let destination = graft_cli::destination_for(&options);
    let code = graft_cli::end_run(
        Err(graft_core::error::GraftError::Io("broken".to_string())),
        None,
        &source,
        &destination,
        22631,
    );
    assert_eq!(code, EXIT_ABORTED);
}

#[cfg(unix)]
#[test]
#[cfg(not(windows))]
fn u_cli_exit_run_stale_lock_is_not_reported_as_held() {
    let directory = exit_directory("stale");
    std::fs::write(
        directory.join("run.lock"),
        "pid 4194303\nboot_id some-other-boot\n",
    )
    .unwrap();
    assert!(!decide(&run_options(&directory)).has(graft_core::policy::Code::R19));
    let output = run_into(&directory);
    assert!(output.stderr.contains(TOOK_OVER), "{}", output.stderr);
    assert!(!directory.join("run.lock").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_exit_finish_run_follows_the_verdict_and_the_environment_write() {
    let options = parse(&args(&["run"])).unwrap();
    let source = graft_cli::source_for(&options).disk;
    let destination = graft_cli::destination_for(&options);
    let plan = graft_cli::plan_for(&options).unwrap();
    let directory = exit_directory("finish");
    let store = Evidence::create(&directory, "run-f").unwrap();
    let mut report = graft_engine::runner::RunReport {
        verdict: Verdict::Pass,
        outcome: RunOutcome::default(),
        plan,
        evidence_root: None,
        journal: Journal::new(),
        stopped: None,
    };
    for (verdict, expected) in [
        (Verdict::Pass, 0),
        (Verdict::Fail, 1),
        (Verdict::Refused, 2),
        (Verdict::Aborted, 3),
        (Verdict::Incomplete, 3),
    ] {
        report.verdict = verdict;
        let code = graft_cli::finish_run(&report, Some(&store), &source, &destination, 22631);
        assert_eq!(code, expected, "{}", verdict.as_str());
        let written = std::fs::read_to_string(store.root().join("environment.txt")).unwrap();
        assert!(written.ends_with(&format!("verdict {}\n", verdict.as_str())));
    }
    report.verdict = Verdict::Pass;
    std::fs::remove_file(store.root().join("environment.txt")).unwrap();
    std::fs::create_dir_all(store.root().join("environment.txt")).unwrap();
    let code = graft_cli::finish_run(&report, Some(&store), &source, &destination, 22631);
    assert_eq!(code, EXIT_ABORTED);
    report.verdict = Verdict::Fail;
    let code = graft_cli::finish_run(&report, Some(&store), &source, &destination, 22631);
    assert_eq!(code, 1);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_a_failed_detection_call_is_a_refusal() {
    let stop = graft_cli::detected::<(), _>(Err("CreateFileW failed")).unwrap_err();
    assert_eq!(stop.code, graft_cli::EXIT_REFUSED);
    assert!(stop.message.starts_with("refused: CreateFileW failed"));
}

#[test]
fn u_cli_evidence_must_lie_on_a_known_third_disk() {
    let options = parse(&args(&["run"])).unwrap();
    let on = |index: u32, letter: &str| {
        let mut disk = graft_cli::destination_for(&options);
        disk.index = index;
        disk.volumes = vec![graft_core::facts::VolumeFacts {
            guid_path: format!(r"\\?\Volume{{{index}}}\"),
            mount_point: Some(letter.to_string()),
            label: String::new(),
            fs: "NTFS".to_string(),
            encrypted: false,
            page_file: false,
            hibernation_file: false,
            disk_index: index,
            offset_bytes: 0,
            len_bytes: 1,
        }];
        disk
    };
    let disks = [
        on(0, r"C:\"),
        on(1, r"E:\"),
        on(2, r"D:\"),
        on(0, r"D:\mnt\"),
    ];
    let check = |typed: &str, canonical: &str| {
        graft_cli::evidence_allowed(
            std::path::Path::new(typed),
            std::path::Path::new(canonical),
            &disks,
            0,
            1,
        )
        .map_err(|stop| stop.message)
    };
    assert_eq!(check(r"D:\runs", r"D:\runs"), Ok(()));
    assert_eq!(check(r"C:\link", r"D:\runs"), Ok(()));
    for (typed, canonical, why) in [
        (r"C:\runs", r"C:\runs", "source disk"),
        (r"E:\runs", r"E:\runs", "destination disk"),
        (r"D:\mnt\runs", r"D:\mnt\runs", "source disk"),
        (r"D:\link", r"C:\runs", "source disk"),
        (
            r"\\localhost\C$\runs",
            r"\\localhost\C$\runs",
            "not under a mount point",
        ),
        (
            r"D:\runs",
            r"\\?\UNC\localhost\C$\runs",
            "not under a mount point",
        ),
        (r"X:\runs", r"D:\runs", "not under a mount point"),
        (r"Z:\runs", r"Z:\runs", "not under a mount point"),
    ] {
        let message = check(typed, canonical).unwrap_err();
        assert!(
            message.contains("R17") && message.contains(why),
            "{typed}: {message}"
        );
    }
}

#[test]
fn u_cli_source_and_destination_flags_reach_the_disks() {
    let options = parse(&args(&["plan", "--source", "5", "--destination", "7"])).unwrap();
    assert_eq!(graft_cli::source_for(&options).disk.index, 5);
    assert_eq!(graft_cli::destination_for(&options).index, 7);
}

#[cfg(not(windows))]
fn journal_up_to_copy() -> Journal {
    let mut journal = Journal::new();
    for phase in Phase::ORDERED {
        if phase == Phase::Snapshot {
            continue;
        }
        journal.append(phase, Event::Enter, "");
        if phase == Phase::Copy {
            break;
        }
        if phase == Phase::LockDestination {
            journal.append(phase, Event::DestinationDestroyed, "serial=X");
        }
        journal.append(phase, Event::Exit, "");
    }
    journal
}

#[cfg(not(windows))]
fn nested_journal(evidence: &std::path::Path) -> std::path::PathBuf {
    let run = evidence.join("run-nested");
    std::fs::create_dir_all(&run).unwrap();
    run.join("journal.tsv")
}

#[cfg(not(windows))]
fn resume_cli(journal: &std::path::Path) -> Output {
    graft(&[
        "resume",
        "--journal",
        journal.to_str().unwrap(),
        "--confirm-serial",
        "DST-SYNTH-001",
        "--confirm-destroy",
        "ERASE DST-SYNTH-001",
        "--accept-warnings",
        "DST-SYNTH-001",
    ])
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_resume_missing_arguments_and_file() {
    assert_eq!(graft(&["resume", "--confirm-serial", "X"]).code, 4);
    assert_eq!(graft(&["resume", "--journal", "nowhere.tsv"]).code, 4);
    let directory = exit_directory("nofile");
    assert_eq!(resume_cli(&directory.join("journal.tsv")).code, 4);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_resume_corrupt_journal_in_each_reader() {
    let directory = exit_directory("corrupt");
    let path = nested_journal(&directory);
    let plan = graft_cli::plan_for(&parse(&args(&["resume"])).unwrap()).unwrap();
    std::fs::write(path.with_file_name("plan.json"), plan.render_json()).unwrap();
    let unparsable = "0\tNoSuchPhase\tenter\t\n";
    let inconsistent = "0\tPreflight\texit\t\n";
    let unidentified = journal_up_to_copy().render();
    assert!(Journal::parse(unparsable).is_err());
    assert!(Journal::parse(inconsistent).unwrap().state().is_err());
    assert!(Journal::parse(&unidentified).unwrap().state().is_ok());
    for text in [unparsable, inconsistent, unidentified.as_str()] {
        std::fs::write(&path, text).unwrap();
        let output = resume_cli(&path);
        assert_eq!(output.code, 3, "{text:?}");
        assert!(
            output.stderr.starts_with("journal unreadable: "),
            "{text:?} {}",
            output.stderr
        );
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_resume_recorded_verdicts() {
    for (verdict, expected) in [
        (Verdict::Pass, 0),
        (Verdict::Fail, 1),
        (Verdict::Refused, 2),
        (Verdict::Aborted, 3),
        (Verdict::Incomplete, 3),
    ] {
        let (journal, directory) = completed_journal("recorded", Some(verdict));
        let output = resume_cli(std::path::Path::new(&journal));
        assert_eq!(output.code, expected, "{}", verdict.as_str());
        let _ = std::fs::remove_dir_all(&directory);
    }
    let (journal, directory) = completed_journal("garbled", None);
    let verdict_path = std::path::Path::new(&journal).with_file_name("verdict.txt");
    std::fs::write(verdict_path, "MAYBE\n").unwrap();
    let output = resume_cli(std::path::Path::new(&journal));
    assert_eq!(output.code, 3);
    assert!(
        output.stderr.starts_with("recorded verdict unreadable: "),
        "{}",
        output.stderr
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_resume_lock_unusable() {
    let directory = exit_directory("resumelock");
    let path = nested_journal(&directory);
    std::fs::write(&path, journal_up_to_copy().render()).unwrap();
    std::fs::create_dir_all(directory.join("run.lock")).unwrap();
    let output = resume_cli(&path);
    assert_eq!(output.code, 3);
    assert!(
        output.stderr.starts_with("run lock unusable: "),
        "{}",
        output.stderr
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_demo_source_facts_are_exact() {
    let source = graft_cli::demo_source();
    assert_eq!(source.disk.capacity_bytes, 1_073_741_824);
    assert_eq!(source.disk.volumes[0].offset_bytes, 122_683_392);
    assert_eq!(source.disk.volumes[0].len_bytes, 798_916_608);
    let types: Vec<_> = source
        .partitions
        .iter()
        .map(|partition| partition.type_guid)
        .collect();
    assert_eq!(
        types,
        vec![
            graft_core::guid::ESP_TYPE,
            graft_core::guid::MSR_TYPE,
            graft_core::guid::BASIC_DATA_TYPE,
            graft_core::guid::WINRE_TYPE,
        ]
    );
}

#[test]
#[cfg(not(windows))]
fn u_cli_probe_prints_both_disks_and_every_partition() {
    let output = graft(&["probe"]);
    assert_eq!(output.code, 0);
    for expected in [
        "SRC-SYNTH-001",
        "DST-SYNTH-001",
        "EFI System Partition",
        "Microsoft reserved partition",
        "Basic data partition",
        "Recovery",
        "firmware UEFI",
    ] {
        assert!(output.stdout.contains(expected), "probe lacks {expected}");
    }
}

#[test]
#[cfg(not(windows))]
fn u_cli_exit_resume_command_sizes_the_destination_like_the_run() {
    let state = interrupted_at("sized", Phase::Copy, Boundary::Enter);
    let output = resume_cli(std::path::Path::new(&state.journal_path));
    assert_eq!(output.code, 2);
    assert!(
        output
            .stderr
            .starts_with("resume refused: destination table mismatch"),
        "{}",
        output.stderr
    );
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[cfg(unix)]
#[test]
#[cfg(not(windows))]
fn u_cli_two_runs_leave_two_directories() {
    let directory = exit_directory("tworuns");
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let before = now();
    let first = run_into(&directory);
    let kept = run_directories(&directory);
    assert_eq!(kept.len(), 1);
    let journal = std::fs::read(kept[0].join("journal.tsv")).unwrap();
    let verdict = std::fs::read(kept[0].join("verdict.txt")).unwrap();
    let second = run_into(&directory);
    let after = now();
    assert_eq!(first.code, second.code);
    let both = run_directories(&directory);
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(both.contains(&kept[0]));
    assert_eq!(std::fs::read(kept[0].join("journal.tsv")).unwrap(), journal);
    assert_eq!(std::fs::read(kept[0].join("verdict.txt")).unwrap(), verdict);
    for (run, output) in [(&kept[0], &first), (&both[0], &first), (&both[1], &second)] {
        assert!(run.join("verdict.txt").exists());
        let name = run.file_name().unwrap().to_string_lossy().into_owned();
        let time = &name[..name.find("Z-").unwrap()];
        let earliest = graft_engine::evidence::run_id_at(before, 0);
        let latest = graft_engine::evidence::run_id_at(after, 0);
        assert!(time >= &earliest[..time.len()], "{name}");
        assert!(time <= &latest[..time.len()], "{name}");
        assert!(output.stdout.contains("evidence "), "{}", output.stdout);
    }
    assert!(first
        .stdout
        .ends_with(&format!("evidence {}\n", kept[0].display())));
    assert!(!directory.join("run.lock").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[cfg(not(windows))]
fn u_cli_resume_is_refused_while_the_run_lock_is_held() {
    let directory = exit_directory("shared");
    let path = nested_journal(&directory);
    std::fs::write(&path, journal_up_to_copy().render()).unwrap();
    let options = parse(&args(&["run", "--evidence", directory.to_str().unwrap()])).unwrap();
    let held = graft_cli::platform::acquire_run_lock(&graft_cli::run_lock_path(&options).unwrap())
        .unwrap();
    let refusal = format!(
        "resume refused: run lock held by process {}\n",
        std::process::id()
    );
    let by_path = resume_cli(&path);
    assert_eq!(by_path.code, 2);
    assert_eq!(by_path.stderr, refusal);
    let inside = std::process::Command::new(env!("CARGO_BIN_EXE_graft"))
        .args([
            "resume",
            "--journal",
            "journal.tsv",
            "--confirm-serial",
            "DST-SYNTH-001",
            "--confirm-destroy",
            "ERASE DST-SYNTH-001",
        ])
        .current_dir(path.parent().unwrap())
        .output()
        .unwrap();
    assert_eq!(inside.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&inside.stderr), refusal);
    drop(held);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_resume_lock_path_is_two_levels_above_the_journal() {
    use std::path::Path;
    for (journal, lock) in [
        (
            "no/such/evidence/run/journal.tsv",
            "no/such/evidence/run.lock",
        ),
        ("/journal.tsv", "/run.lock"),
    ] {
        assert_eq!(
            graft_cli::resume_lock_path(Path::new(journal)),
            Path::new(lock)
        );
    }
}

#[test]
fn u_cli_run_requires_the_destroy_confirmation_before_it_creates_anything() {
    let directory = exit_directory("destroy");
    let evidence = directory.join("evidence");
    for destroy in [None, Some("DST-SYNTH-001"), Some("ERASE SRC-SYNTH-001")] {
        let mut arguments = vec![
            "run",
            "--confirm-serial",
            "DST-SYNTH-001",
            "--evidence",
            evidence.to_str().unwrap(),
        ];
        if let Some(text) = destroy {
            arguments.extend(["--confirm-destroy", text]);
        }
        let options = parse(&args(&arguments)).unwrap();
        assert_eq!(execute(&options), EXIT_REFUSED, "{destroy:?}");
        assert!(!evidence.exists(), "{destroy:?}");
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[cfg(not(windows))]
fn u_cli_destroy_confirmation_messages() {
    let run = graft(&["run", "--confirm-serial", "DST-SYNTH-001"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        "refused: second confirmation is not `ERASE <destination serial>`\n"
    );
    let directory = exit_directory("destroyresume");
    let path = nested_journal(&directory);
    std::fs::write(&path, journal_up_to_copy().render()).unwrap();
    let mut arguments = vec![
        "resume",
        "--journal",
        path.to_str().unwrap(),
        "--confirm-serial",
        "DST-SYNTH-001",
    ];
    let missing = graft(&arguments);
    assert_eq!(missing.code, 4);
    assert_eq!(
        missing.stderr,
        "--confirm-destroy \"ERASE <serial>\" is required\n"
    );
    arguments.extend(["--confirm-destroy", "ERASE SRC-SYNTH-001"]);
    let wrong = graft(&arguments);
    assert_eq!(wrong.code, 2);
    assert_eq!(
        wrong.stderr,
        "resume refused: second confirmation is not `ERASE <destination serial>`\n"
    );
    assert!(!directory.join("run.lock").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_exit_unknown_command_is_usage() {
    let options = parse(&args(&["frobnicate"])).unwrap();
    assert_eq!(execute(&options), EXIT_USAGE);
}

#[test]
fn u_cli_a_plan_error_does_not_hide_the_other_refusals() {
    let options = parse(&args(&["plan"])).unwrap();
    let source = graft_cli::source_for(&options);
    let mut destination = graft_cli::destination_for(&options);
    destination.capacity_bytes = 64 * 1024 * 1024;
    destination.system_flag = true;
    let (plan, decision) = graft_cli::check(&options, &source, &destination, &[7u8; 32]);
    assert!(plan.is_err());
    assert!(decision.has(graft_core::policy::Code::R04));
    assert!(decision.has(graft_core::policy::Code::R05));
    assert_eq!(
        graft_cli::plan_command(&options, &source, &destination),
        EXIT_REFUSED
    );
}

#[cfg(unix)]
#[test]
#[cfg(not(windows))]
fn u_cli_warnings_need_the_destination_serial_and_are_recorded() {
    let directory = exit_directory("warnings");
    let evidence = directory.join("evidence");
    let base = [
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--confirm-destroy",
        "ERASE DST-SYNTH-001",
        "--evidence",
        evidence.to_str().unwrap(),
    ];
    for extra in [None, Some("SRC-SYNTH-001")] {
        let mut arguments = base.to_vec();
        if let Some(serial) = extra {
            arguments.extend(["--accept-warnings", serial]);
        }
        let output = graft(&arguments);
        assert_eq!(output.code, 2, "{extra:?}");
        assert_eq!(
            output.stderr,
            "refused: warnings W03, W06 need --accept-warnings <destination serial>\n"
        );
        assert!(output.stdout.contains("W03") && output.stdout.contains("W06"));
        assert!(!evidence.exists(), "{extra:?}");
    }
    let mut arguments = base.to_vec();
    arguments.extend(["--accept-warnings", "DST-SYNTH-001"]);
    graft(&arguments);
    let runs = run_directories(&evidence);
    let recorded = std::fs::read_to_string(runs[0].join("warnings.txt")).unwrap();
    for code in ["W03", "W06"] {
        assert!(
            recorded.contains(&format!("accepted {code} by typing DST-SYNTH-001: ")),
            "{recorded}"
        );
    }
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_accepting_warnings_lifts_no_refusal() {
    let options = parse(&args(&[
        "run",
        "--source",
        "0",
        "--destination",
        "0",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--confirm-destroy",
        "ERASE DST-SYNTH-001",
        "--accept-warnings",
        "DST-SYNTH-001",
    ]))
    .unwrap();
    assert_eq!(execute(&options), EXIT_REFUSED);
}

#[cfg(unix)]
#[test]
#[cfg(not(windows))]
fn u_cli_runs_without_a_seed_take_new_identities() {
    let guid = |tag: &str, seed: Option<&str>| {
        let directory = exit_directory(tag);
        let mut arguments = vec![
            "run",
            "--confirm-serial",
            "DST-SYNTH-001",
            "--confirm-destroy",
            "ERASE DST-SYNTH-001",
            "--accept-warnings",
            "DST-SYNTH-001",
            "--evidence",
            directory.to_str().unwrap(),
        ];
        if let Some(text) = seed {
            arguments.extend(["--seed", text]);
        }
        graft(&arguments);
        let run = run_directories(&directory).remove(0);
        let text = std::fs::read_to_string(run.join("plan.json")).unwrap();
        let guid = LayoutPlan::parse_json(&text).unwrap().disk_guid;
        let _ = std::fs::remove_dir_all(&directory);
        guid
    };
    assert_ne!(guid("fresh-a", None), guid("fresh-b", None));
    assert_eq!(guid("fixed-a", Some("s")), guid("fixed-b", Some("s")));
}

#[cfg(unix)]
#[test]
#[cfg(not(windows))]
fn u_cli_run_prints_the_plan_before_it_asks_for_anything_destructive() {
    let output = graft(&[
        "run",
        "--seed",
        "shown",
        "--confirm-serial",
        "DST-SYNTH-001",
    ]);
    assert_eq!(output.code, 2);
    let options = parse(&args(&["plan", "--seed", "shown"])).unwrap();
    let plan = graft_cli::plan_for(&options).unwrap().render_text();
    assert!(output.stdout.starts_with(&plan), "{}", output.stdout);
}

#[cfg(windows)]
#[test]
fn u_cli_a_relative_evidence_directory_is_checked_as_an_absolute_path() {
    let found = graft_cli::resolved_path(std::path::Path::new(r"graft-not-there\evidence"));
    assert!(found.is_absolute(), "{}", found.display());
    assert!(found.ends_with(r"graft-not-there\evidence"));
}

fn resume_gate_reaches_devices(
    journal_path: &str,
    typed: &str,
    erase: &str,
    accept: Option<&str>,
    facts: (graft_core::facts::SourceFacts, graft_core::facts::DiskFacts),
) -> (bool, i32) {
    let mut words = vec![
        "resume",
        "--journal",
        journal_path,
        "--confirm-serial",
        typed,
        "--confirm-destroy",
        erase,
    ];
    if let Some(value) = accept {
        words.extend(["--accept-warnings", value]);
    }
    let options = parse(&args(&words)).unwrap();
    let mut reached = false;
    let result = graft_cli::after_resume_preflight(
        &options,
        &facts.0,
        &facts.1,
        || EXIT_PASS,
        || {
            reached = true;
            Ok(EXIT_PASS)
        },
    );
    (reached, result.unwrap_or_else(|stop| stop.code))
}

#[test]
fn u_cli_resume_opens_no_device_until_every_refusal_is_settled() {
    let state = interrupted_at("gate", Phase::Copy, Boundary::Enter);
    let serial = demo_serial();
    let erase = erase_demo();
    let journal = state.journal_path.as_str();
    let lock_path = graft_cli::resume_lock_path(std::path::Path::new(journal));
    let good = Some(serial.as_str());
    assert_eq!(
        resume_gate_reaches_devices(journal, &serial, &erase, good, demo_facts()),
        (true, EXIT_PASS)
    );
    let refused = (false, EXIT_REFUSED);
    assert_eq!(
        resume_gate_reaches_devices(journal, "WRONG", &erase, good, demo_facts()),
        refused
    );
    assert_eq!(
        resume_gate_reaches_devices(journal, &serial, "ERASE WRONG", good, demo_facts()),
        refused
    );
    assert_eq!(
        resume_gate_reaches_devices(journal, &serial, &erase, None, demo_facts()),
        refused
    );
    let mut evidence_on_source = demo_facts();
    evidence_on_source.0.disk.volumes[0].mount_point =
        Some(lock_path.parent().unwrap().display().to_string());
    let mut not_elevated = demo_facts();
    not_elevated.0.elevated = false;
    let mut other_source = demo_facts();
    other_source.0.disk.serial = "ANOTHER-SOURCE".to_string();
    let mut other_model = demo_facts();
    other_model.0.disk.model = "another model".to_string();
    for facts in [evidence_on_source, not_elevated, other_source, other_model] {
        assert_eq!(
            resume_gate_reaches_devices(journal, &serial, &erase, good, facts),
            refused
        );
    }
    assert!(!lock_path.exists());
    let held = graft_cli::platform::acquire_run_lock(&lock_path).unwrap();
    assert_eq!(
        resume_gate_reaches_devices(journal, &serial, &erase, good, demo_facts()),
        refused
    );
    drop(held);
    let (complete, directory) = completed_journal("gate-done", Some(Verdict::Pass));
    assert_eq!(
        resume_gate_reaches_devices(&complete, &serial, &erase, good, demo_facts()),
        (false, EXIT_PASS)
    );
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_disk_that_reports_another_serial_is_refused() {
    let device = || MockDevice::new("opened", "OWN-1", 1 << 20, 512);
    let mismatch = graft_cli::Named::new(device(), "OTHER-2", false)
        .map(|_| ())
        .unwrap_err();
    assert_eq!(mismatch.code, EXIT_REFUSED);
    assert!(mismatch.message.contains("OWN-1") && mismatch.message.contains("OTHER-2"));
    assert!(graft_cli::Named::new(device(), "OTHER-2", true).is_err());
    let same = graft_cli::Named::new(device(), "own-1", false).unwrap();
    assert_eq!(same.info().serial, "own-1");
    let blank = || MockDevice::new("virtual", "", 1 << 20, 512);
    assert!(graft_cli::Named::new(blank(), "LIVEVHD3", false).is_err());
    assert!(graft_cli::Named::new(blank(), "LIVEVHD3", true).is_ok());
}

#[test]
fn u_cli_failed_automount_restore_names_the_command() {
    let mut said = Vec::new();
    drop(graft_cli::RestoreOnDrop::new(
        || Ok(()),
        |message| said.push(message.to_string()),
    ));
    assert!(said.is_empty());
    drop(graft_cli::RestoreOnDrop::new(
        || Err("access denied".to_string()),
        |message| said.push(message.to_string()),
    ));
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("access denied") && said[0].contains("mountvol /E"));
}

#[test]
fn u_evid_stopped_run_keeps_the_environment_and_a_log() {
    let directory = std::env::temp_dir().join(format!("graft-cli-stopped-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let serial = demo_serial();
    let erase = erase_demo();
    let options = parse(&args(&[
        "run",
        "--destination",
        "1",
        "--confirm-serial",
        &serial,
        "--confirm-destroy",
        &erase,
        "--accept-warnings",
        &serial,
        "--evidence",
        directory.to_str().unwrap(),
    ]))
    .unwrap();
    let facts = demo_facts();
    let checked = graft_cli::preflight(&options, &facts.0, &facts.1)
        .map_err(|stop| stop.message)
        .unwrap();
    let sector = checked.plan.sector_size;
    let source_bytes = (checked.plan.source_last_used_lba + 1) * u64::from(sector);
    let destination_bytes = checked.plan.destination_sectors * u64::from(sector);
    let mut filled = MockDevice::new("source", &facts.0.disk.serial, source_bytes, sector);
    filled.fill(0x9A);
    let mut source = filled.with_fault(MockFault::ReadErrorAt(
        checked.plan.partitions[0].source_first_lba * u64::from(sector),
    ));
    let mut destination =
        MockDevice::new("destination", &facts.1.serial, destination_bytes, sector);
    let model = facts.1.model.clone();
    let mut machine = graft_cli::Machine {
        source_facts: facts.0,
        destination_facts: facts.1,
        source: &mut source,
        destination: &mut destination,
    };
    let done = graft_cli::transfer(
        &options,
        &checked,
        &mut machine,
        &graft_engine::device::CancelToken::new(),
        &graft_engine::Progress::default(),
        None,
    )
    .map_err(|stop| stop.message)
    .unwrap();
    assert!(done.outcome.is_err());
    let environment = done.store.read("environment.txt").unwrap();
    assert!(environment.contains(&format!("destination_model {model}")));
    assert!(environment.contains("source_capacity "));
    let log = done.store.read("log.txt").unwrap();
    assert!(log.starts_with("stopped: ") && log.contains("mock read error"));
    drop(done.lock);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_resume_refusals_come_before_the_run_lock_is_taken() {
    let mut state = interrupted_at("before-lock", Phase::Copy, Boundary::Enter);
    let lock = graft_cli::resume_lock_path(std::path::Path::new(&state.journal_path));
    std::fs::create_dir_all(&lock).unwrap();
    let serial = demo_serial();
    let mut resume = |phrase: &str| {
        let options = parse(&args(&[
            "resume",
            "--journal",
            &state.journal_path,
            "--confirm-serial",
            &serial,
            "--confirm-destroy",
            phrase,
            "--accept-warnings",
            &serial,
        ]))
        .unwrap();
        let facts = demo_facts();
        let mut source = MockDevice::new("source", &facts.0.disk.serial, 8 * 1024 * 1024, 512);
        let mut machine = graft_cli::Machine {
            source_facts: facts.0,
            destination_facts: facts.1,
            source: &mut source,
            destination: &mut state.destination,
        };
        graft_cli::resume_with(&options, &mut machine, None)
    };
    assert_eq!(resume("ERASE SOMETHING-ELSE"), EXIT_REFUSED);
    assert_eq!(resume(&erase_demo()), EXIT_ABORTED);
    let _ = std::fs::remove_dir_all(&state.directory);
}

struct Unflushable(graft_engine::device::DeviceInfo);

impl graft_engine::device::BlockDevice for Unflushable {
    fn info(&self) -> &graft_engine::device::DeviceInfo {
        &self.0
    }

    fn read_at(&mut self, _: u64, _: &mut [u8]) -> Result<(), graft_engine::device::DeviceError> {
        Ok(())
    }

    fn write_at(&mut self, _: u64, _: &[u8]) -> Result<(), graft_engine::device::DeviceError> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), graft_engine::device::DeviceError> {
        Err(graft_engine::device::DeviceError::ShortWrite {
            wanted: 1,
            wrote: 0,
        })
    }
}

#[test]
fn u_cli_a_named_disk_passes_reads_writes_and_flushes_to_the_disk_it_wraps() {
    let device = MockDevice::new("opened", "OWN-1", 1 << 20, 512);
    let info = device.info().clone();
    let mut named = graft_cli::Named::new(device, "OWN-1", false).unwrap();
    named.write_at(512, &[9u8; 512]).unwrap();
    let mut back = [0u8; 512];
    named.read_at(512, &mut back).unwrap();
    assert_eq!(back, [9u8; 512]);
    let mut failing = graft_cli::Named::new(Unflushable(info), "OWN-1", false).unwrap();
    assert!(failing.flush().is_err());
}

fn transfer_log(tag: &str, enabled: bool, opened: Option<&str>) -> String {
    let serial = demo_serial();
    let erase = erase_demo();
    let directory = std::env::temp_dir().join(format!("graft-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let options = parse(&args(&[
        "run",
        "--confirm-serial",
        &serial,
        "--confirm-destroy",
        &erase,
        "--accept-warnings",
        &serial,
        "--evidence",
        directory.to_str().unwrap(),
    ]))
    .unwrap();
    let facts = demo_facts();
    let mut checked = graft_cli::preflight(&options, &facts.0, &facts.1)
        .map_err(|stop| stop.message)
        .unwrap();
    checked.notice = graft_cli::automount_notice(Ok::<bool, &str>(enabled))
        .map_err(|stop| stop.message)
        .unwrap();
    let sector = checked.plan.sector_size;
    let mut source = MockDevice::new(
        "source",
        &facts.0.disk.serial,
        (checked.plan.source_last_used_lba + 1) * u64::from(sector),
        sector,
    );
    let mut destination = MockDevice::new(
        "destination",
        opened.unwrap_or(&facts.1.serial),
        checked.plan.destination_sectors * u64::from(sector),
        sector,
    );
    let mut machine = graft_cli::Machine {
        source_facts: facts.0,
        destination_facts: facts.1,
        source: &mut source,
        destination: &mut destination,
    };
    let done = graft_cli::transfer(
        &options,
        &checked,
        &mut machine,
        &graft_engine::device::CancelToken::new(),
        &graft_engine::Progress::default(),
        None,
    )
    .map_err(|stop| stop.message)
    .unwrap();
    assert!(done.outcome.is_ok());
    let log = done.store.read("log.txt").unwrap();
    drop(done.lock);
    let _ = std::fs::remove_dir_all(&directory);
    log
}

#[test]
fn u_cli_automount_on_is_not_mentioned() {
    let log = transfer_log("automount-on", true, None);
    assert!(log.starts_with("segments "), "{log}");
}

#[test]
fn u_cli_automount_off_warns_in_the_log_of_a_run() {
    let log = transfer_log("automount-off", false, None);
    let first = log.lines().next().unwrap();
    assert!(
        first.starts_with("warning: ")
            && first.contains("start with automounting off")
            && first.contains("`mountvol /E` turns it on"),
        "{log}"
    );
    assert!(log.contains("\nsegments "), "{log}");
}

#[test]
fn u_cli_automount_off_is_logged_before_the_engine_decides_anything() {
    let log = transfer_log("automount-refused", false, Some("ANOTHER-DISK"));
    assert!(
        log.starts_with("warning: ") && log.lines().count() == 1,
        "{log}"
    );
}

#[test]
fn u_cli_automount_off_warns_in_the_log_of_a_resume() {
    let mut state = interrupted_at("automount-resume", Phase::Copy, Boundary::Enter);
    let serial = demo_serial();
    let erase = erase_demo();
    let options = parse(&args(&[
        "resume",
        "--journal",
        &state.journal_path,
        "--confirm-serial",
        &serial,
        "--confirm-destroy",
        &erase,
        "--accept-warnings",
        &serial,
    ]))
    .unwrap();
    let facts = demo_facts();
    let mut source = MockDevice::new(
        "source",
        &facts.0.disk.serial,
        (facts.0.last_used_lba() + 1) * 512,
        512,
    );
    source.fill(0x9A);
    let mut machine = graft_cli::Machine {
        source_facts: facts.0,
        destination_facts: facts.1,
        source: &mut source,
        destination: &mut state.destination,
    };
    graft_cli::resume_noting(
        &options,
        &mut machine,
        &graft_engine::device::CancelToken::new(),
        &graft_engine::Progress::default(),
        None,
        Some("warning: automounting is off"),
    );
    let warned = std::fs::read_dir(&state.directory)
        .unwrap()
        .filter_map(|entry| std::fs::read_to_string(entry.unwrap().path().join("log.txt")).ok())
        .any(|log| log.starts_with("warning: automounting is off\n"));
    assert!(warned);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_a_failed_automount_query_is_a_refusal() {
    let stop = graft_cli::automount_notice(Err::<bool, _>("mount manager refused")).unwrap_err();
    assert_eq!(stop.code, EXIT_REFUSED);
    assert!(stop.message.contains("mount manager refused"));
}

struct LockWatch {
    released: std::rc::Rc<std::cell::Cell<bool>>,
    released_at_install: std::rc::Rc<std::cell::Cell<Option<bool>>>,
    inner: MockBootWriter,
}

impl graft_engine::boot::BootWriter for LockWatch {
    fn install_boot_files(&mut self, plan: &LayoutPlan) -> Result<(), graft_engine::BootError> {
        self.released_at_install.set(Some(self.released.get()));
        self.inner.install_boot_files(plan)
    }

    fn ensure_fallback_loader(&mut self, plan: &LayoutPlan) -> Result<(), graft_engine::BootError> {
        self.inner.ensure_fallback_loader(plan)
    }

    fn read_back(&mut self) -> Result<graft_engine::BootReadBack, graft_engine::BootError> {
        self.inner.read_back()
    }
}

struct DropFlag(std::rc::Rc<std::cell::Cell<bool>>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

#[test]
fn u_cli_volume_locks_are_released_before_the_boot_files_are_written() {
    let plan = graft_cli::plan_for(&parse(&args(&["resume"])).unwrap()).unwrap();
    let released = std::rc::Rc::new(std::cell::Cell::new(false));
    let released_at_install = std::rc::Rc::new(std::cell::Cell::new(None));
    let mut locks = Some(DropFlag(released.clone()));
    let watch = LockWatch {
        released: released.clone(),
        released_at_install: released_at_install.clone(),
        inner: MockBootWriter::new(),
    };
    let mut boot = graft_cli::UnlockedForBoot::new(&mut locks, watch);
    assert!(!released.get());

    let checks = graft_engine::boot::boot_checks_from_writer(&mut boot, &plan);

    assert_eq!(released_at_install.get(), Some(true));
    assert_eq!(
        checks,
        graft_engine::boot::boot_checks_from_writer(&mut MockBootWriter::new(), &plan)
    );
}

#[test]
fn u_cli_volume_locks_stay_held_when_no_boot_files_are_written() {
    let released = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut locks = Some(DropFlag(released.clone()));
    drop(graft_cli::UnlockedForBoot::new(
        &mut locks,
        MockBootWriter::new(),
    ));
    assert!(!released.get());
    assert!(locks.is_some());
}

fn awake_transfer(tag: &str, opened: Option<&str>, cancelled: bool) -> Option<i32> {
    let serial = demo_serial();
    let erase = erase_demo();
    let directory = std::env::temp_dir().join(format!("graft-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let options = parse(&args(&[
        "run",
        "--confirm-serial",
        &serial,
        "--confirm-destroy",
        &erase,
        "--accept-warnings",
        &serial,
        "--evidence",
        directory.to_str().unwrap(),
    ]))
    .unwrap();
    let facts = demo_facts();
    let checked = graft_cli::preflight(&options, &facts.0, &facts.1)
        .map_err(|stop| stop.message)
        .unwrap();
    let sector = checked.plan.sector_size;
    let mut source = MockDevice::new(
        "source",
        &facts.0.disk.serial,
        (checked.plan.source_last_used_lba + 1) * u64::from(sector),
        sector,
    );
    let mut destination = MockDevice::new(
        "destination",
        opened.unwrap_or(&facts.1.serial),
        checked.plan.destination_sectors * u64::from(sector),
        sector,
    );
    let mut machine = graft_cli::Machine {
        source_facts: facts.0,
        destination_facts: facts.1,
        source: &mut source,
        destination: &mut destination,
    };
    let cancel = graft_engine::device::CancelToken::new();
    if cancelled {
        cancel.cancel();
    }
    let mut boot = MockBootWriter::new();
    let released = std::rc::Rc::new(std::cell::Cell::new(false));
    let done = graft_cli::while_awake(
        || Ok::<_, &str>(DropFlag(released.clone())),
        |line| panic!("{line}"),
        || {
            assert!(!released.get(), "released before the work");
            let done = graft_cli::transfer(
                &options,
                &checked,
                &mut machine,
                &cancel,
                &graft_engine::Progress::default(),
                Some(&mut boot),
            );
            assert!(!released.get(), "released during the work");
            done
        },
    );
    assert!(released.get(), "still held after the work");
    let code = done.ok().map(|done| {
        let code = graft_cli::end_run(
            done.outcome,
            Some(&done.store),
            &machine.source_facts.disk,
            &machine.destination_facts,
            machine.source_facts.windows_build,
        );
        drop(done.lock);
        code
    });
    let _ = std::fs::remove_dir_all(&directory);
    code
}

#[test]
fn u_cli_the_machine_is_kept_awake_until_a_run_passes() {
    assert_eq!(
        awake_transfer("awake-pass", None, false),
        Some(graft_cli::EXIT_PASS)
    );
}

#[test]
fn u_cli_the_machine_is_released_when_a_run_fails() {
    let code = awake_transfer("awake-fail", Some("another-disk"), false);
    assert_ne!(code, Some(graft_cli::EXIT_PASS));
    assert_ne!(code, Some(graft_cli::EXIT_ABORTED));
}

#[test]
fn u_cli_the_machine_is_released_when_a_run_is_cancelled() {
    assert_eq!(
        awake_transfer("awake-cancel", None, true),
        Some(graft_cli::EXIT_ABORTED)
    );
}

#[test]
fn u_cli_a_failed_keep_awake_request_is_one_warning_and_no_stop() {
    let mut warnings = Vec::new();
    let answer = graft_cli::while_awake(
        || Err::<(), &str>("access is denied"),
        |line| warnings.push(line.to_string()),
        || 7,
    );
    assert_eq!(answer, 7);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("warning: ") && warnings[0].ends_with("access is denied"),
        "{warnings:?}"
    );
}

fn listed(change: impl FnOnce(&mut Vec<graft_core::facts::DiskFacts>)) -> String {
    let (source, destination) = demo_facts();
    let mut disks = vec![source.disk.clone(), destination];
    change(&mut disks);
    graft_cli::disks_report(&source, &disks)
}

fn mounted(mount_point: Option<&str>, page_file: bool) -> graft_core::facts::VolumeFacts {
    graft_core::facts::VolumeFacts {
        guid_path: "volume".to_string(),
        mount_point: mount_point.map(str::to_string),
        label: String::new(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file,
        hibernation_file: false,
        disk_index: 1,
        offset_bytes: 1 << 20,
        len_bytes: 1 << 30,
    }
}

#[test]
fn u_cli_probe_says_a_clean_disk_can_be_a_destination() {
    let report = listed(|_| {});
    assert!(
        report.contains("this PC\n    ready to be copied\n"),
        "{report}"
    );
    assert!(
        report.contains("DST-SYNTH-001\n    no partition table Windows can read; it may still hold data\n    can be a destination\n"),
        "{report}"
    );
    assert!(!report.contains("SRC-SYNTH-001"), "{report}");
}

#[test]
fn u_cli_probe_names_each_reason_a_disk_cannot_be_used() {
    type Change = fn(&mut Vec<graft_core::facts::DiskFacts>);
    let cases: [(&str, Change); 9] = [
        ("R02", |disks| {
            disks[1].volumes.push(mounted(Some("E:\\"), false))
        }),
        ("R03", |disks| disks[1].volumes.push(mounted(None, true))),
        ("R04", |disks| disks[1].boot_flag = true),
        ("R05", |disks| disks[1].capacity_bytes = 1 << 20),
        ("R09", |disks| disks[1].storage_spaces = true),
        ("R10", |disks| disks[1].sector_size = 4096),
        ("R16", |disks| disks[1].read_only = true),
        ("R18", |disks| disks[1].serial = String::new()),
        ("R18", |disks| {
            let mut twin = disks[1].clone();
            twin.index = 2;
            disks.push(twin);
        }),
    ];
    for (code, change) in cases {
        let report = listed(change);
        assert!(
            report.contains(&format!("\n    {code} ")),
            "{code}: {report}"
        );
        assert!(!report.contains("can be a destination"), "{code}: {report}");
    }
}

#[test]
fn u_cli_probe_says_why_this_pc_cannot_be_copied() {
    let (mut source, destination) = demo_facts();
    source.elevated = false;
    let disks = vec![source.disk.clone(), destination];
    let report = graft_cli::disks_report(&source, &disks);
    assert!(report.contains("this PC\n    R11 "), "{report}");
    assert!(!report.contains("ready to be copied"), "{report}");
}

#[test]
fn u_cli_probe_lists_each_volume_on_a_disk_in_disk_order() {
    let report = listed(|disks| {
        let mut small = mounted(None, false);
        small.offset_bytes = 2 << 30;
        small.len_bytes = 650_000_000;
        small.fs = String::new();
        let mut large = mounted(Some("E:\\"), false);
        large.label = "Photos".to_string();
        large.len_bytes = 500_000_000_000;
        disks[1].volumes = vec![small, large];
    });
    assert!(
        report.contains(
            "DST-SYNTH-001\n    E: · Photos · NTFS · 500 GB\n    no letter · no label · unknown file system · 650 MB\n    R02 "
        ),
        "{report}"
    );
    assert!(!report.contains("blank"), "{report}");
    assert!(!report.contains("no volumes"), "{report}");
}

#[test]
fn u_cli_probe_says_a_partitioned_disk_without_volumes_may_hold_data() {
    let report = listed(|disks| {
        disks[1].partition_style = graft_core::facts::PartitionStyle::Gpt;
    });
    assert!(
        report.contains(
            "DST-SYNTH-001\n    no volumes Windows can see; it may still hold data\n    can be a destination\n"
        ),
        "{report}"
    );
    assert!(!report.contains("blank"), "{report}");
}

fn answer(arguments: &[&str]) -> (Option<i32>, String) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_graft"))
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
    )
}

#[test]
fn u_cli_help_is_accepted_first_and_exits_zero() {
    for first in ["--help", "-h", "help"] {
        let (code, text) = answer(&[first]);
        assert_eq!(code, Some(EXIT_PASS), "{first}: {text}");
        assert!(text.contains("usage:"), "{first}: {text}");
        assert!(text.contains("3 ABORTED or INCOMPLETE"), "{first}: {text}");
    }
}

#[test]
fn u_cli_version_names_the_release_and_the_commit() {
    let (code, text) = answer(&["--version"]);
    assert_eq!(code, Some(EXIT_PASS), "{text}");
    let words: Vec<&str> = text.split_whitespace().collect();
    assert_eq!(words[..2], ["graft", env!("CARGO_PKG_VERSION")], "{text}");
    assert_eq!(words[2].len(), 12, "{text}");
    assert!(words[2].chars().all(|c| c.is_ascii_hexdigit()), "{text}");
}

#[test]
fn u_cli_selfcheck_with_a_failed_check_exits_one() {
    let results = std::collections::BTreeMap::from([("holds", true), ("broken", false)]);
    let (text, code) = graft_cli::selfcheck_summary(&results);
    assert_eq!(code, graft_cli::EXIT_FAIL, "{text}");
    assert!(text.contains("1 failure(s)"), "{text}");
    let results = std::collections::BTreeMap::from([("holds", true)]);
    assert_eq!(graft_cli::selfcheck_summary(&results).1, EXIT_PASS);
}

fn boot_failed_run(tag: &str) -> Interrupted {
    let options = parse(&args(&["resume"])).unwrap();
    let plan = graft_cli::plan_for(&options).unwrap();
    let source_facts = graft_cli::source_for(&options);
    let sector = plan.sector_size;
    let mut source = MockDevice::new(
        "source",
        &source_facts.disk.serial,
        (plan.source_last_used_lba + 1) * sector as u64,
        sector,
    );
    source.fill(0x9A);
    let mut destination = MockDevice::new(
        "destination",
        &demo_serial(),
        plan.destination_sectors * sector as u64,
        sector,
    );
    let directory = std::env::temp_dir().join(format!("graft-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let store = Evidence::create(&directory, "run-c").unwrap();
    let config = RunConfig {
        run_id: "run-c".to_string(),
        typed_serial: demo_serial(),
        confirm_destroy: erase_demo(),
        windows_build: source_facts.windows_build,
        destination_model: graft_cli::destination_for(&options).model,
        source_model: source_facts.disk.model.clone(),
        ..RunConfig::default()
    };
    let mut writer = MockBootWriter::new().without_loader();
    run(
        &plan,
        &mut source,
        &mut destination,
        &config,
        None,
        Some(&store),
        Some(&mut writer),
    )
    .unwrap();
    Interrupted {
        journal_path: store.root().join("journal.tsv").display().to_string(),
        destination,
        plan,
        directory,
    }
}

fn repair_to(case: &mut Interrupted, typed: &str, writer: &mut MockBootWriter) -> i32 {
    let erase = erase_demo();
    let options = parse(&args(&[
        "repair-boot",
        "--journal",
        &case.journal_path,
        "--confirm-serial",
        typed,
        "--confirm-destroy",
        &erase,
        "--accept-warnings",
        &demo_serial(),
    ]))
    .unwrap();
    let (source, destination) = demo_facts();
    graft_cli::repair_noting(
        &options,
        &source,
        &destination,
        &mut case.destination,
        &graft_engine::CancelToken::new(),
        writer,
        None,
    )
}

#[test]
fn u_cli_repair_boot_takes_a_failed_boot_step_to_pass_without_writing() {
    let mut case = boot_failed_run("repair-pass");
    let before = case.destination.stats().0;
    let mut writer = MockBootWriter::new();
    assert_eq!(repair_to(&mut case, &demo_serial(), &mut writer), EXIT_PASS);
    assert_eq!(case.destination.stats().0, before);
    assert_eq!(writer.windows_entry_count(), 1);
    let runs = resumed_runs(&case.directory);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let verdict = std::fs::read_to_string(runs[0].join("verdict.txt")).unwrap();
    assert!(verdict.starts_with("PASS\n"), "{verdict}");
    for name in graft_engine::evidence::REQUIRED_FILES {
        assert!(runs[0].join(name).exists(), "{name}");
    }
    case.journal_path = runs[0].join("journal.tsv").display().to_string();
    assert_eq!(repair_to(&mut case, &demo_serial(), &mut writer), EXIT_PASS);
    assert_eq!(resumed_runs(&case.directory).len(), 1);
    let _ = std::fs::remove_dir_all(&case.directory);
}

#[test]
fn u_cli_repair_boot_refusals_call_no_boot_step_and_create_no_run() {
    let mut writer = MockBootWriter::new();

    let mut case = boot_failed_run("repair-serial");
    assert_eq!(repair_to(&mut case, "OTHER", &mut writer), EXIT_REFUSED);
    assert!(resumed_runs(&case.directory).is_empty());

    case.destination.corrupt(512);
    assert_eq!(
        repair_to(&mut case, &demo_serial(), &mut writer),
        EXIT_REFUSED
    );
    assert!(resumed_runs(&case.directory).is_empty());
    let _ = std::fs::remove_dir_all(&case.directory);

    let mut case = interrupted_at("repair-early", Phase::Copy, Boundary::Enter);
    assert_eq!(
        repair_to(&mut case, &demo_serial(), &mut writer),
        EXIT_REFUSED
    );
    assert!(resumed_runs(&case.directory).is_empty());
    assert_eq!(writer.windows_entry_count(), 0);
    let _ = std::fs::remove_dir_all(&case.directory);
}

#[test]
fn u_cli_resume_points_at_repair_boot_after_a_failed_boot_step() {
    let case = boot_failed_run("repair-hint");
    let (source, destination) = demo_facts();
    let erase = erase_demo();
    let serial = demo_serial();
    let options = parse(&args(&[
        "resume",
        "--journal",
        &case.journal_path,
        "--confirm-serial",
        &serial,
        "--confirm-destroy",
        &erase,
    ]))
    .unwrap();
    let stop = match graft_cli::resume_preflight(&options, &source, &destination) {
        Err(stop) => stop,
        Ok(_) => panic!("resume was admitted"),
    };
    assert_eq!(stop.code, EXIT_REFUSED);
    assert!(
        stop.message.contains("graft repair-boot"),
        "{}",
        stop.message
    );
    let _ = std::fs::remove_dir_all(&case.directory);
}

struct Flaky<'a> {
    inner: &'a mut MockDevice,
    write: bool,
    offset: u64,
    pass: u32,
    failures: u32,
}

impl<'a> Flaky<'a> {
    fn new(inner: &'a mut MockDevice, write: bool, offset: u64, pass: u32, failures: u32) -> Self {
        Flaky {
            inner,
            write,
            offset,
            pass,
            failures,
        }
    }

    fn trip(
        &mut self,
        write: bool,
        offset: u64,
        len: usize,
    ) -> Result<(), graft_engine::device::DeviceError> {
        let hit = self.write == write && offset <= self.offset && self.offset - offset < len as u64;
        if !hit || self.failures == 0 {
            return Ok(());
        }
        if self.pass > 0 {
            self.pass -= 1;
            return Ok(());
        }
        self.failures -= 1;
        Err(graft_engine::device::DeviceError::Io(
            "transient".to_string(),
        ))
    }
}

impl graft_engine::device::BlockDevice for Flaky<'_> {
    fn info(&self) -> &graft_engine::device::DeviceInfo {
        self.inner.info()
    }

    fn read_at(
        &mut self,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<(), graft_engine::device::DeviceError> {
        self.trip(false, offset, buffer.len())?;
        self.inner.read_at(offset, buffer)
    }

    fn write_at(
        &mut self,
        offset: u64,
        data: &[u8],
    ) -> Result<(), graft_engine::device::DeviceError> {
        self.trip(true, offset, data.len())?;
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), graft_engine::device::DeviceError> {
        self.inner.flush()
    }
}

fn retry_warnings(directory: &std::path::Path) -> Vec<String> {
    let directory = directory
        .file_name()
        .expect("a scratch folder name")
        .to_string_lossy()
        .into_owned();
    graft_cli::warnings()
        .into_iter()
        .filter(|line| line.contains("retried") && line.contains(&directory))
        .collect()
}

#[cfg(not(windows))]
fn run_with_a_flaky_source(tag: &str, failures: u32) -> (std::path::PathBuf, String) {
    let directory = lock_scratch(tag);
    let options = parse(&args(&[
        "run",
        "--confirm-serial",
        &demo_serial(),
        "--confirm-destroy",
        &erase_demo(),
        "--evidence",
        directory.to_str().unwrap(),
        "--accept-warnings",
        &demo_serial(),
    ]))
    .unwrap();
    let source_facts = graft_cli::source_for(&options);
    let destination_facts = graft_cli::destination_for(&options);
    let checked = graft_cli::preflight(&options, &source_facts, &destination_facts).unwrap();
    let plan = graft_cli::plan_for(&options).unwrap();
    let sector = plan.sector_size;
    let mut source = MockDevice::new(
        "source",
        &source_facts.disk.serial,
        (plan.source_last_used_lba + 1) * sector as u64,
        sector,
    );
    source.fill(0x9A);
    let first = plan
        .partitions
        .iter()
        .find(|partition| partition.copy_bytes > 0)
        .map(|partition| partition.source_first_lba)
        .unwrap();
    let mut source = Flaky::new(&mut source, false, first * sector as u64, 0, failures);
    let mut destination = MockDevice::new(
        "destination",
        &demo_serial(),
        plan.destination_sectors * sector as u64,
        sector,
    );
    let mut machine = graft_cli::Machine {
        source_facts,
        destination_facts,
        source: &mut source,
        destination: &mut destination,
    };
    let done = graft_cli::transfer(
        &options,
        &checked,
        &mut machine,
        &graft_engine::device::CancelToken::new(),
        &graft_engine::Progress::default(),
        None,
    )
    .unwrap_or_else(|stop| panic!("{}", stop.message));
    let mismatches = done.outcome.map(|report| report.outcome.mismatches);
    assert!(mismatches.unwrap().is_empty());
    (directory, done.store.run_id().to_string())
}

#[test]
#[cfg(not(windows))]
fn u_cli_run_says_that_a_read_was_retried() {
    let (directory, run) = run_with_a_flaky_source("retried-run", 2);
    let said = retry_warnings(&directory);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with(
            "warning: retried reads: 1, retried writes: 0. A disk may be failing, see "
        ),
        "{said:?}"
    );
    assert!(directory.join(run).join("retries.tsv").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
#[cfg(not(windows))]
fn u_cli_run_without_retries_says_nothing_about_them() {
    let (directory, run) = run_with_a_flaky_source("unretried-run", 0);
    assert!(retry_warnings(&directory).is_empty());
    assert!(!directory.join(run).join("retries.tsv").exists());
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn u_cli_resume_says_that_a_write_was_retried() {
    let mut state = interrupted_at("retried-resume", Phase::Copy, Boundary::Enter);
    let plan = graft_cli::plan_for(&parse(&args(&["resume"])).unwrap()).unwrap();
    let first = plan
        .partitions
        .iter()
        .find(|partition| partition.copy_bytes > 0)
        .map(|partition| partition.first_lba * plan.sector_size as u64)
        .unwrap();
    let mut destination = Flaky::new(&mut state.destination, true, first, 0, 1);
    resume_on(&state.journal_path, &demo_serial(), &mut destination);
    let said = retry_warnings(&state.directory);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("retried reads: 0, retried writes: 1."),
        "{said:?}"
    );
    let _ = std::fs::remove_dir_all(&state.directory);
}
