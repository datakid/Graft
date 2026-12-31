#![forbid(unsafe_code)]

use std::process::ExitCode;

use graft_gui::fonts::system_fonts;
use graft_gui::icon::viewport;
use graft_gui::session::default_session;
use graft_gui::shell::Shell;
use graft_gui::view;

fn start() -> Result<(), String> {
    let fonts = system_fonts()?;
    let session = default_session().map_err(|stop| stop.message)?;
    let title = if session.is_simulation() {
        "GRAFT (simulation)"
    } else {
        "GRAFT"
    };
    let shell = Shell::new(session);
    let options = eframe::NativeOptions {
        viewport: viewport(),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        title,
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
