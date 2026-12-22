#![cfg(all(windows, feature = "live-vhd"))]

use graft_winf::source_bcd::{has_regf_signature, locate_source_bcd, PROBE_BYTES};
use std::io::Read;

#[test]
fn w_boot_07_the_source_store_of_the_running_windows_is_readable() {
    let path = locate_source_bcd().unwrap_or_else(|error| panic!("{error}"));
    let mut file = std::fs::File::open(&path).expect("open the located store");
    let mut head = vec![0u8; PROBE_BYTES];
    file.read_exact(&mut head)
        .expect("read the first 4096 bytes");
    assert_eq!(&head[..4], b"regf", "{}", path.display());
    assert!(has_regf_signature(&head));
    println!("source store reached through {}", path.display());
}
