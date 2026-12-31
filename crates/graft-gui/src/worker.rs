use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use graft_cli::Stop;
use graft_engine::device::CancelToken;
use graft_engine::{Progress, ProgressSnapshot};

use crate::session::Session;
use crate::state::{Confirmation, Finished, ResumeRequest};

pub struct Worker {
    cancel: CancelToken,
    progress: Progress,
    receiver: Receiver<Result<Finished, Stop>>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(
        session: Arc<dyn Session>,
        confirmation: Confirmation,
        wake: impl FnOnce() + Send + 'static,
    ) -> Worker {
        Worker::spawn(session, wake, move |session, cancel, progress| {
            session.run(&confirmation, cancel, progress)
        })
    }

    pub fn resume(
        session: Arc<dyn Session>,
        request: ResumeRequest,
        wake: impl FnOnce() + Send + 'static,
    ) -> Worker {
        Worker::spawn(session, wake, move |session, cancel, progress| {
            session.resume(&request, cancel, progress)
        })
    }

    fn spawn(
        session: Arc<dyn Session>,
        wake: impl FnOnce() + Send + 'static,
        work: impl FnOnce(&dyn Session, &CancelToken, &Progress) -> Result<Finished, Stop>
            + Send
            + 'static,
    ) -> Worker {
        let cancel = session.cancel_token();
        let token = cancel.clone();
        let progress = Progress::default();
        let published = progress.clone();
        let (sender, receiver) = channel();
        let thread = thread::spawn(move || {
            let result = work(session.as_ref(), &token, &published);
            if sender.send(result).is_ok() {
                wake();
            }
        });
        Worker {
            cancel,
            progress,
            receiver,
            thread: Some(thread),
        }
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn progress(&self) -> ProgressSnapshot {
        self.progress.read()
    }

    pub fn poll(&self) -> Option<Result<Finished, Stop>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(Stop::aborted("the run stopped without a result")))
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.cancel.cancel();
            let _ = thread.join();
        }
    }
}
