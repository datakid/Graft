use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Shape};
use graft_cli::{demo_destination, demo_source, Stop};
use graft_core::facts::{DiskFacts, PartitionStyle, VolumeFacts};
use graft_core::journal::{Journal, Phase};
use graft_core::layout::build_plan;
use graft_core::verdict::{Mismatch, RunOutcome, Verdict};
use graft_engine::device::CancelToken;
use graft_engine::runner::RunReport;
use graft_engine::{Progress, ProgressSnapshot};
use graft_gui::fonts::system_fonts;
use graft_gui::request::listing;
use graft_gui::session::{Session, SimulatedSession};
use graft_gui::shell::Shell;
use graft_gui::state::{Candidate, Choice, Confirmation, Finished, Listing, Screen, Survey};
use graft_gui::view::{palette, Action, EVIDENCE_LABEL, REAL_DISKS_BANNER, SIMULATION_BANNER};

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(system_fonts().expect("system fonts"));
    ctx
}

fn collect(shape: &Shape, out: &mut Vec<(String, Color32)>) {
    match shape {
        Shape::Text(text) => {
            let colour = text
                .galley
                .job
                .sections
                .first()
                .map_or(Color32::TRANSPARENT, |section| section.format.color);
            out.push((text.galley.text().to_string(), colour));
        }
        Shape::Vec(shapes) => {
            for inner in shapes {
                collect(inner, out);
            }
        }
        _ => {}
    }
}

fn draw(ctx: &egui::Context, shell: &mut Shell) -> Vec<(String, Color32)> {
    let mut texts = Vec::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(820.0, 2000.0),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| shell.frame(ctx));
        texts.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut texts);
        }
    }
    texts
}

fn contains(texts: &[(String, Color32)], needle: &str) -> bool {
    texts.iter().any(|(text, _)| text.contains(needle))
}

fn shell(name: &str) -> (Shell, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("graft-gui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let session = Arc::new(SimulatedSession::new(root.clone()));
    (Shell::new(session), root)
}

fn settle_survey(shell: &mut Shell) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while shell.app().is_surveying() {
        assert!(Instant::now() < deadline, "the checks never finished");
        std::thread::sleep(Duration::from_millis(5));
        shell.poll();
    }
}

fn forward(shell: &mut Shell, ctx: &egui::Context) {
    if shell.app().screen() == Screen::Destination {
        let first = shell.app().listing().disks[0].index;
        shell.app().choose(first);
    }
    shell.act(Action::Next, ctx);
    settle_survey(shell);
}

#[test]
fn m_gui_01_each_screen_is_drawn_in_order_and_says_it_is_a_simulation() {
    let ctx = context();
    let (mut shell, root) = shell("view-order");
    let headings = [
        "Source disk (copied from)",
        "Destination disk (will be erased)",
        "Planned layout of the destination",
        "Checks",
        "Everything on the destination disk will be erased",
    ];
    for (index, heading) in headings.iter().enumerate() {
        assert_eq!(shell.app().screen(), Screen::ORDER[index]);
        let texts = draw(&ctx, &mut shell);
        assert!(contains(&texts, heading), "{heading}: {texts:?}");
        assert!(contains(&texts, SIMULATION_BANNER));
        assert!(!contains(&texts, "PASS"));
        forward(&mut shell, &ctx);
    }
    assert_eq!(shell.app().screen(), Screen::Confirmation);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn m_gui_03_the_drawn_result_of_a_simulated_run_is_not_shown_as_success() {
    let ctx = context();
    let (mut shell, root) = shell("view-run");
    for _ in 0..4 {
        forward(&mut shell, &ctx);
    }
    let serial = shell
        .app()
        .survey()
        .expect("survey")
        .destination_serial
        .clone();
    shell.app().typed_serial = serial.clone();
    shell.app().typed_destroy = format!("ERASE {serial}");
    shell.app().typed_warnings = serial;
    shell.act(Action::Start, &ctx);
    assert_eq!(shell.app().screen(), Screen::Progress);
    let deadline = Instant::now() + Duration::from_secs(120);
    while shell.app().screen() == Screen::Progress {
        assert!(Instant::now() < deadline, "the run never finished");
        std::thread::sleep(Duration::from_millis(20));
        shell.poll();
    }
    let texts = draw(&ctx, &mut shell);
    let (headline, colour) = texts
        .iter()
        .find(|(text, _)| text.starts_with("INCOMPLETE"))
        .expect("headline");
    assert_eq!(headline, "INCOMPLETE: not proven, keep the source disk");
    assert!(colour.r() > colour.g(), "{colour:?}");
    assert!(!contains(&texts, "PASS"));
    let _ = std::fs::remove_dir_all(root);
}

struct Held {
    release: Mutex<Receiver<()>>,
    simulation: bool,
}

fn held_survey(choice: &Choice) -> Survey {
    Survey {
        choice: choice.clone(),
        seed: "seed".to_string(),
        destination: "destination".to_string(),
        destination_serial: "DST-1".to_string(),
        plan: "plan".to_string(),
        findings: Vec::new(),
        allowed: true,
        notice: None,
    }
}

fn held_listing() -> Listing {
    Listing {
        source: "source".to_string(),
        disks: vec![Candidate {
            contents: Vec::new(),
            index: 1,
            text: "disk one".to_string(),
        }],
    }
}

impl Session for Held {
    fn is_simulation(&self) -> bool {
        self.simulation
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(held_listing())
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        if !self.simulation {
            self.release
                .lock()
                .expect("lock")
                .recv()
                .map_err(|error| Stop::aborted(error.to_string()))?;
        }
        Ok(held_survey(choice))
    }

    fn run(&self, _: &Confirmation, _: &CancelToken, _: &Progress) -> Result<Finished, Stop> {
        self.release
            .lock()
            .expect("lock")
            .recv()
            .map_err(|error| Stop::aborted(error.to_string()))?;
        Err(Stop::aborted("released"))
    }
}

#[test]
fn w19_closing_the_window_during_a_run_cancels_and_keeps_it_open() {
    let ctx = context();
    let (release, held) = channel();
    let session = Arc::new(Held {
        release: Mutex::new(held),
        simulation: true,
    });
    let mut shell = Shell::new(session);
    for _ in 0..4 {
        forward(&mut shell, &ctx);
    }
    shell.app().typed_serial = "DST-1".to_string();
    shell.app().typed_destroy = "ERASE DST-1".to_string();
    shell.act(Action::Start, &ctx);
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    let output = ctx.run(input, |ctx| shell.frame(ctx));
    let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(
        commands.contains(&egui::ViewportCommand::CancelClose),
        "{commands:?}"
    );
    assert!(shell.app().cancel_requested());
    let texts = draw(&ctx, &mut shell);
    assert!(contains(&texts, "Preparing"), "{texts:?}");
    assert!(contains(&texts, "Cancel requested"), "{texts:?}");
    assert!(!contains(&texts, "PASS"));
    release.send(()).expect("release");
}

#[test]
fn m_gui_02_the_real_disk_screen_says_so_and_checks_off_the_window_thread() {
    let ctx = context();
    let (release, held) = channel();
    let session = Arc::new(Held {
        release: Mutex::new(held),
        simulation: false,
    });
    let mut shell = Shell::new(session);
    let texts = draw(&ctx, &mut shell);
    assert!(contains(&texts, REAL_DISKS_BANNER), "{texts:?}");
    assert!(!contains(&texts, SIMULATION_BANNER));
    shell.act(Action::Next, &ctx);
    let texts = draw(&ctx, &mut shell);
    assert!(contains(&texts, "disk one"), "{texts:?}");
    assert!(contains(&texts, EVIDENCE_LABEL), "{texts:?}");
    shell.app().choose(1);
    shell.app().evidence_folder = std::env::temp_dir().display().to_string();
    shell.act(Action::Next, &ctx);
    assert!(shell.app().is_surveying());
    let texts = draw(&ctx, &mut shell);
    assert!(contains(&texts, "Reading the disks"), "{texts:?}");
    assert_eq!(shell.app().screen(), Screen::Destination);
    release.send(()).expect("release");
    settle_survey(&mut shell);
    assert_eq!(shell.app().screen(), Screen::Plan);
}

struct FailedThenStopped;

fn failed_then_stopped() -> RunReport {
    let plan = build_plan(&demo_source(), &demo_destination(), &[7u8; 32]).expect("a plan");
    let outcome = RunOutcome {
        segments_total: 3,
        segments_verified: 2,
        mismatches: vec![Mismatch {
            partition: 0,
            offset: 0,
            len: 512,
            source_digest: "a".to_string(),
            destination_digest: "b".to_string(),
        }],
        ..RunOutcome::default()
    };
    RunReport {
        stopped: Some("read of the destination failed at byte 4096".to_string()),
        verdict: Verdict::Fail,
        outcome,
        plan,
        evidence_root: None,
        journal: Journal::default(),
    }
}

impl Session for FailedThenStopped {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(held_listing())
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        Ok(held_survey(choice))
    }

    fn run(&self, _: &Confirmation, _: &CancelToken, _: &Progress) -> Result<Finished, Stop> {
        Ok(Finished::from_report(&failed_then_stopped()))
    }
}

#[test]
fn w24_a_failed_run_that_stopped_early_shows_the_verdict_and_why() {
    let ctx = context();
    let mut shell = Shell::new(Arc::new(FailedThenStopped));
    for _ in 0..4 {
        forward(&mut shell, &ctx);
    }
    shell.app().typed_serial = "DST-1".to_string();
    shell.app().typed_destroy = "ERASE DST-1".to_string();
    shell.act(Action::Start, &ctx);
    let deadline = Instant::now() + Duration::from_secs(60);
    while shell.app().result().is_none() {
        assert!(Instant::now() < deadline, "the run never finished");
        std::thread::sleep(Duration::from_millis(5));
        shell.poll();
    }
    let texts = draw(&ctx, &mut shell);
    assert!(
        contains(&texts, "FAIL: do not use the destination disk"),
        "{texts:?}"
    );
    assert!(
        contains(
            &texts,
            "Stopped early: read of the destination failed at byte 4096"
        ),
        "{texts:?}"
    );
}

struct AutomountOff;

impl Session for AutomountOff {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(held_listing())
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        held_survey(choice).with_automount(Ok::<bool, String>(false))
    }

    fn run(&self, _: &Confirmation, _: &CancelToken, _: &Progress) -> Result<Finished, Stop> {
        Err(Stop::refused("not run in this test".to_string()))
    }
}

#[test]
fn w26_the_checks_screen_warns_that_automounting_is_off() {
    let ctx = context();
    let mut shell = Shell::new(Arc::new(AutomountOff));
    for _ in 0..3 {
        forward(&mut shell, &ctx);
    }
    assert_eq!(shell.app().screen(), Screen::Refusals);
    let texts = draw(&ctx, &mut shell);
    assert!(contains(&texts, "automounting is off"), "{texts:?}");
    assert!(contains(&texts, "mountvol /E"), "{texts:?}");
    assert!(!contains(&texts, "No problems found."), "{texts:?}");
}

#[test]
fn w26_automounting_on_adds_no_warning_and_an_unknown_state_is_refused() {
    let choice = Choice {
        destination: 1,
        evidence: None,
    };
    let on = held_survey(&choice)
        .with_automount(Ok::<bool, String>(true))
        .expect("automounting on");
    assert_eq!(on.notice, None);
    let unknown = held_survey(&choice).with_automount(Err("access denied".to_string()));
    let stop = unknown.expect_err("an unknown state is refused");
    assert!(stop.message.contains("access denied"), "{}", stop.message);
}

struct Disks(Vec<DiskFacts>);

impl Session for Disks {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(listing(&demo_source(), &self.0))
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        Ok(held_survey(choice))
    }

    fn run(&self, _: &Confirmation, _: &CancelToken, _: &Progress) -> Result<Finished, Stop> {
        Err(Stop::refused("not run in this test".to_string()))
    }
}

fn volume(mount_point: Option<&str>, label: &str, fs: &str, offset: u64, len: u64) -> VolumeFacts {
    VolumeFacts {
        guid_path: format!("volume-{offset}"),
        mount_point: mount_point.map(str::to_string),
        label: label.to_string(),
        fs: fs.to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        disk_index: 1,
        offset_bytes: offset,
        len_bytes: len,
    }
}

fn destination_screen(volumes: Vec<VolumeFacts>) -> Vec<(String, Color32)> {
    destination_screen_of(PartitionStyle::Gpt, volumes)
}

fn destination_screen_of(
    style: PartitionStyle,
    volumes: Vec<VolumeFacts>,
) -> Vec<(String, Color32)> {
    let ctx = context();
    let mut disk = demo_destination();
    disk.partition_style = style;
    disk.volumes = volumes;
    let mut shell = Shell::new(Arc::new(Disks(vec![disk])));
    forward(&mut shell, &ctx);
    assert_eq!(shell.app().screen(), Screen::Destination);
    assert_eq!(shell.app().chosen(), None);
    draw(&ctx, &mut shell)
}

#[test]
fn w28_each_volume_of_a_candidate_is_listed_with_or_without_a_letter() {
    let texts = destination_screen(vec![
        volume(None, "", "", 900_000_000_000, 650_000_000),
        volume(Some("E:\\"), "Photos", "NTFS", 1_048_576, 500_000_000_000),
    ]);
    let at = |needle: &str| texts.iter().position(|(text, _)| text == needle);
    let first = at("E: · Photos · NTFS · 500 GB");
    let second = at("no letter · no label · unknown file system · 650 MB");
    assert!(first.is_some() && second.is_some(), "{texts:?}");
    assert!(first < second, "disk order: {texts:?}");
    assert!(!contains(&texts, "no volumes Windows can see"), "{texts:?}");
}

#[test]
fn w28_an_empty_candidate_says_it_has_no_volumes() {
    let texts = destination_screen(Vec::new());
    assert!(
        contains(&texts, "no volumes Windows can see; it may still hold data"),
        "{texts:?}"
    );
}

#[test]
fn w32_a_candidate_without_a_partition_table_says_so() {
    let texts = destination_screen_of(PartitionStyle::Unknown, Vec::new());
    assert!(
        contains(
            &texts,
            "no partition table Windows can read; it may still hold data"
        ),
        "{texts:?}"
    );
    assert!(!contains(&texts, "no volumes Windows can see"), "{texts:?}");
}

#[test]
fn w32_a_candidate_with_a_table_is_not_said_to_lack_one() {
    for style in [PartitionStyle::Gpt, PartitionStyle::Mbr] {
        let texts = destination_screen_of(style, Vec::new());
        assert!(
            contains(&texts, "no volumes Windows can see; it may still hold data"),
            "{texts:?}"
        );
        assert!(
            !contains(
                &texts,
                "no partition table Windows can read; it may still hold data"
            ),
            "{texts:?}"
        );
    }
}

fn running() -> (Shell, egui::Context) {
    let ctx = context();
    let mut shell = Shell::new(Arc::new(FailedThenStopped));
    for _ in 0..4 {
        forward(&mut shell, &ctx);
    }
    shell.app().typed_serial = "DST-1".to_string();
    shell.app().typed_destroy = "ERASE DST-1".to_string();
    assert!(shell.app().start().is_some());
    (shell, ctx)
}

fn at(shell: &mut Shell, seconds: u64, phase: Phase, written: u64, verified: u64) {
    shell.app().tick(Duration::from_secs(seconds));
    shell.app().update_progress(ProgressSnapshot {
        phase,
        total_bytes: 1000,
        written_bytes: written,
        verified_bytes: verified,
    });
}

#[test]
fn w29_elapsed_time_shows_at_once_and_an_estimate_only_with_enough_to_base_it_on() {
    let (mut shell, ctx) = running();
    at(&mut shell, 100, Phase::Copy, 0, 0);
    at(&mut shell, 109, Phase::Copy, 500, 0);
    assert_eq!(shell.app().time_left(), None, "nine seconds");
    at(&mut shell, 120, Phase::Copy, 9, 0);
    assert_eq!(shell.app().time_left(), None, "under one part in a hundred");
    at(&mut shell, 160, Phase::Copy, 250, 0);
    assert_eq!(shell.app().time_left(), Some(Duration::from_secs(180)));
    let texts = draw(&ctx, &mut shell);
    assert!(contains(&texts, "Elapsed 0:01:00"), "{texts:?}");
    assert!(
        contains(&texts, "About 3 min left in this step"),
        "{texts:?}"
    );
}

#[test]
fn w29_each_phase_is_timed_from_its_own_start() {
    let (mut shell, ctx) = running();
    at(&mut shell, 0, Phase::Copy, 0, 0);
    at(&mut shell, 3600, Phase::Copy, 1000, 0);
    at(&mut shell, 3700, Phase::Verify, 1000, 100);
    assert_eq!(shell.app().time_left(), None, "verification has just begun");
    at(&mut shell, 3720, Phase::Verify, 1000, 900);
    assert_eq!(shell.app().time_left(), Some(Duration::from_millis(2500)));
    let texts = draw(&ctx, &mut shell);
    assert!(contains(&texts, "Elapsed 1:02:00"), "{texts:?}");
    assert!(
        contains(&texts, "Less than a minute left in this step"),
        "{texts:?}"
    );
}

#[test]
fn w29_no_estimate_once_the_bytes_are_done_or_outside_copy_and_verify() {
    let (mut shell, ctx) = running();
    at(&mut shell, 0, Phase::Verify, 1000, 0);
    at(&mut shell, 7200, Phase::Verify, 1000, 100);
    let texts = draw(&ctx, &mut shell);
    assert!(
        contains(&texts, "About 18 h 0 min left in this step"),
        "{texts:?}"
    );
    at(&mut shell, 7300, Phase::Verify, 1000, 1000);
    assert_eq!(shell.app().time_left(), None, "all bytes checked");
    at(&mut shell, 7400, Phase::BootConfig, 1000, 1000);
    assert_eq!(shell.app().time_left(), None);
    let texts = draw(&ctx, &mut shell);
    assert!(!contains(&texts, "left in this step"), "{texts:?}");
    assert!(contains(&texts, "Elapsed 2:03:20"), "{texts:?}");
}

fn percentages(texts: &[(String, Color32)]) -> Vec<&str> {
    texts
        .iter()
        .filter_map(|(text, _)| text.ends_with('%').then_some(text.as_str()))
        .collect()
}

#[test]
fn w30_nothing_on_the_progress_screen_looks_finished_before_the_verdict() {
    let (mut shell, ctx) = running();
    for (phase, written, verified, step, bar) in [
        (Phase::PartitionTable, 0, 0, "Step 1 of 5", Some("0%")),
        (Phase::Copy, 500, 0, "Step 2 of 5", Some("25%")),
        (Phase::Verify, 1000, 500, "Step 3 of 5", Some("75%")),
        (Phase::Verify, 1000, 1000, "Step 3 of 5", Some("99%")),
        (Phase::BootConfig, 1000, 1000, "Step 4 of 5", None),
        (Phase::Report, 1000, 1000, "Step 5 of 5", None),
        (Phase::Done, 1000, 1000, "Step 5 of 5", None),
    ] {
        at(&mut shell, 1, phase, written, verified);
        let texts = draw(&ctx, &mut shell);
        let line = format!("{step}: {}", shell.app().activity());
        assert!(contains(&texts, &line), "{phase:?} {texts:?}");
        assert_eq!(
            percentages(&texts),
            bar.into_iter().collect::<Vec<_>>(),
            "{phase:?} {texts:?}"
        );
    }
}

fn luminance(colour: Color32) -> f64 {
    let linear = |byte: u8| {
        let channel = f64::from(byte) / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.r()) + 0.7152 * linear(colour.g()) + 0.0722 * linear(colour.b())
}

fn contrast(a: Color32, b: Color32) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn w38_every_status_colour_is_readable_on_both_themes() {
    for (dark, visuals) in [
        (true, egui::Visuals::dark()),
        (false, egui::Visuals::light()),
    ] {
        let colours = palette(dark);
        for (name, colour) in [
            ("warning", colours.warning),
            ("danger", colours.danger),
            ("success", colours.success),
        ] {
            let ratio = contrast(colour, visuals.panel_fill);
            assert!(ratio >= 4.5, "{name}, dark {dark}: {ratio:.2}");
        }
    }
}

struct Ends(Verdict);

impl Session for Ends {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(held_listing())
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        Ok(held_survey(choice))
    }

    fn run(&self, _: &Confirmation, _: &CancelToken, _: &Progress) -> Result<Finished, Stop> {
        let mut report = failed_then_stopped();
        report.verdict = self.0;
        report.stopped = None;
        report.outcome.mismatches.clear();
        Ok(Finished::from_report(&report))
    }
}

fn headline_colour(verdict: Verdict, theme: egui::Theme, headline: &str) -> Color32 {
    let ctx = context();
    ctx.set_theme(theme);
    let mut shell = Shell::new(Arc::new(Ends(verdict)));
    for _ in 0..4 {
        forward(&mut shell, &ctx);
    }
    shell.app().typed_serial = "DST-1".to_string();
    shell.app().typed_destroy = "ERASE DST-1".to_string();
    shell.act(Action::Start, &ctx);
    let deadline = Instant::now() + Duration::from_secs(60);
    while shell.app().result().is_none() {
        assert!(Instant::now() < deadline, "the run never finished");
        std::thread::sleep(Duration::from_millis(5));
        shell.poll();
    }
    let texts = draw(&ctx, &mut shell);
    texts
        .iter()
        .find(|(text, _)| text == headline)
        .unwrap_or_else(|| panic!("{texts:?}"))
        .1
}

#[test]
fn w38_an_unproven_run_is_amber_and_a_failed_one_red_on_both_themes() {
    for (theme, dark) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        let colours = palette(dark);
        for (verdict, headline, expected) in [
            (
                Verdict::Incomplete,
                "INCOMPLETE: not proven, keep the source disk",
                colours.warning,
            ),
            (
                Verdict::Pass,
                "INCOMPLETE: verification did not finish",
                colours.warning,
            ),
            (
                Verdict::Fail,
                "FAIL: do not use the destination disk",
                colours.danger,
            ),
            (
                Verdict::Aborted,
                "ABORTED: the run did not finish",
                colours.danger,
            ),
        ] {
            assert_eq!(
                headline_colour(verdict, theme, headline),
                expected,
                "{headline}, dark {dark}"
            );
        }
    }
}
