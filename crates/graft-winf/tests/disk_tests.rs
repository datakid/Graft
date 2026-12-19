#![cfg(windows)]

use graft_winf::{read_disk_identity, MAX_DISK_INDEX};

#[test]
fn u_enum_05_a_missing_disk_is_an_error_and_never_a_default() {
    let error = read_disk_identity(MAX_DISK_INDEX + 1000).expect_err("no such disk");
    assert_eq!(error.api(), "CreateFileW");
    assert!(error.code() == 2 || error.code() == 3, "{}", error.code());
}
