use crate::destination::free_drive_letters;
use crate::enumerate::mount_points;
use crate::error::WinError;
use crate::ffi::last_error;
use crate::vss_abi::snapshot_volume_root;
use windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows_sys::Win32::Storage::FileSystem::{
    DeleteVolumeMountPointW, GetLogicalDrives, SetVolumeMountPointW,
};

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
            return Ok(DriveRoot {
                root,
                assigned_here: true,
            });
        }
        failure = WinError::new(
            "SetVolumeMountPointW",
            last_error(),
            format!("{root} for {volume_path}"),
        );
    }
    Err(failure)
}
