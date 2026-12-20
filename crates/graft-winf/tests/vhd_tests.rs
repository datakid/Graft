use graft_winf::error::{check_vhd, OpenError};
use graft_winf::parse::{BUS_FILE_BACKED_VIRTUAL, BUS_SATA, BUS_USB, BUS_VIRTUAL};

const SIXTY_FOUR_MB: u64 = 64 * 1024 * 1024;

#[test]
fn u_vhd_a_file_backed_virtual_disk_of_the_expected_size_is_accepted() {
    assert_eq!(
        check_vhd(BUS_FILE_BACKED_VIRTUAL, SIXTY_FOUR_MB, SIXTY_FOUR_MB),
        Ok(())
    );
}

#[test]
fn u_vhd_every_other_bus_type_is_refused_even_with_the_expected_size() {
    for bus in [BUS_VIRTUAL, BUS_SATA, BUS_USB, 0, 6, 16, 17, u32::MAX] {
        assert_eq!(
            check_vhd(bus, SIXTY_FOUR_MB, SIXTY_FOUR_MB),
            Err(OpenError::NotFileBackedVirtual { bus }),
            "bus {bus}"
        );
    }
}

#[test]
fn u_vhd_a_capacity_that_is_not_exact_is_refused_in_both_directions() {
    for actual in [SIXTY_FOUR_MB - 512, SIXTY_FOUR_MB + 512, 1, u64::MAX] {
        assert_eq!(
            check_vhd(BUS_FILE_BACKED_VIRTUAL, actual, SIXTY_FOUR_MB),
            Err(OpenError::CapacityMismatch {
                expected: SIXTY_FOUR_MB,
                actual,
            }),
            "capacity {actual}"
        );
    }
}

#[test]
fn u_vhd_an_expected_size_of_zero_never_identifies_a_disk() {
    assert_eq!(
        check_vhd(BUS_FILE_BACKED_VIRTUAL, 0, 0),
        Err(OpenError::CapacityMismatch {
            expected: 0,
            actual: 0,
        })
    );
}

#[test]
fn u_vhd_the_bus_is_checked_before_the_capacity() {
    assert_eq!(
        check_vhd(BUS_SATA, 1, SIXTY_FOUR_MB),
        Err(OpenError::NotFileBackedVirtual { bus: BUS_SATA })
    );
}

#[test]
fn u_vhd_refusal_messages_name_the_bus_and_both_capacities() {
    assert_eq!(
        OpenError::NotFileBackedVirtual { bus: 11 }.to_string(),
        "disk bus type 11 is not a file backed virtual disk"
    );
    assert_eq!(
        OpenError::CapacityMismatch {
            expected: 100,
            actual: 200
        }
        .to_string(),
        "capacity mismatch: expected 100 bytes, disk reports 200"
    );
}

#[test]
fn u_vhd_the_file_backed_virtual_bus_value_is_fifteen() {
    assert_eq!(BUS_FILE_BACKED_VIRTUAL, 15);
}
