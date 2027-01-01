#![cfg(all(windows, feature = "live-vhd"))]

use graft_winf::{
    auto_mount_enabled, cancel_on_interrupt, session_end_window, AutoMountGuard, AUTOMOUNT_RECORD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SendMessageW, WM_ENDSESSION, WM_QUERYENDSESSION,
};

fn mountvol(flag: &str) {
    let status = std::process::Command::new("mountvol")
        .arg(flag)
        .status()
        .expect("run mountvol");
    assert!(status.success(), "mountvol {flag}: {status}");
}

#[test]
fn w37_windows_shutting_down_cancels_the_run_and_restores_automount() {
    let before = auto_mount_enabled().expect("query automount");
    let folder = std::env::temp_dir().join(format!("graft_w37_live_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    mountvol("/E");
    let token = cancel_on_interrupt().expect("handlers");
    let window = session_end_window().expect("a window") as *mut core::ffi::c_void;
    let guard = AutoMountGuard::disable_recorded(&folder).expect("disable automount");

    let allowed = unsafe { SendMessageW(window, WM_QUERYENDSESSION, 0, 0) };
    assert_eq!(allowed, 1);
    unsafe { SendMessageW(window, WM_ENDSESSION, 0, 0) };
    assert!(!token.is_cancelled(), "a shutdown that was called off");
    unsafe { SendMessageW(window, WM_ENDSESSION, 1, 0) };
    assert!(token.is_cancelled());
    assert!(auto_mount_enabled().expect("query automount"));
    assert!(!folder.join(AUTOMOUNT_RECORD).exists());

    drop(guard);
    mountvol(if before { "/E" } else { "/N" });
    let _ = std::fs::remove_dir_all(&folder);
}
