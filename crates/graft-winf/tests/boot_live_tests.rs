#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{plan, serialised, system32, system_root, tool, Esp};
use graft_core::guid::Guid;
use graft_engine::boot::{BootError, BootWriter};
use graft_winf::bcd::parse_enum_all;
use graft_winf::{SourceStore, WinBootWriter};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;

struct SourceBcd(PathBuf);

impl SourceBcd {
    fn new(name: &str) -> SourceBcd {
        let path =
            std::env::temp_dir().join(format!("graft_boot_{}_{name}.bcd", std::process::id()));
        std::fs::write(&path, b"stand-in for the source boot configuration data").expect("write");
        SourceBcd(path)
    }

    fn store(&self) -> SourceStore {
        SourceStore::File(self.0.clone())
    }
}

impl Drop for SourceBcd {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn installed(name: &str) -> (Esp, SourceBcd, WinBootWriter) {
    let esp = Esp::create(name);
    let source = SourceBcd::new(name);
    let mut writer =
        WinBootWriter::new(&esp.root(), &system_root(), source.store()).expect("writer");
    writer
        .install_boot_files(&plan())
        .expect("install_boot_files");
    writer
        .ensure_fallback_loader(&plan())
        .expect("ensure_fallback_loader");
    (esp, source, writer)
}

fn powershell(command: &str) -> String {
    tool(
        &system32(r"WindowsPowerShell\v1.0\powershell.exe"),
        &["-NoProfile", "-NonInteractive", "-Command", command],
    )
    .trim()
    .to_string()
}

#[test]
fn w_boot_01_the_boot_manager_is_on_the_esp_and_the_fallback_loader_equals_it() {
    let _serial = serialised();
    let (esp, _source, mut writer) = installed("w_boot_01");
    let manager =
        std::fs::read(esp.file(r"EFI\Microsoft\Boot\bootmgfw.efi")).expect("bootmgfw.efi");
    let fallback = std::fs::read(esp.file(r"EFI\Boot\bootx64.efi")).expect("bootx64.efi");
    let read_back = writer.read_back().expect("read_back");
    assert!(!manager.is_empty());
    assert_eq!(manager, fallback);
    assert!(read_back.loader_present);
}

#[test]
fn w_boot_01_a_missing_fallback_loader_is_copied_and_a_differing_one_is_refused() {
    let _serial = serialised();
    let (esp, _source, mut writer) = installed("w_boot_01_copy");
    let fallback_path = esp.file(r"EFI\Boot\bootx64.efi");
    let manager =
        std::fs::read(esp.file(r"EFI\Microsoft\Boot\bootmgfw.efi")).expect("bootmgfw.efi");
    std::fs::remove_file(&fallback_path).expect("remove the fallback loader");
    writer
        .ensure_fallback_loader(&plan())
        .expect("copy when missing");
    let copied = std::fs::read(&fallback_path).expect("bootx64.efi");
    std::fs::write(&fallback_path, b"not the boot manager").expect("overwrite");
    let refused = writer.ensure_fallback_loader(&plan());
    let kept = std::fs::read(&fallback_path).expect("bootx64.efi");
    assert_eq!(copied, manager);
    assert!(matches!(refused, Err(BootError::Install(_))));
    assert_eq!(kept, b"not the boot manager");
}

#[test]
fn w_boot_02_the_destination_store_has_exactly_one_windows_entry() {
    let _serial = serialised();
    let (_esp, _source, mut writer) = installed("w_boot_02");
    let read_back = writer.read_back().expect("read_back");
    assert_eq!(read_back.windows_entry_count, 1);
}

#[test]
fn w_boot_02_entries_copied_from_the_source_store_do_not_survive() {
    let _serial = serialised();
    let (esp, _source, mut writer) = installed("w_boot_02_copied");
    let store = esp.file(r"EFI\Microsoft\Boot\BCD").display().to_string();
    tool(
        &system32("bcdedit.exe"),
        &[
            "/store",
            &store,
            "/copy",
            "{default}",
            "/d",
            "from the source",
        ],
    );
    let inherited = writer.read_back().expect("read_back").windows_entry_count;
    writer
        .install_boot_files(&plan())
        .expect("install over an inherited store");
    let rebuilt = writer.read_back().expect("read_back").windows_entry_count;
    assert_eq!(inherited, 2);
    assert_eq!(rebuilt, 1);
}

#[test]
fn w_boot_03_the_entry_device_matches_the_disk_and_partition_of_the_windows_volume() {
    let _serial = serialised();
    let (_esp, _source, mut writer) = installed("w_boot_03");
    let read_back = writer.read_back().expect("read_back");
    let drive = std::env::var("SystemDrive")
        .expect("SystemDrive")
        .replace(':', "");
    let partition = powershell(&format!("(Get-Partition -DriveLetter {drive}).Guid"));
    let disk = powershell(&format!(
        "(Get-Disk -Number (Get-Partition -DriveLetter {drive}).DiskNumber).Guid"
    ));
    assert_eq!(
        read_back.device_partition_guid,
        Guid::parse(&partition).expect("partition guid")
    );
    assert_eq!(
        read_back.device_disk_guid,
        Guid::parse(&disk).expect("disk guid")
    );
    assert!(!read_back.device_disk_guid.is_zero());
}

#[test]
fn w_boot_04_the_source_store_digest_is_unchanged_and_a_change_is_detected() {
    let _serial = serialised();
    let (_esp, source, mut writer) = installed("w_boot_04");
    let unchanged = writer
        .read_back()
        .expect("read_back")
        .source_bcd_digest_unchanged;
    std::fs::write(&source.0, b"a different source store").expect("change the source");
    let changed = writer
        .read_back()
        .expect("read_back")
        .source_bcd_digest_unchanged;
    assert!(unchanged);
    assert!(!changed);
}

#[test]
fn w_boot_05_a_store_that_cannot_be_read_is_unverified_never_a_pass() {
    let _serial = serialised();
    let (esp, _source, mut writer) = installed("w_boot_05");
    let store = esp.file(r"EFI\Microsoft\Boot\BCD");
    let exclusive = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&store)
        .expect("hold the store exclusively");
    let outcome = writer.read_back();
    drop(exclusive);
    assert!(
        matches!(outcome, Err(BootError::StoreUnreadable(_))),
        "{outcome:?}"
    );
}

#[test]
fn w_boot_06_an_esp_without_a_store_is_missing_never_unverified() {
    let _serial = serialised();
    let esp = Esp::create("w_boot_06");
    let source = SourceBcd::new("w_boot_06");
    let mut writer =
        WinBootWriter::new(&esp.root(), &system_root(), source.store()).expect("writer");
    let outcome = writer.read_back();
    assert!(
        matches!(outcome, Err(BootError::StoreMissing(_))),
        "{outcome:?}"
    );
}

#[test]
fn w_boot_06_the_fallback_step_without_a_boot_manager_is_an_install_error() {
    let _serial = serialised();
    let esp = Esp::create("w_boot_06_fallback");
    let source = SourceBcd::new("w_boot_06_fallback");
    let mut writer =
        WinBootWriter::new(&esp.root(), &system_root(), source.store()).expect("writer");
    let outcome = writer.ensure_fallback_loader(&plan());
    assert!(matches!(outcome, Err(BootError::Install(_))), "{outcome:?}");
}

#[test]
fn w_boot_06_roots_that_are_not_drive_roots_are_refused_naming_the_writer() {
    let source = SourceBcd::new("w_boot_06_roots");
    let esp = WinBootWriter::new(r"T:\EFI", r"C:\", source.store())
        .err()
        .expect("refused");
    let windows = WinBootWriter::new(r"T:\", "C:", source.store())
        .err()
        .expect("refused");
    assert_eq!(esp.api(), "WinBootWriter");
    assert_eq!(windows.api(), "WinBootWriter");
}

#[test]
fn w_boot_06_install_without_a_readable_source_store_is_refused_before_bcdboot_runs() {
    let esp = Esp::create("w_boot_06_nosource");
    let missing = std::env::temp_dir().join("graft_boot_no_such_source.bcd");
    let mut writer = WinBootWriter::new(&esp.root(), &system_root(), SourceStore::File(missing))
        .expect("writer");
    let outcome = writer.install_boot_files(&plan());
    assert!(
        matches!(outcome, Err(BootError::StoreUnreadable(_))),
        "{outcome:?}"
    );
    assert!(!esp.file(r"EFI\Microsoft\Boot\bootmgfw.efi").exists());
}

fn windows_loader_identifier(store: &str) -> String {
    let listing = tool(
        &system32("bcdedit.exe"),
        &["/store", store, "/enum", "all", "/v"],
    );
    parse_enum_all(&listing)
        .iter()
        .find(|entry| entry.is_windows_loader())
        .and_then(|entry| entry.value("identifier"))
        .expect("a Windows loader in the store")
        .to_string()
}

fn store_of(esp: &Esp) -> String {
    esp.file(r"EFI\Microsoft\Boot\BCD").display().to_string()
}

#[test]
fn w_boot_08_a_failing_bcdboot_is_an_install_error_naming_its_exit_code() {
    let _serial = serialised();
    let esp = Esp::create("w_boot_08");
    let source = SourceBcd::new("w_boot_08");
    let mut writer = WinBootWriter::new(&esp.root(), &esp.root(), source.store()).expect("writer");
    assert!(!esp.file("Windows").exists());
    let outcome = writer.install_boot_files(&plan());
    let Err(BootError::Install(message)) = outcome else {
        panic!("{outcome:?}");
    };
    let code = message
        .strip_prefix("bcdboot exited with ")
        .and_then(|rest| rest.split_once(':'))
        .and_then(|(code, _)| code.parse::<i32>().ok());
    assert!(code.is_some_and(|code| code != 0), "{message}");
}

#[test]
fn w_boot_09_an_empty_boot_manager_is_not_a_loader() {
    let _serial = serialised();
    let (esp, _source, mut writer) = installed("w_boot_09");
    std::fs::write(esp.file(r"EFI\Microsoft\Boot\bootmgfw.efi"), b"").expect("truncate");
    let read_back = writer.read_back().expect("read_back");
    assert!(!read_back.loader_present);
}

#[test]
fn w_boot_10_a_store_without_a_windows_loader_reads_back_with_none() {
    let _serial = serialised();
    let (esp, _source, mut writer) = installed("w_boot_10_none");
    let store = store_of(&esp);
    let loader = windows_loader_identifier(&store);
    tool(
        &system32("bcdedit.exe"),
        &["/store", &store, "/delete", &loader, "/f"],
    );
    let read_back = writer.read_back().expect("read_back");
    assert_eq!(read_back.windows_entry_count, 0);
    assert!(read_back.device_disk_guid.is_zero());
    assert!(read_back.device_partition_guid.is_zero());
}

#[test]
fn w_boot_10_a_store_with_a_second_windows_loader_reads_back_with_two() {
    let _serial = serialised();
    let (esp, _source, mut writer) = installed("w_boot_10_two");
    let store = store_of(&esp);
    let loader = windows_loader_identifier(&store);
    tool(
        &system32("bcdedit.exe"),
        &["/store", &store, "/copy", &loader, "/d", "second"],
    );
    let read_back = writer.read_back().expect("read_back");
    assert_eq!(read_back.windows_entry_count, 2);
    assert!(read_back.device_disk_guid.is_zero());
    assert!(read_back.device_partition_guid.is_zero());
}
