use graft_winf::source_bcd::*;

const SAMPLE: &str = include_str!("../../../fixtures/bcd/enum_bootmgr_v.txt");

fn with_device(device: &str) -> String {
    SAMPLE.replace("partition=T:", device)
}

#[test]
fn u_srcbcd_the_captured_boot_manager_names_its_lettered_device() {
    assert_eq!(
        parse_boot_manager_device(SAMPLE),
        Some(BootDevice::Letter('T'))
    );
}

#[test]
fn u_srcbcd_the_same_text_with_crlf_line_ends_parses_the_same() {
    assert_eq!(
        parse_boot_manager_device(&SAMPLE.replace('\n', "\r\n")),
        Some(BootDevice::Letter('T'))
    );
}

#[test]
fn u_srcbcd_an_unlettered_boot_manager_names_its_harddisk_volume() {
    let text = with_device(r"partition=\Device\HarddiskVolume2");
    assert_eq!(
        parse_boot_manager_device(&text),
        Some(BootDevice::HarddiskVolume(2))
    );
    let text = with_device(r"partition=\Device\HarddiskVolume17");
    assert_eq!(
        parse_boot_manager_device(&text),
        Some(BootDevice::HarddiskVolume(17))
    );
}

#[test]
fn u_srcbcd_devices_that_are_not_a_plain_partition_are_refused() {
    for device in [
        "partition=",
        r"partition=\Device\HarddiskVolume",
        r"partition=\Device\HarddiskVolumeX",
        r"partition=\Device\HarddiskVolume2\x",
        r"partition=\Device\HarddiskVolume-1",
        r"partition=\Device\HarddiskVolume+2",
        r"partition=\Other\HarddiskVolume2",
        r"\Device\HarddiskVolume2",
        r"partition=\Device\HarddiskVolume99999999999",
        r"partition=\Device\CdRom0",
        r"ramdisk=[T:]\boot.wim,{guid}",
        "unknown",
        "boot",
    ] {
        assert_eq!(
            parse_boot_manager_device(&with_device(device)),
            None,
            "{device}"
        );
    }
}

#[test]
fn u_srcbcd_text_without_a_device_line_gives_nothing() {
    assert_eq!(parse_boot_manager_device(""), None);
    assert_eq!(parse_boot_manager_device("Access is denied.\n"), None);
    let without = SAMPLE
        .lines()
        .filter(|line| !line.starts_with("device"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(parse_boot_manager_device(&without), None);
}

#[test]
fn u_srcbcd_the_first_entry_with_a_device_wins_over_later_loaders() {
    let text = format!(
        "{SAMPLE}\nWindows Boot Loader\n-------------------\ndevice                  partition=C:\n"
    );
    assert_eq!(
        parse_boot_manager_device(&text),
        Some(BootDevice::Letter('T'))
    );
}

#[test]
fn u_srcbcd_store_paths_name_the_store_on_the_device() {
    assert_eq!(
        store_path(BootDevice::Letter('T')),
        r"T:\EFI\Microsoft\Boot\BCD"
    );
    assert_eq!(
        store_path(BootDevice::HarddiskVolume(3)),
        r"\\?\GLOBALROOT\Device\HarddiskVolume3\EFI\Microsoft\Boot\BCD"
    );
    assert_eq!(STORE_RELATIVE_PATH, r"EFI\Microsoft\Boot\BCD");
}

#[test]
fn u_srcbcd_bcdedit_is_asked_for_the_boot_manager_verbose() {
    assert_eq!(
        bcdedit_bootmgr_arguments(),
        vec!["/enum", "{bootmgr}", "/v"]
    );
}

#[test]
fn u_srcbcd_only_a_buffer_that_starts_with_regf_has_the_signature() {
    assert!(has_regf_signature(b"regf"));
    assert!(has_regf_signature(b"regf\x00\x01rest"));
    assert!(!has_regf_signature(b"reg"));
    assert!(!has_regf_signature(b"regx"));
    assert!(!has_regf_signature(b""));
    assert!(!has_regf_signature(b"Regf"));
    assert!(!has_regf_signature(b"xregf"));
    assert_eq!(PROBE_BYTES, 4096);
}

#[test]
fn u_srcbcd_a_store_path_splits_into_its_volume_and_the_file_on_it() {
    assert_eq!(
        split_store_path(&store_path(BootDevice::HarddiskVolume(3))),
        Some((
            r"\\?\GLOBALROOT\Device\HarddiskVolume3".to_string(),
            STORE_RELATIVE_PATH
        ))
    );
    assert_eq!(
        split_store_path(&store_path(BootDevice::Letter('T'))),
        Some((r"\\.\T:".to_string(), STORE_RELATIVE_PATH))
    );
}

#[test]
fn u_srcbcd_a_path_that_names_no_volume_is_not_split() {
    for path in [
        "",
        "BCD",
        r"T:\",
        r"1:\BCD",
        r"TT:\BCD",
        r"\\server\share\BCD",
        r"\\?\GLOBALROOT\Device\HarddiskVolume3",
        r"\\?\GLOBALROOT\Device\HarddiskVolume3\",
        r"\\?\GLOBALROOT\Device\HarddiskVolume\BCD",
        r"\\?\GLOBALROOT\Device\HarddiskVolumeX\BCD",
        r"\\?\GLOBALROOT\Device\CdRom0\BCD",
    ] {
        assert_eq!(split_store_path(path), None, "{path}");
    }
}
