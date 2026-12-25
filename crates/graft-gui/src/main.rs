#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::sync::Arc;

use eframe::egui;
use graft_gui::fonts::system_fonts;
use graft_gui::session::SimulatedSession;
use graft_gui::shell::Shell;
use graft_gui::view;

fn start() -> Result<(), String> {
    let fonts = system_fonts()?;
    let evidence = std::env::temp_dir().join("graft-gui-simulation");
    let shell = Shell::new(Arc::new(SimulatedSession::new(evidence)))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([820.0, 560.0])
            .with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "GRAFT (simulation)",
        options,
        Box::new(move |creation| {
            creation.egui_ctx.set_fonts(fonts);
            view::style(&creation.egui_ctx);
            Ok(Box::new(shell))
        }),
    )
    .map_err(|error| error.to_string())
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("graft-gui: {error}");
            ExitCode::FAILURE
        }
    }
}
