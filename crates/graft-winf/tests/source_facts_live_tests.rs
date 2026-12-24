#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{system32, tool};
use graft_core::facts::{DiskFacts, Firmware, PartitionKind};
use graft_core::gpt::{GptHeader, GptTable};
use graft_core::policy::evaluate;
use graft_core::{build_plan, Code, Request};
use graft_winf::{enumerate_disk_facts, read_source_facts};
use std::io::{Read, Seek, SeekFrom};

const USE_TOLERANCE: u64 = 2 << 30;

fn powershell(script: &str) -> String {
    let text = tool(
        &system32(r"WindowsPowerShell\v1.0\powershell.exe"),
        &["-NoProfile", "-NonInteractive", "-Command", script],
    );
    text.trim().to_string()
}

fn number(script: &str) -> u64 {
    let text = powershell(script);
    text.parse().unwrap_or_else(|_| panic!("{script}: {text}"))
}

fn windows_disk() -> DiskFacts {
    enumerate_disk_facts()
        .expect("enumerate")
        .into_iter()
        .find(|disk| disk.boot_flag)
        .expect("the disk with the Windows directory")
}

fn system_letter() -> String {
    std::env::var("SystemDrive")
        .expect("SystemDrive")
        .trim_end_matches(':')
        .to_string()
}

#[test]
fn w_facts_01_the_system_disk_agrees_with_what_windows_reports() {
    let index = windows_disk().index;
    let facts = read_source_facts(index).expect("source facts");
    let letter = system_letter();

    assert_eq!(facts.disk.index, index);
    assert_eq!(
        u64::from(facts.windows_build),
        number("[Environment]::OSVersion.Version.Build")
    );
    let firmware =
        std::env::var("firmware_type").unwrap_or_else(|_| powershell("$env:firmware_type"));
    assert_eq!(firmware, "UEFI");
    assert_eq!(facts.firmware, Firmware::Uefi);
    assert_eq!(
        facts.secure_boot,
        powershell("Confirm-SecureBootUEFI") == "True"
    );
    assert!(facts.elevated);
    assert!(facts.virtual_machine);
    assert!(!facts.multi_disk);

    let windows = facts.windows_partition().expect("windows partition");
    assert_eq!(windows.kind, PartitionKind::Windows);
    assert_eq!(
        facts
            .partitions
            .iter()
            .filter(|p| p.kind == PartitionKind::Windows)
            .count(),
        1
    );
    assert_eq!(windows.fs, "NTFS");
    assert_eq!(
        windows.first_lba * u64::from(facts.disk.sector_size),
        number(&format!("(Get-Partition -DriveLetter {letter}).Offset"))
    );
    let used = number(&format!(
        "$v = Get-Volume -DriveLetter {letter}; $v.Size - $v.SizeRemaining"
    ));
    assert!(
        windows.used_bytes.abs_diff(used) < USE_TOLERANCE,
        "{} against {used}",
        windows.used_bytes
    );

    let ours: Vec<String> = facts
        .partitions
        .iter()
        .map(|p| {
            let sector = u64::from(facts.disk.sector_size);
            format!(
                "{} {}",
                p.first_lba * sector,
                (p.last_lba - p.first_lba + 1) * sector
            )
        })
        .collect();
    let theirs = powershell(&format!(
        "Get-Partition -DiskNumber {index} | Sort-Object Offset | ForEach-Object {{ \"$($_.Offset) $($_.Size)\" }}"
    ));
    assert_eq!(ours, theirs.lines().map(str::trim).collect::<Vec<_>>());
}

#[test]
fn w_facts_02_the_partitions_match_the_table_read_from_the_disk() {
    let index = windows_disk().index;
    let facts = read_source_facts(index).expect("source facts");
    let sector = facts.disk.sector_size as usize;
    let mut disk = std::fs::File::open(format!(r"\\.\PhysicalDrive{index}")).expect("open disk");
    let mut header = vec![0u8; sector];
    disk.seek(SeekFrom::Start(sector as u64)).expect("seek");
    disk.read_exact(&mut header).expect("header");
    let parsed = GptHeader::parse(&header).expect("GPT header");
    let mut entries = vec![0u8; 16384];
    disk.seek(SeekFrom::Start(parsed.entries_lba * sector as u64))
        .expect("seek");
    disk.read_exact(&mut entries).expect("entries");
    let mut table = GptTable::parse(&header, &entries)
        .expect("GPT table")
        .used_entries();
    table.sort_by_key(|(_, entry)| entry.first_lba);

    let ours: Vec<_> = facts
        .partitions
        .iter()
        .map(|p| {
            (
                p.type_guid,
                p.unique_guid,
                p.first_lba,
                p.last_lba,
                p.attributes,
                p.name.clone(),
            )
        })
        .collect();
    let theirs: Vec<_> = table
        .into_iter()
        .map(|(_, e)| {
            (
                e.type_guid,
                e.unique_guid,
                e.first_lba,
                e.last_lba,
                e.attributes,
                e.name,
            )
        })
        .collect();
    assert_eq!(ours, theirs);
}

#[test]
fn w_facts_03_the_runner_facts_drive_the_planner_and_the_policy() {
    let facts = read_source_facts(windows_disk().index).expect("source facts");
    let mut destination = facts.disk.clone();
    destination.index = facts.disk.index + 1;
    destination.serial = "DESTINATION".to_string();
    destination.system_flag = false;
    destination.boot_flag = false;
    destination.volumes.clear();
    let plan = build_plan(&facts, &destination, &[7; 32]).expect("plan");
    assert_eq!(plan.partitions.len(), facts.partitions.len());
    let request = Request {
        source_index: facts.disk.index,
        destination_index: destination.index,
        destination_serial_expected: destination.serial.clone(),
        evidence_on_source_or_destination: false,
        run_lock_held: false,
    };
    let decision = evaluate(&facts, &destination, &request, Some(&plan));
    let refused: Vec<Code> = decision.refusals().iter().map(|f| f.code).collect();
    assert_eq!(refused, [Code::R12], "{refused:?}");
}

#[test]
fn w_facts_04_a_disk_without_the_running_windows_is_refused() {
    let other: u32 = std::env::var("GRAFT_LIVE_VHD_DISK")
        .expect("GRAFT_LIVE_VHD_DISK")
        .parse()
        .expect("a disk number");
    let error = read_source_facts(other).expect_err("refused");
    assert!(error.to_string().contains("not on disk"), "{error}");
    let error = read_source_facts(250).expect_err("refused");
    assert!(
        error.to_string().contains("there is no disk 250"),
        "{error}"
    );
}
