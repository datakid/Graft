use graft_core::error::GraftError;
use std::fs::{self, File, OpenOptions};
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
        .unwrap_or_else(|_| "unknown".to_string())
}

pub fn process_is_alive(pid: u32) -> bool {
    if cfg!(target_os = "linux") {
        Path::new(&format!("/proc/{pid}")).exists()
    } else {
        true
    }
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
                "lock {} is unreadable; not reclaiming. Delete it once no Graft is running",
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
        let _one_at_a_time = takeover_guard(path)?;
        let left = match RunLock::inspect(path, alive, boot_id)? {
            LockState::Stale(_) => Some(RunLock::reclaim_stale(path, alive, boot_id)?),
            LockState::Free | LockState::Held(_) => None,
        };
        Ok((RunLock::acquire_with(path, alive, boot_id)?, left))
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

#[cfg(windows)]
fn takeover_guard(path: &Path) -> Result<File, GraftError> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const SHARING_VIOLATION: i32 = 32;
    let guard = path.with_extension("takeover");
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(DELETE_ON_CLOSE)
        .open(&guard)
        .map_err(|error| {
            if error.raw_os_error() == Some(SHARING_VIOLATION) {
                GraftError::Refused(vec![
                    "run lock is being taken by another process".to_string()
                ])
            } else {
                GraftError::Io(format!("open {}: {error}", guard.display()))
            }
        })
}

#[cfg(not(windows))]
fn takeover_guard(path: &Path) -> Result<Option<File>, GraftError> {
    let _ = path;
    Ok(None)
}

impl Drop for RunLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
