use graft_winf::error::WinError;
use graft_winf::probe::*;

#[test]
fn u_probe_a_valid_attribute_word_means_present() {
    for attributes in [0u32, 0x20, 0x26, 0x8000_0000, INVALID_FILE_ATTRIBUTES - 1] {
        assert_eq!(check_probe(attributes, 0, "p"), Ok(true));
        assert_eq!(check_probe(attributes, ERROR_FILE_NOT_FOUND, "p"), Ok(true));
    }
}

#[test]
fn u_probe_not_found_and_path_not_found_mean_absent() {
    assert_eq!(check_probe(INVALID_FILE_ATTRIBUTES, 2, "p"), Ok(false));
    assert_eq!(check_probe(INVALID_FILE_ATTRIBUTES, 3, "p"), Ok(false));
}

#[test]
fn u_probe_every_other_failure_is_an_error_never_absent() {
    for code in [0u32, 1, 4, 5, 21, 123, 1117, 1392] {
        let error = check_probe(INVALID_FILE_ATTRIBUTES, code, r"\\.\R:\pagefile.sys")
            .expect_err("a failed probe is not absence");
        assert_eq!(error.api(), "GetFileAttributesW");
        assert_eq!(error.code(), code);
        assert_eq!(error.context(), r"\\.\R:\pagefile.sys");
    }
}

#[test]
fn u_probe_sharing_violation_means_present_for_an_in_use_file() {
    assert_eq!(check_probe(INVALID_FILE_ATTRIBUTES, 32, "p"), Ok(true));
    assert_eq!(ERROR_SHARING_VIOLATION, 32);
}

#[test]
fn u_probe_access_denied_stays_an_error() {
    let error = check_probe(INVALID_FILE_ATTRIBUTES, 5, "p").expect_err("access denied");
    assert_eq!(error.code(), 5);
}

#[test]
fn u_probe_constants_are_the_published_values() {
    assert_eq!(INVALID_FILE_ATTRIBUTES, u32::MAX);
    assert_eq!(ERROR_FILE_NOT_FOUND, 2);
    assert_eq!(ERROR_PATH_NOT_FOUND, 3);
}

#[test]
fn u_probe_names_cover_the_page_file_swap_file_and_hibernation_file() {
    assert_eq!(PAGE_FILE_NAMES, ["pagefile.sys", "swapfile.sys"]);
    assert_eq!(HIBERNATION_FILE_NAMES, ["hiberfil.sys"]);
}

#[test]
fn u_probe_root_file_path_joins_with_exactly_one_separator() {
    assert_eq!(
        root_file_path(r"\\.\R:", "hiberfil.sys"),
        r"\\.\R:\hiberfil.sys"
    );
    assert_eq!(
        root_file_path(r"\\?\Volume{0f3c}", "pagefile.sys"),
        r"\\?\Volume{0f3c}\pagefile.sys"
    );
    assert_eq!(
        root_file_path(r"\\?\Volume{0f3c}\", "swapfile.sys"),
        r"\\?\Volume{0f3c}\swapfile.sys"
    );
}

fn failure(code: u32) -> WinError {
    WinError::new("GetFileAttributesW", code, "p")
}

#[test]
fn u_probe_any_present_is_true_when_one_probe_finds_a_file() {
    assert_eq!(any_present([Ok(false), Ok(true)]), Ok(true));
    assert_eq!(any_present([Ok(true), Ok(false)]), Ok(true));
    assert_eq!(any_present([Ok(true), Ok(true)]), Ok(true));
}

#[test]
fn u_probe_any_present_is_false_when_every_probe_is_absent_or_there_are_none() {
    assert_eq!(any_present([Ok(false), Ok(false)]), Ok(false));
    assert_eq!(any_present(Vec::new()), Ok(false));
}

#[test]
fn u_probe_any_present_surfaces_a_failure_after_a_file_was_found() {
    assert_eq!(any_present([Ok(true), Err(failure(5))]), Err(failure(5)));
}

#[test]
fn u_probe_any_present_surfaces_a_failure_before_a_file_was_found() {
    assert_eq!(any_present([Err(failure(32)), Ok(true)]), Err(failure(32)));
    assert_eq!(any_present([Ok(false), Err(failure(5))]), Err(failure(5)));
}

#[test]
fn u_probe_any_present_reports_the_first_failure_when_several_probes_fail() {
    assert_eq!(
        any_present([Ok(true), Err(failure(5)), Err(failure(32))]),
        Err(failure(5))
    );
}
