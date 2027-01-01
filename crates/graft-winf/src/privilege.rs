use crate::error::{PrivilegeError, WinError};
use crate::ffi::last_error;
use crate::handle::Handle;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use windows_sys::Win32::Foundation::{ERROR_PRIVILEGE_NOT_HELD, HANDLE, LUID};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenElevation,
    LUID_AND_ATTRIBUTES, SE_BACKUP_NAME, SE_MANAGE_VOLUME_NAME, SE_PRIVILEGE_ENABLED,
    SE_RESTORE_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const MANAGE_VOLUME: &str = "SeManageVolumePrivilege";

fn open_process_token(access: u32) -> Result<Handle, WinError> {
    let mut token: HANDLE = ptr::null_mut();
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut token) };
    if opened == 0 {
        return Err(WinError::new(
            "OpenProcessToken",
            last_error(),
            "current process token",
        ));
    }
    unsafe { Handle::from_raw("OpenProcessToken", token) }
}

pub fn is_elevated() -> Result<bool, WinError> {
    let token = open_process_token(TOKEN_QUERY)?;
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned = 0u32;
    let queried = unsafe {
        GetTokenInformation(
            token.raw(),
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    if queried == 0 {
        return Err(WinError::new(
            "GetTokenInformation",
            last_error(),
            "TokenElevation",
        ));
    }
    Ok(elevation.TokenIsElevated != 0)
}

pub struct PrivilegeGuard {
    token: Handle,
    previous: Option<TOKEN_PRIVILEGES>,
}

impl PrivilegeGuard {
    pub fn restore(mut self) -> Result<(), WinError> {
        self.restore_once()
    }

    fn restore_once(&mut self) -> Result<(), WinError> {
        let Some(previous) = self.previous.take() else {
            return Ok(());
        };
        let adjusted = unsafe {
            AdjustTokenPrivileges(
                self.token.raw(),
                0,
                &previous,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if adjusted == 0 {
            return Err(WinError::new(
                "AdjustTokenPrivileges",
                last_error(),
                "restore previous privilege state",
            ));
        }
        Ok(())
    }
}

impl Drop for PrivilegeGuard {
    fn drop(&mut self) {
        let _ = self.restore_once();
    }
}

fn enable(
    name: windows_sys::core::PCWSTR,
    display: &'static str,
) -> Result<PrivilegeGuard, PrivilegeError> {
    let token = open_process_token(TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES)?;
    let mut luid = LUID {
        LowPart: 0,
        HighPart: 0,
    };
    let found = unsafe { LookupPrivilegeValueW(ptr::null(), name, &mut luid) };
    if found == 0 {
        return Err(WinError::new("LookupPrivilegeValueW", last_error(), display).into());
    }
    let wanted = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    let mut previous = TOKEN_PRIVILEGES {
        PrivilegeCount: 0,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: 0,
        }],
    };
    let mut returned = 0u32;
    let adjusted = unsafe {
        AdjustTokenPrivileges(
            token.raw(),
            0,
            &wanted,
            size_of::<TOKEN_PRIVILEGES>() as u32,
            &mut previous,
            &mut returned,
        )
    };
    if adjusted == 0 {
        return Err(WinError::new("AdjustTokenPrivileges", last_error(), display).into());
    }
    PrivilegeError::check_adjust_status(last_error(), display)?;
    let previous = if previous.PrivilegeCount == 0 {
        None
    } else {
        Some(previous)
    };
    Ok(PrivilegeGuard { token, previous })
}

pub(crate) fn enable_manage_volume_given(elevated: bool) -> Result<PrivilegeGuard, PrivilegeError> {
    PrivilegeError::require_elevated(elevated)?;
    enable(SE_MANAGE_VOLUME_NAME, MANAGE_VOLUME)
}

pub fn enable_manage_volume() -> Result<PrivilegeGuard, PrivilegeError> {
    enable_manage_volume_given(is_elevated()?)
}

pub(crate) fn enable_hive_access() -> Result<[PrivilegeGuard; 2], WinError> {
    let refused = |error: PrivilegeError| {
        WinError::new(
            "AdjustTokenPrivileges",
            ERROR_PRIVILEGE_NOT_HELD,
            error.to_string(),
        )
    };
    Ok([
        enable(SE_BACKUP_NAME, "SeBackupPrivilege").map_err(refused)?,
        enable(SE_RESTORE_NAME, "SeRestorePrivilege").map_err(refused)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};
    use windows_sys::Win32::Security::SE_CREATE_TOKEN_NAME;

    static TOKEN_PRIVILEGES: Mutex<()> = Mutex::new(());

    fn hold_token() -> MutexGuard<'static, ()> {
        TOKEN_PRIVILEGES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn w_priv_01_refuses_when_not_elevated() {
        let _token = hold_token();
        assert_eq!(
            enable_manage_volume_given(false).err(),
            Some(PrivilegeError::NotElevated)
        );
        let elevated = is_elevated().expect("query token elevation");
        let outcome = enable_manage_volume();
        if elevated {
            assert_ne!(outcome.err(), Some(PrivilegeError::NotElevated));
        } else {
            assert_eq!(outcome.err(), Some(PrivilegeError::NotElevated));
        }
    }

    #[test]
    fn u_priv_unheld_privilege_is_reported_not_held() {
        let _token = hold_token();
        let outcome = enable(SE_CREATE_TOKEN_NAME, "SeCreateTokenPrivilege");
        assert_eq!(
            outcome.err(),
            Some(PrivilegeError::PrivilegeNotHeld {
                privilege: "SeCreateTokenPrivilege"
            })
        );
    }

    #[test]
    fn u_priv_elevation_query_is_stable() {
        let first = is_elevated().expect("first query");
        let second = is_elevated().expect("second query");
        assert_eq!(first, second);
    }

    #[test]
    fn u_priv_guard_restores_the_previous_state_on_drop() {
        let _token = hold_token();
        match enable_manage_volume() {
            Ok(first) => {
                let changed = first.previous.is_some();
                drop(first);
                let second = enable_manage_volume().expect("enable again after restore");
                assert_eq!(second.previous.is_some(), changed);
            }
            Err(error) => assert!(matches!(
                error,
                PrivilegeError::NotElevated | PrivilegeError::PrivilegeNotHeld { .. }
            )),
        }
    }
}
