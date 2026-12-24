#![cfg(windows)]

use graft_winf::os_random;

#[test]
fn w_rand_01_two_calls_give_different_bytes() {
    let mut first = [0u8; 32];
    let mut second = [0u8; 32];
    os_random(&mut first).expect("first");
    os_random(&mut second).expect("second");
    assert_ne!(first, [0u8; 32]);
    assert_ne!(first, second);
}

#[test]
fn w_rand_02_every_byte_of_a_long_buffer_is_written() {
    let mut seen = [false; 4096];
    for _ in 0..8 {
        let mut buffer = [0u8; 4096];
        os_random(&mut buffer).expect("random");
        for (mark, byte) in seen.iter_mut().zip(buffer) {
            *mark |= byte != 0;
        }
    }
    assert!(seen.iter().all(|&mark| mark));
}

#[test]
fn w_rand_03_an_empty_buffer_is_accepted() {
    assert!(os_random(&mut []).is_ok());
}
