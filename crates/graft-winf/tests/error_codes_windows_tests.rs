#![cfg(windows)]

use graft_winf::error::{
    ERROR_DEVICE_NOT_CONNECTED, ERROR_DEV_NOT_EXIST, ERROR_NOT_ALL_ASSIGNED, ERROR_NO_SUCH_DEVICE,
    ERROR_WRITE_PROTECT,
};
use windows_sys::Win32::Foundation as sdk;

#[test]
fn u_error_codes_match_the_sdk_constants() {
    assert_eq!(ERROR_WRITE_PROTECT, sdk::ERROR_WRITE_PROTECT);
    assert_eq!(ERROR_DEV_NOT_EXIST, sdk::ERROR_DEV_NOT_EXIST);
    assert_eq!(ERROR_NO_SUCH_DEVICE, sdk::ERROR_NO_SUCH_DEVICE);
    assert_eq!(ERROR_DEVICE_NOT_CONNECTED, sdk::ERROR_DEVICE_NOT_CONNECTED);
    assert_eq!(ERROR_NOT_ALL_ASSIGNED, sdk::ERROR_NOT_ALL_ASSIGNED);
}
