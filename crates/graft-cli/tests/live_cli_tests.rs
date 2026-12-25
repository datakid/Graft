#![cfg(all(windows, feature = "live-vhd"))]

#[path = "../../graft-winf/tests/boot_support/mod.rs"]
mod boot_support;

use boot_support::{serialised, system32, system_root, try_tool};
use graft_core::facts::{DiskFacts, PartitionKind};
use graft_core::layout::LayoutPlan;
use graft_winf::{enumerate_disk_facts, enumerate_disk_identities};
use std::path::{Path, PathBuf};
use std::process::Command;

const DISK_BYTES: u64 = 1024 * 1024 * 1024;
const PAYLOAD: &str = r"Windows\graft-payload.bin";
const PAYLOAD_BYTES: usize = 16 << 20;

fn diskpart(script: &str, name: &str) {
    let path = std::env::temp_dir().join(format!("graft_run_{}_{name}.txt", std::process::id()));
    std::fs::write(&path, script).expect("write the diskpart script");
    let outcome = try_tool(
        &system32("diskpart.exe"),
        &["/s", &path.display().to_string()],
    );
    let _ = std::fs::remove_file(&path);
    outcome.unwrap_or_else(|text| panic!("{text}"));
}

fn disk_indexes() -> Vec<u32> {
    enumerate_disk_identities()
        .expect("enumerate disks")
        .into_iter()
        .map(|disk| disk.index)
        .collect()
}

fn free_letter() -> char {
    ('J'..='P')
        .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
        .expect("a free letter")
}

struct Vhd {
    path: PathBuf,
    name: String,
    index: u32,
}

impl Vhd {
    fn create(name: &str, partitions: &str) -> Vhd {
        let path =
            std::env::temp_dir().join(format!("graft_run_{}_{name}.vhd", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let before = disk_indexes();
        let mut vhd = Vhd {
            path: path.clone(),
            name: name.to_string(),
            index: u32::MAX,
        };
        let file = path.display();
        let megabytes = DISK_BYTES >> 20;
        diskpart(
            &format!(
                "create vdisk file=\"{file}\" maximum={megabytes} type=expandable\nselect vdisk file=\"{file}\"\nattach vdisk\nconvert gpt\n{partitions}exit\n"
            ),
            &format!("{name}_create"),
        );
        let added: Vec<u32> = disk_indexes()
            .into_iter()
            .filter(|index| !before.contains(index))
            .collect();
        assert_eq!(added.len(), 1, "new disks: {added:?}");
        vhd.index = added[0];
        vhd
    }

    fn facts(&self) -> DiskFacts {
        enumerate_disk_facts()
            .expect("enumerate")
            .into_iter()
            .find(|disk| disk.index == self.index)
            .expect("the test disk")
    }
}

impl Drop for Vhd {
    fn drop(&mut self) {
        let file = self.path.display();
        let path = std::env::temp_dir().join(format!(
            "graft_run_{}_{}_detach.txt",
            std::process::id(),
            self.name
        ));
        let script = format!("select vdisk file=\"{file}\"\ndetach vdisk\nexit\n");
        if std::fs::write(&path, script).is_ok() {
            let _ = try_tool(
                &system32("diskpart.exe"),
                &["/s", &path.display().to_string()],
            );
            let _ = std::fs::remove_file(&path);
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

fn copy_file(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().expect("parent")).expect("create directory");
    std::fs::copy(from, to).unwrap_or_else(|error| panic!("{}: {error}", from.display()));
}

fn copy_tree(from: &Path, to: &Path) {
    let entries =
        std::fs::read_dir(from).unwrap_or_else(|error| panic!("{}: {error}", from.display()));
    for entry in entries {
        let entry = entry.expect("directory entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            copy_file(&entry.path(), &target);
        }
    }
}

fn payload() -> Vec<u8> {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    (0..PAYLOAD_BYTES)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

fn source_disk() -> (Vhd, char) {
    let letter = free_letter();
    let vhd = Vhd::create(
        "source",
        &format!(
            "create partition efi size=100\nformat fs=fat32 quick label=GRAFTESP\ncreate partition primary size=700\nformat fs=ntfs quick label=GRAFTSRC\nassign letter={letter}\ncreate partition primary size=150\nformat fs=ntfs quick label=GRAFTRE\nset id=de94bba4-06d1-4d40-a16a-bfd50179d6ac\n"
        ),
    );
    let from = PathBuf::from(format!("{}Windows", system_root()));
    let to = PathBuf::from(format!(r"{letter}:\Windows"));
    copy_tree(&from.join("Boot"), &to.join("Boot"));
    for relative in [
        r"System32\config\BCD-Template",
        r"System32\winload.efi",
        r"System32\bootstr.dll",
        r"System32\en-US\bootstr.dll.mui",
    ] {
        if from.join(relative).exists() {
            copy_file(&from.join(relative), &to.join(relative));
        }
    }
    std::fs::write(format!(r"{letter}:\{PAYLOAD}"), payload()).expect("write the payload");
    (vhd, letter)
}

struct Machines {
    source: Vhd,
    letter: char,
    destination: Vhd,
    bytes: u64,
    evidence: PathBuf,
}

impl Machines {
    fn create() -> Machines {
        let (source, letter) = source_disk();
        let destination = Vhd::create("cli_destination", "");
        let bytes = destination.facts().capacity_bytes;
        let evidence = std::env::temp_dir().join(format!("graft_cli_live_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&evidence);
        std::fs::create_dir_all(&evidence).expect("evidence directory");
        Machines {
            source,
            letter,
            destination,
            bytes,
            evidence,
        }
    }

    fn serial(&self) -> String {
        format!("LIVEVHD{}", self.destination.index)
    }

    fn graft(&self, directory: &Path, arguments: &[&str]) -> (i32, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_graft"))
            .args(arguments)
            .current_dir(directory)
            .env("GRAFT_LIVE_SOURCE_DISK", self.source.index.to_string())
            .env("GRAFT_LIVE_SOURCE_ROOT", format!(r"{}:\", self.letter))
            .env("GRAFT_LIVE_VHD_DISK", self.destination.index.to_string())
            .env("GRAFT_LIVE_VHD_BYTES", self.bytes.to_string())
            .output()
            .expect("run graft");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        println!("graft {arguments:?}\n{text}");
        (output.status.code().unwrap_or(-1), text)
    }

    fn run(&self, directory: &Path, evidence: &str, accept: bool) -> (i32, String) {
        let source = self.source.index.to_string();
        let destination = self.destination.index.to_string();
        let serial = self.serial();
        let erase = format!("ERASE {serial}");
        let mut arguments = vec![
            "run",
            "--source",
            &source,
            "--destination",
            &destination,
            "--confirm-serial",
            &serial,
            "--confirm-destroy",
            &erase,
            "--evidence",
            evidence,
        ];
        if accept {
            arguments.extend(["--accept-warnings", &serial]);
        }
        self.graft(directory, &arguments)
    }

    fn run_directories(&self) -> Vec<PathBuf> {
        std::fs::read_dir(&self.evidence)
            .expect("evidence directory")
            .map(|entry| entry.expect("entry").path())
            .filter(|path| path.is_dir())
            .collect()
    }

    fn untouched(&self) {
        let volumes = self.destination.facts().volumes;
        assert!(volumes.is_empty(), "{volumes:?}");
        assert!(self.run_directories().is_empty());
    }
}

impl Drop for Machines {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.evidence);
    }
}

fn payload_on_destination(destination: &Vhd, run: &Path) -> Vec<u8> {
    let text = std::fs::read_to_string(run.join("plan.json")).expect("plan.json");
    let plan = LayoutPlan::parse_json(&text).expect("plan");
    let number = plan
        .partitions
        .iter()
        .position(|partition| partition.kind == PartitionKind::Windows)
        .expect("a Windows partition")
        + 1;
    let letter = free_letter();
    let select = format!(
        "select disk {}\nselect partition {number}\n",
        destination.index
    );
    diskpart(
        &format!("{select}remove all noerr\nassign letter={letter}\nexit\n"),
        "cli_assign",
    );
    let found = std::fs::read(format!(r"{letter}:\{PAYLOAD}")).expect("read the copied payload");
    diskpart(
        &format!("{select}remove letter={letter}\nexit\n"),
        "cli_remove",
    );
    found
}

#[test]
fn w_cli_01_probe_run_and_verify_between_two_virtual_disks() {
    let _serial = serialised();
    let machines = Machines::create();
    let neutral = machines.evidence.clone();
    let source = machines.source.index.to_string();
    let destination = machines.destination.index.to_string();
    let evidence = machines.evidence.display().to_string();
    let both = ["--source", &source, "--destination", &destination];

    let (code, text) = machines.graft(&neutral, &[&["probe"][..], &both[..]].concat());
    assert_eq!(code, 0, "{text}");
    assert!(text.contains(&machines.serial()), "{text}");

    let (code, text) = machines.graft(&neutral, &[&["plan"][..], &both[..]].concat());
    assert_eq!(code, 0, "{text}");

    let on_source = format!(r"{}:\evidence", machines.letter);
    let (code, text) = machines.run(&neutral, &on_source, true);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("R17"), "{text}");
    let from_source = PathBuf::from(format!(r"{}:\", machines.letter));
    let (code, text) = machines.run(&from_source, "relative-evidence", true);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("R17"), "{text}");

    let (code, text) = machines.run(&neutral, &evidence, false);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("--accept-warnings"), "{text}");
    machines.untouched();

    let (code, text) = machines.run(&neutral, &evidence, true);
    assert_eq!(code, 0, "{text}");
    let runs = machines.run_directories();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0].join("warnings.txt").exists());

    let run = runs[0].display().to_string();
    let (code, text) = machines.graft(
        &neutral,
        &["verify", "--evidence", &run, "--destination", &destination],
    );
    assert_eq!(code, 0, "{text}");

    assert!(
        payload_on_destination(&machines.destination, &runs[0]) == payload(),
        "the copied payload differs"
    );
}
