use graft_winf::error::WinError;
use graft_winf::liveness::*;

#[test]
fn u_live_constants_are_the_published_values() {
    assert_eq!(STILL_ACTIVE, 259);
    assert_eq!(ERROR_ACCESS_DENIED, 5);
    assert_eq!(ERROR_INVALID_PARAMETER, 87);
    assert_eq!(SYSTEM_PROCESS_ID, 4);
}

#[test]
fn u_live_access_denied_on_open_means_the_process_exists() {
    assert_eq!(open_failure_means_alive(5, 4), Ok(true));
}

#[test]
fn u_live_invalid_parameter_on_open_means_the_process_is_gone() {
    assert_eq!(open_failure_means_alive(87, 4242), Ok(false));
}

#[test]
fn u_live_every_other_open_failure_is_an_error_naming_the_process() {
    for code in [0u32, 1, 2, 6, 31, 1117, 1450] {
        let error = open_failure_means_alive(code, 4242).expect_err("not a liveness answer");
        assert_eq!(error, WinError::new("OpenProcess", code, "process 4242"));
    }
}

#[test]
fn u_live_only_exit_code_259_means_still_running() {
    assert!(exit_code_means_alive(259));
    for code in [0u32, 1, 258, 260, 0xC000_013A, u32::MAX] {
        assert!(!exit_code_means_alive(code), "{code}");
    }
}

#[test]
fn u_live_boot_id_is_the_filetime_in_lowercase_hex() {
    assert_eq!(format_boot_id(0x01DB_A5C3_0F00_ABCD), "1dba5c30f00abcd");
}

#[test]
fn u_live_boot_id_keeps_every_digit_of_a_small_value() {
    assert_eq!(format_boot_id(0xAB), "ab");
    assert_eq!(format_boot_id(1), "1");
    assert_eq!(format_boot_id(0), "0");
}

#[test]
fn u_live_boot_id_of_the_largest_filetime_has_sixteen_digits() {
    assert_eq!(format_boot_id(u64::MAX), "ffffffffffffffff");
}

#[test]
fn u_live_boot_id_differs_for_filetimes_one_tick_apart() {
    assert_ne!(format_boot_id(0x1000), format_boot_id(0x1001));
}

#[test]
fn u_live_filetime_joins_high_and_low_halves() {
    assert_eq!(
        filetime_u64(0x89AB_CDEF, 0x0123_4567),
        0x0123_4567_89AB_CDEF
    );
    assert_eq!(filetime_u64(0, 1), 1u64 << 32);
    assert_eq!(filetime_u64(u32::MAX, 0), u64::from(u32::MAX));
    assert_eq!(filetime_u64(u32::MAX, u32::MAX), u64::MAX);
}
