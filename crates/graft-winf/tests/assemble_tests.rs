use graft_core::{BusType, DiskFacts, PartitionStyle};
use graft_winf::assemble::{
    assemble_disks, disk_has_no_media, encrypted_unless_proven_otherwise,
    extents_error_means_no_disk, information_error_keeps_volume, keep_volume_without_information,
    skip_volume_without_disk, volume_information, AssembleError, VolumeRecord, ERROR_ACCESS_DENIED,
    ERROR_INVALID_FUNCTION, ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE, ERROR_UNRECOGNIZED_VOLUME,
};
use graft_winf::error::WinError;
use graft_winf::parse::VolumeExtent;

const SYSTEM: &str = r"\\?\Volume{aaaaaaaa-0000-0000-0000-000000000001}\";
const WINDOWS: &str = r"\\?\Volume{aaaaaaaa-0000-0000-0000-000000000002}\";
const OTHER: &str = r"\\?\Volume{aaaaaaaa-0000-0000-0000-000000000003}\";

fn disk(index: u32) -> DiskFacts {
    DiskFacts {
        index,
        model: format!("Model {index}"),
        serial: format!("S{index}"),
        bus: BusType::Sata,
        capacity_bytes: 1 << 30,
        sector_size: 512,
        partition_style: PartitionStyle::Gpt,
        removable: false,
        read_only: false,
        dynamic: false,
        storage_spaces: false,
        system_flag: false,
        boot_flag: false,
        smart_flagged: false,
        volumes: Vec::new(),
    }
}

fn extent(disk_number: u32, offset_bytes: u64, len_bytes: u64) -> VolumeExtent {
    VolumeExtent {
        disk_number,
        offset_bytes,
        len_bytes,
    }
}

fn volume(guid: &str, extents: Vec<VolumeExtent>) -> VolumeRecord {
    VolumeRecord {
        guid_path: guid.to_string(),
        mount_point: Some(r"C:\".to_string()),
        label: "Label".to_string(),
        fs: "NTFS".to_string(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        extents,
    }
}

#[test]
fn u_assemble_a_volume_lands_on_its_disk_with_every_field_copied() {
    let mut record = volume(SYSTEM, vec![extent(1, 1_048_576, 4_096)]);
    record.mount_point = None;
    record.label = "Boot".to_string();
    record.fs = "ReFS".to_string();
    record.encrypted = true;
    record.page_file = true;
    record.hibernation_file = true;
    let disks =
        assemble_disks(vec![disk(0), disk(1)], &[record], SYSTEM, SYSTEM).expect("assemble");
    assert!(disks[0].volumes.is_empty());
    assert_eq!(disks[1].volumes.len(), 1);
    let placed = &disks[1].volumes[0];
    assert_eq!(placed.guid_path, SYSTEM);
    assert_eq!(placed.mount_point, None);
    assert_eq!(placed.label, "Boot");
    assert_eq!(placed.fs, "ReFS");
    assert!(placed.encrypted && placed.page_file && placed.hibernation_file);
    assert_eq!(placed.disk_index, 1);
    assert_eq!(placed.offset_bytes, 1_048_576);
    assert_eq!(placed.len_bytes, 4_096);
}

#[test]
fn u_assemble_disk_order_and_fields_are_preserved() {
    let disks = assemble_disks(
        vec![disk(5), disk(2), disk(9)],
        &[volume(SYSTEM, vec![extent(2, 0, 1)])],
        SYSTEM,
        SYSTEM,
    )
    .expect("assemble");
    let order: Vec<u32> = disks.iter().map(|d| d.index).collect();
    assert_eq!(order, vec![5, 2, 9]);
    assert_eq!(disks[1].serial, "S2");
    assert_eq!(disks[0].model, "Model 5");
}

#[test]
fn u_assemble_volumes_on_one_disk_are_sorted_by_offset_then_guid() {
    let records = [
        volume(WINDOWS, vec![extent(0, 1_000, 1)]),
        volume(SYSTEM, vec![extent(0, 1_000, 1)]),
        volume(OTHER, vec![extent(0, 500, 1)]),
    ];
    let disks = assemble_disks(vec![disk(0)], &records, SYSTEM, WINDOWS).expect("assemble");
    let order: Vec<&str> = disks[0]
        .volumes
        .iter()
        .map(|v| v.guid_path.as_str())
        .collect();
    assert_eq!(order, vec![OTHER, SYSTEM, WINDOWS]);
}

#[test]
fn u_assemble_a_volume_spanning_two_disks_appears_once_per_extent() {
    let records = [volume(SYSTEM, vec![extent(0, 10, 100), extent(1, 20, 200)])];
    let disks = assemble_disks(vec![disk(0), disk(1)], &records, SYSTEM, SYSTEM).expect("assemble");
    assert_eq!(
        (
            disks[0].volumes[0].offset_bytes,
            disks[0].volumes[0].len_bytes
        ),
        (10, 100)
    );
    assert_eq!(
        (
            disks[1].volumes[0].offset_bytes,
            disks[1].volumes[0].len_bytes
        ),
        (20, 200)
    );
    assert!(disks[0].system_flag && disks[1].system_flag);
    assert!(disks[0].boot_flag && disks[1].boot_flag);
}

#[test]
fn u_assemble_system_and_boot_flags_follow_their_own_volume() {
    let records = [
        volume(SYSTEM, vec![extent(0, 1, 1)]),
        volume(WINDOWS, vec![extent(1, 1, 1)]),
        volume(OTHER, vec![extent(2, 1, 1)]),
    ];
    let disks = assemble_disks(vec![disk(0), disk(1), disk(2)], &records, SYSTEM, WINDOWS)
        .expect("assemble");
    assert_eq!((disks[0].system_flag, disks[0].boot_flag), (true, false));
    assert_eq!((disks[1].system_flag, disks[1].boot_flag), (false, true));
    assert_eq!((disks[2].system_flag, disks[2].boot_flag), (false, false));
}

#[test]
fn u_assemble_directory_volume_match_ignores_ascii_case() {
    let lower = SYSTEM.to_ascii_lowercase();
    let upper = SYSTEM.replace("aaaaaaaa", "AAAAAAAA");
    let disks = assemble_disks(
        vec![disk(0)],
        &[volume(&upper, vec![extent(0, 1, 1)])],
        &lower,
        &lower,
    )
    .expect("assemble");
    assert!(disks[0].system_flag && disks[0].boot_flag);
}

#[test]
fn u_assemble_a_directory_volume_that_is_not_enumerated_is_an_error() {
    let records = [volume(OTHER, vec![extent(0, 1, 1)])];
    assert_eq!(
        assemble_disks(vec![disk(0)], &records, SYSTEM, OTHER),
        Err(AssembleError::DirectoryVolumeNotFound {
            directory: "system",
            guid_path: SYSTEM.to_string()
        })
    );
    assert_eq!(
        assemble_disks(vec![disk(0)], &records, OTHER, WINDOWS),
        Err(AssembleError::DirectoryVolumeNotFound {
            directory: "windows",
            guid_path: WINDOWS.to_string()
        })
    );
}

#[test]
fn u_assemble_a_volume_without_extents_is_an_error() {
    let records = [volume(SYSTEM, Vec::new())];
    assert_eq!(
        assemble_disks(vec![disk(0)], &records, SYSTEM, SYSTEM),
        Err(AssembleError::VolumeWithoutExtents {
            guid_path: SYSTEM.to_string()
        })
    );
}

#[test]
fn u_assemble_a_volume_on_a_disk_that_was_not_enumerated_is_an_error() {
    let records = [volume(SYSTEM, vec![extent(0, 1, 1), extent(7, 1, 1)])];
    assert_eq!(
        assemble_disks(vec![disk(0)], &records, SYSTEM, SYSTEM),
        Err(AssembleError::VolumeOnUnknownDisk {
            guid_path: SYSTEM.to_string(),
            disk_index: 7
        })
    );
}

#[test]
fn u_assemble_a_disk_enumerated_twice_is_an_error() {
    assert_eq!(
        assemble_disks(vec![disk(3), disk(4), disk(3)], &[], SYSTEM, SYSTEM),
        Err(AssembleError::DuplicateDisk { index: 3 })
    );
}

#[test]
fn u_assemble_no_volumes_means_the_directory_volumes_are_missing() {
    assert!(matches!(
        assemble_disks(vec![disk(0)], &[], SYSTEM, WINDOWS),
        Err(AssembleError::DirectoryVolumeNotFound {
            directory: "system",
            ..
        })
    ));
}

#[test]
fn u_assemble_error_messages_name_the_volume_and_the_disk() {
    assert_eq!(
        AssembleError::VolumeOnUnknownDisk {
            guid_path: "V".to_string(),
            disk_index: 7
        }
        .to_string(),
        "volume V lies on disk 7 which was not enumerated"
    );
    assert_eq!(
        AssembleError::DuplicateDisk { index: 3 }.to_string(),
        "disk 3 was enumerated twice"
    );
    assert_eq!(
        AssembleError::VolumeWithoutExtents {
            guid_path: "V".to_string()
        }
        .to_string(),
        "volume V reports no disk extents"
    );
    assert_eq!(
        AssembleError::DirectoryVolumeNotFound {
            directory: "windows",
            guid_path: "V".to_string()
        }
        .to_string(),
        "the windows directory is on volume V which was not enumerated"
    );
}

fn failure(code: u32) -> WinError {
    WinError::new("IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS", code, "volume")
}

#[test]
fn u_assemble_policy_codes_are_the_published_values() {
    assert_eq!(ERROR_INVALID_FUNCTION, 1);
    assert_eq!(ERROR_ACCESS_DENIED, 5);
    assert_eq!(ERROR_NOT_READY, 21);
    assert_eq!(ERROR_UNRECOGNIZED_VOLUME, 1005);
    assert_eq!(ERROR_NO_MEDIA_IN_DRIVE, 1112);
}

#[test]
fn u_assemble_extents_errors_for_a_volume_without_a_disk_are_exactly_three() {
    for code in [1u32, 21, 1112] {
        assert!(extents_error_means_no_disk(code), "{code}");
    }
    for code in [0u32, 2, 3, 5, 32, 87, 1005, 1117, 1392] {
        assert!(!extents_error_means_no_disk(code), "{code}");
    }
}

#[test]
fn u_assemble_information_errors_that_keep_a_volume_are_exactly_two() {
    for code in [5u32, 1005] {
        assert!(information_error_keeps_volume(code), "{code}");
    }
    for code in [0u32, 1, 2, 32, 87, 1112, 1117, 1392] {
        assert!(!information_error_keeps_volume(code), "{code}");
    }
}

fn answers(codes: &[u32]) -> (Result<Option<(String, String)>, WinError>, usize) {
    let mut asked = 0;
    let kept = volume_information(|| {
        let code = codes[asked];
        asked += 1;
        match code {
            0 => Ok(("label".to_string(), "NTFS".to_string())),
            _ => Err(failure(code)),
        }
    });
    (kept, asked)
}

#[test]
fn u_assemble_an_offline_volume_that_first_answers_87_is_asked_again() {
    assert_eq!(answers(&[87, 21]), (Ok(None), 2));
    let read = Some(("label".to_string(), "NTFS".to_string()));
    assert_eq!(answers(&[87, 0]), (Ok(read), 2));
}

#[test]
fn u_assemble_only_one_87_is_forgiven() {
    assert_eq!(answers(&[87, 87]), (Err(failure(87)), 2));
    assert_eq!(answers(&[87, 32]), (Err(failure(32)), 2));
    assert_eq!(answers(&[32]), (Err(failure(32)), 1));
    assert_eq!(answers(&[21]), (Ok(None), 1));
}

#[test]
fn u_assemble_a_volume_whose_extents_call_finds_no_disk_is_skipped() {
    for code in [1u32, 21, 1112] {
        assert_eq!(skip_volume_without_disk::<u8>(Err(failure(code))), Ok(None));
    }
}

#[test]
fn u_assemble_any_other_extents_error_fails_the_whole_call() {
    for code in [5u32, 32, 87, 1005, 1117] {
        assert_eq!(
            skip_volume_without_disk::<u8>(Err(failure(code))),
            Err(failure(code))
        );
    }
}

#[test]
fn u_assemble_a_successful_extents_call_keeps_its_value() {
    assert_eq!(skip_volume_without_disk(Ok(7u8)), Ok(Some(7)));
}

#[test]
fn u_assemble_an_unreadable_volume_is_kept_without_label_and_file_system() {
    for code in [5u32, 1005] {
        assert_eq!(
            keep_volume_without_information(Err(failure(code))),
            Ok(None)
        );
    }
}

#[test]
fn u_assemble_any_other_information_error_fails_the_whole_call() {
    for code in [1u32, 32, 87, 1112, 1117] {
        assert_eq!(
            keep_volume_without_information(Err(failure(code))),
            Err(failure(code))
        );
    }
}

#[test]
fn u_assemble_readable_volume_information_is_returned_unchanged() {
    assert_eq!(
        keep_volume_without_information(Ok(("LABEL".to_string(), "NTFS".to_string()))),
        Ok(Some(("LABEL".to_string(), "NTFS".to_string())))
    );
}

#[test]
fn u_assemble_a_volume_that_is_not_ready_for_information_is_kept_without_it() {
    assert!(information_error_keeps_volume(ERROR_NOT_READY));
    assert_eq!(
        keep_volume_without_information(Err(failure(ERROR_NOT_READY))),
        Ok(None)
    );
}

#[test]
fn u_assemble_a_volume_that_is_not_ready_to_read_counts_as_encrypted() {
    let not_ready = WinError::new("ReadFile", 21, "first volume sector");
    assert_eq!(encrypted_unless_proven_otherwise(Err(not_ready)), Ok(true));
    assert_eq!(encrypted_unless_proven_otherwise(Ok(false)), Ok(false));
    assert_eq!(encrypted_unless_proven_otherwise(Ok(true)), Ok(true));
    for code in [1, 5, 38, 1005, 1112] {
        let error = WinError::new("ReadFile", code, "first volume sector");
        assert_eq!(
            encrypted_unless_proven_otherwise(Err(error.clone())),
            Err(error),
            "{code}"
        );
    }
}

#[test]
fn a_reader_slot_with_no_media_is_not_a_disk() {
    for code in [21, 1112] {
        assert!(disk_has_no_media(code), "{code}");
    }
    for code in [1, 2, 5, 13, 1117] {
        assert!(!disk_has_no_media(code), "{code}");
    }
}
