#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{serialised, system32, system_root, try_tool};
use graft_core::facts::{
    DiskFacts, Firmware, PartitionKind, SourceFacts, SourcePartition, VolumeFacts,
};
use graft_core::gpt::{GptEntry, GptTable};
use graft_core::layout::build_plan;
use graft_core::verdict::Verdict;
use graft_engine::device::{BlockDevice, DeviceError, DeviceInfo};
use graft_engine::runner::{run, RunConfig, RunReport};
use graft_engine::snapshot::SnapshotBackedSource;
use graft_winf::{
    enumerate_disk_facts, enumerate_disk_identities, lock_and_dismount, open_destination_vhd,
    open_source, AutoMountGuard, SourceStore, VolumeLock, WinBootWriter, WinDisk,
    WinSnapshotProvider,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const DISK_BYTES: u64 = 1024 * 1024 * 1024;
const SECTOR: u64 = 512;
const ENTRY_SECTORS: u64 = 32;
const DESTINATION_SERIAL: &str = "GRAFT-W17";
const PAYLOAD: &str = r"Windows\graft-payload.bin";
const PAYLOAD_BYTES: usize = 16 << 20;
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(120);

struct Named {
    inner: WinDisk,
    info: DeviceInfo,
}

impl Named {
    fn new(inner: WinDisk, serial: &str) -> Named {
        let mut info = inner.info().clone();
        info.serial = serial.to_string();
        Named { inner, info }
    }
}

impl BlockDevice for Named {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        self.inner.read_at(offset, buffer)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        self.inner.write_at(offset, data)
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        self.inner.flush()
    }
}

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

    fn entries(&self) -> Vec<GptEntry> {
        let mut disk = open_source(self.index).expect("open the disk");
        let mut start = vec![0u8; ((2 + ENTRY_SECTORS) * SECTOR) as usize];
        disk.read_at(0, &mut start).expect("read the GPT");
        let (header, entries) = start[SECTOR as usize..].split_at(SECTOR as usize);
        let mut used: Vec<GptEntry> = GptTable::parse(header, entries)
            .expect("GPT")
            .used_entries()
            .into_iter()
            .map(|(_, entry)| entry)
            .collect();
        used.sort_by_key(|entry| entry.first_lba);
        used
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

fn source_facts(vhd: &Vhd, letter: char) -> SourceFacts {
    let disk = vhd.facts();
    let windows_root = format!(r"{letter}:\");
    let mut windows = 0;
    let mut partitions = Vec::new();
    for (position, entry) in vhd.entries().into_iter().enumerate() {
        let index = position as u32 + 1;
        let volume = disk
            .volumes
            .iter()
            .find(|volume| volume.offset_bytes == entry.first_lba * SECTOR);
        if volume.and_then(|v| v.mount_point.as_deref()) == Some(windows_root.as_str()) {
            windows = index;
        }
        partitions.push(SourcePartition {
            index,
            kind: SourcePartition::classify(&entry.type_guid),
            type_guid: entry.type_guid,
            unique_guid: entry.unique_guid,
            first_lba: entry.first_lba,
            last_lba: entry.last_lba,
            attributes: entry.attributes,
            name: entry.name,
            fs: volume.map(|v| v.fs.clone()).unwrap_or_default(),
            used_bytes: 0,
        });
    }
    assert_ne!(windows, 0, "{:?}", disk.volumes);
    for partition in &mut partitions {
        partition.reclassify_as_windows(windows);
    }
    SourceFacts {
        disk,
        windows_build: 22631,
        firmware: Firmware::Uefi,
        secure_boot: false,
        elevated: true,
        partitions,
        multi_disk: false,
        windows_partition_index: windows,
        virtual_machine: true,
    }
}

fn journal(report: &RunReport) -> String {
    report
        .journal
        .entries()
        .iter()
        .map(|entry| {
            format!(
                "{} {:?} {}",
                entry.phase.as_str(),
                entry.event,
                entry.detail
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn copy_and_read_back(destination_partitions: &str, name: &str) -> Vec<u8> {
    let (source, letter) = source_disk();
    let destination = Vhd::create(name, destination_partitions);
    let _automount = AutoMountGuard::disable().expect("disable automount");

    let facts = source_facts(&source, letter);
    let target = destination.facts();
    let plan = build_plan(&facts, &target, &[0x17; 32]).expect("plan");

    let snapshotted: Vec<&VolumeFacts> = facts
        .disk
        .volumes
        .iter()
        .filter(|volume| volume.mount_point.is_some())
        .collect();
    let extents: Vec<(u64, u64)> = snapshotted
        .iter()
        .map(|volume| (volume.offset_bytes, volume.len_bytes))
        .collect();
    let names: Vec<&str> = snapshotted
        .iter()
        .map(|volume| volume.guid_path.as_str())
        .collect();
    let mut provider = WinSnapshotProvider::new(&names).expect("snapshot provider");
    let mut raw = open_source(source.index).expect("open the source");
    let mut reader =
        SnapshotBackedSource::open(&mut provider, &mut raw, &extents, SNAPSHOT_TIMEOUT)
            .expect("snapshot source");

    let locks: Vec<VolumeLock> = target
        .volumes
        .iter()
        .map(|volume| {
            lock_and_dismount(&volume.guid_path)
                .unwrap_or_else(|error| panic!("lock {}: {error}", volume.guid_path))
        })
        .collect();
    let mut writer_disk = Named::new(
        open_destination_vhd(destination.index, DISK_BYTES).expect("open the destination"),
        DESTINATION_SERIAL,
    );
    let mut boot = WinBootWriter::for_destination(destination.index, SourceStore::System);
    let config = RunConfig {
        run_id: name.to_string(),
        typed_serial: DESTINATION_SERIAL.to_string(),
        confirm_destroy: format!("ERASE {DESTINATION_SERIAL}"),
        seed: [0x17; 32],
        ..RunConfig::default()
    };
    let report = run(
        &plan,
        &mut reader,
        &mut writer_disk,
        &config,
        None,
        None,
        Some(&mut boot),
    )
    .unwrap_or_else(|error| panic!("run: {error}"));
    assert_eq!(
        report.verdict,
        Verdict::Pass,
        "boot {:?}; mismatches {}; {}",
        report.outcome.boot_checks,
        report.outcome.mismatches.len(),
        journal(&report)
    );
    drop(boot);
    drop(writer_disk);
    reader.release().expect("release the snapshot");

    let position = plan
        .partitions
        .iter()
        .position(|partition| partition.kind == PartitionKind::Windows)
        .expect("a Windows partition");
    let start = plan.partitions[position].first_lba * SECTOR;
    drop(locks);
    let copied = free_letter();
    let volume = destination
        .facts()
        .volumes
        .into_iter()
        .find(|volume| volume.offset_bytes == start)
        .expect("the copied Windows volume");
    let mounted = std::process::Command::new(system32("mountvol.exe"))
        .args([format!("{copied}:"), volume.guid_path.clone()])
        .status()
        .expect("mountvol");
    assert!(mounted.success(), "mountvol {copied}: {}", volume.guid_path);
    let found = std::fs::read(format!(r"{copied}:\{PAYLOAD}")).expect("read the copied payload");
    let _ = std::process::Command::new(system32("mountvol.exe"))
        .args([format!("{copied}:"), "/D".to_string()])
        .status();
    found
}

#[test]
fn w_run_01_a_run_onto_an_empty_destination_ends_in_pass() {
    let _serial = serialised();
    let found = copy_and_read_back("", "w_run_01");
    assert!(found == payload(), "the copied payload differs");
}

#[test]
fn w_run_02_a_run_onto_a_used_destination_ends_in_pass() {
    let _serial = serialised();
    let found = copy_and_read_back(
        "create partition primary\nformat fs=ntfs quick label=GRAFTOLD\n",
        "w_run_02",
    );
    assert!(found == payload(), "the copied payload differs");
}
