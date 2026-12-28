use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use graft_cli::Stop;

use crate::session::Session;
use crate::state::{App, Choice, Screen, Survey};
use crate::view::{self, Action};
use crate::worker::Worker;

pub struct Shell {
    session: Arc<dyn Session>,
    app: App,
    worker: Option<Worker>,
    survey: Option<Receiver<Result<Survey, Stop>>>,
    opened: Instant,
}

impl Shell {
    pub fn new(session: Arc<dyn Session>) -> Shell {
        let app = App::new(session.is_simulation(), session.disks());
        Shell {
            session,
            app,
            worker: None,
            survey: None,
            opened: Instant::now(),
        }
    }

    pub fn app(&mut self) -> &mut App {
        &mut self.app
    }

    pub fn act(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Next => {
                if let Some(choice) = self.app.advance() {
                    self.start_survey(choice, ctx);
                }
            }
            Action::Back => self.app.back(),
            Action::Start => {
                if let Some(confirmation) = self.app.start() {
                    self.app.tick(self.opened.elapsed());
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

    fn start_survey(&mut self, choice: Choice, ctx: &egui::Context) {
        let (sender, receiver) = channel();
        let session = self.session.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if sender.send(session.survey(&choice)).is_ok() {
                ctx.request_repaint();
            }
        });
        self.survey = Some(receiver);
    }

    fn poll_survey(&mut self) {
        let Some(receiver) = &self.survey else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(Stop::aborted("the checks stopped without a result"))
            }
        };
        self.survey = None;
        self.app.surveyed(result);
    }

    fn cancel(&mut self) {
        self.app.request_cancel();
        if let Some(worker) = &self.worker {
            worker.cancel();
        }
    }

    pub fn poll(&mut self) {
        self.poll_survey();
        let Some(worker) = &self.worker else {
            return;
        };
        self.app.tick(self.opened.elapsed());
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
        if self.app.screen() == Screen::Progress || self.app.is_surveying() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl eframe::App for Shell {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame(ctx);
    }
}
