use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use graft_cli::{demo_source, Stop, EXIT_REFUSED};
use graft_core::journal::Phase;
use graft_core::policy::{Code, Finding, Severity};
use graft_core::verdict::Verdict;
use graft_engine::device::CancelToken;
use graft_engine::{Progress, ProgressSnapshot};
use graft_gui::request::{
    listing as list_disks, run_options, source_disk, survey_options, with_warnings,
};
use graft_gui::session::{default_session, Session, SimulatedSession};
use graft_gui::state::{App, Candidate, Choice, Confirmation, Finished, Listing, Screen, Survey};
use graft_gui::worker::Worker;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let path = std::env::temp_dir().join(format!("graft-gui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn listing() -> Listing {
    Listing {
        source: "source".to_string(),
        disks: vec![
            Candidate {
                contents: Vec::new(),
                index: 1,
                text: "first".to_string(),
            },
            Candidate {
                contents: Vec::new(),
                index: 2,
                text: "second".to_string(),
            },
        ],
    }
}

fn survey() -> Survey {
    Survey {
        notice: None,
        choice: Choice {
            destination: 1,
            evidence: None,
        },
        seed: "seed".to_string(),
        destination: "destination".to_string(),
        destination_serial: "DST-1".to_string(),
        plan: "plan".to_string(),
        findings: Vec::new(),
        allowed: true,
    }
}

fn surveyed(survey: Survey) -> App {
    let mut app = App::new(true, Ok(listing()));
    app.advance();
    app.choose(1);
    assert_eq!(app.advance(), Some(survey.choice.clone()));
    app.surveyed(Ok(survey));
    app
}

fn at_confirmation(survey: Survey) -> App {
    let mut app = surveyed(survey);
    app.advance();
    app.advance();
    assert_eq!(app.screen(), Screen::Confirmation);
    app
}

fn typed(app: &mut App) {
    app.typed_serial = "DST-1".to_string();
    app.typed_destroy = "ERASE DST-1".to_string();
}

fn finished(verdict: Verdict, total: u64, verified: u64, mismatches: usize) -> Finished {
    Finished {
        verdict,
        segments_total: total,
        segments_verified: verified,
        mismatches,
        report: String::new(),
        evidence: None,
        stopped: None,
        warnings: Vec::new(),
    }
}

fn wait(worker: &Worker) -> Result<Finished, Stop> {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if let Some(result) = worker.poll() {
            return result;
        }
        assert!(Instant::now() < deadline, "the worker never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn m_gui_01_screens_appear_in_the_required_order() {
    let mut app = App::new(true, Ok(listing()));
    let mut seen = vec![app.screen()];
    app.advance();
    seen.push(app.screen());
    app.choose(1);
    app.advance();
    app.surveyed(Ok(survey()));
    seen.push(app.screen());
    while app.can_next() {
        app.advance();
        seen.push(app.screen());
    }
    typed(&mut app);
    assert!(app.start().is_some());
    seen.push(app.screen());
    app.finish(Ok(finished(Verdict::Incomplete, 1, 1, 0)));
    seen.push(app.screen());
    assert_eq!(seen, Screen::ORDER.to_vec());
    assert!(!app.can_next());
    assert!(!app.can_back());
}

#[test]
fn m_gui_01_a_refusal_stops_at_the_checks_screen() {
    let mut refused = survey();
    refused.allowed = false;
    refused.findings.push(Finding::new(Code::R18));
    let mut app = surveyed(refused);
    for _ in 0..10 {
        app.advance();
    }
    assert_eq!(app.screen(), Screen::Refusals);
    typed(&mut app);
    assert!(app.start().is_none());
    assert_eq!(app.screen(), Screen::Refusals);
}

#[test]
fn m_gui_02_only_the_typed_serial_confirms() {
    for (serial, destroy) in [
        ("", ""),
        ("DST-1", ""),
        ("", "ERASE DST-1"),
        ("dst-1", "ERASE DST-1"),
        ("DST-1 ", "ERASE DST-1"),
        ("DST-1", "ERASE DST-2"),
        ("DST-1", "erase DST-1"),
        ("DST-2", "ERASE DST-2"),
    ] {
        let mut app = at_confirmation(survey());
        app.typed_serial = serial.to_string();
        app.typed_destroy = destroy.to_string();
        assert_eq!(app.start(), None, "{serial:?} {destroy:?}");
        assert_eq!(app.screen(), Screen::Confirmation);
    }
    let mut app = at_confirmation(survey());
    typed(&mut app);
    assert_eq!(
        app.start(),
        Some(Confirmation {
            choice: survey().choice,
            seed: "seed".to_string(),
            serial: "DST-1".to_string(),
            destroy: "ERASE DST-1".to_string(),
            accepted_warnings: None,
        })
    );
}

#[test]
fn m_gui_02_warnings_need_the_serial_typed_again() {
    let mut warned = survey();
    let mut warning = Finding::new(Code::R01);
    warning.severity = Severity::Warning;
    warned.findings.push(warning);
    let mut app = at_confirmation(warned);
    typed(&mut app);
    assert_eq!(app.start(), None);
    app.typed_warnings = "yes".to_string();
    assert_eq!(app.start(), None);
    app.typed_warnings = "DST-1".to_string();
    let confirmation = app.start().expect("confirmed");
    assert_eq!(confirmation.accepted_warnings.as_deref(), Some("DST-1"));
}

#[test]
fn m_gui_02_a_disk_without_a_serial_is_never_confirmed() {
    let mut blank = survey();
    blank.destination_serial = String::new();
    let mut app = at_confirmation(blank);
    app.typed_destroy = "ERASE ".to_string();
    assert_eq!(app.start(), None);
}

fn simulated_confirmation(session: &SimulatedSession) -> Confirmation {
    simulated_survey(session).1
}

fn simulated_survey(session: &SimulatedSession) -> (Survey, Confirmation) {
    let disks = session.disks().expect("disks").disks;
    assert_eq!(disks.len(), 1);
    let choice = Choice {
        destination: disks[0].index,
        evidence: None,
    };
    let survey = session.survey(&choice).expect("survey");
    let serial = survey.destination_serial.clone();
    let confirmation = Confirmation {
        choice,
        seed: survey.seed.clone(),
        destroy: format!("ERASE {serial}"),
        accepted_warnings: Some(serial.clone()),
        serial,
    };
    (survey, confirmation)
}

#[test]
fn m_gui_02_the_session_refuses_warnings_nobody_accepted() {
    let scratch = Scratch::new("unaccepted");
    let session = SimulatedSession::new(scratch.0.clone());
    let mut confirmation = simulated_confirmation(&session);
    confirmation.accepted_warnings = None;
    let refused = session.run(&confirmation, &CancelToken::new(), &Progress::default());
    let stop = refused.expect_err("refusal");
    assert_eq!(stop.code, EXIT_REFUSED);
    assert!(
        stop.message.contains("--accept-warnings"),
        "{}",
        stop.message
    );
}

#[test]
fn m_gui_02_going_back_forgets_what_was_typed() {
    let mut app = at_confirmation(survey());
    typed(&mut app);
    app.back();
    app.advance();
    assert_eq!(app.screen(), Screen::Confirmation);
    assert_eq!(app.confirmation(), None);
}

#[test]
fn m_gui_03_no_success_before_verification_completes() {
    let mut app = App::new(true, Ok(listing()));
    for _ in 0..4 {
        assert!(!app.is_success());
        assert_eq!(app.headline(), None);
        app.finish(Ok(finished(Verdict::Pass, 1, 1, 0)));
        assert_eq!(app.result(), None);
        app.choose(1);
        if app.advance().is_some() {
            app.surveyed(Ok(survey()));
        }
    }
    assert_eq!(app.screen(), Screen::Confirmation);
    typed(&mut app);
    assert!(app.start().is_some());
    assert!(!app.is_success());
    assert_eq!(app.headline(), None);
}

#[test]
fn m_gui_03_only_a_verified_pass_reads_as_success() {
    let cases = [
        (finished(Verdict::Pass, 4, 4, 0), true),
        (finished(Verdict::Pass, 4, 3, 0), false),
        (finished(Verdict::Pass, 4, 4, 1), false),
        (finished(Verdict::Pass, 0, 0, 0), false),
        (finished(Verdict::Incomplete, 4, 4, 0), false),
        (finished(Verdict::Fail, 4, 4, 1), false),
        (finished(Verdict::Aborted, 4, 0, 0), false),
        (finished(Verdict::Refused, 4, 0, 0), false),
    ];
    for (result, success) in cases {
        let mut app = at_confirmation(survey());
        typed(&mut app);
        assert!(app.start().is_some());
        app.finish(Ok(result.clone()));
        assert_eq!(app.is_success(), success, "{result:?}");
        let headline = app.headline().expect("headline");
        assert_eq!(headline.starts_with("PASS"), success, "{headline}");
    }
    let mut app = at_confirmation(survey());
    typed(&mut app);
    assert!(app.start().is_some());
    app.finish(Err(Stop::aborted("boom")));
    assert!(!app.is_success());
    assert_eq!(app.headline(), Some("STOPPED: the run ended with an error"));
    let mut app = at_confirmation(survey());
    typed(&mut app);
    assert!(app.start().is_some());
    app.finish(Err(Stop::refused("no")));
    assert!(!app.is_success());
    assert_eq!(app.headline(), Some("REFUSED: the run was not allowed"));
}

#[test]
fn w19_the_simulated_run_goes_through_the_engine_and_is_not_a_pass() {
    let scratch = Scratch::new("run");
    let session = Arc::new(SimulatedSession::new(scratch.0.clone()));
    let mut app = App::new(true, session.disks());
    app.advance();
    app.choose(app.listing().disks[0].index);
    let choice = app.advance().expect("a survey is wanted");
    app.surveyed(session.survey(&choice));
    app.advance();
    app.advance();
    let serial = app.survey().expect("survey").destination_serial.clone();
    app.typed_serial = serial.clone();
    app.typed_destroy = format!("ERASE {serial}");
    app.typed_warnings = serial;
    let confirmation = app.start().expect("confirmed");
    let woken = Arc::new(AtomicBool::new(false));
    let flag = woken.clone();
    let worker = Worker::start(session, confirmation, move || {
        flag.store(true, Ordering::SeqCst)
    });
    let result = wait(&worker).expect("run");
    assert_eq!(result.verdict, Verdict::Incomplete, "{}", result.report);
    assert!(result.segments_total > 0);
    assert_eq!(result.segments_verified, result.segments_total);
    let published = worker.progress();
    assert!(published.total_bytes > 0);
    assert_eq!(published.written_bytes, published.total_bytes);
    assert_eq!(published.verified_bytes, published.total_bytes);
    let evidence = result.evidence.clone().expect("evidence");
    assert!(std::path::Path::new(&evidence)
        .join("verdict.txt")
        .is_file());
    app.finish(Ok(result));
    assert!(!app.is_success());
    let deadline = Instant::now() + Duration::from_secs(5);
    while !woken.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(woken.load(Ordering::SeqCst));
}

struct Held {
    release: Mutex<Receiver<()>>,
}

impl Session for Held {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(listing())
    }

    fn survey(&self, _: &Choice) -> Result<Survey, Stop> {
        Ok(survey())
    }

    fn run(&self, _: &Confirmation, cancel: &CancelToken, _: &Progress) -> Result<Finished, Stop> {
        self.release
            .lock()
            .expect("lock")
            .recv()
            .map_err(|error| Stop::aborted(error.to_string()))?;
        let verdict = if cancel.is_cancelled() {
            Verdict::Aborted
        } else {
            Verdict::Incomplete
        };
        Ok(finished(verdict, 1, 0, 0))
    }
}

fn confirmation() -> Confirmation {
    Confirmation {
        choice: survey().choice,
        seed: survey().seed,
        serial: "DST-1".to_string(),
        destroy: "ERASE DST-1".to_string(),
        accepted_warnings: None,
    }
}

#[test]
fn w19_starting_and_polling_do_not_wait_for_the_run_and_cancel_reaches_it() {
    let (release, held) = channel();
    let session = Arc::new(Held {
        release: Mutex::new(held),
    });
    let worker = Worker::start(session, confirmation(), || {});
    assert_eq!(worker.poll(), None);
    worker.cancel();
    release.send(()).expect("release");
    assert_eq!(wait(&worker).expect("run").verdict, Verdict::Aborted);
}

#[test]
fn w19_a_run_that_dies_is_reported_as_stopped() {
    let (release, held) = channel::<()>();
    drop(release);
    let session = Arc::new(Held {
        release: Mutex::new(held),
    });
    let worker = Worker::start(session, confirmation(), || {});
    assert!(wait(&worker).is_err());
}

#[test]
fn w19_a_cancelled_simulated_run_ends_aborted() {
    let scratch = Scratch::new("cancel");
    let session = SimulatedSession::new(scratch.0.clone());
    let confirmation = simulated_confirmation(&session);
    let cancel = CancelToken::new();
    cancel.cancel();
    let result = session
        .run(&confirmation, &cancel, &Progress::default())
        .expect("run");
    assert_eq!(result.verdict, Verdict::Aborted, "{}", result.report);
    assert_eq!(result.segments_verified, 0);
}

fn snapshot(phase: Phase, written: u64, verified: u64) -> ProgressSnapshot {
    ProgressSnapshot {
        phase,
        total_bytes: 100,
        written_bytes: written,
        verified_bytes: verified,
    }
}

#[test]
fn w19_progress_counts_both_passes_and_only_while_running() {
    let mut app = at_confirmation(survey());
    app.update_progress(snapshot(Phase::Copy, 50, 0));
    assert_eq!(app.progress(), None);
    typed(&mut app);
    assert!(app.start().is_some());
    assert_eq!(app.fraction(), 0.0);
    for (value, fraction, activity) in [
        (
            snapshot(Phase::PartitionTable, 0, 0),
            0.0,
            "Writing the partition table",
        ),
        (snapshot(Phase::Copy, 50, 0), 0.25, "Copying"),
        (snapshot(Phase::Verify, 100, 50), 0.75, "Verifying the copy"),
        (snapshot(Phase::Report, 100, 100), 1.0, "Writing the report"),
        (snapshot(Phase::Report, 500, 500), 1.0, "Writing the report"),
    ] {
        app.update_progress(value);
        assert_eq!(app.fraction(), fraction);
        assert_eq!(app.activity(), activity);
        assert!(!app.is_success());
        assert_eq!(app.headline(), None);
    }
}

fn real_choice(folder: &str) -> Option<Choice> {
    let mut app = App::new(false, Ok(listing()));
    app.advance();
    app.choose(2);
    app.evidence_folder = folder.to_string();
    app.choice()
}

#[test]
fn m_gui_02_no_disk_is_chosen_until_the_operator_chooses_one() {
    let mut app = App::new(true, Ok(listing()));
    app.choose(1);
    assert_eq!(app.chosen(), None);
    app.advance();
    assert_eq!(app.chosen(), None);
    assert!(!app.can_next());
    assert_eq!(app.advance(), None);
    assert!(!app.is_surveying());
    app.choose(7);
    assert_eq!(app.chosen(), None);
    app.choose(2);
    assert_eq!(
        app.advance(),
        Some(Choice {
            destination: 2,
            evidence: None,
        })
    );
    assert!(app.is_surveying());
    assert!(!app.can_next() && !app.can_back());
    app.choose(1);
    assert_eq!(app.chosen(), Some(2));
}

#[test]
fn m_gui_02_a_real_run_needs_a_full_path_for_the_records() {
    for folder in ["", "   ", "records", "./records"] {
        assert_eq!(real_choice(folder), None, "{folder:?}");
    }
    let full = std::env::temp_dir().display().to_string();
    assert_eq!(
        real_choice(&format!("  {full}  ")),
        Some(Choice {
            destination: 2,
            evidence: Some(full.trim().to_string()),
        })
    );
}

#[test]
fn m_gui_01_a_failed_check_stays_on_the_destination_with_the_reason() {
    let mut app = App::new(true, Ok(listing()));
    app.advance();
    app.choose(1);
    app.advance();
    app.surveyed(Err(Stop::refused("refused: no")));
    assert_eq!(app.screen(), Screen::Destination);
    assert_eq!(app.problem(), Some("refused: no"));
    assert!(app.survey().is_none());
    assert!(app.can_next() && app.can_back());
    app.surveyed(Ok(survey()));
    assert_eq!(app.screen(), Screen::Destination);
}

#[test]
fn m_gui_01_going_back_from_the_plan_drops_the_old_checks() {
    let mut app = surveyed(survey());
    app.back();
    assert_eq!(app.screen(), Screen::Destination);
    assert!(app.survey().is_none());
    app.choose(2);
    assert_eq!(app.advance().map(|choice| choice.destination), Some(2));
}

#[test]
fn m_gui_01_a_machine_that_cannot_be_read_offers_nothing() {
    let mut app = App::new(false, Err(Stop::refused("refused: not an administrator")));
    assert_eq!(app.problem(), Some("refused: not an administrator"));
    assert!(!app.can_next());
    assert_eq!(app.advance(), None);
    assert_eq!(app.screen(), Screen::Source);
}

#[test]
fn m_gui_02_the_source_disk_is_never_offered_as_a_destination() {
    let source = demo_source();
    let mut other = source.disk.clone();
    other.index = 3;
    other.system_flag = false;
    let listed = list_disks(&source, &[other, source.disk.clone()]);
    let indexes: Vec<u32> = listed.disks.iter().map(|disk| disk.index).collect();
    assert_eq!(indexes, [3]);
    let mut system = source.disk.clone();
    system.index = 5;
    system.system_flag = true;
    let mut plain = system.clone();
    plain.index = 4;
    plain.system_flag = false;
    let disks = [plain, system];
    assert_eq!(source_disk(None, &disks), Ok(5));
    assert_eq!(source_disk(Some(4), &disks), Ok(4));
    assert!(source_disk(None, &disks[..1]).is_err());
}

#[test]
fn m_gui_02_the_run_is_built_from_what_was_shown_and_typed() {
    let choice = Choice {
        destination: 2,
        evidence: Some("/records".to_string()),
    };
    let shown = survey_options(None, &choice, "abc");
    assert_eq!(shown.accept_warnings, None);
    assert_eq!(shown.confirm_destroy, None);
    let confirmation = Confirmation {
        choice,
        seed: "abc".to_string(),
        serial: "DST-9".to_string(),
        destroy: "ERASE DST-9".to_string(),
        accepted_warnings: Some("DST-9".to_string()),
    };
    let run = run_options(None, &confirmation);
    assert_eq!(run.command, "run");
    assert_eq!(run.destination, Some(2));
    assert_eq!(run.source, None);
    assert_eq!(run.evidence, shown.evidence);
    assert_eq!(run.seed, shown.seed);
    assert_eq!(run.confirm_serial.as_deref(), Some("DST-9"));
    assert_eq!(run.confirm_destroy.as_deref(), Some("ERASE DST-9"));
    assert_eq!(run.accept_warnings.as_deref(), Some("DST-9"));
}

#[test]
fn m_gui_01_the_plan_shown_is_the_plan_run() {
    let scratch = Scratch::new("same-plan");
    let session = SimulatedSession::new(scratch.0.clone());
    let (shown, confirmation) = simulated_survey(&session);
    let other = session.survey(&confirmation.choice).expect("survey");
    assert_ne!(other.seed, shown.seed);
    assert_ne!(other.plan, shown.plan);
    let result = session
        .run(&confirmation, &CancelToken::new(), &Progress::default())
        .expect("run");
    let evidence = result.evidence.expect("evidence");
    let written = std::fs::read_to_string(std::path::Path::new(&evidence).join("plan.txt"))
        .expect("plan.txt");
    assert_eq!(written.trim(), shown.plan.trim());
}

struct Stubborn {
    finished: Arc<AtomicBool>,
}

impl Session for Stubborn {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(listing())
    }

    fn survey(&self, _: &Choice) -> Result<Survey, Stop> {
        Ok(survey())
    }

    fn run(&self, _: &Confirmation, cancel: &CancelToken, _: &Progress) -> Result<Finished, Stop> {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !cancel.is_cancelled() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(cancel.is_cancelled());
        std::thread::sleep(Duration::from_millis(100));
        self.finished.store(true, Ordering::SeqCst);
        Err(Stop::aborted("cancelled"))
    }
}

#[test]
fn u_gui_dropping_the_window_cancels_and_waits_for_the_run() {
    let done = Arc::new(AtomicBool::new(false));
    let session = Arc::new(Stubborn {
        finished: done.clone(),
    });
    let worker = Worker::start(session, confirmation(), || {});
    drop(worker);
    assert!(done.load(Ordering::SeqCst));
}

#[test]
fn u_gui_windows_never_gets_the_simulation() {
    let session = default_session().expect("a session");
    assert_eq!(session.is_simulation(), !cfg!(windows));
}

#[cfg(windows)]
#[test]
fn u_gui_the_real_session_lists_this_machine_without_its_own_disk() {
    let session = default_session().expect("a session");
    let listed = session.disks().expect("this machine");
    assert!(listed.source.contains("source"), "{}", listed.source);
    let system = graft_winf::enumerate_disk_facts()
        .expect("disks")
        .into_iter()
        .find(|disk| disk.system_flag)
        .expect("a system disk");
    assert!(listed.disks.iter().all(|disk| disk.index != system.index));
}

#[test]
fn u_gui_no_release_build_reads_a_virtual_disk_as_the_machine() {
    assert!(!include_str!("../Cargo.toml").contains("live-vhd"));
}

#[test]
fn u_gui_the_practice_disks_own_no_drive_letter_of_this_computer() {
    let session = SimulatedSession::new(std::env::temp_dir());
    let destination = session.disks().expect("disks").disks[0].index;
    let survey = session
        .survey(&Choice {
            destination,
            evidence: Some("C:\\Users\\practice".to_string()),
        })
        .expect("survey");
    assert!(survey.allowed, "{:?}", survey.findings);
}

#[test]
fn w37_warnings_from_a_run_reach_the_result() {
    let lines = vec![
        "the snapshot was not released: busy".to_string(),
        "automatic mounting was not turned back on".to_string(),
    ];
    let done = with_warnings(Ok(finished(Verdict::Pass, 1, 1, 0)), lines.clone())
        .unwrap_or_else(|stop| panic!("{}", stop.message));
    assert_eq!(done.warnings, lines);
    let stop = Stop::refused("the resume stopped (exit 2)".to_string());
    let said = vec![
        "the resume stopped (exit 2)".to_string(),
        "resume refused: run lock left by dead process 7".to_string(),
    ];
    let stop = with_warnings(Err(stop), said).expect_err("still stopped");
    assert_eq!(
        stop.message,
        "the resume stopped (exit 2)\nresume refused: run lock left by dead process 7"
    );
}

#[test]
fn w37_what_the_command_line_says_is_kept_for_the_window() {
    graft_cli::warn("w37 one");
    graft_cli::warn("w37 two");
    let kept = graft_cli::take_warnings();
    assert!(
        kept.ends_with(&["w37 one".to_string(), "w37 two".to_string()]),
        "{kept:?}"
    );
    assert!(!graft_cli::take_warnings().contains(&"w37 one".to_string()));
}

#[test]
fn w37_what_was_said_during_the_checks_joins_the_notice_once() {
    let lines = vec!["turned back on".to_string(), "off now".to_string()];
    let mut checked = survey();
    checked.notice = Some("off now".to_string());
    assert_eq!(
        checked.noting(lines).notice.as_deref(),
        Some("turned back on\noff now")
    );
    let mut checked = survey();
    checked.notice = Some("off now".to_string());
    assert_eq!(
        checked.noting(Vec::new()).notice.as_deref(),
        Some("off now")
    );
    assert_eq!(survey().noting(Vec::new()).notice, None);
}
