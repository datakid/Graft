use graft_engine::device::DeviceError;
use graft_winf::transfer::{transfer_in_chunks, Direction};
use std::num::NonZeroUsize;

fn chunk(bytes: usize) -> NonZeroUsize {
    NonZeroUsize::new(bytes).expect("a chunk")
}

fn run(
    direction: Direction,
    wanted: usize,
    moved: &[usize],
) -> (Result<(), DeviceError>, Vec<(usize, usize)>) {
    let mut calls = Vec::new();
    let result = transfer_in_chunks(direction, wanted, chunk(4), |done, len| {
        calls.push((done, len));
        Ok(moved[calls.len() - 1])
    });
    (result, calls)
}

#[test]
fn u_transfer_01_a_whole_transfer_is_cut_into_chunks_that_cover_it_once() {
    for direction in [Direction::Read, Direction::Write] {
        let (result, calls) = run(direction, 10, &[4, 4, 2]);
        assert_eq!(result, Ok(()));
        assert_eq!(calls, [(0, 4), (4, 4), (8, 2)]);
        let (result, calls) = run(direction, 8, &[4, 4]);
        assert_eq!(result, Ok(()));
        assert_eq!(calls, [(0, 4), (4, 4)]);
    }
}

#[test]
fn u_transfer_02_a_short_write_at_any_chunk_is_an_error_and_stops_the_transfer() {
    for (moved, wrote, calls_made) in [
        (vec![3], 3, 1),
        (vec![0], 0, 1),
        (vec![4, 1], 5, 2),
        (vec![4, 4, 1], 9, 3),
    ] {
        let (result, calls) = run(Direction::Write, 10, &moved);
        assert_eq!(result, Err(DeviceError::ShortWrite { wanted: 10, wrote }));
        assert_eq!(calls.len(), calls_made);
    }
}

#[test]
fn u_transfer_03_a_short_read_at_any_chunk_is_an_error_and_stops_the_transfer() {
    for (moved, got, calls_made) in [(vec![0], 0, 1), (vec![4, 3], 7, 2), (vec![4, 4, 0], 8, 3)] {
        let (result, calls) = run(Direction::Read, 10, &moved);
        assert_eq!(result, Err(DeviceError::ShortRead { wanted: 10, got }));
        assert_eq!(calls.len(), calls_made);
    }
}

#[test]
fn u_transfer_04_more_than_asked_for_is_an_error() {
    let (result, _) = run(Direction::Write, 10, &[5]);
    assert_eq!(
        result,
        Err(DeviceError::ShortWrite {
            wanted: 10,
            wrote: 5
        })
    );
}

#[test]
fn u_transfer_05_a_failed_chunk_ends_the_transfer_with_its_error() {
    let mut calls = 0;
    let result = transfer_in_chunks(Direction::Read, 12, chunk(4), |_, len| {
        calls += 1;
        if calls == 2 {
            Err(DeviceError::Io("gone".to_string()))
        } else {
            Ok(len)
        }
    });
    assert_eq!(result, Err(DeviceError::Io("gone".to_string())));
    assert_eq!(calls, 2);
}

#[test]
fn u_transfer_06_an_empty_transfer_moves_nothing() {
    let (result, calls) = run(Direction::Write, 0, &[]);
    assert_eq!(result, Ok(()));
    assert!(calls.is_empty());
}
