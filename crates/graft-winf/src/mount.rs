use crate::assemble::ERROR_NOT_READY;
use crate::destination::{ask_while_not_ready, free_drive_letters};
use crate::enumerate::mount_points;
use crate::error::WinError;
use crate::ffi::last_error;
use crate::vss_abi::snapshot_volume_root;
use std::io;
use std::time::Duration;
use windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows_sys::Win32::Storage::FileSystem::{
    DeleteVolumeMountPointW, GetLogicalDrives, SetVolumeMountPointW,
};

const ROOT_READY_TIMEOUT: Duration = Duration::from_secs(60);
const ROOT_READY_PAUSE: Duration = Duration::from_millis(100);

pub fn wait_for_root(root: &str) -> io::Result<()> {
    let answer = ask_while_not_ready(ROOT_READY_TIMEOUT, ROOT_READY_PAUSE, || {
        let answer = std::fs::read_dir(root).map(drop);
        if let Err(error) = &answer {
            eprintln!("PROBEW {root} {:?} {error}", error.raw_os_error());
        }
        answer
    });
    match answer {
        Err(error) if error.raw_os_error() == Some(ERROR_NOT_READY as i32) => Err(error),
        _ => Ok(()),
    }
}

pub(crate) fn waited_for_root(root: &str) -> bool {
    let refused = matches!(
        std::fs::read_dir(root),
        Err(error) if error.raw_os_error() == Some(ERROR_NOT_READY as i32)
    );
    eprintln!("PROBEG after a failed tool {root} refused {refused}");
    refused && wait_for_root(root).is_ok()
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub(crate) struct DriveRoot {
    root: String,
    assigned_here: bool,
}

impl DriveRoot {
    pub(crate) fn root(&self) -> &str {
        &self.root
    }
}

impl Drop for DriveRoot {
    fn drop(&mut self) {
        if self.assigned_here {
            let root = to_wide(&self.root);
            let _ = unsafe { DeleteVolumeMountPointW(root.as_ptr()) };
        }
    }
}

pub(crate) fn mount(volume_path: &str) -> Result<DriveRoot, WinError> {
    let existing = mount_points(volume_path)?
        .iter()
        .find_map(|path| snapshot_volume_root(path));
    if let Some(root) = existing {
        return Ok(DriveRoot {
            root,
            assigned_here: false,
        });
    }
    let taken = unsafe { GetLogicalDrives() };
    if taken == 0 {
        return Err(WinError::new(
            "GetLogicalDrives",
            last_error(),
            "drive letters",
        ));
    }
    let volume = to_wide(&format!("{}\\", volume_path.trim_end_matches('\\')));
    let mut failure = WinError::new(
        "SetVolumeMountPointW",
        ERROR_NO_MORE_ITEMS,
        format!("no free drive letter for {volume_path}"),
    );
    for letter in free_drive_letters(taken) {
        let root = format!("{letter}:\\");
        let done = unsafe { SetVolumeMountPointW(to_wide(&root).as_ptr(), volume.as_ptr()) };
        if done != 0 {
            let drive = DriveRoot {
                root,
                assigned_here: true,
            };
            wait_for_root(drive.root()).map_err(|error| {
                WinError::new(
                    "FindFirstFileW",
                    error.raw_os_error().unwrap_or_default() as u32,
                    format!("{} for {volume_path}", drive.root()),
                )
            })?;
            return Ok(drive);
        }
        failure = WinError::new(
            "SetVolumeMountPointW",
            last_error(),
            format!("{root} for {volume_path}"),
        );
    }
    Err(failure)
}
