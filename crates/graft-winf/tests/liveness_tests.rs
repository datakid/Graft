use graft_winf::error::WinError;
use graft_winf::liveness::*;

const MINUTE: u64 = FILETIME_PER_MINUTE;

#[test]
fn u_live_constants_are_the_published_values() {
    assert_eq!(STILL_ACTIVE, 259);
    assert_eq!(ERROR_ACCESS_DENIED, 5);
    assert_eq!(ERROR_INVALID_PARAMETER, 87);
    assert_eq!(FILETIME_PER_MILLISECOND, 10_000);
    assert_eq!(FILETIME_PER_MINUTE, 600_000_000);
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
fn u_live_boot_id_is_the_boot_minute_in_hex() {
    let now = 1000 * MINUTE;
    assert_eq!(
        boot_id_from(now, 10 * 60_000),
        Some(format!("{:x}", 990u64))
    );
}

#[test]
fn u_live_boot_id_rounds_half_a_minute_up_and_below_it_down() {
    let boot = 5000 * MINUTE;
    let uptime_ms = 60 * 60_000;
    let now_at = |offset: u64| boot + offset + uptime_ms * FILETIME_PER_MILLISECOND;
    assert_eq!(
        boot_id_from(now_at(MINUTE / 2 - 1), uptime_ms),
        Some(format!("{:x}", 5000u64))
    );
    assert_eq!(
        boot_id_from(now_at(MINUTE / 2), uptime_ms),
        Some(format!("{:x}", 5001u64))
    );
}

#[test]
fn u_live_boot_id_is_stable_under_small_clock_jitter() {
    let now = 7000 * MINUTE;
    let first = boot_id_from(now, 3_600_000);
    let second = boot_id_from(now + 16 * FILETIME_PER_MILLISECOND, 3_600_016);
    assert_eq!(first, second);
}

#[test]
fn u_live_boot_id_differs_between_boots_a_minute_apart() {
    let now = 9000 * MINUTE;
    assert_ne!(boot_id_from(now, 120_000), boot_id_from(now, 180_000));
}

#[test]
fn u_live_boot_id_is_none_when_uptime_exceeds_the_clock() {
    assert_eq!(boot_id_from(10, 1), None);
    assert_eq!(boot_id_from(0, 1), None);
}

#[test]
fn u_live_boot_id_is_none_on_arithmetic_overflow() {
    assert_eq!(boot_id_from(u64::MAX, u64::MAX), None);
    assert_eq!(boot_id_from(u64::MAX, 0), None);
}

#[test]
fn u_live_boot_id_of_zero_uptime_and_of_an_uptime_reaching_the_epoch_minute() {
    let now = 3 * MINUTE;
    assert_eq!(boot_id_from(now, 0), Some(format!("{:x}", 3u64)));
    assert_eq!(boot_id_from(now, 3 * 60_000), Some("0".to_string()));
}
