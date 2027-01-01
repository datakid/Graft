use graft_core::error::GraftError;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockHolder {
    pub pid: u32,
    pub boot_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    Free,
    Held(LockHolder),
    Stale(LockHolder),
}

#[derive(Debug)]
pub struct RunLock {
    path: PathBuf,
    holder: LockHolder,
}

pub fn current_boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|text| text.trim().to_string())
        .unwrap_or_else(|_| UNKNOWN_BOOT.to_string())
}

pub fn process_is_alive(pid: u32) -> bool {
    if cfg!(target_os = "linux") {
        Path::new(&format!("/proc/{pid}")).exists()
    } else {
        true
    }
}

const UNKNOWN_BOOT: &str = "unknown";

fn proven_gone(holder: &LockHolder, alive: &dyn Fn(u32) -> bool, boot_id: &str) -> bool {
    !alive(holder.pid)
        || (holder.boot_id != boot_id && holder.boot_id != UNKNOWN_BOOT && boot_id != UNKNOWN_BOOT)
}

fn render(holder: &LockHolder) -> String {
    format!("pid {}\nboot_id {}\n", holder.pid, holder.boot_id)
}

fn parse(text: &str) -> Option<LockHolder> {
    let mut pid = None;
    let mut boot_id = None;
    for line in text.lines() {
        match line.split_once(' ') {
            Some(("pid", value)) => pid = value.trim().parse().ok(),
            Some(("boot_id", value)) => boot_id = Some(value.trim().to_string()),
            _ => {}
        }
    }
    Some(LockHolder {
        pid: pid?,
        boot_id: boot_id?,
    })
}

impl RunLock {
    pub fn inspect(
        path: &Path,
        alive: &dyn Fn(u32) -> bool,
        boot_id: &str,
    ) -> Result<LockState, GraftError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LockState::Free)
            }
            Err(error) => {
                return Err(GraftError::Io(format!(
                    "read lock {}: {error}",
                    path.display()
                )))
            }
        };
        let holder = parse(&text).ok_or_else(|| {
            GraftError::Io(format!(
                "lock {} is unreadable; not reclaiming",
                path.display()
            ))
        })?;
        if holder.boot_id == boot_id && alive(holder.pid) {
            Ok(LockState::Held(holder))
        } else {
            Ok(LockState::Stale(holder))
        }
    }

    pub fn acquire(path: &Path) -> Result<RunLock, GraftError> {
        RunLock::acquire_with(path, &process_is_alive, &current_boot_id())
    }

    pub fn acquire_with(
        path: &Path,
        alive: &dyn Fn(u32) -> bool,
        boot_id: &str,
    ) -> Result<RunLock, GraftError> {
        let holder = LockHolder {
            pid: std::process::id(),
            boot_id: boot_id.to_string(),
        };
        let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(match RunLock::inspect(path, alive, boot_id)? {
                    LockState::Held(other) => {
                        GraftError::Refused(vec![format!("run lock held by process {}", other.pid)])
                    }
                    LockState::Stale(other) => GraftError::Refused(vec![format!(
                        "run lock left by dead process {}; reclaim it explicitly",
                        other.pid
                    )]),
                    LockState::Free => {
                        GraftError::Io("run lock vanished during acquire".to_string())
                    }
                });
            }
            Err(error) => {
                return Err(GraftError::Io(format!(
                    "create lock {}: {error}",
                    path.display()
                )))
            }
        };
        file.write_all(render(&holder).as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|error| GraftError::Io(format!("write lock {}: {error}", path.display())))?;
        Ok(RunLock {
            path: path.to_path_buf(),
            holder,
        })
    }

    pub fn acquire_taking_over(
        path: &Path,
        alive: &dyn Fn(u32) -> bool,
        boot_id: &str,
    ) -> Result<(RunLock, Option<LockHolder>), GraftError> {
        let left_behind = || -> Result<bool, GraftError> {
            Ok(matches!(
                RunLock::inspect(path, alive, boot_id)?,
                LockState::Stale(holder) if proven_gone(&holder, alive, boot_id)
            ))
        };
        if !left_behind()? {
            return Ok((RunLock::acquire_with(path, alive, boot_id)?, None));
        }
        let claim = path.with_extension("lock.takeover");
        if let LockState::Stale(_) = RunLock::inspect(&claim, alive, boot_id)? {
            RunLock::reclaim_stale(&claim, alive, boot_id)?;
        }
        let _claim = RunLock::acquire_with(&claim, alive, boot_id)?;
        let holder = if left_behind()? {
            Some(RunLock::reclaim_stale(path, alive, boot_id)?)
        } else {
            None
        };
        Ok((RunLock::acquire_with(path, alive, boot_id)?, holder))
    }

    pub fn reclaim_stale(
        path: &Path,
        alive: &dyn Fn(u32) -> bool,
        boot_id: &str,
    ) -> Result<LockHolder, GraftError> {
        match RunLock::inspect(path, alive, boot_id)? {
            LockState::Stale(holder) => {
                fs::remove_file(path).map_err(|error| {
                    GraftError::Io(format!("remove stale lock {}: {error}", path.display()))
                })?;
                Ok(holder)
            }
            LockState::Held(holder) => Err(GraftError::Refused(vec![format!(
                "run lock held by process {}",
                holder.pid
            )])),
            LockState::Free => Err(GraftError::Io("no lock to reclaim".to_string())),
        }
    }

    pub fn holder(&self) -> &LockHolder {
        &self.holder
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
