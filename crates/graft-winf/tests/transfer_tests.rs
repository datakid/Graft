use graft_engine::device::DeviceError;
use graft_winf::transfer::{read_through, transfer_in_chunks, write_through, Direction};
use graft_winf::AlignedBuf;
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

fn sector_aligned(bytes: &[u8]) -> bool {
    bytes.as_ptr() as usize % 4096 == 0
}

fn scratch() -> AlignedBuf {
    AlignedBuf::zeroed(8192, 512).expect("scratch")
}

#[test]
fn w42_a_read_into_memory_that_is_not_aligned_goes_through_the_aligned_buffer() {
    let disk: Vec<u8> = (0..20_480usize).map(|at| (at % 251) as u8).collect();
    let mut room = vec![0u8; 20_481 + 1];
    let shift = usize::from(sector_aligned(&room[..]));
    let caller = &mut room[shift..shift + 20_480];
    assert!(!sector_aligned(caller));
    let mut seen = Vec::new();
    read_through(&mut scratch(), caller, |done, chunk| {
        seen.push((done, chunk.len(), sector_aligned(chunk)));
        chunk.copy_from_slice(&disk[done..done + chunk.len()]);
        Ok::<_, DeviceError>(chunk.len())
    })
    .expect("read");
    assert_eq!(
        seen,
        [(0, 8192, true), (8192, 8192, true), (16384, 4096, true)]
    );
    assert!(caller == &disk[..]);
}

#[test]
fn w42_a_write_from_memory_that_is_not_aligned_goes_through_the_aligned_buffer() {
    let room: Vec<u8> = (0..12_289usize + 1).map(|at| (at % 241) as u8).collect();
    let shift = usize::from(sector_aligned(&room[..]));
    let caller = &room[shift..shift + 12_288];
    let mut disk = vec![0u8; 12_288];
    let mut aligned = Vec::new();
    write_through(&mut scratch(), caller, |done, chunk| {
        aligned.push(sector_aligned(chunk));
        disk[done..done + chunk.len()].copy_from_slice(chunk);
        Ok::<_, DeviceError>(chunk.len())
    })
    .expect("write");
    assert_eq!(aligned, [true, true]);
    assert!(caller == &disk[..]);
}

#[test]
fn w42_a_short_read_through_the_buffer_is_an_error_and_copies_nothing_of_that_chunk() {
    let mut caller = vec![7u8; 16_384];
    let ended = read_through(&mut scratch(), &mut caller, |done, chunk| {
        chunk.fill(1);
        Ok::<_, DeviceError>(if done == 0 { chunk.len() } else { 512 })
    });
    assert_eq!(
        ended,
        Err(DeviceError::ShortRead {
            wanted: 16_384,
            got: 8704
        })
    );
    assert!(caller[..8192].iter().all(|byte| *byte == 1));
    assert!(caller[8192..].iter().all(|byte| *byte == 7));
}
