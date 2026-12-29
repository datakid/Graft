#![cfg(all(windows, feature = "live-vhd"))]

use graft_core::facts::BusType;
use graft_winf::{enumerate_disk_identities, read_disk_identity};

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set by the live job"))
}

fn disk_index() -> u32 {
    variable("GRAFT_LIVE_VHD_DISK")
        .parse()
        .expect("GRAFT_LIVE_VHD_DISK must be a disk index")
}

fn disk_bytes() -> u64 {
    variable("GRAFT_LIVE_VHD_BYTES")
        .parse()
        .expect("GRAFT_LIVE_VHD_BYTES must be a byte count")
}

#[test]
fn u_enum_01_vhd_identity_matches_what_the_live_job_created() {
    let identity = read_disk_identity(disk_index()).expect("read the test vhd");
    assert_eq!(identity.index, disk_index());
    assert_eq!(identity.capacity_bytes, disk_bytes());
    assert_eq!(identity.sector_size, 512);
    assert_eq!(identity.capacity_bytes % u64::from(identity.sector_size), 0);
    assert_eq!(identity.bus, BusType::Virtual);
    assert!(!identity.removable);
    assert!(!identity.dynamic);
    assert!(!identity.storage_spaces);
    assert!(
        identity.model.contains("Virtual Disk"),
        "{}",
        identity.model
    );
}

#[test]
fn u_enum_01_enumeration_lists_the_vhd_once_with_ascending_unique_indexes() {
    let disks = enumerate_disk_identities().expect("enumerate disks");
    let indexes: Vec<u32> = disks.iter().map(|disk| disk.index).collect();
    let mut sorted = indexes.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(indexes, sorted);
    assert_eq!(
        indexes
            .iter()
            .filter(|index| **index == disk_index())
            .count(),
        1
    );
    for disk in &disks {
        assert!(disk.sector_size == 512 || disk.sector_size == 4096);
        assert_eq!(disk.capacity_bytes % u64::from(disk.sector_size), 0);
        assert!(!disk.model.is_empty());
    }
}

#[test]
fn w_enum_07_a_disk_that_cannot_be_opened_is_named() {
    let error = read_disk_identity(251).expect_err("there is no disk 251");
    assert!(error.to_string().contains("disk 251"), "{error}");
}
