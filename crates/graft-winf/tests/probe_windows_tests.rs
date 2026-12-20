#![cfg(windows)]

use graft_winf::probe::*;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND as SDK_NOT_FOUND, ERROR_PATH_NOT_FOUND as SDK_PATH_NOT_FOUND,
};
use windows_sys::Win32::Storage::FileSystem::INVALID_FILE_ATTRIBUTES as SDK_INVALID;

#[test]
fn u_probe_constants_equal_the_sdk_constants() {
    assert_eq!(INVALID_FILE_ATTRIBUTES, SDK_INVALID);
    assert_eq!(ERROR_FILE_NOT_FOUND, SDK_NOT_FOUND);
    assert_eq!(ERROR_PATH_NOT_FOUND, SDK_PATH_NOT_FOUND);
}
