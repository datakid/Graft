#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{system32, tool};

use graft_engine::device::BlockDevice;
use graft_engine::snapshot::{SnapshotError, SnapshotProvider, SnapshotSet};
use graft_winf::{device_length, WinDisk, WinSnapshotProvider};
use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(120);

static SERIAL: Mutex<()> = Mutex::new(());

fn serialised() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn single(set: SnapshotSet<WinDisk>) -> (String, WinDisk) {
    let SnapshotSet { id, mut devices } = set;
    assert_eq!(devices.len(), 1);
    (id, devices.remove(0))
}

fn letter() -> String {
    std::env::var("GRAFT_LIVE_VHD_SCRATCH_LETTER").expect(
        "GRAFT_LIVE_VHD_SCRATCH_LETTER must name the drive letter of the formatted scratch VHD volume",
    )
}

fn root() -> String {
    format!(r"{}:\", letter())
}

fn volume_sector(length: usize) -> Vec<u8> {
    let mut volume = std::fs::File::open(format!(r"\\.\{}:", letter())).expect("open the volume");
    let mut bytes = vec![0u8; length];
    volume.read_exact(&mut bytes).expect("read the volume");
    bytes
}

fn first_sector(device: &mut WinDisk) -> Vec<u8> {
    let mut bytes = vec![0u8; device.info().sector_size as usize];
    device.read_at(0, &mut bytes).expect("read the snapshot");
    bytes
}

struct Marker(String);

impl Marker {
    fn new(name: &str) -> Marker {
        Marker(format!(r"{}:\{}", letter(), name))
    }
}

impl Drop for Marker {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn w_snap_01_a_snapshot_of_the_scratch_volume_reads_the_volumes_first_sector() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (id, mut device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let from_snapshot = first_sector(&mut device);
    let from_volume = volume_sector(from_snapshot.len());
    drop(device);
    provider.release(&id).expect("release");
    assert_eq!(from_snapshot, from_volume);
    assert!(from_snapshot.iter().any(|byte| *byte != 0));
}

#[test]
fn w_snap_02_the_snapshot_serves_the_old_text_and_the_volume_the_new_text() {
    let _serial = serialised();
    let marker = Marker::new("w_snap_02_marker.txt");
    std::fs::write(&marker.0, b"old text").expect("write the marker");
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (id, device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let device_path = device.info().name.clone();
    std::fs::write(&marker.0, b"new text").expect("overwrite the marker");
    let old = std::fs::read_to_string(format!(r"{device_path}\w_snap_02_marker.txt"));
    let new = std::fs::read_to_string(&marker.0);
    drop(device);
    provider.release(&id).expect("release");
    assert_eq!(old.expect("read through the snapshot"), "old text");
    assert_eq!(new.expect("read through the volume"), "new text");
}

#[test]
fn w_snap_03_after_release_the_device_path_no_longer_opens() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (id, device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let device_path = device.info().name.clone();
    let opens_while_held = std::fs::File::open(&device_path).is_ok();
    drop(device);
    provider.release(&id).expect("release");
    let opens_after = std::fs::File::open(&device_path).is_ok();
    assert!(opens_while_held);
    assert!(!opens_after);
}

#[test]
fn w_snap_03_dropping_the_provider_deletes_the_snapshot() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (_, device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let device_path = device.info().name.clone();
    drop(device);
    drop(provider);
    assert!(std::fs::File::open(&device_path).is_err());
}

#[test]
fn w_snap_04_two_snapshots_one_after_the_other_both_work() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let mut sectors = Vec::new();
    let mut paths = Vec::new();
    for _ in 0..2 {
        let (id, mut device) = single(provider.create(TIMEOUT).expect("snapshot"));
        sectors.push(first_sector(&mut device));
        paths.push(device.info().name.clone());
        drop(device);
        provider.release(&id).expect("release");
    }
    assert_eq!(sectors[0], sectors[1]);
    assert_ne!(paths[0], paths[1]);
}

#[test]
fn w_snap_04_a_second_create_while_one_is_held_is_refused() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (id, device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let second = provider.create(TIMEOUT);
    drop(device);
    provider.release(&id).expect("release");
    assert!(matches!(second, Err(SnapshotError::CreateFailed(_))));
}

#[test]
fn w_snap_05_a_missing_drive_letter_refuses_naming_add_to_snapshot_set() {
    let _serial = serialised();
    let missing = ('D'..='Z')
        .rev()
        .find(|candidate| !Path::new(&format!(r"{candidate}:\")).exists())
        .expect("a free drive letter");
    let mut provider = WinSnapshotProvider::new(&format!(r"{missing}:\")).expect("provider");
    let outcome = provider.create(TIMEOUT);
    match outcome {
        Err(SnapshotError::CreateFailed(message)) => {
            assert!(message.contains("AddToSnapshotSet"), "{message}")
        }
        Err(other) => panic!("unexpected refusal: {other}"),
        Ok(_) => panic!("a snapshot of a missing drive was created"),
    }
}

#[test]
fn w_snap_05_a_path_that_is_not_a_drive_root_is_refused_naming_add_to_snapshot_set() {
    let error = WinSnapshotProvider::new(r"S:\folder")
        .err()
        .expect("refused");
    assert_eq!(error.api(), "AddToSnapshotSet");
}

#[test]
fn w_snap_08_a_release_with_another_set_id_is_refused_and_the_snapshot_stays_readable() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (id, mut device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let other = "{00000000-0000-0000-0000-000000000000}";
    let refused = provider.release(other);
    let from_snapshot = first_sector(&mut device);
    let path = device.info().name.clone();
    let still_opens = std::fs::File::open(&path).is_ok();
    drop(device);
    let released = provider.release(&id);
    assert_ne!(id, other);
    assert!(
        matches!(refused, Err(SnapshotError::ReleaseFailed(_))),
        "{refused:?}"
    );
    assert!(still_opens);
    assert!(from_snapshot.iter().any(|byte| *byte != 0));
    released.expect("release the held set");
}

#[test]
fn w_snap_06_snapshot_of_the_system_volume() {
    let _serial = serialised();
    let system = format!(r"{}\", std::env::var("SystemDrive").expect("SystemDrive"));
    let mut provider = WinSnapshotProvider::new(&system).expect("provider");
    let (id, mut device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let sector = first_sector(&mut device);
    let path = device.info().name.clone();
    drop(device);
    provider.release(&id).expect("release");
    assert_eq!(&sector[3..11], b"NTFS    ");
    assert!(std::fs::File::open(&path).is_err(), "{path}");
}

#[test]
fn w_snap_07_snapshot_length_matches_the_volume() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (id, device) = single(provider.create(TIMEOUT).expect("snapshot"));
    let from_shadow = device_length(&device.info().name);
    let from_volume = device_length(&format!(r"\\.\{}:", letter()));
    let reported = device.info().capacity_bytes;
    drop(device);
    provider.release(&id).expect("release");
    let from_volume = from_volume.expect("volume length");
    assert_eq!(from_shadow.expect("shadow device length"), from_volume);
    assert_eq!(reported, from_volume);
}

struct SecondVolume {
    vhd: std::path::PathBuf,
    root: String,
}

impl SecondVolume {
    fn script(&self, lines: &[String]) {
        let path = std::env::temp_dir().join(format!("graft_set_{}.txt", std::process::id()));
        std::fs::write(&path, format!("{}\nexit\n", lines.join("\n")))
            .expect("write the diskpart script");
        tool(
            &system32("diskpart.exe"),
            &["/s", &path.display().to_string()],
        );
        let _ = std::fs::remove_file(&path);
    }

    fn create() -> SecondVolume {
        let vhd = std::env::temp_dir().join(format!("graft_set_{}.vhd", std::process::id()));
        let _ = std::fs::remove_file(&vhd);
        let mut volume = SecondVolume {
            vhd,
            root: String::new(),
        };
        let letter = ('J'..='Q')
            .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
            .expect("a free drive letter");
        let file = volume.vhd.display().to_string();
        volume.script(&[
            format!("create vdisk file=\"{file}\" maximum=128 type=expandable"),
            format!("select vdisk file=\"{file}\""),
            "attach vdisk".to_string(),
            "create partition primary".to_string(),
            "format fs=ntfs quick label=GRAFTSET".to_string(),
            "remove all noerr".to_string(),
            format!("assign letter={letter}"),
        ]);
        let point = format!(r"{letter}:\");
        let listed = tool(&system32("mountvol.exe"), &[&point, "/L"]);
        volume.root = listed.trim().to_string();
        tool(&system32("mountvol.exe"), &[&point, "/D"]);
        assert!(volume.root.starts_with(r"\\?\Volume{"), "{listed}");
        volume
    }
}

impl Drop for SecondVolume {
    fn drop(&mut self) {
        let file = self.vhd.display().to_string();
        let path = std::env::temp_dir().join(format!("graft_set_{}_off.txt", std::process::id()));
        let script = format!("select vdisk file=\"{file}\"\ndetach vdisk\nexit\n");
        if std::fs::write(&path, script).is_ok() {
            let _ = boot_support::try_tool(
                &system32("diskpart.exe"),
                &["/s", &path.display().to_string()],
            );
            let _ = std::fs::remove_file(&path);
        }
        let _ = std::fs::remove_file(&self.vhd);
    }
}

fn missing_root() -> String {
    let letter = ('D'..='Z')
        .rev()
        .find(|candidate| !Path::new(&format!(r"{candidate}:\")).exists())
        .expect("a free drive letter");
    format!(r"{letter}:\")
}

fn refusal_of(volumes: &[String]) -> String {
    let mut provider = WinSnapshotProvider::for_volumes(volumes).expect("provider");
    match provider.create(TIMEOUT) {
        Err(SnapshotError::CreateFailed(message)) => message,
        Err(other) => panic!("unexpected refusal: {other}"),
        Ok(_) => panic!("a snapshot set was created"),
    }
}

#[test]
fn w_snap_09_one_set_over_two_volumes_serves_both_old_contents_in_the_order_given() {
    let _serial = serialised();
    let second = SecondVolume::create();
    let marker = Marker::new("w_snap_09_marker.txt");
    let second_marker = format!("{}w_snap_09_marker.txt", second.root);
    std::fs::write(&marker.0, b"old scratch").expect("write the scratch marker");
    std::fs::write(&second_marker, b"old second").expect("write the second marker");
    let mut provider =
        WinSnapshotProvider::for_volumes(&[second.root.clone(), root()]).expect("provider");
    let SnapshotSet { id, devices } = provider.create(TIMEOUT).expect("snapshot set");
    let paths: Vec<String> = devices
        .iter()
        .map(|device| device.info().name.clone())
        .collect();
    let lengths: Vec<u64> = devices
        .iter()
        .map(|device| device.info().capacity_bytes)
        .collect();
    std::fs::write(&marker.0, b"new scratch").expect("overwrite the scratch marker");
    std::fs::write(&second_marker, b"new second").expect("overwrite the second marker");
    let old: Vec<std::io::Result<String>> = paths
        .iter()
        .map(|path| std::fs::read_to_string(format!(r"{path}\w_snap_09_marker.txt")))
        .collect();
    drop(devices);
    provider.release(&id).expect("release");
    let left: Vec<&String> = paths
        .iter()
        .filter(|path| std::fs::File::open(path).is_ok())
        .collect();
    let old: Vec<String> = old
        .into_iter()
        .map(|text| text.expect("read through the snapshot"))
        .collect();
    assert_eq!(old, ["old second", "old scratch"]);
    assert!(lengths[0] > lengths[1], "{lengths:?}");
    assert_ne!(paths[0], paths[1]);
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn w_snap_10_dropping_the_provider_deletes_every_snapshot_of_the_set() {
    let _serial = serialised();
    let second = SecondVolume::create();
    let mut provider =
        WinSnapshotProvider::for_volumes(&[root(), second.root.clone()]).expect("provider");
    let SnapshotSet { devices, .. } = provider.create(TIMEOUT).expect("snapshot set");
    let paths: Vec<String> = devices
        .iter()
        .map(|device| device.info().name.clone())
        .collect();
    let opened = paths
        .iter()
        .filter(|path| std::fs::File::open(path).is_ok())
        .count();
    drop(devices);
    drop(provider);
    let left = paths
        .iter()
        .filter(|path| std::fs::File::open(path).is_ok())
        .count();
    assert_eq!((paths.len(), opened, left), (2, 2, 0));
}

#[test]
fn w_snap_11_a_set_with_one_volume_that_cannot_be_added_is_refused_whole() {
    let _serial = serialised();
    for volumes in [[root(), missing_root()], [root(), root()]] {
        let message = refusal_of(&volumes);
        assert!(message.contains("AddToSnapshotSet"), "{message}");
    }
    let mut provider = WinSnapshotProvider::new(&root()).expect("provider");
    let (id, device) = single(provider.create(TIMEOUT).expect("snapshot"));
    drop(device);
    provider.release(&id).expect("release");
}

#[test]
fn w_snap_11_an_empty_volume_list_is_refused_naming_add_to_snapshot_set() {
    let error = WinSnapshotProvider::for_volumes::<&str>(&[])
        .err()
        .expect("refused");
    assert_eq!(error.api(), "AddToSnapshotSet");
}
