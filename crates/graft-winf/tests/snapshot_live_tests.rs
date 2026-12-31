#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{system32, tool, try_tool};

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

fn one(set: SnapshotSet<WinDisk>) -> (String, WinDisk) {
    let SnapshotSet { id, mut devices } = set;
    assert_eq!(devices.len(), 1);
    (id, devices.remove(0))
}

fn second_letter() -> String {
    std::env::var("GRAFT_LIVE_VHD_SECOND_LETTER")
        .expect("GRAFT_LIVE_VHD_SECOND_LETTER must name a second formatted VHD volume")
}

fn volume_name(root: &str) -> String {
    let output = std::process::Command::new("mountvol")
        .args([root, "/L"])
        .output()
        .expect("mountvol");
    assert!(output.status.success(), "mountvol {root} /L failed");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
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
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (id, mut device) = one(provider.create(TIMEOUT).expect("snapshot"));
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
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (id, device) = one(provider.create(TIMEOUT).expect("snapshot"));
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
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (id, device) = one(provider.create(TIMEOUT).expect("snapshot"));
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
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (_, device) = one(provider.create(TIMEOUT).expect("snapshot"));
    let device_path = device.info().name.clone();
    drop(device);
    drop(provider);
    assert!(std::fs::File::open(&device_path).is_err());
}

#[test]
fn w_snap_04_two_snapshots_one_after_the_other_both_work() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let mut sectors = Vec::new();
    let mut paths = Vec::new();
    for _ in 0..2 {
        let (id, mut device) = one(provider.create(TIMEOUT).expect("snapshot"));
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
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (id, device) = one(provider.create(TIMEOUT).expect("snapshot"));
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
    let mut provider = WinSnapshotProvider::new(&[format!(r"{missing}:\")]).expect("provider");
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
    let error = WinSnapshotProvider::new(&[r"S:\folder"])
        .err()
        .expect("refused");
    assert_eq!(error.api(), "AddToSnapshotSet");
}

#[test]
fn w_snap_08_a_release_with_another_set_id_is_refused_and_the_snapshot_stays_readable() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (id, mut device) = one(provider.create(TIMEOUT).expect("snapshot"));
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
    let mut provider = WinSnapshotProvider::new(&[system]).expect("provider");
    let (id, mut device) = one(provider.create(TIMEOUT).expect("snapshot"));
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
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (id, device) = one(provider.create(TIMEOUT).expect("snapshot"));
    let from_shadow = device_length(&device.info().name);
    let from_volume = device_length(&format!(r"\\.\{}:", letter()));
    let reported = device.info().capacity_bytes;
    drop(device);
    provider.release(&id).expect("release");
    let from_volume = from_volume.expect("volume length");
    assert_eq!(from_shadow.expect("shadow device length"), from_volume);
    assert_eq!(reported, from_volume);
}

#[test]
fn w_snap_09_one_set_serves_the_old_content_of_two_volumes_in_the_order_asked() {
    let _serial = serialised();
    let first = Marker::new("w_snap_09_first.txt");
    let second = Marker(format!(r"{}:\w_snap_09_second.txt", second_letter()));
    std::fs::write(&first.0, b"old first").expect("write the first marker");
    std::fs::write(&second.0, b"old second").expect("write the second marker");
    let second_name = volume_name(&format!(r"{}:\", second_letter()));
    let mut provider = WinSnapshotProvider::new(&[root(), second_name]).expect("provider");
    let SnapshotSet { id, devices } = provider.create(TIMEOUT).expect("snapshot");
    let paths: Vec<String> = devices
        .iter()
        .map(|device| device.info().name.clone())
        .collect();
    std::fs::write(&first.0, b"new first").expect("overwrite the first marker");
    std::fs::write(&second.0, b"new second").expect("overwrite the second marker");
    let old_first =
        std::fs::read_to_string(format!(r"{}\w_snap_09_first.txt", paths[0])).map_err(|e| e.kind());
    let old_second = std::fs::read_to_string(format!(r"{}\w_snap_09_second.txt", paths[1]))
        .map_err(|e| e.kind());
    drop(devices);
    provider.release(&id).expect("release");
    assert_eq!(paths.len(), 2);
    assert_eq!(old_first, Ok("old first".to_string()));
    assert_eq!(old_second, Ok("old second".to_string()));
    for path in &paths {
        assert!(std::fs::File::open(path).is_err(), "{path} is still open");
    }
}

#[test]
fn w_snap_10_a_volume_that_cannot_be_added_fails_the_whole_set_and_holds_nothing() {
    let _serial = serialised();
    let missing = r"\\?\Volume{00000000-0000-0000-0000-000000000000}\".to_string();
    let mut provider = WinSnapshotProvider::new(&[root(), missing]).expect("provider");
    for _ in 0..2 {
        match provider.create(TIMEOUT) {
            Err(SnapshotError::CreateFailed(message)) => {
                assert!(message.contains("AddToSnapshotSet"), "{message}")
            }
            Err(other) => panic!("unexpected refusal: {other}"),
            Ok(_) => panic!("a set with a missing volume was created"),
        }
    }
}

#[test]
fn w_snap_05_no_volume_is_refused_before_vss_is_touched() {
    let empty: [&str; 0] = [];
    let error = WinSnapshotProvider::new(&empty).err().expect("refused");
    assert_eq!(error.api(), "AddToSnapshotSet");
}

struct TemporaryVolume {
    vhd: std::path::PathBuf,
    name: String,
}

fn diskpart_script(lines: &[String]) -> (std::path::PathBuf, String) {
    let path = std::env::temp_dir().join(format!("graft_set_{}.txt", std::process::id()));
    std::fs::write(&path, format!("{}\nexit\n", lines.join("\n")))
        .expect("write the diskpart script");
    let argument = path.display().to_string();
    (path, argument)
}

impl TemporaryVolume {
    fn create() -> TemporaryVolume {
        let vhd = std::env::temp_dir().join(format!("graft_set_{}.vhd", std::process::id()));
        let _ = std::fs::remove_file(&vhd);
        let mut volume = TemporaryVolume {
            vhd,
            name: String::new(),
        };
        let letter = ('J'..='P')
            .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
            .expect("a free drive letter");
        let file = volume.vhd.display().to_string();
        let (path, argument) = diskpart_script(&[
            format!("create vdisk file=\"{file}\" maximum=128 type=expandable"),
            format!("select vdisk file=\"{file}\""),
            "attach vdisk".to_string(),
            "create partition primary".to_string(),
            "format fs=ntfs quick label=GRAFTSET".to_string(),
            "remove all noerr".to_string(),
            format!("assign letter={letter}"),
        ]);
        tool(&system32("diskpart.exe"), &["/s", &argument]);
        let _ = std::fs::remove_file(&path);
        let point = format!(r"{letter}:\");
        volume.name = volume_name(&point);
        tool(&system32("mountvol.exe"), &[&point, "/D"]);
        volume
    }
}

impl Drop for TemporaryVolume {
    fn drop(&mut self) {
        let file = self.vhd.display().to_string();
        let (path, argument) = diskpart_script(&[
            format!("select vdisk file=\"{file}\""),
            "detach vdisk".to_string(),
        ]);
        let _ = try_tool(&system32("diskpart.exe"), &["/s", &argument]);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&self.vhd);
    }
}

#[test]
fn w_snap_11_a_dropped_two_volume_set_is_gone_and_its_disk_can_be_detached() {
    let _serial = serialised();
    for _ in 0..3 {
        let temporary = TemporaryVolume::create();
        let mut provider =
            WinSnapshotProvider::new(&[root(), temporary.name.clone()]).expect("provider");
        let SnapshotSet { devices, .. } = provider.create(TIMEOUT).expect("snapshot set");
        let paths: Vec<String> = devices
            .iter()
            .map(|device| device.info().name.clone())
            .collect();
        drop(devices);
        drop(provider);
        let left = paths
            .iter()
            .filter(|path| std::fs::File::open(path).is_ok())
            .count();
        assert_eq!((paths.len(), left), (2, 0));
    }
}

#[test]
fn w_snap_12_a_snapshot_reads_to_the_end_of_the_volume() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let (id, mut device) = one(provider.create(TIMEOUT).expect("snapshot"));
    let sector = u64::from(device.info().sector_size);
    let end = device.info().capacity_bytes;
    let boot = first_sector(&mut device);
    let mut last = vec![0u8; 1 << 16];
    device
        .read_at(end - (1 << 16), &mut last)
        .expect("read the last 64 KiB");
    assert_eq!(last[last.len() - sector as usize..], boot[..]);
    drop(device);
    provider.release(&id).expect("release");
}

#[test]
fn w34_a_snapshot_that_outlasts_the_timeout_is_refused_and_the_next_one_works() {
    let _serial = serialised();
    let mut provider = WinSnapshotProvider::new(&[root()]).expect("provider");
    let refused = provider
        .create(Duration::from_millis(1))
        .err()
        .expect("a snapshot cannot be made in 1 ms")
        .to_string();
    assert!(refused.contains("snapshot timeout"), "{refused}");
    let (id, device) = one(provider.create(TIMEOUT).expect("snapshot"));
    drop(device);
    provider.release(&id).expect("release");
}
