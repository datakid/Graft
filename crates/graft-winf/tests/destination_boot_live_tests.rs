#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{serialised, system32, system_root, try_tool};
use graft_core::facts::PartitionKind;
use graft_core::gpt::GptTable;
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE};
use graft_core::layout::{LayoutPlan, TargetAction, TargetPartition};
use graft_engine::boot::{BootError, BootWriter};
use graft_engine::device::BlockDevice;
use graft_winf::{
    enumerate_disk_facts, enumerate_disk_identities, open_source, AutoMountGuard, SourceStore,
    WinBootWriter,
};
use std::path::{Path, PathBuf};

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
                "create vdisk file=\"{file}\" maximum=2048 type=expandable\nselect vdisk file=\"{file}\"\nattach vdisk\nconvert gpt\ncreate partition efi size=100\nformat fs=fat32 quick label=GRAFTESP\ncreate partition primary\nformat fs=ntfs quick label=GRAFTWIN\nexit\n"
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

    fn copy_windows_boot_files(&self) {
        let letter = ('J'..='S')
            .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
            .expect("a free letter");
        let file = self.vhd.display();
        let select = format!("select vdisk file=\"{file}\"\nselect partition 2\n");
        diskpart(
            &format!("{select}assign letter={letter}\nexit\n"),
            &format!("{}_assign", self.name),
        );
        let from = PathBuf::from(format!("{}Windows", system_root()));
        let to = PathBuf::from(format!(r"{letter}:\Windows"));
        copy_tree(&from.join("Boot"), &to.join("Boot"));
        for relative in [r"System32\config\BCD-Template", r"System32\winload.efi"] {
            copy_file(&from.join(relative), &to.join(relative));
        }
        diskpart(
            &format!("{select}remove letter={letter}\nexit\n"),
            &format!("{}_remove", self.name),
        );
    }

    fn plan(&self) -> LayoutPlan {
        let mut source = open_source(self.index).expect("open the disk");
        let mut header = [0u8; 512];
        source.read_at(512, &mut header).expect("GPT header");
        let mut entries = vec![0u8; 32 * 512];
        source.read_at(1024, &mut entries).expect("GPT entries");
        let table = GptTable::parse(&header, &entries).expect("GPT");
        let partitions = table
            .used_entries()
            .into_iter()
            .filter_map(|(index, entry)| {
                let kind = if entry.type_guid == ESP_TYPE {
                    PartitionKind::Esp
                } else if entry.type_guid == BASIC_DATA_TYPE {
                    PartitionKind::Windows
                } else {
                    return None;
                };
                Some(TargetPartition {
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
                })
            })
            .collect();
        LayoutPlan {
            disk_guid: table.header.disk_guid,
            sector_size: 512,
            destination_sectors: 0,
            source_last_used_lba: 0,
            partitions,
            required_extent_bytes: 0,
            trailing_free_bytes: 0,
            first_usable_lba: table.header.first_usable_lba,
            last_usable_lba: table.header.last_usable_lba,
        }
    }

    fn mount_points(&self) -> Vec<String> {
        enumerate_disk_facts()
            .expect("disk facts")
            .into_iter()
            .find(|disk| disk.index == self.index)
            .expect("the test disk")
            .volumes
            .into_iter()
            .filter_map(|volume| volume.mount_point)
            .collect()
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

#[test]
fn w_boot_12_an_install_on_the_destination_disk_reads_back_the_planned_guids() {
    let _serial = serialised();
    let _automount = AutoMountGuard::disable().expect("disable automount");
    let disk = Disk::create("w_boot_12");
    disk.copy_windows_boot_files();
    let plan = disk.plan();
    assert_eq!(disk.mount_points(), Vec::<String>::new());

    let mut writer = WinBootWriter::for_destination(disk.index, SourceStore::System);
    writer
        .install_boot_files(&plan)
        .expect("install_boot_files");
    assert_eq!(disk.mount_points().len(), 2);
    writer
        .ensure_fallback_loader(&plan)
        .expect("ensure_fallback_loader");
    let read_back = writer.read_back().expect("read_back");
    assert_eq!(read_back.windows_entry_count, 1);
    assert_eq!(read_back.device_disk_guid, plan.disk_guid);
    let windows = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows)
        .expect("Windows partition");
    assert_eq!(read_back.device_partition_guid, windows.new_unique_guid);
    assert!(read_back.loader_present);
    assert!(read_back.source_bcd_digest_unchanged);

    drop(writer);
    assert_eq!(disk.mount_points(), Vec::<String>::new());
}

#[test]
fn w_boot_13_no_letter_is_left_after_a_failed_step() {
    let _serial = serialised();
    let _automount = AutoMountGuard::disable().expect("disable automount");
    let disk = Disk::create("w_boot_13");
    let plan = disk.plan();

    let mut writer = WinBootWriter::for_destination(disk.index, SourceStore::System);
    let outcome = writer.install_boot_files(&plan);
    let Err(BootError::Install(message)) = outcome else {
        panic!("{outcome:?}");
    };
    assert!(message.starts_with("bcdboot exited with "), "{message}");
    assert_eq!(disk.mount_points(), Vec::<String>::new());

    disk.copy_windows_boot_files();
    writer
        .install_boot_files(&plan)
        .expect("install_boot_files");
    let manager = disk
        .mount_points()
        .iter()
        .map(|root| PathBuf::from(format!(r"{root}EFI\Microsoft\Boot\bootmgfw.efi")))
        .find(|path| path.exists())
        .expect("the boot manager on the ESP");
    std::fs::remove_file(manager).expect("remove the boot manager");
    let outcome = writer.ensure_fallback_loader(&plan);
    assert!(matches!(outcome, Err(BootError::Install(_))), "{outcome:?}");
    assert_eq!(disk.mount_points(), Vec::<String>::new());
}

#[test]
fn w_boot_14_a_plan_for_another_disk_is_refused_before_any_letter() {
    let _serial = serialised();
    let _automount = AutoMountGuard::disable().expect("disable automount");
    let disk = Disk::create("w_boot_14");
    let good = disk.plan();

    let mut other_disk = good.clone();
    other_disk.disk_guid = Guid::from_bytes([7; 16]);
    let mut other_partition = good.clone();
    other_partition.partitions[0].new_unique_guid = Guid::from_bytes([7; 16]);
    for plan in [other_disk, other_partition] {
        let mut writer = WinBootWriter::for_destination(disk.index, SourceStore::System);
        let outcome = writer.install_boot_files(&plan);
        let Err(BootError::Install(message)) = outcome else {
            panic!("{outcome:?}");
        };
        assert!(message.starts_with("disk "), "{message}");
        assert_eq!(disk.mount_points(), Vec::<String>::new());
    }
}
