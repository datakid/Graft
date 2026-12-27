#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{serialised, system32, system_root, try_tool};
use graft_core::facts::PartitionKind;
use graft_core::gpt::GptTable;
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, WINRE_TYPE};
use graft_core::layout::{LayoutPlan, TargetAction, TargetPartition};
use graft_engine::boot::{BootError, BootWriter};
use graft_engine::device::BlockDevice;
use graft_winf::{
    disk_mount_points, enumerate_disk_facts, enumerate_disk_identities, open_destination_vhd,
    open_source, wait_for_root, AutoMountGuard, SourceStore, WinBootWriter,
};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::IO::DeviceIoControl;

const DISK_BYTES: u64 = 2048 * 1024 * 1024;
const SECTOR: u64 = 512;
const ENTRY_SECTORS: u64 = 32;

fn diskpart(script: &str, name: &str) {
    let path = std::env::temp_dir().join(format!("graft_dest_{}_{name}.txt", std::process::id()));
    std::fs::write(&path, script).expect("write the diskpart script");
    let outcome = try_tool(
        &system32("diskpart.exe"),
        &["/s", &path.display().to_string()],
    );
    let _ = std::fs::remove_file(&path);
    outcome.unwrap_or_else(|text| panic!("{text}"));
}

struct Disk {
    vhd: PathBuf,
    index: u32,
    name: String,
}

impl Disk {
    fn create(name: &str) -> Disk {
        let vhd =
            std::env::temp_dir().join(format!("graft_dest_{}_{name}.vhd", std::process::id()));
        let _ = std::fs::remove_file(&vhd);
        let before: Vec<u32> = disk_indexes();
        let file = vhd.display();
        let mut disk = Disk {
            vhd: vhd.clone(),
            index: u32::MAX,
            name: name.to_string(),
        };
        diskpart(
            &format!(
                "create vdisk file=\"{file}\" maximum=2048 type=expandable\nselect vdisk file=\"{file}\"\nattach vdisk\nconvert gpt\ncreate partition efi size=100\nformat fs=fat32 quick label=GRAFTESP\ncreate partition primary size=1500\nformat fs=ntfs quick label=GRAFTWIN\ncreate partition primary size=200\nformat fs=ntfs quick label=GRAFTRE\nset id=de94bba4-06d1-4d40-a16a-bfd50179d6ac\nexit\n"
            ),
            &format!("{name}_create"),
        );
        let added: Vec<u32> = disk_indexes()
            .into_iter()
            .filter(|index| !before.contains(index))
            .collect();
        assert_eq!(added.len(), 1, "new disks: {added:?}");
        disk.index = added[0];
        disk
    }

    fn partition_number(&self, type_guid: Guid) -> usize {
        let (_, table) = self.read_table();
        table
            .used_entries()
            .iter()
            .position(|(_, entry)| entry.type_guid == type_guid)
            .expect("a partition of that type")
            + 1
    }

    fn copy_windows_boot_files(&self) {
        let letter = ('J'..='S')
            .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
            .expect("a free letter");
        let number = self.partition_number(BASIC_DATA_TYPE);
        let select = format!("select disk {}\nselect partition {number}\n", self.index);
        diskpart(
            &format!("{select}remove all noerr\nassign letter={letter}\nexit\n"),
            &format!("{}_assign", self.name),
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
        diskpart(
            &format!("{select}remove letter={letter}\nexit\n"),
            &format!("{}_remove", self.name),
        );
    }

    fn read_table(&self) -> (Vec<u8>, GptTable) {
        let mut source = open_source(self.index).expect("open the disk");
        let mut start = vec![0u8; ((2 + ENTRY_SECTORS) * SECTOR) as usize];
        source.read_at(0, &mut start).expect("read the GPT");
        let (mbr, rest) = start.split_at(SECTOR as usize);
        let (header, entries) = rest.split_at(SECTOR as usize);
        let table = GptTable::parse(header, entries).expect("GPT");
        (mbr.to_vec(), table)
    }

    fn write_table_with_new_partition_ids(&self) -> LayoutPlan {
        let (mbr, mut table) = self.read_table();
        for entry in &mut table.entries {
            if entry.is_used() {
                entry.unique_guid = Guid::from_bytes(entry.unique_guid.0.map(|byte| byte ^ 0x5A));
            }
        }
        diskpart(
            &format!("select disk {}\nclean\nexit\n", self.index),
            &format!("{}_clean", self.name),
        );

        let primary = table.clone();
        let mut backup = table.clone();
        backup.header.current_lba = table.header.backup_lba;
        backup.header.backup_lba = 1;
        backup.header.entries_lba = table.header.backup_lba - ENTRY_SECTORS;
        let (primary_header, entries) = primary.encode(SECTOR as u32).expect("primary GPT");
        let (backup_header, _) = backup.encode(SECTOR as u32).expect("backup GPT");

        let mut disk = open_destination_vhd(self.index, DISK_BYTES).expect("open for writing");
        for (lba, bytes) in [
            (backup.header.entries_lba, &entries),
            (backup.header.current_lba, &backup_header),
            (table.header.entries_lba, &entries),
            (1, &primary_header),
            (0, &mbr),
        ] {
            disk.write_at(lba * SECTOR, bytes).expect("write the GPT");
        }
        disk.flush().expect("flush");
        plan_of(&table)
    }

    fn mount_points(&self) -> Vec<String> {
        disk_mount_points(self.index).expect("mount points")
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let file = self.vhd.display();
        let path = std::env::temp_dir().join(format!(
            "graft_dest_{}_{}_detach.txt",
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
        let _ = std::fs::remove_file(&self.vhd);
    }
}

fn plan_of(table: &GptTable) -> LayoutPlan {
    let partitions = table
        .used_entries()
        .into_iter()
        .map(|(index, entry)| {
            let kind = if entry.type_guid == ESP_TYPE {
                PartitionKind::Esp
            } else if entry.type_guid == BASIC_DATA_TYPE {
                PartitionKind::Windows
            } else if entry.type_guid == WINRE_TYPE {
                PartitionKind::WinRe
            } else {
                PartitionKind::Msr
            };
            TargetPartition {
                source_index: index as u32,
                kind,
                type_guid: entry.type_guid,
                new_unique_guid: entry.unique_guid,
                source_first_lba: entry.first_lba,
                source_last_lba: entry.last_lba,
                first_lba: entry.first_lba,
                last_lba: entry.last_lba,
                attributes: entry.attributes,
                name: entry.name,
                action: TargetAction::Copy,
                copy_bytes: 0,
            }
        })
        .collect();
    LayoutPlan {
        disk_guid: table.header.disk_guid,
        sector_size: SECTOR as u32,
        destination_sectors: DISK_BYTES / SECTOR,
        source_last_used_lba: 0,
        partitions,
        required_extent_bytes: 0,
        trailing_free_bytes: 0,
        first_usable_lba: table.header.first_usable_lba,
        last_usable_lba: table.header.last_usable_lba,
    }
}

fn disk_indexes() -> Vec<u32> {
    enumerate_disk_identities()
        .expect("enumerate disks")
        .into_iter()
        .map(|disk| disk.index)
        .collect()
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

fn windows_partition(plan: &LayoutPlan) -> Guid {
    plan.partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .expect("Windows partition")
        .new_unique_guid
}

fn esp_file(disk: &Disk, relative: &str) -> PathBuf {
    disk.mount_points()
        .iter()
        .map(|root| PathBuf::from(format!("{root}{relative}")))
        .find(|path| path.exists())
        .unwrap_or_else(|| panic!("{relative} on the ESP"))
}

fn refused_install(writer: &mut WinBootWriter, plan: &LayoutPlan) -> String {
    let outcome = writer.install_boot_files(plan);
    let Err(BootError::Install(message)) = outcome else {
        panic!("{outcome:?}");
    };
    message
}

#[test]
fn w_boot_12_an_install_on_the_destination_disk_reads_back_the_planned_guids() {
    let _serial = serialised();
    let disk = Disk::create("w_boot_12");
    disk.copy_windows_boot_files();
    let _automount = AutoMountGuard::disable().expect("disable automount");
    let plan = disk.write_table_with_new_partition_ids();

    let mut writer = WinBootWriter::for_destination(disk.index, SourceStore::System);
    writer
        .install_boot_files(&plan)
        .expect("install_boot_files");
    assert_eq!(disk.mount_points().len(), 2);
    let volumes = enumerate_disk_facts()
        .expect("enumerate after volumes arrived while automount was off")
        .into_iter()
        .find(|facts| facts.index == disk.index)
        .expect("the test disk")
        .volumes;
    assert!(volumes.len() >= 2, "{volumes:?}");
    writer
        .ensure_fallback_loader(&plan)
        .expect("ensure_fallback_loader");
    let read_back = writer.read_back().expect("read_back");
    assert_eq!(read_back.windows_entry_count, 1);
    assert_eq!(read_back.device_disk_guid, plan.disk_guid);
    assert_eq!(read_back.device_partition_guid, windows_partition(&plan));
    assert!(read_back.loader_present);
    assert!(read_back.source_bcd_digest_unchanged);

    drop(writer);
    assert_eq!(disk.mount_points(), Vec::<String>::new());
}

#[test]
fn w_boot_13_no_letter_is_left_after_bcdboot_fails() {
    let _serial = serialised();
    let disk = Disk::create("w_boot_13");
    let _automount = AutoMountGuard::disable().expect("disable automount");
    let plan = disk.write_table_with_new_partition_ids();

    let mut writer = WinBootWriter::for_destination(disk.index, SourceStore::System);
    let message = refused_install(&mut writer, &plan);
    assert!(message.starts_with("bcdboot exited with "), "{message}");
    assert_eq!(disk.mount_points(), Vec::<String>::new());
}

#[test]
fn w_boot_14_a_plan_for_another_disk_is_refused_before_any_letter() {
    let _serial = serialised();
    let disk = Disk::create("w_boot_14");
    let _automount = AutoMountGuard::disable().expect("disable automount");
    let good = disk.write_table_with_new_partition_ids();

    let mut other_disk = good.clone();
    other_disk.disk_guid = Guid::from_bytes([7; 16]);
    let mut other_partition = good.clone();
    for partition in &mut other_partition.partitions {
        partition.new_unique_guid = Guid::from_bytes([7; 16]);
    }
    for plan in [other_disk, other_partition] {
        let mut writer = WinBootWriter::for_destination(disk.index, SourceStore::System);
        let message = refused_install(&mut writer, &plan);
        assert!(message.starts_with("disk "), "{message}");
        assert_eq!(disk.mount_points(), Vec::<String>::new());
    }
}

#[test]
fn w_boot_15_no_letter_is_left_after_a_later_step_fails() {
    let _serial = serialised();
    let disk = Disk::create("w_boot_15");
    disk.copy_windows_boot_files();
    let _automount = AutoMountGuard::disable().expect("disable automount");
    let plan = disk.write_table_with_new_partition_ids();
    let mut writer = WinBootWriter::for_destination(disk.index, SourceStore::System);

    writer
        .install_boot_files(&plan)
        .expect("install_boot_files");
    std::fs::remove_file(esp_file(&disk, r"EFI\Microsoft\Boot\bootmgfw.efi"))
        .expect("remove the boot manager");
    let outcome = writer.ensure_fallback_loader(&plan);
    assert!(matches!(outcome, Err(BootError::Install(_))), "{outcome:?}");
    assert_eq!(disk.mount_points(), Vec::<String>::new());

    writer.install_boot_files(&plan).expect("install again");
    std::fs::remove_file(esp_file(&disk, r"EFI\Microsoft\Boot\BCD")).expect("remove the store");
    let outcome = writer.read_back();
    assert!(
        matches!(outcome, Err(BootError::StoreMissing(_))),
        "{outcome:?}"
    );
    assert_eq!(disk.mount_points(), Vec::<String>::new());
}

const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
const IOCTL_VOLUME_ONLINE: u32 = 0x0056_C008;
const IOCTL_VOLUME_OFFLINE: u32 = 0x0056_C00C;

fn volume_control(volume: &std::fs::File, code: u32) {
    let mut returned = 0u32;
    let done = unsafe {
        DeviceIoControl(
            volume.as_raw_handle() as HANDLE,
            code,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(
        done,
        0,
        "volume control {code:#x}: {}",
        std::io::Error::last_os_error()
    );
}

#[test]
fn w_boot_16_a_volume_that_is_not_ready_yet_is_waited_for() {
    let _serial = serialised();
    let disk = Disk::create("w_boot_16");
    let letter = ('J'..='S')
        .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
        .expect("a free letter");
    let root = format!(r"{letter}:\");
    let number = disk.partition_number(BASIC_DATA_TYPE);
    diskpart(
        &format!(
            "select disk {}\nselect partition {number}\nremove all noerr\nassign letter={letter}\nexit\n",
            disk.index
        ),
        "w_boot_16_assign",
    );
    wait_for_root(&root).expect("the volume answers");
    let volume = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\{letter}:"))
        .expect("open the volume");
    volume_control(&volume, FSCTL_DISMOUNT_VOLUME);
    volume_control(&volume, IOCTL_VOLUME_OFFLINE);
    let refused = std::fs::read_dir(&root).expect_err("an offline volume does not answer");
    assert_eq!(refused.raw_os_error(), Some(21), "{refused}");

    let start = Instant::now();
    let online = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        volume_control(&volume, IOCTL_VOLUME_ONLINE);
    });
    let answer = wait_for_root(&root);
    let waited = start.elapsed();
    online.join().expect("bring the volume online");
    answer.expect("the volume answers after it is online");
    assert!(waited >= Duration::from_secs(3), "{waited:?}");
}
