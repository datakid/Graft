#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{plan, serialised, system32, system_root, tool, Esp};
use graft_engine::boot::BootWriter;
use graft_winf::bcd::parse_enum_all;
use graft_winf::{canonical_bytes, read_system_store, SourceStore, StoreKey, WinBootWriter};

const BOOT_MANAGER_OBJECT: &str = "{9dea862c-5cdd-4e70-acc1-f32b344d4795}";

fn subkey<'a>(key: &'a StoreKey, name: &str) -> &'a StoreKey {
    key.subkeys
        .iter()
        .find(|subkey| subkey.name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("{} has no subkey {name}", key.name))
}

fn has_element_data(key: &StoreKey) -> bool {
    key.values
        .iter()
        .any(|value| value.name == "Element" && !value.data.is_empty())
        || key.subkeys.iter().any(has_element_data)
}

#[test]
fn w_boot_07_the_system_store_of_the_running_windows_is_readable_and_stable() {
    let _serial = serialised();
    let before = read_system_store().expect("read the system store");
    assert_eq!(before.name, "BCD00000000");
    let objects = subkey(&before, "Objects");
    assert!(has_element_data(subkey(objects, BOOT_MANAGER_OBJECT)));

    let listing = tool(&system32("bcdedit.exe"), &["/enum", "all", "/v"]);
    let entries = parse_enum_all(&listing);
    assert!(!entries.is_empty(), "{listing}");
    for entry in &entries {
        let identifier = entry.value("identifier").expect("identifier");
        subkey(objects, identifier);
    }

    let after = read_system_store().expect("read the system store again");
    assert_eq!(canonical_bytes(&after), canonical_bytes(&before));
    assert_eq!(
        SourceStore::System.content().expect("content"),
        canonical_bytes(&before)
    );
}

#[test]
fn w_boot_11_an_install_reads_back_with_the_system_store_unchanged() {
    let _serial = serialised();
    let esp = Esp::create("w_boot_11");
    let mut writer =
        WinBootWriter::new(&esp.root(), &system_root(), SourceStore::System).expect("writer");
    writer
        .install_boot_files(&plan())
        .expect("install_boot_files");
    let read_back = writer.read_back().expect("read_back");
    assert!(read_back.source_bcd_digest_unchanged);
    assert_eq!(read_back.windows_entry_count, 1);
}
