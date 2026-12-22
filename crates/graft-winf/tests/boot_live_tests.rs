#![cfg(all(windows, feature = "live-vhd"))]

use graft_core::guid::Guid;
use graft_core::layout::LayoutPlan;
use graft_engine::boot::{BootError, BootWriter};
use graft_winf::bcd::parse_enum_all;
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
    let mut writer = WinBootWriter::new(&esp.root(), &esp.root(), &source.0).expect("writer");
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
