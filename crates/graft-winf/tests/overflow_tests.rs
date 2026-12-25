use graft_engine::device::DeviceError;
use graft_winf::align::head_length;
use graft_winf::transfer::{transfer_in_chunks, Direction};
use std::num::NonZeroUsize;

#[test]
fn u_winf_transfer_a_count_past_usize_stays_at_the_top_and_does_not_panic() {
    let chunk = NonZeroUsize::new(4).expect("a chunk");
    for direction in [Direction::Read, Direction::Write] {
        let mut moved = [4, usize::MAX].into_iter();
        let result = transfer_in_chunks(direction, 10, chunk, |_, _| {
            Ok(moved.next().expect("two chunks"))
        });
        let top = usize::MAX as u64;
        let expected = match direction {
            Direction::Read => DeviceError::ShortRead {
                wanted: 10,
                got: top,
            },
            Direction::Write => DeviceError::ShortWrite {
                wanted: 10,
                wrote: top,
            },
        };
        assert_eq!(result, Err(expected));
    }
}

#[test]
fn u_winf_head_length_keeps_a_length_wider_than_32_bits() {
    assert_eq!(head_length(0, usize::MAX, u64::MAX), usize::MAX);
}
