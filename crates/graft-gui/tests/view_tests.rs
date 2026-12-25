use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Shape};
use graft_engine::device::CancelToken;
use graft_engine::Progress;
use graft_gui::fonts::system_fonts;
use graft_gui::session::{Session, SimulatedSession};
use graft_gui::shell::Shell;
use graft_gui::state::{Confirmation, Finished, Screen, Survey};
use graft_gui::view::{Action, SIMULATION_BANNER};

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
    (Shell::new(session).expect("shell"), root)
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
        shell.act(Action::Next, &ctx);
    }
    assert_eq!(shell.app().screen(), Screen::Confirmation);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn m_gui_03_the_drawn_result_of_a_simulated_run_is_not_shown_as_success() {
    let ctx = context();
    let (mut shell, root) = shell("view-run");
    for _ in 0..4 {
        shell.act(Action::Next, &ctx);
    }
    let serial = shell.app().survey().destination_serial.clone();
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
}

impl Session for Held {
    fn survey(&self) -> Result<Survey, String> {
        Ok(Survey {
            source: "source".to_string(),
            destination: "destination".to_string(),
            destination_serial: "DST-1".to_string(),
            plan: "plan".to_string(),
            findings: Vec::new(),
            allowed: true,
        })
    }

    fn run(&self, _: &Confirmation, _: &CancelToken, _: &Progress) -> Result<Finished, String> {
        self.release
            .lock()
            .expect("lock")
            .recv()
            .map_err(|error| error.to_string())?;
        Err("released".to_string())
    }
}

#[test]
fn w19_closing_the_window_during_a_run_cancels_and_keeps_it_open() {
    let ctx = context();
    let (release, held) = channel();
    let session = Arc::new(Held {
        release: Mutex::new(held),
    });
    let mut shell = Shell::new(session).expect("shell");
    for _ in 0..4 {
        shell.act(Action::Next, &ctx);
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
