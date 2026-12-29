use graft_engine::DeviceError;
use graft_winf::error::{
    ERROR_DEVICE_NOT_CONNECTED, ERROR_DEV_NOT_EXIST, ERROR_NO_SUCH_DEVICE, ERROR_WRITE_PROTECT,
};
use graft_winf::WinError;

#[test]
fn u_error_win32_codes_are_the_published_values() {
    assert_eq!(ERROR_WRITE_PROTECT, 19);
    assert_eq!(ERROR_DEV_NOT_EXIST, 55);
    assert_eq!(ERROR_NO_SUCH_DEVICE, 433);
    assert_eq!(ERROR_DEVICE_NOT_CONNECTED, 1167);
}

#[test]
fn u_error_accessors_return_what_was_given() {
    let error = WinError::new("DeviceIoControl", 5, "layout query");
    assert_eq!(error.api(), "DeviceIoControl");
    assert_eq!(error.code(), 5);
    assert_eq!(error.context(), "layout query");
}

#[test]
fn u_error_display_names_api_code_and_context() {
    assert_eq!(
        WinError::new("CreateFileW", 5, "PhysicalDrive3").to_string(),
        "CreateFileW failed with Win32 error 5: PhysicalDrive3"
    );
}

#[test]
fn u_error_display_without_context_has_no_trailing_separator() {
    assert_eq!(
        WinError::new("FlushFileBuffers", 1117, "").to_string(),
        "FlushFileBuffers failed with Win32 error 1117"
    );
}

#[test]
fn u_error_write_protect_becomes_read_only() {
    let converted: DeviceError = WinError::new("WriteFile", 19, "sector 8").into();
    assert_eq!(converted, DeviceError::ReadOnly);
}

#[test]
fn u_error_vanished_device_codes_become_disconnected_with_the_full_message() {
    for code in [55u32, 433, 1167] {
        let converted: DeviceError = WinError::new("ReadFile", code, "sector 8").into();
        assert_eq!(
            converted,
            DeviceError::Disconnected(format!("ReadFile failed with Win32 error {code}: sector 8"))
        );
    }
}

#[test]
fn u_error_every_other_code_becomes_io_with_the_full_message() {
    for code in [0u32, 5, 21, 23, 27, 1117, 995, 87, u32::MAX] {
        let converted: DeviceError = WinError::new("DeviceIoControl", code, "layout query").into();
        assert_eq!(
            converted,
            DeviceError::Io(format!(
                "DeviceIoControl failed with Win32 error {code}: layout query"
            ))
        );
    }
}

#[test]
fn u_error_codes_adjacent_to_the_mapped_ones_are_not_mapped() {
    for code in [18u32, 20, 54, 56, 432, 434, 1166, 1168] {
        let converted: DeviceError = WinError::new("ReadFile", code, "").into();
        assert!(matches!(converted, DeviceError::Io(_)), "code {code}");
    }
}

#[test]
fn u_error_is_a_std_error_and_clones_equal() {
    fn require_error<E: std::error::Error>(_: &E) {}
    let error = WinError::new("CloseHandle", 6, "handle close");
    require_error(&error);
    assert_eq!(error.clone(), error);
    assert_ne!(error, WinError::new("CloseHandle", 6, "other"));
    assert_ne!(error, WinError::new("CloseHandle", 7, "handle close"));
    assert_ne!(error, WinError::new("CreateFileW", 6, "handle close"));
}

#[test]
fn a_failure_can_name_the_device_it_happened_on() {
    let bare = WinError::new("DeviceIoControl", 1117, "").on("disk 2");
    assert_eq!(
        bare.to_string(),
        "DeviceIoControl failed with Win32 error 1117: disk 2"
    );
    let full = WinError::new("DeviceIoControl", 1117, "IOCTL_STORAGE_PREDICT_FAILURE")
        .on("disk 2 (Model X)");
    assert_eq!(
        full.to_string(),
        "DeviceIoControl failed with Win32 error 1117: disk 2 (Model X): IOCTL_STORAGE_PREDICT_FAILURE"
    );
    assert_eq!(full.api(), "DeviceIoControl");
    assert_eq!(full.code(), 1117);
}
