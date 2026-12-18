use graft_winf::error::ERROR_NOT_ALL_ASSIGNED;
use graft_winf::{PrivilegeError, WinError};
use std::error::Error;

const NAME: &str = "SeManageVolumePrivilege";

#[test]
fn u_priv_not_elevated_is_refused() {
    assert_eq!(
        PrivilegeError::require_elevated(false),
        Err(PrivilegeError::NotElevated)
    );
}

#[test]
fn u_priv_elevated_is_accepted() {
    assert_eq!(PrivilegeError::require_elevated(true), Ok(()));
}

#[test]
fn u_priv_adjust_status_zero_is_success() {
    assert_eq!(PrivilegeError::check_adjust_status(0, NAME), Ok(()));
}

#[test]
fn u_priv_not_all_assigned_means_not_held() {
    assert_eq!(ERROR_NOT_ALL_ASSIGNED, 1300);
    assert_eq!(
        PrivilegeError::check_adjust_status(1300, NAME),
        Err(PrivilegeError::PrivilegeNotHeld { privilege: NAME })
    );
}

#[test]
fn u_priv_other_adjust_codes_are_call_errors() {
    for code in [1u32, 5, 1299, 1301, u32::MAX] {
        assert_eq!(
            PrivilegeError::check_adjust_status(code, NAME),
            Err(PrivilegeError::Call(WinError::new(
                "AdjustTokenPrivileges",
                code,
                NAME
            )))
        );
    }
}

#[test]
fn u_priv_messages_are_exact() {
    assert_eq!(
        PrivilegeError::NotElevated.to_string(),
        "process is not elevated"
    );
    assert_eq!(
        PrivilegeError::PrivilegeNotHeld { privilege: NAME }.to_string(),
        "privilege SeManageVolumePrivilege is not held by the process token"
    );
    assert_eq!(
        PrivilegeError::Call(WinError::new(
            "OpenProcessToken",
            5,
            "current process token"
        ))
        .to_string(),
        "OpenProcessToken failed with Win32 error 5: current process token"
    );
}

#[test]
fn u_priv_call_error_exposes_its_source() {
    let inner = WinError::new("LookupPrivilegeValueW", 1313, NAME);
    let error = PrivilegeError::from(inner.clone());
    assert_eq!(error, PrivilegeError::Call(inner.clone()));
    assert_eq!(
        error.source().expect("source present").to_string(),
        inner.to_string()
    );
    assert!(PrivilegeError::NotElevated.source().is_none());
    assert!(PrivilegeError::PrivilegeNotHeld { privilege: NAME }
        .source()
        .is_none());
}
