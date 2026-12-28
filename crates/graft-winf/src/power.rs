use crate::error::WinError;
use crate::ffi::last_error;
use std::sync::mpsc::{channel, Sender};
use std::thread::{Builder, JoinHandle};
use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED, EXECUTION_STATE,
};

const CALL: &str = "SetThreadExecutionState";
const CONTEXT: &str = "keep the machine awake";

pub struct KeepAwake {
    release: Option<Sender<()>>,
    holder: Option<JoinHandle<()>>,
}

impl KeepAwake {
    pub fn request() -> Result<KeepAwake, WinError> {
        let (release, released) = channel::<()>();
        let (answer, answered) = channel();
        let holder = Builder::new()
            .name("graft-keep-awake".to_string())
            .spawn(move || {
                let asked = set_state(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
                let held = asked.is_ok();
                if answer.send(asked).is_ok() && held {
                    let _ = released.recv();
                    let _ = set_state(ES_CONTINUOUS);
                }
            })
            .map_err(|error| {
                let code = error.raw_os_error().unwrap_or_default() as u32;
                WinError::new("CreateThread", code, CONTEXT)
            })?;
        let guard = KeepAwake {
            release: Some(release),
            holder: Some(holder),
        };
        answered
            .recv()
            .map_err(|_| WinError::new(CALL, 0, CONTEXT))??;
        Ok(guard)
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        drop(self.release.take());
        if let Some(holder) = self.holder.take() {
            let _ = holder.join();
        }
    }
}

fn set_state(flags: EXECUTION_STATE) -> Result<(), WinError> {
    if unsafe { SetThreadExecutionState(flags) } == 0 {
        return Err(WinError::new(CALL, last_error(), CONTEXT));
    }
    Ok(())
}
