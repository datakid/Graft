use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use graft_core::journal::Phase;
use graft_core::policy::{Code, Finding, Severity};
use graft_core::verdict::Verdict;
use graft_engine::device::CancelToken;
use graft_engine::{Progress, ProgressSnapshot};
use graft_gui::session::{Session, SimulatedSession};
use graft_gui::state::{App, Confirmation, Finished, Screen, Survey};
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

fn survey() -> Survey {
    Survey {
        source: "source".to_string(),
        destination: "destination".to_string(),
        destination_serial: "DST-1".to_string(),
        plan: "plan".to_string(),
        findings: Vec::new(),
        allowed: true,
    }
}

fn at_confirmation(survey: Survey) -> App {
    let mut app = App::new(survey);
    for _ in 0..4 {
        app.next();
    }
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
    }
}

fn wait(worker: &Worker) -> Result<Finished, String> {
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
    let mut app = App::new(survey());
    let mut seen = vec![app.screen()];
    while app.can_next() {
        app.next();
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
    let mut app = App::new(refused);
    for _ in 0..10 {
        app.next();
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

#[test]
fn m_gui_02_the_session_refuses_warnings_nobody_accepted() {
    let scratch = Scratch::new("unaccepted");
    let session = SimulatedSession::new(scratch.0.clone());
    let serial = session.survey().expect("survey").destination_serial;
    let refused = session.run(
        &Confirmation {
            destroy: format!("ERASE {serial}"),
            serial,
            accepted_warnings: None,
        },
        &CancelToken::new(),
        &Progress::default(),
    );
    assert!(refused.expect_err("refusal").contains("--accept-warnings"));
}

#[test]
fn m_gui_02_going_back_forgets_what_was_typed() {
    let mut app = at_confirmation(survey());
    typed(&mut app);
    app.back();
    app.next();
    assert_eq!(app.screen(), Screen::Confirmation);
    assert_eq!(app.confirmation(), None);
}

#[test]
fn m_gui_03_no_success_before_verification_completes() {
    let mut app = App::new(survey());
    for _ in 0..4 {
        assert!(!app.is_success());
        assert_eq!(app.headline(), None);
        app.finish(Ok(finished(Verdict::Pass, 1, 1, 0)));
        assert_eq!(app.result(), None);
        app.next();
    }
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
    app.finish(Err("boom".to_string()));
    assert!(!app.is_success());
    assert_eq!(app.headline(), Some("STOPPED: the run ended with an error"));
}

#[test]
fn w19_the_simulated_run_goes_through_the_engine_and_is_not_a_pass() {
    let scratch = Scratch::new("run");
    let session = Arc::new(SimulatedSession::new(scratch.0.clone()));
    let mut app = App::new(session.survey().expect("survey"));
    for _ in 0..4 {
        app.next();
    }
    let serial = app.survey().destination_serial.clone();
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
    fn survey(&self) -> Result<Survey, String> {
        Ok(survey())
    }

    fn run(
        &self,
        _: &Confirmation,
        cancel: &CancelToken,
        _: &Progress,
    ) -> Result<Finished, String> {
        self.release
            .lock()
            .expect("lock")
            .recv()
            .map_err(|error| error.to_string())?;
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
    let serial = session.survey().expect("survey").destination_serial;
    let cancel = CancelToken::new();
    cancel.cancel();
    let result = session
        .run(
            &Confirmation {
                serial: serial.clone(),
                destroy: format!("ERASE {serial}"),
                accepted_warnings: Some(serial),
            },
            &cancel,
            &Progress::default(),
        )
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
