use eframe::egui::{self, Color32, RichText, TextEdit, Ui};
use graft_core::policy::Severity;
use std::time::Duration;

use crate::browse::Field;
use crate::state::{App, Screen, STEPS};

pub const SIMULATION_BANNER: &str =
    "SIMULATION: practice disks only. No real disk is read or changed.";
pub const REAL_DISKS_BANNER: &str = "REAL DISKS: the destination disk you choose will be erased.";
pub const NEXT_STEP: &str = "Next: shut down, unplug the source disk, and choose the new disk \
                             in the firmware boot menu.";
pub const EVIDENCE_LABEL: &str =
    "Folder for the run records, on a third disk (full path, for example E:\\graft):";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub warning: Color32,
    pub danger: Color32,
    pub success: Color32,
}

pub fn palette(dark_mode: bool) -> Palette {
    if dark_mode {
        Palette {
            warning: Color32::from_rgb(230, 165, 40),
            danger: Color32::from_rgb(255, 110, 110),
            success: Color32::from_rgb(80, 200, 120),
        }
    } else {
        Palette {
            warning: Color32::from_rgb(150, 85, 0),
            danger: Color32::from_rgb(180, 35, 35),
            success: Color32::from_rgb(20, 120, 55),
        }
    }
}

fn colours(ui: &Ui) -> Palette {
    palette(ui.visuals().dark_mode)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Next,
    Back,
    Start,
    Cancel,
    Close,
    Refresh,
    Resume,
}

pub fn style(ctx: &egui::Context) {
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(200);
    });
}

pub fn show(ctx: &egui::Context, app: &mut App) -> Option<Action> {
    let mut action = None;
    egui::TopBottomPanel::top("steps").show(ctx, |ui| {
        ui.add_space(6.0);
        let (banner, colour) = if app.is_simulation() {
            (SIMULATION_BANNER, colours(ui).warning)
        } else {
            (REAL_DISKS_BANNER, colours(ui).danger)
        };
        ui.label(RichText::new(banner).color(colour).strong());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (number, screen) in Screen::ORDER.iter().enumerate() {
                let text = format!("{} {}", number + 1, screen.title());
                if *screen == app.screen() {
                    ui.label(RichText::new(text).strong().underline());
                } else {
                    ui.label(RichText::new(text).weak());
                }
                ui.add_space(10.0);
            }
        });
        ui.add_space(6.0);
    });
    egui::TopBottomPanel::bottom("buttons").show(ctx, |ui| {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if app.can_back() && ui.button("Back").clicked() {
                action = Some(Action::Back);
            }
            let lists = matches!(
                app.screen(),
                Screen::Source | Screen::Destination | Screen::Resume
            );
            if lists
                && ui
                    .add_enabled(app.can_refresh(), egui::Button::new("Refresh"))
                    .clicked()
            {
                action = Some(Action::Refresh);
            }
            if app.screen() == Screen::Source
                && app.can_resume()
                && ui.button("Resume a stopped run").clicked()
            {
                app.open_resume();
            }
            match app.screen() {
                Screen::Source | Screen::Destination | Screen::Plan | Screen::Refusals => {
                    if ui
                        .add_enabled(app.can_next(), egui::Button::new("Next"))
                        .clicked()
                    {
                        action = Some(Action::Next);
                    }
                }
                Screen::Confirmation => {
                    let ready = app.confirmation().is_some();
                    if ui
                        .add_enabled(ready, egui::Button::new("Erase and copy"))
                        .clicked()
                    {
                        action = Some(Action::Start);
                    }
                }
                Screen::Resume => {
                    let ready = app.resume_request().is_some();
                    if ui
                        .add_enabled(ready, egui::Button::new("Resume the run"))
                        .clicked()
                    {
                        action = Some(Action::Resume);
                    }
                }
                Screen::Progress => {
                    let idle = !app.cancel_requested();
                    if ui.add_enabled(idle, egui::Button::new("Cancel")).clicked() {
                        action = Some(Action::Cancel);
                    }
                }
                Screen::Verdict => {
                    if ui.button("Close").clicked() {
                        action = Some(Action::Close);
                    }
                }
            }
        });
        ui.add_space(8.0);
    });
    egui::CentralPanel::default().show(ctx, |ui| {
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| body(ui, app));
    });
    action
}

fn facts(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).monospace());
}

fn body(ui: &mut Ui, app: &mut App) {
    match app.screen() {
        Screen::Source => {
            ui.heading("Source disk (copied from)");
            reading(ui, app);
            facts(ui, &app.listing().source);
            problem(ui, app);
        }
        Screen::Destination => destination(ui, app),
        Screen::Plan => {
            ui.heading("Planned layout of the destination");
            if let Some(survey) = app.survey() {
                facts(ui, &survey.plan);
            }
        }
        Screen::Refusals => checks(ui, app),
        Screen::Confirmation => confirmation(ui, app),
        Screen::Progress => progress(ui, app),
        Screen::Verdict => verdict(ui, app),
        Screen::Resume => resume(ui, app),
    }
}

fn problem(ui: &mut Ui, app: &App) {
    if let Some(problem) = app.problem() {
        ui.label(RichText::new(problem).color(colours(ui).danger).strong());
    }
}

fn reading(ui: &mut Ui, app: &App) {
    if app.is_listing() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Reading the disks");
        });
    }
}

fn disk_choices(ui: &mut Ui, app: &mut App) {
    reading(ui, app);
    let disks = app.listing().disks.clone();
    for disk in &disks {
        let chosen = app.chosen() == Some(disk.index);
        if ui
            .radio(chosen, RichText::new(&disk.text).monospace())
            .clicked()
        {
            app.choose(disk.index);
        }
        ui.indent(("contents", disk.index), |ui| {
            for line in &disk.contents {
                ui.label(RichText::new(line).monospace());
            }
        });
    }
}

fn folder_field(ui: &mut Ui, app: &mut App, field: Field) {
    let editable = !app.is_surveying();
    ui.horizontal(|ui| {
        let text = match field {
            Field::Evidence => &mut app.evidence_folder,
            Field::ResumeFolder => &mut app.resume_folder,
        };
        ui.add_enabled(
            editable,
            TextEdit::singleline(text).id_salt(("folder", field as u8)),
        );
        if ui
            .add_enabled(editable, egui::Button::new("Browse"))
            .clicked()
        {
            app.browse(field);
        }
    });
    let Some(browser) = app.browser().filter(|browser| browser.field == field) else {
        return;
    };
    let browser = browser.clone();
    ui.group(|ui| {
        match &browser.at {
            Some(folder) => ui.label(format!("In {}", folder.display())),
            None => ui.label("Choose a drive"),
        };
        ui.horizontal(|ui| {
            if browser.at.is_some() && ui.button("Up").clicked() {
                app.browse_up();
            }
            if browser.at.is_some() && ui.button("Use this folder").clicked() {
                app.browse_take();
            }
            if ui.button("Close list").clicked() {
                app.browse_close();
            }
        });
        if let Some(problem) = &browser.problem {
            ui.label(RichText::new(problem).color(colours(ui).danger));
        }
        for folder in &browser.folders {
            let name = folder
                .file_name()
                .unwrap_or(folder.as_os_str())
                .to_string_lossy()
                .into_owned();
            if ui.selectable_label(false, name).clicked() {
                app.browse_into(folder.clone());
            }
        }
    });
}

fn resume(ui: &mut Ui, app: &mut App) {
    ui.heading("Resume a stopped run");
    ui.label("Folder of the stopped run (it holds journal.tsv):");
    folder_field(ui, app, Field::ResumeFolder);
    ui.add_space(8.0);
    ui.label("Destination disk of that run (it will be written again):");
    disk_choices(ui, app);
    ui.add_space(8.0);
    ui.label("Type the serial number of the destination:");
    ui.add(TextEdit::singleline(&mut app.typed_serial).id_salt("serial"));
    ui.label("Type ERASE, a space, and the serial number:");
    ui.add(TextEdit::singleline(&mut app.typed_destroy).id_salt("destroy"));
    ui.label("If the checks gave warnings, type the serial number again to accept them:");
    ui.add(TextEdit::singleline(&mut app.typed_warnings).id_salt("warnings"));
}

fn destination(ui: &mut Ui, app: &mut App) {
    ui.heading("Destination disk (will be erased)");
    disk_choices(ui, app);
    if !app.is_simulation() {
        ui.add_space(8.0);
        ui.label(EVIDENCE_LABEL);
        folder_field(ui, app, Field::Evidence);
    }
    if app.is_surveying() {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Reading the disks and checking");
        });
    }
    problem(ui, app);
}

fn clock_text(time: Duration) -> String {
    let seconds = time.as_secs();
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn time_left_text(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60);
    match (minutes / 60, minutes % 60) {
        _ if left.as_secs() < 60 => "Less than a minute left in this step".to_string(),
        (0, minutes) => format!("About {minutes} min left in this step"),
        (hours, minutes) => format!("About {hours} h {minutes} min left in this step"),
    }
}

fn progress(ui: &mut Ui, app: &App) {
    ui.heading("Copying and verifying");
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(format!(
            "Step {} of {STEPS}: {}",
            app.step(),
            app.activity()
        ));
    });
    if let Some(bar) = app.bar() {
        ui.add(egui::ProgressBar::new(bar).show_percentage());
    }
    if let Some(progress) = app.progress() {
        ui.label(format!(
            "Copied {} of {} MB, checked {} MB",
            progress.written_bytes / 1_000_000,
            progress.total_bytes / 1_000_000,
            progress.verified_bytes / 1_000_000
        ));
    }
    if let Some(elapsed) = app.elapsed() {
        ui.label(format!("Elapsed {}", clock_text(elapsed)));
    }
    if let Some(left) = app.time_left() {
        ui.label(time_left_text(left));
    }
    ui.label("Keep this window open.");
    if app.cancel_requested() {
        ui.label(
            "Cancel requested. The run stops after the current block. \
             The last steps after the check cannot be stopped.",
        );
    }
}

fn checks(ui: &mut Ui, app: &App) {
    ui.heading("Checks");
    let Some(survey) = app.survey() else {
        return;
    };
    if let Some(notice) = &survey.notice {
        ui.label(RichText::new(notice).color(colours(ui).warning));
    } else if survey.findings.is_empty() {
        ui.label("No problems found.");
    }
    for finding in &survey.findings {
        let colour = match finding.severity {
            Severity::Refusal => colours(ui).danger,
            Severity::Warning => colours(ui).warning,
        };
        ui.label(
            RichText::new(format!(
                "{}  {}  {}",
                finding.code.as_str(),
                finding.severity.as_str(),
                finding.title
            ))
            .color(colour),
        );
        if !finding.detail.is_empty() {
            ui.label(&finding.detail);
        }
    }
    if !survey.allowed {
        ui.add_space(8.0);
        ui.label(RichText::new("This run is refused. Nothing can be written.").strong());
    }
}

fn confirmation(ui: &mut Ui, app: &mut App) {
    let Some(survey) = app.survey() else {
        return;
    };
    let serial = survey.destination_serial.clone();
    ui.heading("Everything on the destination disk will be erased");
    facts(ui, &survey.destination);
    if serial.trim().is_empty() {
        ui.label(
            RichText::new("This disk reports no serial number, so it cannot be confirmed.")
                .color(colours(ui).danger),
        );
        return;
    }
    ui.add_space(8.0);
    ui.label(format!(
        "Type the serial number of the destination: {serial}"
    ));
    ui.add(TextEdit::singleline(&mut app.typed_serial).id_salt("serial"));
    ui.add_space(8.0);
    ui.label(format!("Type: ERASE {serial}"));
    ui.add(TextEdit::singleline(&mut app.typed_destroy).id_salt("destroy"));
    if app.has_warnings() {
        ui.add_space(8.0);
        ui.label("The checks gave warnings. Type the serial number again to accept them.");
        ui.add(TextEdit::singleline(&mut app.typed_warnings).id_salt("warnings"));
    }
}

fn verdict(ui: &mut Ui, app: &App) {
    let colour = if app.is_success() {
        colours(ui).success
    } else if app.is_incomplete() {
        colours(ui).warning
    } else {
        colours(ui).danger
    };
    if let Some(headline) = app.headline() {
        ui.heading(RichText::new(headline).color(colour));
    }
    if app.is_success() {
        ui.label(RichText::new(NEXT_STEP).strong());
    }
    match app.result() {
        Some(Ok(finished)) => {
            if let Some(stopped) = &finished.stopped {
                ui.label(
                    RichText::new(format!("Stopped early: {stopped}")).color(colours(ui).danger),
                );
            }
            facts(ui, &finished.report);
            for line in &finished.warnings {
                ui.label(RichText::new(line).color(colours(ui).warning));
            }
            if let Some(evidence) = &finished.evidence {
                ui.label(format!("Evidence saved in {evidence}"));
            }
        }
        Some(Err(stop)) => {
            ui.label(&stop.message);
        }
        None => {}
    }
}
