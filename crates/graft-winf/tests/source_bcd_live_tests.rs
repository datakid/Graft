#![cfg(all(windows, feature = "live-vhd"))]

use graft_winf::source_bcd::{has_regf_signature, locate_source_bcd, read_source_bcd, PROBE_BYTES};

#[test]
fn w_boot_07_the_source_store_of_the_running_windows_is_readable() {
    let path = locate_source_bcd().unwrap_or_else(|error| panic!("{error}"));
    let bytes = read_source_bcd(&path).expect("read the located store");
    assert!(bytes.len() >= PROBE_BYTES, "{} bytes", bytes.len());
    assert_eq!(&bytes[..4], b"regf", "{}", path.display());
    assert!(has_regf_signature(&bytes));
}
