use graft_core::facts::PartitionKind;
use graft_core::guid::Guid;
use graft_core::layout::{LayoutPlan, TargetAction, TargetPartition};
use graft_core::verdict::BootCheck;
use graft_engine::{boot_checks_from_read_back, BootReadBack};

fn guid(last: u8) -> Guid {
    Guid::parse(&format!("11111111-2222-3333-4444-5555555555{last:02x}")).expect("guid")
}

fn plan() -> LayoutPlan {
    LayoutPlan {
        disk_guid: guid(1),
        sector_size: 512,
        destination_sectors: 4096,
        source_last_used_lba: 2047,
        partitions: vec![TargetPartition {
            source_index: 3,
            kind: PartitionKind::Windows,
            type_guid: guid(9),
            new_unique_guid: guid(2),
            source_first_lba: 1024,
            source_last_lba: 2047,
            first_lba: 1024,
            last_lba: 2047,
            attributes: 0,
            name: "Windows".to_string(),
            action: TargetAction::Copy,
            copy_bytes: 524_288,
        }],
        required_extent_bytes: 1_048_576,
        trailing_free_bytes: 0,
        first_usable_lba: 34,
        last_usable_lba: 4062,
    }
}

fn checks(osdevice_disk: Guid, osdevice_partition: Guid) -> Vec<BootCheck> {
    let plan = plan();
    boot_checks_from_read_back(
        &plan,
        Ok(BootReadBack {
            windows_entry_count: 1,
            device_disk_guid: guid(1),
            device_partition_guid: guid(2),
            osdevice_disk_guid: osdevice_disk,
            osdevice_partition_guid: osdevice_partition,
            loader_present: true,
            source_bcd_digest_unchanged: true,
        }),
    )
    .into_iter()
    .map(|(check, _)| check)
    .collect()
}

#[test]
fn w35_a_loader_whose_two_elements_name_the_destination_passes() {
    assert_eq!(
        checks(guid(1), guid(2)),
        [
            BootCheck::BootLoaderPresent,
            BootCheck::BcdReferencesDestination
        ]
    );
}

#[test]
fn w35_an_osdevice_on_another_partition_or_disk_fails_the_boot_check() {
    for (disk, partition) in [(guid(1), guid(7)), (guid(7), guid(2))] {
        assert_eq!(
            checks(disk, partition),
            [BootCheck::BootLoaderPresent, BootCheck::Failed],
            "{disk} {partition}"
        );
    }
}
