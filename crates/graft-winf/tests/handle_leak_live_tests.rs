#![cfg(all(windows, feature = "live-vhd"))]

use graft_engine::device::BlockDevice;
use graft_engine::snapshot::{SnapshotProvider, SnapshotSet};
use graft_winf::{
    enumerate_disk_facts, enumerate_disk_identities, lock_and_dismount, open_source,
    WinSnapshotProvider,
};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

const TIMEOUT: Duration = Duration::from_secs(120);
const WARM_UP: usize = 5;
const ROUNDS: usize = 50;
const SLACK: u32 = 25;

static SERIAL: Mutex<()> = Mutex::new(());

fn serialised() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn disk_index() -> u32 {
    std::env::var("GRAFT_LIVE_VHD_DISK")
        .expect("GRAFT_LIVE_VHD_DISK")
        .parse()
        .expect("a disk number")
}

fn letter() -> String {
    std::env::var("GRAFT_LIVE_VHD_SCRATCH_LETTER").expect("GRAFT_LIVE_VHD_SCRATCH_LETTER")
}

fn handle_count() -> u32 {
    let mut count = 0u32;
    let done = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) };
    assert_ne!(done, 0);
    count
}

fn assert_no_growth(what: &str, mut round: impl FnMut()) {
    for _ in 0..WARM_UP {
        round();
    }
    let before = handle_count();
    for _ in 0..ROUNDS {
        round();
    }
    let after = handle_count();
    assert!(
        after <= before + SLACK,
        "{what}: {before} handles before {ROUNDS} rounds, {after} after"
    );
}

fn read_first_sector(disk: &mut impl BlockDevice) {
    let mut sector = vec![0u8; disk.info().sector_size as usize];
    disk.read_at(0, &mut sector).expect("read the first sector");
}

#[test]
fn w_leak_01_the_handle_count_sees_a_handle_that_is_never_closed() {
    let _serial = serialised();
    let before = handle_count();
    for _ in 0..ROUNDS {
        std::mem::forget(open_source(disk_index()).expect("open the disk"));
    }
    let after = handle_count();
    assert!(
        after >= before + ROUNDS as u32,
        "{before} before, {after} after"
    );
}

#[test]
fn w_leak_02_opening_and_closing_disks_does_not_grow_the_handle_count() {
    let _serial = serialised();
    assert_no_growth("disks", || {
        let mut disk = open_source(disk_index()).expect("open the disk");
        read_first_sector(&mut disk);
        enumerate_disk_identities().expect("identities");
        enumerate_disk_facts().expect("facts");
    });
}

#[test]
fn w_leak_03_locking_a_volume_does_not_grow_the_handle_count() {
    let _serial = serialised();
    let volume = format!(r"\\.\{}:", letter());
    assert_no_growth("locks", || {
        let lock = lock_and_dismount(&volume).expect("lock and dismount");
        lock.release().expect("unlock");
        drop(lock_and_dismount(&volume).expect("lock again"));
    });
}

#[test]
fn w_leak_04_snapshots_do_not_grow_the_handle_count() {
    let _serial = serialised();
    let root = format!(r"{}:\", letter());
    let mut release = false;
    assert_no_growth("snapshots", || {
        let mut provider = WinSnapshotProvider::new(&[root.clone()]).expect("provider");
        let SnapshotSet { id, mut devices } = provider.create(TIMEOUT).expect("snapshot");
        read_first_sector(&mut devices[0]);
        drop(devices);
        release = !release;
        if release {
            provider.release(&id).expect("release");
        }
    });
}
