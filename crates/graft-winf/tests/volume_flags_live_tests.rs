#![cfg(all(windows, feature = "live-vhd"))]

use graft_winf::{read_disk_identity, read_volume_flags, VolumeFlags};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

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

fn device_path() -> String {
    format!(r"\\.\{}:", letter())
}

fn root_file(name: &str) -> PathBuf {
    PathBuf::from(format!(r"{}:\{}", letter(), name))
}

struct Planted(PathBuf);

impl Planted {
    fn at_root(name: &str) -> Planted {
        let path = root_file(name);
        std::fs::write(&path, b"x").expect("create the marker file at the volume root");
        Planted(path)
    }
}

impl Drop for Planted {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

const NONE: VolumeFlags = VolumeFlags {
    page_file: false,
    hibernation_file: false,
    encrypted: false,
};

#[test]
fn u_flags_01_a_fresh_ntfs_volume_reports_no_special_files_and_no_encryption() {
    let _serial = serialised();
    assert_eq!(read_volume_flags(&device_path()), Ok(NONE));
}

#[test]
fn u_flags_02_a_page_file_name_at_the_root_sets_only_the_page_file_flag() {
    let _serial = serialised();
    let expected = VolumeFlags {
        page_file: true,
        ..NONE
    };
    for name in ["pagefile.sys", "swapfile.sys"] {
        {
            let _planted = Planted::at_root(name);
            assert_eq!(read_volume_flags(&device_path()), Ok(expected), "{name}");
        }
        assert_eq!(
            read_volume_flags(&device_path()),
            Ok(NONE),
            "{name} removed"
        );
    }
}

#[test]
fn u_flags_03_a_hibernation_file_name_at_the_root_sets_only_the_hibernation_flag() {
    let _serial = serialised();
    {
        let _planted = Planted::at_root("hiberfil.sys");
        assert_eq!(
            read_volume_flags(&device_path()),
            Ok(VolumeFlags {
                hibernation_file: true,
                ..NONE
            })
        );
    }
    assert_eq!(read_volume_flags(&device_path()), Ok(NONE));
}

#[test]
fn u_flags_04_both_kinds_at_once_set_both_flags() {
    let _serial = serialised();
    let _page = Planted::at_root("pagefile.sys");
    let _hibernation = Planted::at_root("hiberfil.sys");
    assert_eq!(
        read_volume_flags(&device_path()),
        Ok(VolumeFlags {
            page_file: true,
            hibernation_file: true,
            encrypted: false,
        })
    );
}

#[test]
fn u_flags_05_a_volume_that_does_not_exist_is_an_error_and_never_a_default() {
    let _serial = serialised();
    let outcome = read_volume_flags(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\");
    assert!(outcome.is_err(), "{outcome:?}");
}

#[test]
fn u_flags_06_a_path_that_is_not_a_volume_is_refused_before_any_call() {
    let _serial = serialised();
    for path in [r"C:\", r"\\.\PhysicalDrive0", "", "R:"] {
        let error = read_volume_flags(path).expect_err(path);
        assert_eq!(error.api(), "CreateFileW", "{path}");
    }
}

#[test]
fn u_flags_07_the_scratch_vhd_is_not_a_storage_spaces_member() {
    let _serial = serialised();
    let index: u32 = std::env::var("GRAFT_LIVE_VHD_SCRATCH_DISK")
        .expect("GRAFT_LIVE_VHD_SCRATCH_DISK must hold the disk index of the scratch VHD")
        .parse()
        .expect("GRAFT_LIVE_VHD_SCRATCH_DISK must be a number");
    let identity = read_disk_identity(index).expect("read the scratch vhd");
    assert!(!identity.storage_spaces);
}
