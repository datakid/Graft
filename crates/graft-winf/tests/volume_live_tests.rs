#![cfg(all(windows, feature = "live-vhd"))]

use graft_winf::{
    auto_mount_enabled, lock_and_dismount, lock_for_reading, restore_left_off,
    restore_owed_automount, AutoMountGuard, AUTOMOUNT_RECORD,
};
use std::fs::File;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

fn serialised() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn letter() -> String {
    std::env::var("GRAFT_LIVE_VHD_LETTER")
        .expect("GRAFT_LIVE_VHD_LETTER must name the drive letter of the formatted test VHD volume")
}

fn device_path() -> String {
    format!(r"\\.\{}:", letter())
}

#[test]
fn u_lock_01_lock_and_dismount_succeeds_on_the_test_volume() {
    let _serial = serialised();
    let lock = lock_and_dismount(&device_path()).expect("lock and dismount the test volume");
    assert_eq!(lock.release(), Ok(()));
}

#[test]
fn u_lock_02_a_volume_held_open_is_refused_cleanly() {
    let _serial = serialised();
    let holder_path = format!("{}:\\graft-live-holder.bin", letter());
    let holder = File::create(&holder_path).expect("create the holder file");
    let outcome = lock_and_dismount(&device_path());
    drop(holder);
    std::fs::remove_file(&holder_path).expect("remove the holder file");
    let error = outcome
        .err()
        .expect("a volume with an open file must be refused");
    assert_eq!(error.api(), "DeviceIoControl");
    assert_eq!(error.context(), "FSCTL_LOCK_VOLUME");
}

#[test]
fn u_lock_03_automount_is_restored_after_a_run_and_after_an_abort() {
    let _serial = serialised();
    let before = auto_mount_enabled().expect("query automount");
    let guard = AutoMountGuard::disable().expect("disable automount");
    assert!(!auto_mount_enabled().expect("query while disabled"));
    guard.restore().expect("restore automount");
    assert_eq!(auto_mount_enabled().expect("query after restore"), before);

    let aborted = catch_unwind(AssertUnwindSafe(|| {
        let _guard = AutoMountGuard::disable().expect("disable automount");
        assert!(!auto_mount_enabled().expect("query while disabled"));
        panic!("simulated abort");
    }));
    assert!(aborted.is_err());
    assert_eq!(auto_mount_enabled().expect("query after abort"), before);
}

#[test]
fn u_lock_04_a_read_only_handle_locks_and_dismounts_and_keeps_what_was_written() {
    let _serial = serialised();
    let path = format!(r"{}:\graft-held.bin", letter());
    std::fs::write(&path, b"written just before the lock").expect("write");
    let lock = lock_for_reading(&device_path()).expect("lock with a read-only handle");
    assert!(File::open(&path).is_err(), "a locked volume opens no files");
    assert_eq!(lock.release(), Ok(()));
    assert_eq!(
        std::fs::read(&path).expect("read after release"),
        b"written just before the lock"
    );
    std::fs::remove_file(&path).expect("remove");
}

fn mountvol(flag: &str) {
    let status = std::process::Command::new("mountvol")
        .arg(flag)
        .status()
        .expect("run mountvol");
    assert!(status.success(), "mountvol {flag}: {status}");
}

#[test]
fn w36_a_run_that_never_restored_is_put_right_from_its_note() {
    let _serial = serialised();
    let before = auto_mount_enabled().expect("query automount");
    let folder = std::env::temp_dir().join(format!("graft_w36_live_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let note = folder.join(AUTOMOUNT_RECORD);
    let on = || auto_mount_enabled().expect("query automount");
    let off_noted = || AutoMountGuard::disable_recorded(&folder).expect("disable automount");
    mountvol("/E");

    std::mem::forget(off_noted());
    assert!(!on() && note.is_file());
    assert!(restore_left_off(&folder).expect("restore from the note"));
    assert!(on() && !note.exists());
    assert!(!restore_left_off(&folder).expect("nothing left to restore"));

    off_noted().restore().expect("restore automount");
    assert!(on() && !note.exists());

    let guard = off_noted();
    restore_owed_automount();
    assert!(on() && !note.exists());
    drop(guard);

    std::mem::forget(off_noted());
    drop(off_noted());
    assert!(on() && !note.exists(), "the second run lost the setting");

    mountvol("/N");
    let guard = off_noted();
    assert!(!note.exists());
    drop(guard);
    assert!(!on() && !restore_left_off(&folder).expect("nothing to restore"));

    mountvol(if before { "/E" } else { "/N" });
    let _ = std::fs::remove_dir_all(&folder);
}
