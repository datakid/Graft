use crate::device::DeviceError;
use crate::evidence::Evidence;
use std::time::Duration;

pub const ATTEMPTS: u32 = 3;
pub const PAUSE: Duration = Duration::from_millis(500);
pub const RETRY_LOG: &str = "retries.tsv";

#[derive(Debug, Clone)]
pub struct RetryLog {
    sink: Option<Evidence>,
    attempts: u32,
}

impl Default for RetryLog {
    fn default() -> RetryLog {
        RetryLog {
            sink: None,
            attempts: ATTEMPTS,
        }
    }
}

impl RetryLog {
    pub fn once() -> RetryLog {
        RetryLog {
            sink: None,
            attempts: 1,
        }
    }

    pub fn record_to(&mut self, store: Evidence) {
        self.sink = Some(store);
    }

    pub fn run(
        &mut self,
        operation: &str,
        offset: u64,
        len: u64,
        mut action: impl FnMut() -> Result<(), DeviceError>,
    ) -> Result<(), DeviceError> {
        let mut attempt = 1;
        loop {
            let error = match action() {
                Err(DeviceError::Io(detail)) if attempt < self.attempts => DeviceError::Io(detail),
                other => return other,
            };
            if !self.recorded(operation, offset, len, attempt, &error) {
                return Err(error);
            }
            std::thread::sleep(PAUSE);
            attempt += 1;
        }
    }

    fn recorded(
        &self,
        operation: &str,
        offset: u64,
        len: u64,
        attempt: u32,
        error: &DeviceError,
    ) -> bool {
        let Some(store) = &self.sink else {
            return true;
        };
        let reason = error.to_string().replace(['\t', '\r', '\n'], " ");
        store
            .append_line(
                RETRY_LOG,
                &format!("{operation}\t{offset}\t{len}\t{attempt}\t{reason}"),
            )
            .is_ok()
    }
}
