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
    assert!(graft_cli::evidence_on_target(&options));
    assert_eq!(execute(&options), EXIT_REFUSED);
    assert!(!std::path::Path::new(directory).exists());
}

#[test]
fn u_cli_evidence_on_third_device_is_not_flagged() {
    let directory = "E:\\graft-evidence-third";
    let options = parse(&args(&[
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--evidence",
        directory,
    ]))
    .unwrap();
    assert!(!graft_cli::evidence_on_target(&options));
    let source = graft_cli::source_for(&options).disk;
    let mut destination = graft_cli::destination_for(&options);
    assert!(graft_engine::evidence::refuse_evidence_on_target(
        std::path::Path::new(directory),
        &source,
        &destination
    )
    .is_ok());
    let mut mounted = source.volumes[0].clone();
    mounted.mount_point = Some("E:\\".to_string());
    mounted.guid_path = "\\\\?\\Volume{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}\\".to_string();
    destination.volumes.push(mounted);
    let error = graft_engine::evidence::refuse_evidence_on_target(
        std::path::Path::new(directory),
        &source,
        &destination,
    )
    .unwrap_err();
    assert!(error.to_string().contains("destination disk"), "{error}");
    assert!(!std::path::Path::new(directory).exists());
}

use graft_cli::{resume_with, EXIT_ABORTED, EXIT_FAIL, EXIT_PASS};
use graft_core::journal::{Event, Journal, Phase};
use graft_core::layout::LayoutPlan;
use graft_core::verdict::{RunOutcome, Verdict};
use graft_engine::mock::MockDevice;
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
        chunk_bytes: 1024 * 1024,
        seed: seed_from(&options.seed),
        evidence_dir: None,
        failpoint: Some(Failpoint { phase, boundary }),
        windows_build: source_facts.windows_build,
    };
    assert!(run(
        &plan,
        &mut source,
        &mut destination,
        &config,
        None,
        Some(&store)
    )
    .is_err());
    Interrupted {
        journal_path: store.root().join("journal.tsv").display().to_string(),
        destination,
        plan,
        directory,
    }
}

#[test]
fn u_cli_resume_permitted_from_copy_with_matching_destination() {
    let mut state = interrupted_at("ok", Phase::Copy, Boundary::Enter);
    let before = state.destination.stats();
    let code = resume_with(
        &state.journal_path,
        &demo_serial(),
        &mut state.destination,
        &state.plan,
    );
    assert_eq!(code, EXIT_PASS);
    assert_eq!(state.destination.stats().0, before.0);
    assert_eq!(state.destination.stats().3, before.3);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_typed_serial_differs() {
    let mut state = interrupted_at("typed", Phase::Copy, Boundary::Enter);
    let before = state.destination.stats();
    let code = resume_with(
        &state.journal_path,
        "SOMETHING-ELSE",
        &mut state.destination,
        &state.plan,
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
    let code = resume_with(
        &state.journal_path,
        "OTHER-DISK",
        &mut state.destination,
        &state.plan,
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
    let code = resume_with(
        &state.journal_path,
        &demo_serial(),
        &mut smaller,
        &state.plan,
    );
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(smaller.stats().0, 0);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_partition_table_corrupt() {
    let mut state = interrupted_at("table", Phase::PartitionTable, Boundary::Exit);
    state.destination.corrupt(1024);
    let before = state.destination.stats();
    let code = resume_with(
        &state.journal_path,
        &demo_serial(),
        &mut state.destination,
        &state.plan,
    );
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(state.destination.stats().0, before.0);
    assert_eq!(state.destination.stats().3, before.3);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_destination_was_never_touched() {
    let mut state = interrupted_at("fresh", Phase::Confirm, Boundary::Exit);
    let code = resume_with(
        &state.journal_path,
        &demo_serial(),
        &mut state.destination,
        &state.plan,
    );
    assert_eq!(code, EXIT_REFUSED);
    let _ = std::fs::remove_dir_all(&state.directory);
}

#[test]
fn u_cli_resume_refused_when_phase_is_unsafe() {
    let mut state = interrupted_at("unsafe", Phase::Report, Boundary::Exit);
    let code = resume_with(
        &state.journal_path,
        &demo_serial(),
        &mut state.destination,
        &state.plan,
    );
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
        let code = resume_with(&journal_path, "UNRELATED", &mut destination, &plan);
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
        resume_with(&journal_path, &demo_serial(), &mut destination, &plan),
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
        resume_with(
            bad.to_str().unwrap(),
            &demo_serial(),
            &mut destination,
            &plan
        ),
        EXIT_ABORTED
    );
    assert_eq!(
        resume_with(
            directory.join("missing.tsv").to_str().unwrap(),
            &demo_serial(),
            &mut destination,
            &plan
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
    ]))
    .unwrap();
    assert_eq!(execute(&options), EXIT_REFUSED);
    let missing = parse(&args(&["resume", "--confirm-serial", "X"])).unwrap();
    assert_eq!(execute(&missing), EXIT_USAGE);
    let _ = std::fs::remove_dir_all(&state.directory);
}
