#![cfg(all(windows, feature = "live-vhd"))]

use graft_core::DiskFacts;
use graft_winf::enumerate_disk_facts;

fn index_of(name: &str) -> u32 {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} must be set by the live job"))
        .parse()
        .unwrap_or_else(|_| panic!("{name} must be a disk index"))
}

fn facts() -> Vec<DiskFacts> {
    enumerate_disk_facts().expect("enumerate the disk facts")
}

fn disk(all: &[DiskFacts], index: u32) -> &DiskFacts {
    all.iter()
        .find(|candidate| candidate.index == index)
        .unwrap_or_else(|| panic!("disk {index} is missing from the facts"))
}

#[test]
fn u_facts_01_the_live_vhds_are_listed_and_none_is_flagged_system_or_boot() {
    let all = facts();
    for name in [
        "GRAFT_LIVE_VHD_DISK",
        "GRAFT_LIVE_VHD_DISPOSABLE_DISK",
        "GRAFT_LIVE_VHD_SCRATCH_DISK",
    ] {
        let found = disk(&all, index_of(name));
        assert!(!found.system_flag, "{name} system flag");
        assert!(!found.boot_flag, "{name} boot flag");
    }
}

#[test]
fn u_facts_02_the_main_vhd_carries_one_labelled_ntfs_volume_on_its_drive_letter() {
    let all = facts();
    let main = disk(&all, index_of("GRAFT_LIVE_VHD_DISK"));
    assert_eq!(main.volumes.len(), 1, "{:?}", main.volumes);
    let volume = &main.volumes[0];
    let letter = std::env::var("GRAFT_LIVE_VHD_LETTER").expect("GRAFT_LIVE_VHD_LETTER");
    assert_eq!(volume.mount_point, Some(format!(r"{letter}:\")));
    assert_eq!(volume.label, "GRAFTLIVE");
    assert_eq!(volume.fs, "NTFS");
    assert_eq!(volume.disk_index, main.index);
    assert!(volume.guid_path.starts_with(r"\\?\Volume{"));
    assert!(!volume.encrypted && !volume.page_file && !volume.hibernation_file);
    assert!(volume.offset_bytes > 0);
    assert!(volume.len_bytes > 0);
    assert!(volume.offset_bytes + volume.len_bytes <= main.capacity_bytes);
}

#[test]
fn u_facts_03_the_disposable_vhd_has_no_volumes() {
    let all = facts();
    let spare = disk(&all, index_of("GRAFT_LIVE_VHD_DISPOSABLE_DISK"));
    assert!(spare.volumes.is_empty(), "{:?}", spare.volumes);
}

#[test]
fn u_facts_04_the_scratch_vhd_carries_one_ntfs_volume_on_its_drive_letter() {
    let all = facts();
    let scratch = disk(&all, index_of("GRAFT_LIVE_VHD_SCRATCH_DISK"));
    assert_eq!(scratch.volumes.len(), 1, "{:?}", scratch.volumes);
    let letter =
        std::env::var("GRAFT_LIVE_VHD_SCRATCH_LETTER").expect("GRAFT_LIVE_VHD_SCRATCH_LETTER");
    assert_eq!(scratch.volumes[0].mount_point, Some(format!(r"{letter}:\")));
    assert_eq!(scratch.volumes[0].fs, "NTFS");
}

#[test]
fn u_facts_05_the_disk_that_holds_the_windows_directory_is_flagged_system_and_boot() {
    let all = facts();
    let holder: Vec<&DiskFacts> = all
        .iter()
        .filter(|candidate| {
            candidate
                .volumes
                .iter()
                .any(|volume| volume.mount_point.as_deref() == Some(r"C:\"))
        })
        .collect();
    assert_eq!(holder.len(), 1, "one disk holds C:");
    assert!(holder[0].system_flag);
    assert!(holder[0].boot_flag);
}

#[test]
fn u_facts_06_every_volume_lies_inside_the_disk_that_lists_it() {
    let all = facts();
    for candidate in &all {
        for volume in &candidate.volumes {
            assert_eq!(volume.disk_index, candidate.index, "{}", volume.guid_path);
            assert!(
                volume.offset_bytes + volume.len_bytes <= candidate.capacity_bytes,
                "{} on disk {}",
                volume.guid_path,
                candidate.index
            );
        }
    }
}
