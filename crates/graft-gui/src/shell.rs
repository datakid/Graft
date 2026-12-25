use std::sync::Arc;
use std::time::Duration;

use eframe::egui;

use crate::session::Session;
use crate::state::{App, Screen};
use crate::view::{self, Action};
use crate::worker::Worker;

pub struct Shell {
    session: Arc<dyn Session>,
    app: App,
    worker: Option<Worker>,
}

impl Shell {
    pub fn new(session: Arc<dyn Session>) -> Result<Shell, String> {
        let app = App::new(session.survey()?);
        Ok(Shell {
            session,
            app,
            worker: None,
        })
    }

    pub fn app(&mut self) -> &mut App {
        &mut self.app
    }

    pub fn act(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Next => self.app.next(),
            Action::Back => self.app.back(),
            Action::Start => {
                if let Some(confirmation) = self.app.start() {
                    let ctx = ctx.clone();
                    self.worker = Some(Worker::start(
                        self.session.clone(),
                        confirmation,
                        move || ctx.request_repaint(),
                    ));
                }
            }
            Action::Cancel => self.cancel(),
            Action::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn cancel(&mut self) {
        self.app.request_cancel();
        if let Some(worker) = &self.worker {
            worker.cancel();
        }
    }

    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        self.app.update_progress(worker.progress());
        if let Some(result) = worker.poll() {
            self.app.finish(result);
            self.worker = None;
        }
    }

    pub fn frame(&mut self, ctx: &egui::Context) {
        self.poll();
        let running = self.app.screen() == Screen::Progress;
        if running && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.cancel();
        }
        if let Some(action) = view::show(ctx, &mut self.app) {
            self.act(action, ctx);
            ctx.request_repaint();
        }
        if self.app.screen() == Screen::Progress {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl eframe::App for Shell {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame(ctx);
    }
}
