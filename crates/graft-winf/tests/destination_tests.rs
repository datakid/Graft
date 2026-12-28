use graft_core::facts::PartitionKind;
use graft_core::guid::Guid;
use graft_core::layout::{LayoutPlan, TargetAction, TargetPartition};
use graft_winf::destination::{
    ask_while_not_ready, free_drive_letters, planned_volumes, run_again_if_not_ready, volume_at,
};
use graft_winf::parse::VolumeExtent;
use std::io;
use std::time::Duration;

fn guid(byte: u8) -> Guid {
    Guid::from_bytes([byte; 16])
}

fn partition(kind: PartitionKind, first_lba: u64, id: u8) -> TargetPartition {
    TargetPartition {
        source_index: u32::from(id),
        kind,
        type_guid: Guid::ZERO,
        new_unique_guid: guid(id),
        source_first_lba: first_lba,
        source_last_lba: first_lba + 1,
        first_lba,
        last_lba: first_lba + 1,
        attributes: 0,
        name: String::new(),
        action: TargetAction::Copy,
        copy_bytes: 0,
    }
}

fn plan(partitions: Vec<TargetPartition>) -> LayoutPlan {
    LayoutPlan {
        disk_guid: guid(9),
        sector_size: 4096,
        destination_sectors: 0,
        source_last_used_lba: 0,
        partitions,
        required_extent_bytes: 0,
        trailing_free_bytes: 0,
        first_usable_lba: 0,
        last_usable_lba: 0,
    }
}

fn extent(disk_number: u32, offset_bytes: u64) -> VolumeExtent {
    VolumeExtent {
        disk_number,
        offset_bytes,
        len_bytes: 1,
    }
}

fn volume(path: &str, extents: Vec<VolumeExtent>) -> (String, Vec<VolumeExtent>) {
    (path.to_string(), extents)
}

#[test]
fn u_dest_the_esp_and_windows_partitions_are_taken_from_the_plan_in_bytes() {
    let found = planned_volumes(&plan(vec![
        partition(PartitionKind::Windows, 500, 2),
        partition(PartitionKind::Msr, 400, 3),
        partition(PartitionKind::Esp, 256, 1),
    ]))
    .expect("planned");
    assert_eq!(found.esp.offset_bytes, 256 * 4096);
    assert_eq!(found.esp.unique_guid, guid(1));
    assert_eq!(found.windows.offset_bytes, 500 * 4096);
    assert_eq!(found.windows.unique_guid, guid(2));
}

#[test]
fn u_dest_a_plan_without_exactly_one_of_each_is_refused() {
    let esp = partition(PartitionKind::Esp, 256, 1);
    let windows = partition(PartitionKind::Windows, 500, 2);
    for partitions in [
        vec![esp.clone()],
        vec![windows.clone()],
        vec![esp.clone(), esp.clone(), windows.clone()],
        vec![esp.clone(), windows.clone(), windows.clone()],
    ] {
        assert!(planned_volumes(&plan(partitions)).is_err());
    }
}

#[test]
fn u_dest_an_offset_past_u64_is_refused() {
    let outcome = planned_volumes(&plan(vec![
        partition(PartitionKind::Esp, u64::MAX / 4096 + 1, 1),
        partition(PartitionKind::Windows, 500, 2),
    ]));
    assert!(outcome.is_err(), "{outcome:?}");
}

#[test]
fn u_dest_a_volume_is_found_by_disk_and_starting_byte() {
    let volumes = vec![
        volume("other disk", vec![extent(1, 100)]),
        volume("other offset", vec![extent(2, 101)]),
        volume("spanned", vec![extent(2, 100), extent(3, 0)]),
        volume("none", vec![]),
        volume("wanted", vec![extent(2, 100)]),
    ];
    assert_eq!(volume_at(&volumes, 2, 100), Ok(Some("wanted")));
    assert_eq!(volume_at(&volumes, 4, 100), Ok(None));
}

#[test]
fn u_dest_two_volumes_at_one_place_are_refused() {
    let volumes = vec![
        volume("first", vec![extent(2, 100)]),
        volume("second", vec![extent(2, 100)]),
    ];
    assert!(volume_at(&volumes, 2, 100).is_err());
}

#[test]
fn u_dest_free_letters_run_from_z_down_and_never_below_d() {
    let all = free_drive_letters(0);
    assert_eq!(all.first(), Some(&'Z'));
    assert_eq!(all.last(), Some(&'D'));
    assert_eq!(all.len(), 23);
}

#[test]
fn u_dest_a_taken_letter_is_not_offered() {
    let letters = free_drive_letters((1 << 25) | (1 << 3) | (1 << 2));
    assert_eq!(letters.first(), Some(&'Y'));
    assert_eq!(letters.last(), Some(&'E'));
    assert_eq!(letters.len(), 21);
}

fn os_error(code: i32) -> io::Result<()> {
    Err(io::Error::from_raw_os_error(code))
}

#[test]
fn u_dest_a_volume_that_is_not_ready_is_asked_again() {
    let mut asked = 0;
    ask_while_not_ready(Duration::from_secs(60), Duration::ZERO, || {
        asked += 1;
        if asked < 3 {
            os_error(21)
        } else {
            Ok(())
        }
    })
    .expect("ready on the third question");
    assert_eq!(asked, 3);
}

#[test]
fn u_dest_any_other_answer_is_returned_at_once() {
    let mut asked = 0;
    let error = ask_while_not_ready(Duration::from_secs(60), Duration::ZERO, || {
        asked += 1;
        os_error(5)
    })
    .expect_err("access denied stays an error");
    assert_eq!(error.raw_os_error(), Some(5));
    assert_eq!(asked, 1);
}

#[test]
fn u_dest_a_volume_that_stays_not_ready_ends_in_that_error() {
    let mut asked = 0;
    let error = ask_while_not_ready(Duration::from_millis(20), Duration::from_millis(5), || {
        asked += 1;
        os_error(21)
    })
    .expect_err("never ready");
    assert_eq!(error.raw_os_error(), Some(21));
    assert!(asked > 1, "asked {asked} times");
}

fn tool_runs(codes: &[i32], not_ready: bool) -> (i32, usize, usize) {
    let mut runs = 0;
    let mut looked = 0;
    let code = run_again_if_not_ready(
        || {
            runs += 1;
            Ok::<i32, ()>(codes[runs - 1])
        },
        |code| *code == 0,
        || {
            looked += 1;
            not_ready
        },
    )
    .expect("the tool ran");
    (code, runs, looked)
}

#[test]
fn u_dest_a_tool_refused_by_a_volume_that_was_not_ready_runs_again() {
    assert_eq!(tool_runs(&[31, 0], true), (0, 2, 1));
}

#[test]
fn u_dest_a_tool_that_fails_on_ready_volumes_is_not_run_again() {
    assert_eq!(tool_runs(&[31], false), (31, 1, 1));
}

#[test]
fn u_dest_a_tool_that_succeeds_is_run_once() {
    assert_eq!(tool_runs(&[0], true), (0, 1, 0));
}

#[test]
fn u_dest_a_tool_is_run_again_only_once() {
    assert_eq!(tool_runs(&[31, 31], true), (31, 2, 1));
}
