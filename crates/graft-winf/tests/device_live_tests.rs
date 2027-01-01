#![cfg(all(windows, feature = "live-vhd"))]

use graft_engine::device::{BlockDevice, DeviceError};
use graft_winf::{
    open_destination, open_destination_vhd, open_source, read_disk_identity, OpenError, WinDisk,
    IO_CHUNK_BYTES,
};
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

fn serialised() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn index() -> u32 {
    std::env::var("GRAFT_LIVE_VHD_DISK")
        .expect("GRAFT_LIVE_VHD_DISK must be set by the live job")
        .parse()
        .expect("GRAFT_LIVE_VHD_DISK must be a disk index")
}

fn disposable() -> u32 {
    std::env::var("GRAFT_LIVE_VHD_DISPOSABLE_DISK")
        .expect("GRAFT_LIVE_VHD_DISPOSABLE_DISK must be set by the live job")
        .parse()
        .expect("GRAFT_LIVE_VHD_DISPOSABLE_DISK must be a disk index")
}

fn bytes() -> u64 {
    std::env::var("GRAFT_LIVE_VHD_BYTES")
        .expect("GRAFT_LIVE_VHD_BYTES must be set by the live job")
        .parse()
        .expect("GRAFT_LIVE_VHD_BYTES must be a byte count")
}

fn open_vhd() -> WinDisk {
    open_destination_vhd(disposable(), bytes()).expect("open the destination")
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|position| (position as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

#[test]
fn u_io_01_aligned_multi_chunk_write_then_read_round_trips_through_a_second_handle() {
    let _serial = serialised();
    let mut destination = open_vhd();
    let sector = destination.sector_size() as usize;
    let offset = 17 * 4096u64;
    let len = IO_CHUNK_BYTES * 2 + IO_CHUNK_BYTES / 2 + sector;
    assert!(offset + len as u64 <= destination.capacity());
    let data = pattern(len, 5);
    destination.write_at(offset, &data).expect("write");
    destination.flush().expect("flush");

    let mut source = open_source(disposable()).expect("open the source");
    let mut back = vec![0u8; len];
    source.read_at(offset, &mut back).expect("read");
    assert!(back == data);

    let mut single = vec![0u8; sector];
    destination
        .read_at(offset, &mut single)
        .expect("read one sector");
    assert_eq!(single, data[..sector].to_vec());
}

#[test]
fn u_io_02_unaligned_requests_are_rejected_before_the_device() {
    let _serial = serialised();
    let mut destination = open_vhd();
    let sector = destination.sector_size() as usize;
    let before = vec![0xA5u8; sector];
    destination.write_at(0, &before).expect("seed sector zero");
    let mut buffer = vec![0u8; sector];
    assert!(matches!(
        destination.read_at(1, &mut buffer),
        Err(DeviceError::Unaligned { .. })
    ));
    assert!(matches!(
        destination.write_at(0, &vec![0xFFu8; sector - 1]),
        Err(DeviceError::Unaligned { .. })
    ));
    assert!(matches!(
        destination.write_at(sector as u64 + 1, &vec![0xFFu8; sector]),
        Err(DeviceError::Unaligned { .. })
    ));
    let mut after = vec![0u8; sector];
    destination.read_at(0, &mut after).expect("read back");
    assert_eq!(after, before);
}

#[test]
fn u_io_03_a_write_past_the_end_fails_and_leaves_the_device_unchanged() {
    let _serial = serialised();
    let mut destination = open_vhd();
    let sector = destination.sector_size() as usize;
    let capacity = destination.capacity();
    let last = capacity - sector as u64;
    let marker = vec![0x3Cu8; sector];
    destination
        .write_at(last, &marker)
        .expect("write the last sector");
    assert!(matches!(
        destination.write_at(capacity, &vec![0xEEu8; sector]),
        Err(DeviceError::OutOfRange { .. })
    ));
    assert!(matches!(
        destination.write_at(last, &vec![0xEEu8; sector * 2]),
        Err(DeviceError::OutOfRange { .. })
    ));
    assert!(matches!(
        destination.write_at(u64::MAX - 511, &vec![0xEEu8; 512]),
        Err(DeviceError::OutOfRange { .. }) | Err(DeviceError::Unaligned { .. })
    ));
    let mut after = vec![0u8; sector];
    destination
        .read_at(last, &mut after)
        .expect("read the last sector");
    assert_eq!(after, marker);
}

#[test]
fn u_io_04_flush_succeeds_after_writes() {
    let _serial = serialised();
    let mut destination = open_vhd();
    let sector = destination.sector_size() as usize;
    destination.write_at(0, &pattern(sector, 9)).expect("write");
    assert_eq!(destination.flush(), Ok(()));
}

#[test]
fn u_io_the_vhd_reports_no_serial_and_production_open_refuses_every_serial() {
    let _serial = serialised();
    for expected in ["", "X"] {
        let error = open_destination(index(), expected)
            .err()
            .expect("a disk without a serial must be refused");
        assert_eq!(
            error,
            OpenError::EmptySerial,
            "expected serial {expected:?}"
        );
    }
}

#[test]
fn u_io_vhd_open_refuses_a_capacity_that_is_not_the_exact_size() {
    let _serial = serialised();
    for wrong in [bytes() - 512, bytes() + 512] {
        let error = open_destination_vhd(index(), wrong)
            .err()
            .expect("a wrong capacity must be refused");
        assert_eq!(
            error,
            OpenError::CapacityMismatch {
                expected: wrong,
                actual: bytes(),
            }
        );
    }
}

#[test]
fn u_io_vhd_open_succeeds_on_the_file_backed_virtual_disk() {
    let _serial = serialised();
    let _destination = open_vhd();
    let identity = read_disk_identity(disposable()).expect("read the disposable vhd");
    assert_eq!(identity.bus_raw, 15);
    assert_eq!(identity.capacity_bytes, bytes());
}

#[test]
fn u_src_source_reports_read_only_and_refuses_writes_without_touching_the_device() {
    let _serial = serialised();
    let mut source = open_source(index()).expect("open the source");
    let sector = source.sector_size() as usize;
    assert!(!source.info().writable);
    assert_eq!(
        source.write_at(0, &vec![0u8; sector]),
        Err(DeviceError::ReadOnly)
    );
    assert_eq!(source.flush(), Ok(()));
}

#[test]
fn w42_memory_that_is_not_aligned_is_written_and_read_back() {
    let _serial = serialised();
    let mut destination = open_vhd();
    let sector = destination.sector_size() as usize;
    let offset = 33 * 4096u64;
    let len = IO_CHUNK_BYTES + sector;
    let mut room = pattern(len + 2, 9);
    let shift = usize::from(room.as_ptr() as usize % 4096 == 0);
    let data = room[shift..shift + len].to_vec();
    destination
        .write_at(offset, &room[shift..shift + len])
        .expect("write from unaligned memory");
    destination.flush().expect("flush");
    room.fill(0);
    destination
        .read_at(offset, &mut room[shift..shift + len])
        .expect("read into unaligned memory");
    assert!(room[shift..shift + len] == data[..]);
}
