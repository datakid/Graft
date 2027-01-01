#![cfg(all(windows, feature = "live-vhd"))]

use graft_core::guid::Guid;
use graft_winf::mounted_devices::{gpt_value, rename_mounted_devices, PartitionMove};
use std::process::Command;

fn reg(arguments: &[&str]) -> String {
    let output = Command::new("reg.exe")
        .args(arguments)
        .output()
        .expect("reg.exe runs");
    assert!(
        output.status.success(),
        "reg {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .concat()
}

fn data_of(listing: &str, name: &str) -> String {
    listing
        .lines()
        .find(|line| line.trim_start().starts_with(name))
        .and_then(|line| line.split_whitespace().last())
        .unwrap_or_else(|| panic!("{name} is not in {listing}"))
        .to_string()
}

#[test]
fn w_mounted_01_letters_and_volume_names_follow_the_new_partition() {
    let id = std::process::id();
    let root = std::env::temp_dir().join(format!("graft-hive-{id}"));
    let config = root.join(r"Windows\System32\config");
    std::fs::create_dir_all(&config).expect("hive directory");
    let file = config.join("SYSTEM").display().to_string();
    let seed = format!(r"HKCU\Software\GraftHive{id}");
    let loaded = format!(r"HKLM\GraftHiveCheck{id}");
    let old = Guid::from_bytes([0x21; 16]);
    let new = Guid::from_bytes([0x31; 16]);
    let other = Guid::from_bytes([0x41; 16]);
    let volume = r"\??\Volume{11111111-2222-3333-4444-555555555555}";
    let devices = format!(r"{seed}\MountedDevices");
    for (name, data) in [
        (r"\DosDevices\R:", gpt_value(old)),
        (volume, gpt_value(old)),
        (r"\DosDevices\E:", gpt_value(other)),
        (r"\DosDevices\F:", vec![0x55; 12]),
    ] {
        reg(&[
            "add",
            &devices,
            "/v",
            name,
            "/t",
            "REG_BINARY",
            "/d",
            &hex(&data),
            "/f",
        ]);
    }
    reg(&["save", &seed, &file, "/y"]);
    reg(&["delete", &seed, "/f"]);

    let moves = [PartitionMove { from: old, to: new }];
    let base = format!(r"{}\", root.display());
    let renamed = rename_mounted_devices(&base, &moves).expect("rename");

    reg(&["load", &loaded, &file]);
    let listing = reg(&["query", &format!(r"{loaded}\MountedDevices")]);
    reg(&["unload", &loaded]);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(renamed, 2);
    assert_eq!(data_of(&listing, r"\DosDevices\R:"), hex(&gpt_value(new)));
    assert_eq!(data_of(&listing, volume), hex(&gpt_value(new)));
    assert_eq!(data_of(&listing, r"\DosDevices\E:"), hex(&gpt_value(other)));
    assert_eq!(data_of(&listing, r"\DosDevices\F:"), hex(&[0x55; 12]));
}

#[test]
fn w_mounted_02_a_hive_with_no_letter_table_needs_no_change() {
    let id = std::process::id();
    let root = std::env::temp_dir().join(format!("graft-hive-empty-{id}"));
    let config = root.join(r"Windows\System32\config");
    std::fs::create_dir_all(&config).expect("hive directory");
    let file = config.join("SYSTEM").display().to_string();
    let seed = format!(r"HKCU\Software\GraftHiveEmpty{id}");
    reg(&["add", &format!(r"{seed}\Other"), "/f"]);
    reg(&["save", &seed, &file, "/y"]);
    reg(&["delete", &seed, "/f"]);

    let moves = [PartitionMove {
        from: Guid::from_bytes([0x21; 16]),
        to: Guid::from_bytes([0x31; 16]),
    }];
    let renamed = rename_mounted_devices(&format!(r"{}\", root.display()), &moves);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(renamed.expect("rename"), 0);
}
