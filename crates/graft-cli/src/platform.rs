use graft_core::error::GraftError;
use graft_engine::lock::{LockHolder, LockState, RunLock};
use std::path::Path;

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    graft_winf::process_is_alive(pid).unwrap_or(true)
}

#[cfg(windows)]
fn boot_id() -> String {
    graft_winf::boot_id().unwrap_or_else(|_| "unknown".to_string())
}

#[cfg(windows)]
pub fn acquire_run_lock(path: &Path) -> Result<RunLock, GraftError> {
    RunLock::acquire_with(path, &alive, &boot_id())
}

#[cfg(not(windows))]
pub fn acquire_run_lock(path: &Path) -> Result<RunLock, GraftError> {
    RunLock::acquire(path)
}

#[cfg(windows)]
pub fn take_run_lock(path: &Path) -> Result<(RunLock, Option<LockHolder>), GraftError> {
    RunLock::acquire_taking_over(path, &alive, &boot_id())
}

#[cfg(not(windows))]
pub fn take_run_lock(path: &Path) -> Result<(RunLock, Option<LockHolder>), GraftError> {
    RunLock::acquire_taking_over(
        path,
        &graft_engine::lock::process_is_alive,
        &graft_engine::lock::current_boot_id(),
    )
}

#[cfg(windows)]
pub fn inspect_run_lock(path: &Path) -> Result<LockState, GraftError> {
    RunLock::inspect(path, &alive, &boot_id())
}

#[cfg(not(windows))]
pub fn inspect_run_lock(path: &Path) -> Result<LockState, GraftError> {
    RunLock::inspect(
        path,
        &graft_engine::lock::process_is_alive,
        &graft_engine::lock::current_boot_id(),
    )
}
