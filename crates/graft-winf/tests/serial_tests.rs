use graft_winf::{check_serial, OpenError, WinError};
use std::error::Error;

#[test]
fn u_winf_serial_equal_values_match() {
    assert_eq!(check_serial("S3Z9NB0K123456A", "S3Z9NB0K123456A"), Ok(()));
}

#[test]
fn u_winf_serial_surrounding_whitespace_is_ignored_on_both_sides() {
    assert_eq!(check_serial("  ABC123 ", "ABC123\t"), Ok(()));
}

#[test]
fn u_winf_serial_comparison_is_case_sensitive() {
    assert_eq!(
        check_serial("abc123", "ABC123"),
        Err(OpenError::SerialMismatch {
            expected: "abc123".to_string(),
            actual: "ABC123".to_string()
        })
    );
}

#[test]
fn u_winf_serial_a_prefix_or_a_longer_value_is_a_mismatch() {
    for (expected, actual) in [
        ("ABC12", "ABC123"),
        ("ABC1234", "ABC123"),
        ("ABC 123", "ABC123"),
    ] {
        assert!(matches!(
            check_serial(expected, actual),
            Err(OpenError::SerialMismatch { .. })
        ));
    }
}

#[test]
fn u_winf_serial_empty_on_either_side_is_refused_even_when_both_are_empty() {
    for (expected, actual) in [
        ("", ""),
        ("   ", "\t"),
        ("ABC", ""),
        ("", "ABC"),
        (" ", "ABC"),
    ] {
        assert_eq!(check_serial(expected, actual), Err(OpenError::EmptySerial));
    }
}

#[test]
fn u_winf_serial_mismatch_reports_the_trimmed_values() {
    assert_eq!(
        check_serial(" EXPECTED ", " ACTUAL "),
        Err(OpenError::SerialMismatch {
            expected: "EXPECTED".to_string(),
            actual: "ACTUAL".to_string()
        })
    );
}

#[test]
fn u_winf_open_error_messages_are_exact() {
    assert_eq!(
        OpenError::EmptySerial.to_string(),
        "a disk without a serial cannot be identified"
    );
    assert_eq!(
        OpenError::SerialMismatch {
            expected: "A1".to_string(),
            actual: "B2".to_string()
        }
        .to_string(),
        "serial mismatch: expected A1, disk reports B2"
    );
    assert_eq!(
        OpenError::Win(WinError::new("CreateFileW", 5, "PhysicalDrive3")).to_string(),
        "CreateFileW failed with Win32 error 5: PhysicalDrive3"
    );
}

#[test]
fn u_winf_open_error_exposes_the_win_error_as_its_source() {
    let inner = WinError::new("CreateFileW", 2, "PhysicalDrive9");
    let error = OpenError::from(inner.clone());
    assert_eq!(error, OpenError::Win(inner.clone()));
    assert_eq!(
        error.source().expect("source").to_string(),
        inner.to_string()
    );
    assert!(OpenError::EmptySerial.source().is_none());
}
