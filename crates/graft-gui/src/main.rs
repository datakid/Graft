#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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

fn tell(error: &str) {
    eprintln!("graft-gui: {error}");
    #[cfg(windows)]
    graft_winf::error_dialog("GRAFT", error);
}

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|panic| {
        tell(&format!("GRAFT stopped unexpectedly: {panic}"));
    }));
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tell(&format!("GRAFT could not start: {error}"));
            ExitCode::FAILURE
        }
    }
}
