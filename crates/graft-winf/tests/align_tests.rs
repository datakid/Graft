use graft_engine::DeviceError;
use graft_winf::{
    check_whole_sectors, round_up_to_sector, AlignError, AlignedBuf, BUFFER_ALIGNMENT,
};

#[test]
fn u_align_every_buffer_address_is_4096_aligned() {
    let mut held = Vec::new();
    for sector_size in [512u32, 1024, 2048, 4096] {
        for sectors in [1usize, 3, 8, 64, 2048] {
            let len = sectors * sector_size as usize;
            for _ in 0..8 {
                held.push((len, AlignedBuf::zeroed(len, sector_size).expect("allocate")));
            }
        }
    }
    assert_eq!(BUFFER_ALIGNMENT, 4096);
    for (len, buf) in &held {
        assert_eq!(buf.as_slice().as_ptr() as usize % 4096, 0);
        assert_eq!(buf.len(), *len);
        assert_eq!(buf.as_slice().len(), *len);
    }
}

#[test]
fn u_align_buffer_starts_zeroed() {
    let buf = AlignedBuf::zeroed(1 << 20, 512).expect("allocate");
    assert!(buf.as_slice().iter().all(|byte| *byte == 0));
}

#[test]
fn u_align_writes_are_visible_through_the_shared_view_and_stay_in_bounds() {
    let mut buf = AlignedBuf::zeroed(4096, 512).expect("allocate");
    buf.as_mut_slice()[0] = 0xAB;
    buf.as_mut_slice()[4095] = 0xCD;
    assert_eq!(buf.as_mut_slice().len(), 4096);
    assert_eq!(buf.as_slice()[0], 0xAB);
    assert_eq!(buf.as_slice()[4095], 0xCD);
    assert_eq!(buf.as_slice().iter().filter(|byte| **byte != 0).count(), 2);
}

#[test]
fn u_align_buffer_is_never_empty() {
    let buf = AlignedBuf::zeroed(512, 512).expect("allocate");
    assert!(!buf.is_empty());
    assert_eq!(
        AlignedBuf::zeroed(0, 512).unwrap_err(),
        AlignError::ZeroLength
    );
}

#[test]
fn u_align_zero_sector_size_is_refused() {
    assert_eq!(
        AlignedBuf::zeroed(4096, 0).unwrap_err(),
        AlignError::ZeroSectorSize
    );
    assert_eq!(
        check_whole_sectors(4096, 0).unwrap_err(),
        AlignError::ZeroSectorSize
    );
    assert_eq!(
        round_up_to_sector(4096, 0).unwrap_err(),
        AlignError::ZeroSectorSize
    );
}

#[test]
fn u_align_unsupported_sector_sizes_are_refused() {
    for size in [1u32, 256, 511, 513, 520, 1000, 3000, 8192, 65536, u32::MAX] {
        let expected = AlignError::InvalidSectorSize(size);
        assert_eq!(AlignedBuf::zeroed(8192, size).unwrap_err(), expected);
        assert_eq!(check_whole_sectors(8192, size).unwrap_err(), expected);
        assert_eq!(round_up_to_sector(8192, size).unwrap_err(), expected);
    }
}

#[test]
fn u_align_partial_sector_lengths_are_refused() {
    assert_eq!(
        AlignedBuf::zeroed(1000, 512).unwrap_err(),
        AlignError::NotWholeSectors {
            len: 1000,
            sector_size: 512
        }
    );
    assert_eq!(
        AlignedBuf::zeroed(512, 4096).unwrap_err(),
        AlignError::NotWholeSectors {
            len: 512,
            sector_size: 4096
        }
    );
    assert_eq!(
        AlignedBuf::zeroed(4097, 4096).unwrap_err(),
        AlignError::NotWholeSectors {
            len: 4097,
            sector_size: 4096
        }
    );
}

#[test]
fn u_align_length_beyond_the_layout_limit_is_an_overflow_not_a_panic() {
    let len = usize::MAX & !511;
    assert_eq!(check_whole_sectors(len, 512), Ok(len / 512));
    assert_eq!(
        AlignedBuf::zeroed(len, 512).unwrap_err(),
        AlignError::LengthOverflow { len }
    );
}

#[test]
fn u_align_whole_sector_check_returns_the_sector_count() {
    assert_eq!(check_whole_sectors(512, 512), Ok(1));
    assert_eq!(check_whole_sectors(4096, 512), Ok(8));
    assert_eq!(check_whole_sectors(4096, 4096), Ok(1));
    assert_eq!(check_whole_sectors(1 << 30, 4096), Ok(1 << 18));
    assert_eq!(check_whole_sectors(0, 512), Err(AlignError::ZeroLength));
    assert_eq!(
        check_whole_sectors(511, 512),
        Err(AlignError::NotWholeSectors {
            len: 511,
            sector_size: 512
        })
    );
}

#[test]
fn u_align_round_up_reaches_the_next_whole_sector() {
    assert_eq!(round_up_to_sector(1, 512), Ok(512));
    assert_eq!(round_up_to_sector(512, 512), Ok(512));
    assert_eq!(round_up_to_sector(513, 512), Ok(1024));
    assert_eq!(round_up_to_sector(4095, 4096), Ok(4096));
    assert_eq!(round_up_to_sector(4096, 4096), Ok(4096));
    assert_eq!(round_up_to_sector(4097, 4096), Ok(8192));
    assert_eq!(round_up_to_sector(0, 512), Err(AlignError::ZeroLength));
}

#[test]
fn u_align_round_up_overflow_edges() {
    let last_whole = usize::MAX - 511;
    assert_eq!(round_up_to_sector(last_whole, 512), Ok(last_whole));
    assert_eq!(round_up_to_sector(usize::MAX - 512, 512), Ok(last_whole));
    assert_eq!(
        round_up_to_sector(last_whole + 1, 512),
        Err(AlignError::LengthOverflow {
            len: last_whole + 1
        })
    );
    assert_eq!(
        round_up_to_sector(usize::MAX, 512),
        Err(AlignError::LengthOverflow { len: usize::MAX })
    );
    assert_eq!(
        round_up_to_sector(usize::MAX, 4096),
        Err(AlignError::LengthOverflow { len: usize::MAX })
    );
}

#[test]
fn u_align_error_messages_are_exact() {
    assert_eq!(
        AlignError::ZeroSectorSize.to_string(),
        "device reports a zero sector size"
    );
    assert_eq!(
        AlignError::InvalidSectorSize(520).to_string(),
        "unsupported sector size 520"
    );
    assert_eq!(AlignError::ZeroLength.to_string(), "zero length buffer");
    assert_eq!(
        AlignError::NotWholeSectors {
            len: 1000,
            sector_size: 512
        }
        .to_string(),
        "length 1000 is not a whole number of 512 byte sectors"
    );
    assert_eq!(
        AlignError::LengthOverflow { len: 7 }.to_string(),
        "length 7 overflows"
    );
    assert_eq!(
        AlignError::AllocationFailed { len: 9 }.to_string(),
        "allocation of 9 aligned bytes failed"
    );
}

#[test]
fn u_align_errors_convert_to_a_device_io_error_carrying_the_message() {
    let converted: DeviceError = AlignError::NotWholeSectors {
        len: 1000,
        sector_size: 512,
    }
    .into();
    assert_eq!(
        converted,
        DeviceError::Io("length 1000 is not a whole number of 512 byte sectors".to_string())
    );
}
