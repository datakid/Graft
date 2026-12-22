#![cfg(all(windows, feature = "live-vhd"))]

use graft_core::guid::Guid;
use graft_core::layout::LayoutPlan;
use graft_engine::boot::{BootError, BootWriter};
use graft_winf::WinBootWriter;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

fn serialised() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn plan() -> LayoutPlan {
    LayoutPlan {
        disk_guid: Guid::ZERO,
        sector_size: 512,
        destination_sectors: 0,
        source_last_used_lba: 0,
        partitions: Vec::new(),
        required_extent_bytes: 0,
        trailing_free_bytes: 0,
        first_usable_lba: 0,
        last_usable_lba: 0,
    }
}

fn system32(name: &str) -> String {
    let root = std::env::var("SystemRoot").expect("SystemRoot");
    format!(r"{root}\System32\{name}")
}

fn try_tool(program: &str, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    let joined = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let one_line: Vec<&str> = joined
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let text = format!(
        "{program} {arguments:?} exited with {:?}: {}",
        output.status.code(),
        one_line.join(" | ")
    );
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(text)
    }
}

fn tool(program: &str, arguments: &[&str]) -> String {
    try_tool(program, arguments).unwrap_or_else(|text| panic!("{text}"))
}

fn script_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("graft_boot_{}_{name}.txt", std::process::id()))
}

fn try_diskpart(script: &str, name: &str) -> Result<String, String> {
    let path = script_path(name);
    std::fs::write(&path, script).expect("write the diskpart script");
    let outcome = try_tool(
        &system32("diskpart.exe"),
        &["/s", &path.display().to_string()],
    );
    let _ = std::fs::remove_file(&path);
    outcome
}

fn diskpart(script: &str, name: &str) {
    try_diskpart(script, name).unwrap_or_else(|text| panic!("{text}"));
}

struct Esp {
    letter: char,
    vhd: PathBuf,
    name: String,
}

impl Esp {
    fn create(name: &str) -> Esp {
        let vhd =
            std::env::temp_dir().join(format!("graft_boot_{}_{name}.vhd", std::process::id()));
        let _ = std::fs::remove_file(&vhd);
        let file = vhd.display();
        diskpart(
            &format!(
                "create vdisk file=\"{file}\" maximum=128 type=expandable\nselect vdisk file=\"{file}\"\nattach vdisk\nconvert gpt\ncreate partition efi size=100\nformat fs=fat32 quick label=GRAFTESP\nexit\n"
            ),
            &format!("{name}_create"),
        );
        let mut failures = Vec::new();
        for candidate in 'T'..='Z' {
            if Path::new(&format!(r"{candidate}:\")).exists() {
                continue;
            }
            let assigned = try_diskpart(
                &format!(
                    "select vdisk file=\"{file}\"\nselect partition 1\nassign letter={candidate}\nexit\n"
                ),
                &format!("{name}_assign_{candidate}"),
            );
            match assigned {
                Ok(_) => {
                    return Esp {
                        letter: candidate,
                        vhd,
                        name: name.to_string(),
                    }
                }
                Err(text) => failures.push(format!("{candidate}: {text}")),
            }
        }
        let esp = Esp {
            letter: '?',
            vhd,
            name: name.to_string(),
        };
        drop(esp);
        panic!("no drive letter could be assigned: {failures:#?}");
    }

    fn root(&self) -> String {
        format!(r"{}:\", self.letter)
    }

    fn file(&self, relative: &str) -> PathBuf {
        PathBuf::from(format!(r"{}:\{relative}", self.letter))
    }
}

impl Drop for Esp {
    fn drop(&mut self) {
        let file = self.vhd.display();
        let release = if self.letter.is_ascii_alphabetic() {
            format!("select partition 1\nremove letter={} noerr\n", self.letter)
        } else {
            String::new()
        };
        let script = format!("select vdisk file=\"{file}\"\n{release}detach vdisk\nexit\n");
        let path = std::env::temp_dir().join(format!(
            "graft_boot_{}_{}_detach.txt",
            std::process::id(),
            self.name
        ));
        if std::fs::write(&path, script).is_ok() {
            let _ = Command::new(system32("diskpart.exe"))
                .args(["/s", &path.display().to_string()])
                .output();
            let _ = std::fs::remove_file(&path);
        }
        let _ = std::fs::remove_file(&self.vhd);
    }
}

struct SourceBcd(PathBuf);

impl SourceBcd {
    fn new(name: &str) -> SourceBcd {
        let path =
            std::env::temp_dir().join(format!("graft_boot_{}_{name}.bcd", std::process::id()));
        std::fs::write(&path, b"stand-in for the source boot configuration data").expect("write");
        SourceBcd(path)
    }
}

impl Drop for SourceBcd {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn system_root() -> String {
    format!("{}\\", std::env::var("SystemDrive").expect("SystemDrive"))
}

fn installed(name: &str) -> (Esp, SourceBcd, WinBootWriter) {
    let esp = Esp::create(name);
    let source = SourceBcd::new(name);
    let mut writer = WinBootWriter::new(&esp.root(), &system_root(), &source.0).expect("writer");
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
    let mut writer = WinBootWriter::new(&esp.root(), &system_root(), &source.0).expect("writer");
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
    let mut writer = WinBootWriter::new(&esp.root(), &system_root(), &source.0).expect("writer");
    let outcome = writer.ensure_fallback_loader(&plan());
    assert!(matches!(outcome, Err(BootError::Install(_))), "{outcome:?}");
}

#[test]
fn w_boot_06_roots_that_are_not_drive_roots_are_refused_naming_the_writer() {
    let source = SourceBcd::new("w_boot_06_roots");
    let esp = WinBootWriter::new(r"T:\EFI", r"C:\", &source.0)
        .err()
        .expect("refused");
    let windows = WinBootWriter::new(r"T:\", "C:", &source.0)
        .err()
        .expect("refused");
    assert_eq!(esp.api(), "WinBootWriter");
    assert_eq!(windows.api(), "WinBootWriter");
}

fn le32(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

fn le16(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes([b[at], b[at + 1]]) as usize
}

fn cell(b: &[u8], offset: usize) -> usize {
    4096 + offset + 4
}

fn subkeys(b: &[u8], list: usize, out: &mut Vec<usize>) {
    let at = cell(b, list);
    for index in 0..le16(b, at + 2) {
        match &b[at..at + 2] {
            b"lf" | b"lh" => out.push(le32(b, at + 4 + index * 8)),
            b"li" => out.push(le32(b, at + 4 + index * 4)),
            _ => subkeys(b, le32(b, at + 4 + index * 4), out),
        }
    }
}

fn walk(b: &[u8], key: usize, path: &str, out: &mut std::collections::BTreeSet<String>) {
    let at = cell(b, key);
    let name = String::from_utf8_lossy(&b[at + 76..at + 76 + le16(b, at + 72)]).into_owned();
    let path = format!("{path}/{name}");
    out.insert(path.clone());
    let values = le32(b, at + 36);
    for index in 0..values {
        let vk = cell(b, le32(b, cell(b, le32(b, at + 40)) + index * 4));
        let name = String::from_utf8_lossy(&b[vk + 20..vk + 20 + le16(b, vk + 2)]).into_owned();
        let raw = le32(b, vk + 4);
        let size = raw & 0x7FFF_FFFF;
        let data = if raw & 0x8000_0000 != 0 {
            b[vk + 8..vk + 8 + size.min(4)].to_vec()
        } else if size == 0 {
            Vec::new()
        } else {
            let start = cell(b, le32(b, vk + 8));
            b[start..(start + size).min(b.len())].to_vec()
        };
        out.insert(format!("{path}:{name}={} {data:02x?}", le32(b, vk + 12)));
    }
    if le32(b, at + 20) > 0 {
        let mut children = Vec::new();
        subkeys(b, le32(b, at + 28), &mut children);
        for child in children {
            walk(b, child, &path, out);
        }
    }
}

fn content(b: &[u8]) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    walk(b, le32(b, 36), "", &mut out);
    out
}

#[test]
fn w_boot_07_an_install_leaves_the_store_of_the_running_windows_unchanged() {
    use graft_winf::source_bcd::{locate_source_bcd, read_source_bcd};
    let esp = Esp::create("w_boot_07_source");
    let source = locate_source_bcd().expect("locate the source store");
    let mut report = Vec::new();
    let mut last = read_source_bcd(&source).expect("read");
    let mut step = |name: &str, action: &mut dyn FnMut()| {
        action();
        std::thread::sleep(std::time::Duration::from_secs(20));
        let now = read_source_bcd(&source).expect("read");
        let bytes = last.iter().zip(&now).filter(|(a, b)| a != b).count();
        let (old, new) = (content(&last), content(&now));
        let gone: Vec<&String> = old.difference(&new).take(4).collect();
        let added: Vec<&String> = new.difference(&old).take(4).collect();
        report.push(format!(
            "{name}: len {} bytes {bytes} seq {}/{} items {} gone {gone:?} added {added:?}",
            now.len(),
            le32(&now, 4),
            le32(&now, 8),
            new.len()
        ));
        last = now;
    };
    let tool = |name: &str, arguments: &[&str]| {
        let out = std::process::Command::new(name)
            .args(arguments)
            .output()
            .expect("tool");
        assert!(out.status.success(), "{name} {arguments:?}");
    };
    let windows = format!("{}Windows", system_root());
    let letter = esp.root()[..2].to_string();
    step("idle", &mut || {});
    step("enum-bootmgr", &mut || {
        tool("bcdedit.exe", &["/enum", "{bootmgr}", "/v"])
    });
    step("enum-all", &mut || {
        tool("bcdedit.exe", &["/enum", "all", "/v"])
    });
    step("bcdboot-1", &mut || {
        tool("bcdboot.exe", &[&windows, "/s", &letter, "/f", "UEFI"])
    });
    step("bcdboot-2", &mut || {
        tool("bcdboot.exe", &[&windows, "/s", &letter, "/f", "UEFI"])
    });
    step("enum-store", &mut || {
        let store = format!(r"{letter}\EFI\Microsoft\Boot\BCD");
        tool("bcdedit.exe", &["/store", &store, "/enum", "all", "/v"])
    });
    panic!("{}", report.join(" | "));
}

#[test]
fn w_boot_06_install_without_a_readable_source_store_is_refused_before_bcdboot_runs() {
    let esp = Esp::create("w_boot_06_nosource");
    let missing = std::env::temp_dir().join("graft_boot_no_such_source.bcd");
    let mut writer = WinBootWriter::new(&esp.root(), &system_root(), &missing).expect("writer");
    let outcome = writer.install_boot_files(&plan());
    assert!(
        matches!(outcome, Err(BootError::StoreUnreadable(_))),
        "{outcome:?}"
    );
    assert!(!esp.file(r"EFI\Microsoft\Boot\bootmgfw.efi").exists());
}
