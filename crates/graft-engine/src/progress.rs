use graft_core::journal::Phase;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressSnapshot {
    pub phase: Phase,
    pub total_bytes: u64,
    pub written_bytes: u64,
    pub verified_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct Progress {
    shared: Arc<Mutex<ProgressSnapshot>>,
}

impl Default for Progress {
    fn default() -> Progress {
        Progress {
            shared: Arc::new(Mutex::new(ProgressSnapshot {
                phase: Phase::Preflight,
                total_bytes: 0,
                written_bytes: 0,
                verified_bytes: 0,
            })),
        }
    }
}

impl Progress {
    pub fn read(&self) -> ProgressSnapshot {
        *self.lock()
    }

    pub(crate) fn begin(&self, total_bytes: u64) {
        *self.lock() = ProgressSnapshot {
            phase: Phase::Preflight,
            total_bytes,
            written_bytes: 0,
            verified_bytes: 0,
        };
    }

    pub(crate) fn enter(&self, phase: Phase) {
        self.lock().phase = phase;
    }

    pub(crate) fn add_written(&self, bytes: u64) {
        self.lock().written_bytes += bytes;
    }

    pub(crate) fn add_verified(&self, bytes: u64) {
        self.lock().verified_bytes += bytes;
    }

    fn lock(&self) -> MutexGuard<'_, ProgressSnapshot> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
