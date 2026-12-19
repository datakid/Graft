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
    let directory = std::env::temp_dir().join("graft-third-device");
    let options = parse(&args(&[
        "run",
        "--confirm-serial",
        "DST-SYNTH-001",
        "--evidence",
        directory.to_str().unwrap(),
    ]))
    .unwrap();
    assert!(!graft_cli::evidence_on_target(&options));
}
