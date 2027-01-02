use graft_core::facts::VolumeFacts;
use graft_core::guid::Guid;
use graft_winf::bcd::*;
use graft_winf::parse::{
    gpt_partition_id_at, parse_gpt_disk_id, DriveLayout, EntryKind, ParseError, PartitionEntry,
};

const SAMPLE: &str = include_str!("../../../fixtures/bcd/enum_all_v.txt");

fn crlf(text: &str) -> String {
    text.replace('\n', "\r\n")
}

fn entry<'a>(entries: &'a [BcdEntry], identifier: &str) -> &'a BcdEntry {
    entries
        .iter()
        .find(|entry| entry.value("identifier") == Some(identifier))
        .expect(identifier)
}

#[test]
fn u_bcd_sample_has_eleven_sections_in_order() {
    let entries = parse_enum_all(SAMPLE);
    let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Windows Boot Manager",
            "Windows Boot Loader",
            "Resume from Hibernate",
            "Windows Memory Tester",
            "EMS Settings",
            "Debugger Settings",
            "RAM Defects",
            "Global Settings",
            "Boot Loader Settings",
            "Hypervisor Settings",
            "Resume Loader Settings",
        ]
    );
}

#[test]
fn u_bcd_sample_exactly_one_windows_loader() {
    let entries = parse_enum_all(SAMPLE);
    let loaders = windows_loaders(&entries);
    assert_eq!(loaders.len(), 1);
    assert_eq!(
        loaders[0].value("identifier"),
        Some("{79e0ea85-fcbc-11f1-bd0b-e4fade57647f}")
    );
    assert_eq!(loaders[0].value("device"), Some("partition=C:"));
    assert_eq!(loaders[0].value("osdevice"), Some("partition=C:"));
    assert_eq!(
        loaders[0].value("path"),
        Some("\\Windows\\system32\\winload.efi")
    );
    assert_eq!(loaders[0].value("systemroot"), Some("\\Windows"));
}

#[test]
fn u_bcd_sample_boot_manager_fields() {
    let entries = parse_enum_all(SAMPLE);
    let manager = entry(&entries, "{9dea862c-5cdd-4e70-acc1-f32b344d4795}");
    assert_eq!(manager.value("device"), Some("partition=T:"));
    assert_eq!(
        manager.value("path"),
        Some("\\EFI\\Microsoft\\Boot\\bootmgfw.efi")
    );
    assert_eq!(manager.value("timeout"), Some("30"));
    assert!(!manager.is_windows_loader());
}

#[test]
fn u_bcd_sample_resume_entry_is_not_a_windows_loader() {
    let entries = parse_enum_all(SAMPLE);
    let resume = entry(&entries, "{79e0ea84-fcbc-11f1-bd0b-e4fade57647f}");
    assert_eq!(resume.title, "Resume from Hibernate");
    assert_eq!(resume.value("filepath"), Some("\\hiberfil.sys"));
    assert!(!resume.is_windows_loader());
}

#[test]
fn u_bcd_sample_continuation_lines_join_into_one_value() {
    let entries = parse_enum_all(SAMPLE);
    let global = entry(&entries, "{7ea2e1ac-2e61-4728-aaa3-896d9d0a9f0e}");
    assert_eq!(
        global.value("inherit"),
        Some(
            "{4636856e-540f-4170-a130-a84776f4c654} {0ce4991b-e6b3-4b16-b23c-5e0d9250e5d9} {5189b25c-5558-4bf2-bca4-289b11bd29e2}"
        )
    );
}

#[test]
fn u_bcd_sample_with_crlf_line_ends_parses_the_same() {
    assert_eq!(parse_enum_all(&crlf(SAMPLE)), parse_enum_all(SAMPLE));
}

#[test]
fn u_bcd_sample_without_a_final_newline_parses_the_same() {
    assert_eq!(parse_enum_all(SAMPLE.trim_end()), parse_enum_all(SAMPLE));
    assert_eq!(
        parse_enum_all(crlf(SAMPLE).trim_end()),
        parse_enum_all(SAMPLE)
    );
}

#[test]
fn u_bcd_a_localised_title_still_counts_the_loader_by_its_osdevice_key() {
    let text = SAMPLE.replace("Windows Boot Loader", "Windows-Startladeprogramm");
    let entries = parse_enum_all(&text);
    assert_eq!(windows_loaders(&entries).len(), 1);
}

#[test]
fn u_bcd_two_loaders_are_counted_as_two() {
    let second = "\nWindows Boot Loader\n-------------------\nidentifier              {11111111-2222-3333-4444-555555555555}\ndevice                  partition=D:\npath                    \\Windows\\system32\\winload.efi\nosdevice                partition=D:\n";
    let text = format!("{SAMPLE}{second}");
    assert_eq!(windows_loaders(&parse_enum_all(&text)).len(), 2);
}

#[test]
fn u_bcd_empty_and_garbage_text_parse_to_no_entries() {
    assert!(parse_enum_all("").is_empty());
    assert!(parse_enum_all("\n\n").is_empty());
    assert!(parse_enum_all("Access is denied.\n").is_empty());
    assert!(parse_enum_all(
        "The boot configuration data store could not be opened.\nAccess is denied.\n"
    )
    .is_empty());
}

#[test]
fn u_bcd_a_header_without_an_underline_is_not_a_section() {
    assert!(parse_enum_all("Windows Boot Loader\nidentifier {x}\n").is_empty());
    assert!(parse_enum_all("Windows Boot Loader\n--\nidentifier {x}\n").is_empty());
}

#[test]
fn u_bcd_a_key_without_a_value_is_kept_with_an_empty_value() {
    let entries = parse_enum_all("Title\n-----\nbootems\nidentifier {a}\n");
    assert_eq!(entries[0].value("bootems"), Some(""));
    assert_eq!(entries[0].value("identifier"), Some("{a}"));
}

#[test]
fn u_bcd_value_lookup_is_exact_and_returns_the_first_match() {
    let entries = parse_enum_all("Title\n-----\ndevice one\ndevice two\ndevices three\n");
    assert_eq!(entries[0].value("device"), Some("one"));
    assert_eq!(entries[0].value("devices"), Some("three"));
    assert_eq!(entries[0].value("dev"), None);
}

#[test]
fn u_bcd_device_letter_reads_partition_equals_letter_colon() {
    assert_eq!(device_drive_letter("partition=C:"), Some('C'));
    assert_eq!(device_drive_letter("partition=t:"), Some('T'));
    assert_eq!(device_drive_letter("  partition=W:  "), Some('W'));
}

#[test]
fn u_bcd_device_letter_refuses_everything_else() {
    for text in [
        "",
        "unknown",
        "partition=",
        "partition=C",
        "partition=C:\\",
        "partition=CC:",
        "partition=1:",
        "boot",
        "ramdisk=[C:]\\x.wim,{guid}",
        "partition=\\Device\\HarddiskVolume3",
        "volume=C:",
        "C:",
        "partition=CX",
        "partition=C;",
    ] {
        assert_eq!(device_drive_letter(text), None, "{text}");
    }
}

#[test]
fn u_bcd_bcdboot_arguments_are_windows_directory_s_letter_f_uefi() {
    assert_eq!(
        bcdboot_arguments("W:\\", "T:\\"),
        Some(vec![
            "W:\\Windows".to_string(),
            "/s".to_string(),
            "T:".to_string(),
            "/f".to_string(),
            "UEFI".to_string(),
        ])
    );
    assert_eq!(
        bcdboot_arguments("w:\\", "t:\\").map(|args| (args[0].clone(), args[2].clone())),
        Some(("W:\\Windows".to_string(), "T:".to_string()))
    );
}

#[test]
fn u_bcd_bcdboot_arguments_refuse_anything_that_is_not_a_drive_root() {
    for bad in [
        "",
        "W:",
        "W:\\Windows",
        "\\\\?\\Volume{1}\\",
        "W:\\ /f",
        "W:\\\"",
        "..\\",
    ] {
        assert_eq!(bcdboot_arguments(bad, "T:\\"), None, "windows {bad}");
        assert_eq!(bcdboot_arguments("W:\\", bad), None, "esp {bad}");
    }
}

#[test]
fn u_bcd_bcdedit_arguments_name_the_store_and_ask_for_everything_verbose() {
    assert_eq!(
        bcdedit_arguments("T:\\EFI\\Microsoft\\Boot\\BCD"),
        [
            "/store",
            "T:\\EFI\\Microsoft\\Boot\\BCD",
            "/enum",
            "all",
            "/v"
        ]
    );
}

#[test]
fn u_bcd_fallback_action_covers_every_state() {
    let loader = [1u8, 2, 3];
    assert_eq!(fallback_action(None, None), FallbackAction::ManagerMissing);
    assert_eq!(
        fallback_action(None, Some(&loader)),
        FallbackAction::ManagerMissing
    );
    assert_eq!(
        fallback_action(Some(&[]), None),
        FallbackAction::ManagerEmpty
    );
    assert_eq!(
        fallback_action(Some(&[]), Some(&[])),
        FallbackAction::ManagerEmpty
    );
    assert_eq!(fallback_action(Some(&loader), None), FallbackAction::Copy);
    assert_eq!(
        fallback_action(Some(&loader), Some(&loader)),
        FallbackAction::Equal
    );
    assert_eq!(
        fallback_action(Some(&loader), Some(&[1, 2, 4])),
        FallbackAction::Differs
    );
    assert_eq!(
        fallback_action(Some(&loader), Some(&[1, 2])),
        FallbackAction::Differs
    );
    assert_eq!(
        fallback_action(Some(&loader), Some(&[])),
        FallbackAction::Differs
    );
}

fn volume(mount: Option<&str>, offset: u64) -> VolumeFacts {
    VolumeFacts {
        guid_path: String::new(),
        mount_point: mount.map(str::to_string),
        label: String::new(),
        fs: String::new(),
        encrypted: false,
        page_file: false,
        hibernation_file: false,
        disk_index: 0,
        offset_bytes: offset,
        len_bytes: 1,
    }
}

#[test]
fn u_bcd_locate_returns_the_disk_and_offset_of_the_lettered_volume() {
    let volumes = vec![
        (0, volume(Some("C:\\"), 1_048_576)),
        (2, volume(Some("T:\\"), 16_777_216)),
        (2, volume(None, 200_000_000)),
    ];
    assert_eq!(locate_letter('T', &volumes), Ok((2, 16_777_216)));
    assert_eq!(locate_letter('t', &volumes), Ok((2, 16_777_216)));
    assert_eq!(locate_letter('C', &volumes), Ok((0, 1_048_576)));
}

#[test]
fn u_bcd_locate_refuses_an_unmounted_letter() {
    let volumes = vec![(0, volume(Some("C:\\"), 0)), (0, volume(None, 5))];
    assert_eq!(
        locate_letter('D', &volumes),
        Err(LocateError::NotMounted('D'))
    );
    assert_eq!(locate_letter('C', &[]), Err(LocateError::NotMounted('C')));
}

#[test]
fn u_bcd_locate_refuses_a_volume_spanning_two_extents() {
    let volumes = vec![(0, volume(Some("D:\\"), 0)), (1, volume(Some("D:\\"), 0))];
    assert_eq!(locate_letter('D', &volumes), Err(LocateError::Spanned('D')));
}

#[test]
fn u_bcd_locate_error_text_names_the_letter() {
    assert_eq!(
        LocateError::NotMounted('T').to_string(),
        "no volume is mounted at T:"
    );
    assert_eq!(
        LocateError::Spanned('T').to_string(),
        "the volume at T: spans more than one extent"
    );
}

fn guid(first: u8) -> Guid {
    let mut bytes = [0u8; 16];
    bytes[0] = first;
    Guid::from_bytes(bytes)
}

fn layout_with(entries: Vec<(u64, EntryKind)>) -> DriveLayout {
    DriveLayout {
        style: graft_core::facts::PartitionStyle::Gpt,
        entries: entries
            .into_iter()
            .enumerate()
            .map(|(number, (starting_offset, kind))| PartitionEntry {
                starting_offset,
                length: 1,
                number: number as u32 + 1,
                kind,
            })
            .collect(),
    }
}

#[test]
fn u_bcd_partition_id_is_found_by_its_starting_offset() {
    let layout = layout_with(vec![
        (
            1024,
            EntryKind::Gpt {
                type_guid: guid(9),
                id: guid(1),
            },
        ),
        (
            4096,
            EntryKind::Gpt {
                type_guid: guid(9),
                id: guid(2),
            },
        ),
    ]);
    assert_eq!(gpt_partition_id_at(&layout, 4096), Some(guid(2)));
    assert_eq!(gpt_partition_id_at(&layout, 1024), Some(guid(1)));
    assert_eq!(gpt_partition_id_at(&layout, 2048), None);
}

#[test]
fn u_bcd_partition_id_ignores_entries_that_are_not_gpt() {
    let layout = layout_with(vec![
        (1024, EntryKind::Mbr { type_byte: 7 }),
        (4096, EntryKind::Raw),
    ]);
    assert_eq!(gpt_partition_id_at(&layout, 1024), None);
    assert_eq!(gpt_partition_id_at(&layout, 4096), None);
}

fn layout_buffer(style: u32, disk_id: [u8; 16]) -> Vec<u8> {
    let mut buffer = vec![0u8; 48];
    buffer[0..4].copy_from_slice(&style.to_le_bytes());
    buffer[8..24].copy_from_slice(&disk_id);
    buffer
}

#[test]
fn u_bcd_gpt_disk_id_is_read_from_offset_eight() {
    let id: [u8; 16] = core::array::from_fn(|index| index as u8 + 1);
    assert_eq!(
        parse_gpt_disk_id(&layout_buffer(1, id)),
        Ok(Guid::from_bytes(id))
    );
}

#[test]
fn u_bcd_gpt_disk_id_refuses_an_mbr_or_raw_layout() {
    let id = [7u8; 16];
    for style in [0u32, 2] {
        assert!(
            matches!(
                parse_gpt_disk_id(&layout_buffer(style, id)),
                Err(ParseError::Invalid { value, .. }) if value == u64::from(style)
            ),
            "{style}"
        );
    }
}

#[test]
fn u_bcd_gpt_disk_id_refuses_a_short_buffer_and_an_unknown_style() {
    let id = [7u8; 16];
    let short = &layout_buffer(1, id)[..23];
    assert!(matches!(
        parse_gpt_disk_id(short),
        Err(ParseError::TooShort { .. })
    ));
    assert!(parse_gpt_disk_id(&layout_buffer(9, id)).is_err());
    assert!(parse_gpt_disk_id(&[]).is_err());
}

#[test]
fn u_bcd_a_title_line_is_only_a_header_above_a_pure_dash_line() {
    assert!(parse_enum_all("Title\nfoo-bar\nidentifier {x}\n").is_empty());
    assert!(parse_enum_all("Title\n--x--\nidentifier {x}\n").is_empty());
}

#[test]
fn u_bcd_blank_and_indented_lines_never_become_headers() {
    assert!(parse_enum_all("\n------\nidentifier {x}\n").is_empty());
    assert!(parse_enum_all("   \n------\nidentifier {x}\n").is_empty());
    assert!(parse_enum_all("  Title\n------\nidentifier {x}\n").is_empty());
}

#[test]
fn u_bcd_the_underline_is_not_a_field_of_the_section() {
    let entries = parse_enum_all("Title\n-----\nidentifier {a}\ndescription  Some text\n");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].fields,
        vec![
            ("identifier".to_string(), "{a}".to_string()),
            ("description".to_string(), "Some text".to_string()),
        ]
    );
    assert_eq!(entries[0].title, "Title");
}

#[test]
fn u_bcd_locate_matches_the_letter_and_mount_in_any_case() {
    let lower = vec![(3, volume(Some("t:\\"), 4096))];
    assert_eq!(locate_letter('T', &lower), Ok((3, 4096)));
    assert_eq!(locate_letter('t', &lower), Ok((3, 4096)));
    let upper = vec![(3, volume(Some("T:\\"), 4096))];
    assert_eq!(locate_letter('t', &upper), Ok((3, 4096)));
}

#[test]
fn w42_an_entry_with_a_german_header_and_identifier_label_is_read() {
    let text = "\r\nWindows-Startladeprogramm\r\n-------------------------\r\n\
Bezeichner              {79e0ea85-fcbc-11f1-bd0b-e4fade57647f}\r\n\
device                  partition=C:\r\n\
path                    \\Windows\\system32\\winload.efi\r\n\
osdevice                partition=C:\r\n\r\n";
    let entries = parse_enum_all(text);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "Windows-Startladeprogramm");
    assert_eq!(
        entries[0].value("Bezeichner"),
        Some("{79e0ea85-fcbc-11f1-bd0b-e4fade57647f}")
    );
    assert_eq!(entries[0].value("device"), Some("partition=C:"));
    assert_eq!(windows_loaders(&entries).len(), 1);
}
