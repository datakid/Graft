use graft_core::facts::PartitionKind;
use graft_core::guid::Guid;
use graft_core::layout::{LayoutPlan, TargetAction, TargetPartition};
use graft_winf::bcd::{parse_enum_all, windows_loaders};
use graft_winf::winre::*;

const LOADER: &str = "{3c35e85f-0183-11f2-93ad-895b453ff724}";
const SOURCE_DISK: &str = "{8cf71909-c9e0-4b80-bf80-e4854893c007}";

fn xml(state: &str, path: &str, offset: &str, disk: &str) -> String {
    format!(
        "<?xml version='1.0' encoding='utf-8'?>\r\n\r\n<WindowsRE version=\"2.0\">\r\n  <WinreBCD id=\"{LOADER}\"/>\r\n  <WinreLocation path=\"{path}\" id=\"0\" offset=\"{offset}\" guid=\"{disk}\"/>\r\n  <ImageLocation path=\"\" id=\"0\" offset=\"0\" guid=\"{{00000000-0000-0000-0000-000000000000}}\"/>\r\n  <InstallState state=\"{state}\"/>\r\n</WindowsRE>\r\n"
    )
}

fn enabled() -> String {
    xml("1", r"\Recovery\WindowsRE", "65302167552", SOURCE_DISK)
}

fn guid(text: &str) -> Guid {
    Guid::parse(text).expect("guid")
}

fn part(kind: PartitionKind, source: u64, first: u64, copy_bytes: u64) -> TargetPartition {
    TargetPartition {
        source_index: 1,
        kind,
        type_guid: Guid::ZERO,
        new_unique_guid: Guid::ZERO,
        source_first_lba: source,
        source_last_lba: source + 7,
        first_lba: first,
        last_lba: first + 7,
        attributes: 0,
        name: String::new(),
        action: TargetAction::Copy,
        copy_bytes,
    }
}

fn plan(partitions: Vec<TargetPartition>) -> LayoutPlan {
    LayoutPlan {
        disk_guid: guid("17110634-fe9a-8982-be59-a60cd36c9ea2"),
        sector_size: 512,
        destination_sectors: 0,
        source_last_used_lba: 0,
        partitions,
        required_extent_bytes: 0,
        trailing_free_bytes: 0,
        first_usable_lba: 0,
        last_usable_lba: 0,
    }
}

#[test]
fn u_winre_reads_where_an_enabled_environment_is() {
    let found = configured_recovery(&enabled()).expect("xml").expect("on");
    assert_eq!(found.loader, guid(LOADER));
    assert_eq!(found.disk, guid(SOURCE_DISK));
    assert_eq!(found.offset_bytes, 65_302_167_552);
    assert_eq!(found.directory, r"\Recovery\WindowsRE");
}

#[test]
fn u_winre_a_disabled_or_unplaced_environment_is_left_alone() {
    let nowhere = "{00000000-0000-0000-0000-000000000000}";
    for text in [
        xml("0", r"\Recovery\WindowsRE", "1048576", SOURCE_DISK),
        xml("1", "", "1048576", SOURCE_DISK),
        xml("1", r"\Recovery\WindowsRE", "0", nowhere),
    ] {
        assert_eq!(configured_recovery(&text), Ok(None), "{text}");
    }
}

#[test]
fn u_winre_a_setting_that_cannot_be_read_is_an_error() {
    assert!(configured_recovery("<WindowsRE/>").is_err());
    for text in [
        xml("1", r"Recovery\WindowsRE", "1048576", SOURCE_DISK),
        xml("1", r"\Recovery\WindowsRE", "far", SOURCE_DISK),
        xml("1", r"\Recovery\WindowsRE", "1048576", "disk"),
        enabled().replace(LOADER, "{00000000-0000-0000-0000-000000000000}"),
    ] {
        assert!(configured_recovery(&text).is_err(), "{text}");
    }
}

#[test]
fn u_winre_finds_the_copy_of_the_partition_that_holds_it() {
    let found = configured_recovery(&enabled()).expect("xml").expect("on");
    let source_lba = found.offset_bytes / 512;
    let moved = plan(vec![
        part(PartitionKind::Windows, 2048, source_lba, 512),
        part(PartitionKind::WinRe, source_lba, 4096, 512),
    ]);
    let copy = copied_partition(&found, &moved, guid(SOURCE_DISK)).expect("copied");
    assert_eq!(copy.first_lba, 4096);

    let again = Recovery {
        disk: moved.disk_guid,
        offset_bytes: 4096 * 512,
        ..found.clone()
    };
    let copy = copied_partition(&again, &moved, guid(SOURCE_DISK)).expect("copied");
    assert_eq!(copy.first_lba, 4096);
}

#[test]
fn u_winre_on_another_disk_or_an_uncopied_partition_is_not_followed() {
    let found = configured_recovery(&enabled()).expect("xml").expect("on");
    let source_lba = found.offset_bytes / 512;
    let copied = plan(vec![part(PartitionKind::WinRe, source_lba, 4096, 512)]);
    let elsewhere = guid("11111111-2222-3333-4444-555555555555");
    assert_eq!(copied_partition(&found, &copied, elsewhere), None);
    let at_a_copy = Recovery {
        disk: elsewhere,
        offset_bytes: 4096 * 512,
        ..found.clone()
    };
    assert_eq!(
        copied_partition(&at_a_copy, &copied, guid(SOURCE_DISK)),
        None
    );
    for partition in [
        part(PartitionKind::WinRe, source_lba, 4096, 0),
        part(PartitionKind::Other, source_lba, 4096, 512),
        part(PartitionKind::WinRe, source_lba + 1, 4096, 512),
    ] {
        let text = plan(vec![partition]);
        assert_eq!(copied_partition(&found, &text, guid(SOURCE_DISK)), None);
    }
}

#[test]
fn u_winre_repoints_only_the_location_at_the_new_disk() {
    let new = guid("17110634-fe9a-8982-be59-a60cd36c9ea2");
    let moved = relocated(&enabled(), new, 2_097_152).expect("moved");
    let expected = xml(
        "1",
        r"\Recovery\WindowsRE",
        "2097152",
        "{17110634-fe9a-8982-be59-a60cd36c9ea2}",
    );
    assert_eq!(moved, expected);
}

#[test]
fn u_winre_writes_both_entries_and_points_the_default_loader_at_them() {
    let entries = RecoveryEntries {
        options: guid("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
        loader: guid(LOADER),
        volume: r"\Device\HarddiskVolume4".to_string(),
        directory: r"\Recovery\WindowsRE".to_string(),
        locale: Some("en-us".to_string()),
        resume: Some("{2c534b49-0144-11f2-a8d7-b679942f82ef}".to_string()),
    };
    let commands: Vec<String> = recovery_commands(r"S:\BCD", &entries)
        .iter()
        .map(|command| command.join("|"))
        .collect();
    let o = "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}";
    let l = LOADER.to_ascii_uppercase();
    let r = "{2c534b49-0144-11f2-a8d7-b679942f82ef}";
    let volume = r"\Device\HarddiskVolume4";
    let image = format!(r"ramdisk=[{volume}]\Recovery\WindowsRE\Winre.wim,{o}");
    let expected: Vec<String> = [
        format!("/create|{o}|/d|Windows Recovery|/device"),
        format!("/set|{o}|ramdisksdidevice|partition={volume}"),
        format!(r"/set|{o}|ramdisksdipath|\Recovery\WindowsRE\boot.sdi"),
        format!("/create|{l}|/d|Windows Recovery Environment|/application|osloader"),
        format!("/set|{l}|device|{image}"),
        format!(r"/set|{l}|path|\windows\system32\winload.efi"),
        format!("/set|{l}|inherit|{{bootloadersettings}}"),
        format!("/set|{l}|displaymessage|Recovery"),
        format!("/set|{l}|osdevice|{image}"),
        format!(r"/set|{l}|systemroot|\windows"),
        format!("/set|{l}|nx|OptIn"),
        format!("/set|{l}|bootmenupolicy|Standard"),
        format!("/set|{l}|winpe|yes"),
        format!("/set|{l}|custom:46000010|yes"),
        format!("/set|{l}|locale|en-us"),
        format!("/set|{{default}}|recoverysequence|{l}"),
        "/set|{default}|recoveryenabled|yes".to_string(),
        "/set|{default}|displaymessageoverride|Recovery".to_string(),
        format!("/set|{r}|recoverysequence|{l}"),
        format!("/set|{r}|recoveryenabled|yes"),
    ]
    .iter()
    .map(|command| format!(r"/store|S:\BCD|{command}"))
    .collect();
    assert_eq!(commands, expected);
}

#[test]
fn u_winre_the_device_entry_gets_a_version_4_guid() {
    let text = entry_guid([0xFF; 16]).to_upper_string();
    assert_eq!(text, "FFFFFFFF-FFFF-4FFF-BFFF-FFFFFFFFFFFF");
    let text = entry_guid([0x00; 16]).to_upper_string();
    assert_eq!(text, "00000000-0000-4000-8000-000000000000");
}

#[test]
fn u_winre_the_recovery_loader_is_not_counted_as_a_windows_loader() {
    let text = "Windows Boot Loader\n-------------------\nidentifier  {a}\nosdevice    partition=W:\n\nWindows Boot Loader\n-------------------\nidentifier  {b}\nosdevice    ramdisk=[\\Device\\HarddiskVolume4]\\Recovery\\WindowsRE\\Winre.wim,{c}\n";
    let entries = parse_enum_all(text);
    let loaders: Vec<_> = windows_loaders(&entries)
        .iter()
        .filter_map(|entry| entry.value("identifier"))
        .collect();
    assert_eq!(loaders, ["{a}"]);
}
