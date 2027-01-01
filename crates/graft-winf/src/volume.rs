use crate::assemble::encrypted_unless_proven_otherwise;
use crate::automount::{automount_is_owed, forget_note, note_before_disabling};
use crate::device::read_positioned;
use crate::disk::physical_drive_path;
use crate::enumerate::volume_extents;
use crate::error::WinError;
use crate::ffi::last_error;
use crate::handle::Handle;
use crate::parse::parse_ntfs_data_end;
use crate::parse::sector_is_bitlocker;
use crate::probe::{
    any_present, check_probe, root_file_path, HIBERNATION_FILE_NAMES, PAGE_FILE_NAMES,
};
use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows_sys::Win32::Foundation::{
    ERROR_HANDLE_EOF, ERROR_INVALID_DATA, ERROR_INVALID_NAME, ERROR_INVALID_PARAMETER,
    ERROR_NO_MORE_FILES, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetFileAttributesW,
    FILE_FLAG_NO_BUFFERING, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_GET_NTFS_VOLUME_DATA, FSCTL_LOCK_VOLUME, FSCTL_UNLOCK_VOLUME,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

pub const MOUNT_MANAGER_PATH: &str = r"\\.\MountPointManager";

const MOUNTMGRCONTROLTYPE: u32 = 0x6D;
const METHOD_BUFFERED: u32 = 0;
const FILE_ANY_ACCESS: u32 = 0;
const FILE_READ_ACCESS: u32 = 1;
const FILE_WRITE_ACCESS: u32 = 2;
const AUTO_MOUNT_DISABLED: u32 = 0;
const AUTO_MOUNT_ENABLED: u32 = 1;

pub const fn ctl_code(device_type: u32, function: u32, method: u32, access: u32) -> u32 {
    (device_type << 16) | (access << 14) | (function << 2) | method
}

pub const IOCTL_MOUNTMGR_QUERY_AUTO_MOUNT: u32 =
    ctl_code(MOUNTMGRCONTROLTYPE, 15, METHOD_BUFFERED, FILE_ANY_ACCESS);
pub const IOCTL_MOUNTMGR_SET_AUTO_MOUNT: u32 = ctl_code(
    MOUNTMGRCONTROLTYPE,
    16,
    METHOD_BUFFERED,
    FILE_READ_ACCESS | FILE_WRITE_ACCESS,
);

#[repr(C)]
struct AutoMountState {
    state: u32,
}

pub fn normalise_volume_path(path: &str) -> Result<String, WinError> {
    let invalid = |context: &'static str| WinError::new("CreateFileW", ERROR_INVALID_NAME, context);
    if path.contains('\0') {
        return Err(WinError::new(
            "CreateFileW",
            ERROR_INVALID_PARAMETER,
            "path contains a NUL",
        ));
    }
    if let Some(rest) = path.strip_prefix(r"\\.\") {
        let bytes = rest.as_bytes();
        if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return Ok(path.to_string());
        }
        return Err(invalid("not a drive letter volume path"));
    }
    if let Some(rest) = path.strip_prefix(r"\\?\Volume{") {
        let trimmed = rest.strip_suffix('\\').unwrap_or(rest);
        if trimmed.ends_with('}') && !trimmed.contains('\\') && trimmed.len() > 1 {
            return Ok(format!(r"\\?\Volume{{{trimmed}"));
        }
        return Err(invalid("not a volume GUID path"));
    }
    Err(invalid("not a volume device path"))
}

fn ioctl<I, O>(
    handle: &Handle,
    code: u32,
    input: Option<&I>,
    output: Option<&mut O>,
    context: &'static str,
) -> Result<(), WinError> {
    let (in_ptr, in_len) = match input {
        Some(value) => ((value as *const I).cast::<c_void>(), size_of::<I>() as u32),
        None => (ptr::null(), 0),
    };
    let (out_ptr, out_len) = match output {
        Some(value) => ((value as *mut O).cast::<c_void>(), size_of::<O>() as u32),
        None => (ptr::null_mut(), 0),
    };
    let mut returned = 0u32;
    let done = unsafe {
        DeviceIoControl(
            handle.raw(),
            code,
            in_ptr,
            in_len,
            out_ptr,
            out_len,
            &mut returned,
            ptr::null_mut(),
        )
    };
    if done == 0 {
        return Err(WinError::new("DeviceIoControl", last_error(), context));
    }
    Ok(())
}

pub(crate) fn ntfs_data_end(handle: &Handle) -> Result<u64, WinError> {
    let mut data = [0u8; 128];
    ioctl::<(), [u8; 128]>(
        handle,
        FSCTL_GET_NTFS_VOLUME_DATA,
        None,
        Some(&mut data),
        "FSCTL_GET_NTFS_VOLUME_DATA",
    )?;
    parse_ntfs_data_end(&data).map_err(|error| {
        WinError::new(
            "DeviceIoControl",
            ERROR_INVALID_DATA,
            format!("FSCTL_GET_NTFS_VOLUME_DATA: {error}"),
        )
    })
}

fn ioctl_none(handle: &Handle, code: u32, context: &'static str) -> Result<(), WinError> {
    ioctl::<(), ()>(handle, code, None, None, context)
}

pub(crate) fn open_device(path: &str, access: u32) -> Result<Handle, WinError> {
    open_with(path, access, 0)
}

pub(crate) fn open_disk(path: &str, access: u32) -> Result<Handle, WinError> {
    open_with(path, access, FILE_FLAG_NO_BUFFERING)
}

fn open_with(path: &str, access: u32, flags: u32) -> Result<Handle, WinError> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let raw = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            flags,
            ptr::null_mut(),
        )
    };
    unsafe { Handle::from_raw("CreateFileW", raw) }
}

struct VolumeSearch {
    raw: HANDLE,
}

impl Drop for VolumeSearch {
    fn drop(&mut self) {
        let _ = unsafe { FindVolumeClose(self.raw) };
    }
}

fn decode_volume_name(buffer: &[u16]) -> Result<String, WinError> {
    let end = buffer.iter().position(|unit| *unit == 0).ok_or_else(|| {
        WinError::new(
            "FindNextVolumeW",
            ERROR_INVALID_DATA,
            "volume name is not terminated",
        )
    })?;
    String::from_utf16(&buffer[..end]).map_err(|_| {
        WinError::new(
            "FindNextVolumeW",
            ERROR_INVALID_DATA,
            "volume name is not valid UTF-16",
        )
    })
}

pub fn enumerate_volume_paths() -> Result<Vec<String>, WinError> {
    let mut buffer = [0u16; 261];
    let raw = unsafe { FindFirstVolumeW(buffer.as_mut_ptr(), buffer.len() as u32) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(WinError::new(
            "FindFirstVolumeW",
            last_error(),
            "first volume",
        ));
    }
    let search = VolumeSearch { raw };
    let mut paths = vec![decode_volume_name(&buffer)?];
    loop {
        let advanced =
            unsafe { FindNextVolumeW(search.raw, buffer.as_mut_ptr(), buffer.len() as u32) };
        if advanced == 0 {
            let code = last_error();
            if code == ERROR_NO_MORE_FILES {
                return Ok(paths);
            }
            return Err(WinError::new("FindNextVolumeW", code, "next volume"));
        }
        paths.push(decode_volume_name(&buffer)?);
    }
}

pub struct VolumeLock {
    handle: Option<Handle>,
    unlocked: bool,
}

impl VolumeLock {
    fn handle(&self) -> Result<&Handle, WinError> {
        self.handle.as_ref().ok_or_else(|| {
            WinError::new(
                "DeviceIoControl",
                ERROR_INVALID_PARAMETER,
                "volume handle released",
            )
        })
    }

    fn unlock_once(&mut self) -> Result<(), WinError> {
        if self.unlocked {
            return Ok(());
        }
        ioctl_none(self.handle()?, FSCTL_UNLOCK_VOLUME, "FSCTL_UNLOCK_VOLUME")?;
        self.unlocked = true;
        Ok(())
    }

    pub fn release(mut self) -> Result<(), WinError> {
        let unlocked = self.unlock_once();
        let closed = match self.handle.take() {
            Some(handle) => handle.close(),
            None => Ok(()),
        };
        unlocked.and(closed)
    }
}

impl Drop for VolumeLock {
    fn drop(&mut self) {
        let _ = self.unlock_once();
    }
}

pub fn lock_and_dismount(volume: &str) -> Result<VolumeLock, WinError> {
    lock_with(volume, GENERIC_READ | GENERIC_WRITE)
}

pub fn lock_for_reading(volume: &str) -> Result<VolumeLock, WinError> {
    lock_with(volume, GENERIC_READ)
}

fn lock_with(volume: &str, access: u32) -> Result<VolumeLock, WinError> {
    let device = normalise_volume_path(volume)?;
    let handle = open_device(&device, access)?;
    ioctl_none(&handle, FSCTL_LOCK_VOLUME, "FSCTL_LOCK_VOLUME")?;
    let lock = VolumeLock {
        handle: Some(handle),
        unlocked: false,
    };
    ioctl_none(
        lock.handle()?,
        FSCTL_DISMOUNT_VOLUME,
        "FSCTL_DISMOUNT_VOLUME",
    )?;
    Ok(lock)
}

fn query_auto_mount(handle: &Handle) -> Result<bool, WinError> {
    let mut current = AutoMountState { state: 0 };
    ioctl::<(), AutoMountState>(
        handle,
        IOCTL_MOUNTMGR_QUERY_AUTO_MOUNT,
        None,
        Some(&mut current),
        "IOCTL_MOUNTMGR_QUERY_AUTO_MOUNT",
    )?;
    match current.state {
        AUTO_MOUNT_DISABLED => Ok(false),
        AUTO_MOUNT_ENABLED => Ok(true),
        _ => Err(WinError::new(
            "DeviceIoControl",
            ERROR_INVALID_DATA,
            "IOCTL_MOUNTMGR_QUERY_AUTO_MOUNT returned an unknown state",
        )),
    }
}

fn set_auto_mount(handle: &Handle, enabled: bool) -> Result<(), WinError> {
    let wanted = AutoMountState {
        state: if enabled {
            AUTO_MOUNT_ENABLED
        } else {
            AUTO_MOUNT_DISABLED
        },
    };
    ioctl::<AutoMountState, ()>(
        handle,
        IOCTL_MOUNTMGR_SET_AUTO_MOUNT,
        Some(&wanted),
        None,
        "IOCTL_MOUNTMGR_SET_AUTO_MOUNT",
    )
}

pub fn auto_mount_enabled() -> Result<bool, WinError> {
    let handle = open_device(MOUNT_MANAGER_PATH, GENERIC_READ)?;
    query_auto_mount(&handle)
}

static OWED: Mutex<Option<PathBuf>> = Mutex::new(None);

fn owed() -> MutexGuard<'static, Option<PathBuf>> {
    OWED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn record_error(error: std::io::Error) -> WinError {
    let code = error.raw_os_error().unwrap_or(0) as u32;
    WinError::new("WriteFile", code, format!("automount record: {error}"))
}

pub fn restore_left_off(folder: &Path) -> Result<bool, WinError> {
    if !automount_is_owed(folder) {
        return Ok(false);
    }
    let handle = open_device(MOUNT_MANAGER_PATH, GENERIC_READ | GENERIC_WRITE)?;
    let off = !query_auto_mount(&handle)?;
    if off {
        set_auto_mount(&handle, true)?;
    }
    forget_note(folder).map_err(record_error)?;
    Ok(off)
}

pub fn restore_owed_automount() {
    let folder = owed().clone();
    if let Some(folder) = folder {
        let _ = restore_left_off(&folder);
    }
}

pub struct AutoMountGuard {
    handle: Handle,
    previous_enabled: bool,
    restored: bool,
    record: Option<PathBuf>,
}

impl AutoMountGuard {
    pub fn disable() -> Result<AutoMountGuard, WinError> {
        let handle = open_device(MOUNT_MANAGER_PATH, GENERIC_READ | GENERIC_WRITE)?;
        let previous_enabled = query_auto_mount(&handle)?;
        set_auto_mount(&handle, false)?;
        Ok(AutoMountGuard {
            handle,
            previous_enabled,
            restored: false,
            record: None,
        })
    }

    pub fn disable_recorded(folder: &Path) -> Result<AutoMountGuard, WinError> {
        let handle = open_device(MOUNT_MANAGER_PATH, GENERIC_READ | GENERIC_WRITE)?;
        let enabled_now = query_auto_mount(&handle)?;
        let previous_enabled = note_before_disabling(folder, enabled_now).map_err(record_error)?;
        if previous_enabled {
            *owed() = Some(folder.to_path_buf());
        }
        let guard = AutoMountGuard {
            handle,
            previous_enabled,
            restored: false,
            record: previous_enabled.then(|| folder.to_path_buf()),
        };
        set_auto_mount(&guard.handle, false)?;
        Ok(guard)
    }

    fn restore_once(&mut self) -> Result<(), WinError> {
        if self.restored {
            return Ok(());
        }
        if self.previous_enabled {
            set_auto_mount(&self.handle, true)?;
        }
        if let Some(folder) = self.record.take() {
            *owed() = None;
            let _ = forget_note(&folder);
        }
        self.restored = true;
        Ok(())
    }

    pub fn restore(mut self) -> Result<(), WinError> {
        self.restore_once()
    }
}

impl Drop for AutoMountGuard {
    fn drop(&mut self) {
        let _ = self.restore_once();
    }
}

const VOLUME_SECTOR_PROBE_BYTES: usize = 4096;
const VOLUME_SIGNATURE_WINDOW_BYTES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolumeFlags {
    pub page_file: bool,
    pub hibernation_file: bool,
    pub encrypted: bool,
}

fn file_present(path: &str) -> Result<bool, WinError> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
    check_probe(attributes, last_error(), path)
}

fn names_present(device_path: &str, names: &[&str]) -> Result<bool, WinError> {
    any_present(
        names
            .iter()
            .map(|name| file_present(&root_file_path(device_path, name))),
    )
}

fn first_sector_on_disk(volume_device_path: &str) -> Result<Vec<u8>, WinError> {
    let extents = volume_extents(volume_device_path)?;
    let Some(extent) = extents.first() else {
        return Err(WinError::new(
            "IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS",
            ERROR_INVALID_DATA,
            format!("{volume_device_path} has no disk extent"),
        ));
    };
    let disk = open_device(&physical_drive_path(extent.disk_number), GENERIC_READ)?;
    let mut sector = vec![0u8; VOLUME_SECTOR_PROBE_BYTES];
    let read = read_positioned(&disk, extent.offset_bytes, &mut sector)?;
    if read != VOLUME_SECTOR_PROBE_BYTES {
        return Err(WinError::new(
            "ReadFile",
            ERROR_HANDLE_EOF,
            "short read of the first volume sector",
        ));
    }
    Ok(sector)
}

fn first_sector_is_encrypted(device_path: &str) -> Result<bool, WinError> {
    let sector = first_sector_on_disk(device_path)?;
    sector_is_bitlocker(&sector[..VOLUME_SIGNATURE_WINDOW_BYTES]).map_err(|error| {
        WinError::new(
            "ReadFile",
            ERROR_INVALID_DATA,
            format!("first volume sector: {error}"),
        )
    })
}

pub(crate) fn read_encryption_only(path: &str) -> Result<VolumeFlags, WinError> {
    let device_path = normalise_volume_path(path)?;
    Ok(VolumeFlags {
        page_file: false,
        hibernation_file: false,
        encrypted: encrypted_unless_proven_otherwise(first_sector_is_encrypted(&device_path))?,
    })
}

pub fn read_volume_flags(path: &str) -> Result<VolumeFlags, WinError> {
    let device_path = normalise_volume_path(path)?;
    Ok(VolumeFlags {
        page_file: names_present(&device_path, &PAGE_FILE_NAMES)?,
        hibernation_file: names_present(&device_path, &HIBERNATION_FILE_NAMES)?,
        encrypted: first_sector_is_encrypted(&device_path)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Ioctl as sdk;

    #[test]
    fn u_volume_ctl_code_reproduces_the_sdk_fsctl_values() {
        assert_eq!(ctl_code(9, 6, 0, 0), sdk::FSCTL_LOCK_VOLUME);
        assert_eq!(ctl_code(9, 7, 0, 0), sdk::FSCTL_UNLOCK_VOLUME);
        assert_eq!(ctl_code(9, 8, 0, 0), sdk::FSCTL_DISMOUNT_VOLUME);
    }

    #[test]
    fn u_volume_mount_manager_codes_match_the_header_values() {
        assert_eq!(IOCTL_MOUNTMGR_QUERY_AUTO_MOUNT, 0x006D_003C);
        assert_eq!(IOCTL_MOUNTMGR_SET_AUTO_MOUNT, 0x006D_C040);
    }

    #[test]
    fn u_volume_drive_letter_paths_are_accepted_as_given() {
        assert_eq!(normalise_volume_path(r"\\.\E:").unwrap(), r"\\.\E:");
        assert_eq!(normalise_volume_path(r"\\.\z:").unwrap(), r"\\.\z:");
    }

    #[test]
    fn u_volume_guid_paths_lose_exactly_one_trailing_backslash() {
        let guid = r"\\?\Volume{0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0}";
        assert_eq!(normalise_volume_path(guid).unwrap(), guid);
        assert_eq!(normalise_volume_path(&format!("{guid}\\")).unwrap(), guid);
        assert!(normalise_volume_path(&format!("{guid}\\\\")).is_err());
    }

    #[test]
    fn u_volume_physical_drives_and_other_paths_are_refused() {
        for path in [
            r"\\.\PhysicalDrive0",
            r"\\.\E:\",
            r"\\.\",
            r"\\.\1:",
            r"\\?\Volume{}\x",
            r"C:\",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1",
            "",
        ] {
            let error = normalise_volume_path(path).expect_err(path);
            assert_eq!(error.api(), "CreateFileW");
            assert_eq!(error.code(), ERROR_INVALID_NAME);
        }
    }

    #[test]
    fn u_volume_embedded_nul_is_refused_with_invalid_parameter() {
        let error = normalise_volume_path("\\\\.\\E:\0").expect_err("nul");
        assert_eq!(error.code(), ERROR_INVALID_PARAMETER);
    }

    #[test]
    fn u_volume_enumeration_lists_guid_paths() {
        let paths = enumerate_volume_paths().expect("enumerate volumes");
        assert!(!paths.is_empty());
        for path in &paths {
            assert!(path.starts_with(r"\\?\Volume{"), "{path}");
            assert!(path.ends_with("}\\"), "{path}");
            assert!(normalise_volume_path(path).is_ok(), "{path}");
        }
    }
}

#[cfg(all(test, feature = "live-vhd"))]
mod live_tests {
    use super::*;

    #[test]
    fn u_flags_08_the_sector_read_from_the_disk_is_the_boot_sector_of_the_volume() {
        let letter = std::env::var("GRAFT_LIVE_VHD_SCRATCH_LETTER")
            .expect("GRAFT_LIVE_VHD_SCRATCH_LETTER must name the scratch volume");
        let sector = first_sector_on_disk(&format!(r"\\.\{letter}:")).expect("read the sector");
        assert_eq!(&sector[3..11], b"NTFS    ");
    }
}
