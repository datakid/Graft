use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;

use graft_engine::device::CancelToken;

use crate::session::Session;
use crate::state::{Confirmation, Finished};

pub struct Worker {
    cancel: CancelToken,
    receiver: Receiver<Result<Finished, String>>,
}

impl Worker {
    pub fn start(
        session: Arc<dyn Session>,
        confirmation: Confirmation,
        wake: impl FnOnce() + Send + 'static,
    ) -> Worker {
        let cancel = CancelToken::new();
        let token = cancel.clone();
        let (sender, receiver) = channel();
        thread::spawn(move || {
            let result = session.run(&confirmation, &token);
            if sender.send(result).is_ok() {
                wake();
            }
        });
        Worker { cancel, receiver }
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn poll(&self) -> Option<Result<Finished, String>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("the run stopped without a result".to_string()))
            }
        }
    }
}
