#![cfg(all(windows, feature = "live-vhd"))]

use graft_engine::device::{BlockDevice, DeviceError};
use graft_winf::{open_destination, open_source, read_disk_identity, OpenError, IO_CHUNK_BYTES};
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

fn serial() -> String {
    read_disk_identity(index())
        .expect("read the test vhd")
        .serial
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|position| (position as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

#[test]
fn u_io_01_aligned_multi_chunk_write_then_read_round_trips_through_a_second_handle() {
    let _serial = serialised();
    let mut destination = open_destination(index(), &serial()).expect("open the destination");
    let sector = destination.sector_size() as usize;
    let offset = 17 * 4096u64;
    let len = IO_CHUNK_BYTES * 2 + IO_CHUNK_BYTES / 2 + sector;
    assert!(offset + len as u64 <= destination.capacity());
    let data = pattern(len, 5);
    destination.write_at(offset, &data).expect("write");
    destination.flush().expect("flush");

    let mut source = open_source(index()).expect("open the source");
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
    let mut destination = open_destination(index(), &serial()).expect("open the destination");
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
    let mut destination = open_destination(index(), &serial()).expect("open the destination");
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
    let mut destination = open_destination(index(), &serial()).expect("open the destination");
    let sector = destination.sector_size() as usize;
    destination.write_at(0, &pattern(sector, 9)).expect("write");
    assert_eq!(destination.flush(), Ok(()));
}

#[test]
fn u_io_destination_with_the_wrong_serial_is_refused() {
    let _serial = serialised();
    let outcome = open_destination(index(), "not-the-serial-of-this-disk");
    let error = outcome.err().expect("a wrong serial must be refused");
    assert!(
        matches!(
            error,
            OpenError::SerialMismatch { .. } | OpenError::EmptySerial
        ),
        "{error}"
    );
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
