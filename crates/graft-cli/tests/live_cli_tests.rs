#![cfg(all(windows, feature = "live-vhd"))]

#[path = "../../graft-winf/tests/boot_support/mod.rs"]
mod boot_support;

use boot_support::{serialised, system32, system_root, try_tool};
use graft_cli::windows::{run_on_this_machine, AUTOMOUNT_TURNED_BACK_ON};
use graft_cli::{end_run, EXIT_ABORTED, EXIT_PASS, EXIT_REFUSED};
use graft_core::facts::{DiskFacts, PartitionKind};
use graft_core::layout::LayoutPlan;
use graft_engine::{CancelToken, Progress};
use graft_winf::{
    auto_mount_enabled, enumerate_disk_facts, enumerate_disk_identities, AUTOMOUNT_RECORD,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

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

    fn reattach(&self) {
        let file = self.path.display();
        diskpart(
            &format!("select vdisk file=\"{file}\"\ndetach vdisk\nexit\n"),
            &format!("{}_off", self.name),
        );
        let without = disk_indexes();
        diskpart(
            &format!("select vdisk file=\"{file}\"\nattach vdisk\nexit\n"),
            &format!("{}_on", self.name),
        );
        let added: Vec<u32> = disk_indexes()
            .into_iter()
            .filter(|index| !without.contains(index))
            .collect();
        assert_eq!(added, vec![self.index], "the disk came back elsewhere");
    }

    fn mount_points(&self) -> Vec<String> {
        std::thread::sleep(Duration::from_secs(15));
        self.facts()
            .volumes
            .into_iter()
            .filter_map(|volume| volume.mount_point)
            .collect()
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
            "create partition efi size=100\nformat fs=fat32 quick label=GRAFTESP\ncreate partition primary size=600\nformat fs=ntfs quick label=GRAFTSRC\nassign letter={letter}\ncreate partition primary size=150\nformat fs=ntfs quick label=GRAFTRE\nset id=de94bba4-06d1-4d40-a16a-bfd50179d6ac\n"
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
    let spare = free_letter();
    let file = vhd.path.display().to_string();
    diskpart(
        &format!("select vdisk file=\"{file}\"\ncreate partition primary size=100\nformat fs=ntfs quick label=OEMRESTORE\nassign letter={spare}\n"),
        "vendor",
    );
    std::fs::write(format!(r"{spare}:\vendor.bin"), &payload()[..3 << 20]).expect("vendor file");
    diskpart(
        &format!("select volume {spare}\nset id=de94bba4-06d1-4d40-a16a-bfd50179d6ac override\nremove letter={spare}\ngpt attributes=0xC000000000000000\n"),
        "hide",
    );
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

    fn stop_during_transfer(&self, past: u64) -> PathBuf {
        let source = self.source.index.to_string();
        let destination = self.destination.index.to_string();
        let serial = self.serial();
        let erase = format!("ERASE {serial}");
        let evidence = self.evidence.display().to_string();
        let options = graft_cli::parse(
            &[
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
                &evidence,
                "--accept-warnings",
                &serial,
            ]
            .map(str::to_string),
        )
        .unwrap_or_else(|_| panic!("the run arguments do not parse"));
        std::env::set_var("GRAFT_LIVE_SOURCE_DISK", &source);
        std::env::set_var("GRAFT_LIVE_SOURCE_ROOT", format!(r"{}:\", self.letter));
        std::env::set_var("GRAFT_LIVE_VHD_DISK", &destination);
        std::env::set_var("GRAFT_LIVE_VHD_BYTES", self.bytes.to_string());

        let cancel = CancelToken::new();
        let progress = Progress::default();
        let finished = AtomicBool::new(false);
        let run = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !finished.load(Ordering::SeqCst) {
                    if progress.read().written_bytes > past {
                        cancel.cancel();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            let run = run_on_this_machine(&options, &cancel, &progress);
            finished.store(true, Ordering::SeqCst);
            run
        })
        .unwrap_or_else(|stop| panic!("{}", stop.message));

        let reached = progress.read();
        let journal = run.done.store.path("journal.tsv");
        let code = end_run(
            run.done.outcome,
            Some(&run.done.store),
            &run.source.disk,
            &run.destination,
            run.source.windows_build,
        );
        drop(run.done.lock);
        assert_eq!(code, EXIT_ABORTED);
        assert!(
            reached.written_bytes > past && reached.written_bytes < reached.total_bytes,
            "the run was not stopped during the copy: {reached:?}"
        );
        journal
    }

    fn resume(&self, journal: &Path) -> (i32, String) {
        let journal = journal.display().to_string();
        let source = self.source.index.to_string();
        let destination = self.destination.index.to_string();
        let serial = self.serial();
        let erase = format!("ERASE {serial}");
        self.graft(
            &self.evidence,
            &[
                "resume",
                "--journal",
                &journal,
                "--source",
                &source,
                "--destination",
                &destination,
                "--confirm-serial",
                &serial,
                "--confirm-destroy",
                &erase,
                "--accept-warnings",
                &serial,
            ],
        )
    }

    fn repair(&self, journal: &Path) -> (i32, String) {
        let journal = journal.display().to_string();
        let source = self.source.index.to_string();
        let destination = self.destination.index.to_string();
        let serial = self.serial();
        let erase = format!("ERASE {serial}");
        self.graft(
            &self.evidence,
            &[
                "repair-boot",
                "--journal",
                &journal,
                "--source",
                &source,
                "--destination",
                &destination,
                "--confirm-serial",
                &serial,
                "--confirm-destroy",
                &erase,
                "--accept-warnings",
                &serial,
            ],
        )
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
    assert_eq!(code, 3, "{text}");
    assert!(text.contains("verify: partly checked"), "{text}");
    assert!(!text.contains("FAILED"), "{text}");

    assert!(
        payload_on_destination(&machines.destination, &runs[0]) == payload(),
        "the copied payload differs"
    );
}

struct AutomountOn {
    was_on: bool,
}

impl AutomountOn {
    fn new() -> AutomountOn {
        let was_on = auto_mount_enabled().expect("query automounting");
        mountvol(&["/E"]);
        AutomountOn { was_on }
    }
}

impl Drop for AutomountOn {
    fn drop(&mut self) {
        if !self.was_on {
            let _ = try_tool(&system32("mountvol.exe"), &["/N"]);
        }
    }
}

fn mountvol(arguments: &[&str]) {
    try_tool(&system32("mountvol.exe"), arguments).unwrap_or_else(|text| panic!("{text}"));
}

#[test]
fn w_cli_02_a_run_stopped_during_transfer_resumes_to_pass() {
    let _serial = serialised();
    let machines = Machines::create();

    let journal = machines.stop_during_transfer(0);
    let (code, text) = machines.resume(&journal);
    assert_eq!(code, EXIT_PASS, "{text}");
    assert!(
        text.contains("resuming a run interrupted in Copy"),
        "{text}"
    );

    let run = journal.parent().expect("the run directory");
    assert!(
        payload_on_destination(&machines.destination, run) == payload(),
        "the copied payload differs"
    );
}

#[test]
fn w_cli_03_a_destination_reattached_with_automounting_on_resumes_to_pass() {
    let _serial = serialised();
    let machines = Machines::create();

    let journal = machines.stop_during_transfer(DISK_BYTES / 2);
    let _automount = AutomountOn::new();
    machines.destination.reattach();
    let mounted = machines.destination.mount_points();
    println!("after the reattach the destination is mounted at {mounted:?}");

    let (mut code, mut text) = machines.resume(&journal);
    if !mounted.is_empty() {
        assert_eq!(code, EXIT_REFUSED, "{text}");
        for mount_point in &mounted {
            mountvol(&[mount_point, "/D"]);
        }
        (code, text) = machines.resume(&journal);
    }
    assert_eq!(code, EXIT_PASS, "{text}");

    let run = journal.parent().expect("the run directory");
    assert!(
        payload_on_destination(&machines.destination, run) == payload(),
        "the copied payload differs"
    );
}

const KILL_ME: &str = "GRAFT_W36_RUN_TO_KILL";

#[test]
fn w36_the_run_that_is_killed_mid_copy() {
    let Ok(arguments) = std::env::var(KILL_ME) else {
        return;
    };
    let arguments: Vec<String> = arguments.lines().map(str::to_string).collect();
    let options =
        graft_cli::parse(&arguments).unwrap_or_else(|_| panic!("the run arguments do not parse"));
    let progress = Progress::default();
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !finished.load(Ordering::SeqCst) {
                if progress.read().written_bytes > 0 {
                    let id = std::process::id().to_string();
                    let _ = try_tool(&system32("taskkill.exe"), &["/F", "/PID", &id]);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let run = run_on_this_machine(&options, &CancelToken::new(), &progress);
        finished.store(true, Ordering::SeqCst);
        run.map(|_| ())
            .unwrap_or_else(|stop| panic!("{}", stop.message));
    });
}

#[test]
fn w36_a_killed_run_gets_automatic_mounting_back_on_the_next_start() {
    let _serial = serialised();
    let machines = Machines::create();
    let _automount = AutomountOn::new();
    let source = machines.source.index.to_string();
    let destination = machines.destination.index.to_string();
    let serial = machines.serial();
    let erase = format!("ERASE {serial}");
    let evidence = machines.evidence.display().to_string();
    let note = machines.evidence.join(AUTOMOUNT_RECORD);
    let arguments = [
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
        &evidence,
        "--accept-warnings",
        &serial,
    ]
    .join("\n");

    let killed = Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            "w36_the_run_that_is_killed_mid_copy",
            "--exact",
            "--nocapture",
        ])
        .env(KILL_ME, arguments)
        .env("GRAFT_LIVE_SOURCE_DISK", &source)
        .env("GRAFT_LIVE_SOURCE_ROOT", format!(r"{}:\", machines.letter))
        .env("GRAFT_LIVE_VHD_DISK", &destination)
        .env("GRAFT_LIVE_VHD_BYTES", machines.bytes.to_string())
        .output()
        .expect("start the run to kill");
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&killed.stdout),
        String::from_utf8_lossy(&killed.stderr)
    );
    assert!(!killed.status.success(), "{printed}");
    let runs = machines.run_directories();
    assert_eq!(runs.len(), 1, "{runs:?} {printed}");
    assert!(!runs[0].join("verdict.txt").exists(), "{printed}");
    assert!(
        !auto_mount_enabled().expect("query automounting"),
        "the killed run turned it back on: {printed}"
    );
    assert!(note.is_file(), "{printed}");

    let (_, text) = machines.graft(
        &machines.evidence,
        &[
            "plan",
            "--source",
            &source,
            "--destination",
            &destination,
            "--evidence",
            &evidence,
        ],
    );
    assert!(text.contains(AUTOMOUNT_TURNED_BACK_ON), "{text}");
    assert!(auto_mount_enabled().expect("query automounting"), "{text}");
    assert!(!note.exists(), "{text}");
}

fn verdict_of(report: &str, index: u32) -> String {
    let heading = format!("  disk {index} ·");
    report
        .lines()
        .skip_while(|line| !line.starts_with(&heading))
        .skip(1)
        .take_while(|line| line.starts_with("    "))
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("; ")
}

#[test]
fn w_cli_04_probe_says_which_disks_can_be_a_destination() {
    let _serial = serialised();
    let machines = Machines::create();
    let system = enumerate_disk_facts()
        .expect("disk facts")
        .into_iter()
        .find(|disk| disk.system_flag)
        .expect("the system disk");

    let source = machines.source.index.to_string();
    let (code, text) = machines.graft(&machines.evidence, &["probe", "--source", &source]);

    assert_eq!(code, EXIT_PASS, "{text}");
    let (_, others) = text.split_once("\nother disks\n").expect("other disks");
    assert_eq!(
        verdict_of(others, machines.destination.index),
        "no volumes Windows can see; it may still hold data; can be a destination",
        "{text}"
    );
    assert!(others.contains(&machines.serial()), "{text}");
    assert!(verdict_of(others, system.index).contains("R04 "), "{text}");
    assert_eq!(verdict_of(others, machines.source.index), "", "{text}");
}

#[test]
fn w_cli_05_a_run_left_at_the_boot_step_is_repaired_to_pass() {
    let _serial = serialised();
    let machines = Machines::create();
    let neutral = machines.evidence.clone();
    let evidence = machines.evidence.display().to_string();

    let (code, text) = machines.run(&neutral, &evidence, true);
    assert_eq!(code, EXIT_PASS, "{text}");
    let runs = machines.run_directories();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let journal = runs[0].join("journal.tsv");
    let recorded = std::fs::read_to_string(&journal).expect("journal.tsv");
    let verified = recorded
        .find("\tVerify\texit\t")
        .expect("a finished verify");
    let end = verified + recorded[verified..].find('\n').expect("a whole line") + 1;
    std::fs::write(&journal, &recorded[..end]).expect("cut the journal");

    for mount_point in machines.destination.mount_points() {
        mountvol(&[&mount_point, "/D"]);
    }
    let (code, text) = machines.repair(&journal);
    assert_eq!(code, EXIT_PASS, "{text}");
    assert!(text.contains("running the boot step alone"), "{text}");
    assert_eq!(machines.run_directories().len(), 2);
    assert!(
        payload_on_destination(&machines.destination, &runs[0]) == payload(),
        "the copied payload differs"
    );
}
