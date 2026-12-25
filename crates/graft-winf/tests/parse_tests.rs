use graft_core::facts::{BusType, PartitionStyle};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE};
use graft_winf::parse::*;

struct Fields<'a> {
    vendor: Option<&'a str>,
    product: Option<&'a str>,
    revision: Option<&'a str>,
    serial: Option<&'a str>,
    bus: u32,
    removable: bool,
}

fn fields() -> Fields<'static> {
    Fields {
        vendor: Some("ATA     "),
        product: Some("Samsung SSD 860 EVO 500GB "),
        revision: Some("RVT01B6Q"),
        serial: Some("S3Z9NB0K123456A  "),
        bus: BUS_SATA,
        removable: false,
    }
}

fn descriptor(fields: &Fields) -> Vec<u8> {
    let mut buffer = vec![0u8; DESCRIPTOR_SIZE];
    buffer[DESCRIPTOR_OFFSET_REMOVABLE] = fields.removable as u8;
    buffer[DESCRIPTOR_OFFSET_BUS_TYPE..DESCRIPTOR_OFFSET_BUS_TYPE + 4]
        .copy_from_slice(&fields.bus.to_le_bytes());
    for (slot, text) in [
        (DESCRIPTOR_OFFSET_VENDOR, fields.vendor),
        (DESCRIPTOR_OFFSET_PRODUCT, fields.product),
        (DESCRIPTOR_OFFSET_REVISION, fields.revision),
        (DESCRIPTOR_OFFSET_SERIAL, fields.serial),
    ] {
        if let Some(text) = text {
            let offset = buffer.len() as u32;
            buffer[slot..slot + 4].copy_from_slice(&offset.to_le_bytes());
            buffer.extend_from_slice(text.as_bytes());
            buffer.push(0);
        }
    }
    let size = buffer.len() as u32;
    buffer[DESCRIPTOR_OFFSET_SIZE..DESCRIPTOR_OFFSET_SIZE + 4].copy_from_slice(&size.to_le_bytes());
    buffer
}

fn put_u32(buffer: &mut [u8], offset: usize, value: u32) {
    buffer[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_i64(buffer: &mut [u8], offset: usize, value: i64) {
    buffer[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn geometry(bytes_per_sector: u32, disk_size: i64) -> Vec<u8> {
    let mut buffer = vec![0u8; 40];
    put_u32(
        &mut buffer,
        GEOMETRY_OFFSET_BYTES_PER_SECTOR,
        bytes_per_sector,
    );
    put_i64(&mut buffer, GEOMETRY_OFFSET_DISK_SIZE, disk_size);
    buffer
}

fn entry(style: u32, start: i64, length: i64, number: u32, kind: &[u8], id: &[u8; 16]) -> Vec<u8> {
    let mut buffer = vec![0u8; PARTITION_ENTRY_SIZE];
    put_u32(&mut buffer, ENTRY_OFFSET_STYLE, style);
    put_i64(&mut buffer, ENTRY_OFFSET_START, start);
    put_i64(&mut buffer, ENTRY_OFFSET_LENGTH, length);
    put_u32(&mut buffer, ENTRY_OFFSET_NUMBER, number);
    buffer[ENTRY_OFFSET_GPT_TYPE..ENTRY_OFFSET_GPT_TYPE + kind.len()].copy_from_slice(kind);
    if style == STYLE_GPT {
        buffer[ENTRY_OFFSET_GPT_ID..ENTRY_OFFSET_GPT_ID + 16].copy_from_slice(id);
    }
    buffer
}

fn layout(style: u32, entries: &[Vec<u8>]) -> Vec<u8> {
    let mut buffer = vec![0u8; LAYOUT_OFFSET_ENTRIES];
    put_u32(&mut buffer, LAYOUT_OFFSET_STYLE, style);
    put_u32(&mut buffer, LAYOUT_OFFSET_COUNT, entries.len() as u32);
    for item in entries {
        buffer.extend_from_slice(item);
    }
    buffer
}

fn gpt(start: i64, length: i64, number: u32, kind: &Guid) -> Vec<u8> {
    entry(STYLE_GPT, start, length, number, &kind.0, &[7u8; 16])
}

#[test]
fn u_parse_descriptor_reads_strings_flags_and_bus() {
    let mut input = fields();
    input.removable = true;
    input.bus = BUS_USB;
    let parsed = parse_device_descriptor(&descriptor(&input)).expect("parse");
    assert_eq!(parsed.vendor.as_deref(), Some("ATA"));
    assert_eq!(parsed.product.as_deref(), Some("Samsung SSD 860 EVO 500GB"));
    assert_eq!(parsed.revision.as_deref(), Some("RVT01B6Q"));
    assert_eq!(parsed.serial.as_deref(), Some("S3Z9NB0K123456A"));
    assert!(parsed.removable);
    assert_eq!(parsed.bus_type, BUS_USB);
}

#[test]
fn u_parse_serial_keeps_its_case_and_inner_characters() {
    let mut input = fields();
    input.serial = Some("  0025_38b5_11A4_a3C3.  ");
    let parsed = parse_device_descriptor(&descriptor(&input)).expect("parse");
    assert_eq!(parsed.serial.as_deref(), Some("0025_38b5_11A4_a3C3."));
}

#[test]
fn u_parse_absent_string_offsets_are_none_not_empty() {
    let mut input = fields();
    input.vendor = None;
    input.serial = None;
    let parsed = parse_device_descriptor(&descriptor(&input)).expect("parse");
    assert_eq!(parsed.vendor, None);
    assert_eq!(parsed.serial, None);
    assert!(parsed.product.is_some());
}

#[test]
fn u_parse_model_joins_vendor_and_product() {
    let both = parse_device_descriptor(&descriptor(&Fields {
        vendor: Some("Msft"),
        product: Some("Virtual Disk"),
        ..fields()
    }))
    .expect("parse");
    assert_eq!(both.model().as_deref(), Some("Msft Virtual Disk"));
    let product_only = parse_device_descriptor(&descriptor(&Fields {
        vendor: Some("   "),
        product: Some("WDC WD10"),
        ..fields()
    }))
    .expect("parse");
    assert_eq!(product_only.model().as_deref(), Some("WDC WD10"));
    let vendor_only = parse_device_descriptor(&descriptor(&Fields {
        vendor: Some("ACME"),
        product: None,
        ..fields()
    }))
    .expect("parse");
    assert_eq!(vendor_only.model().as_deref(), Some("ACME"));
    let neither = parse_device_descriptor(&descriptor(&Fields {
        vendor: None,
        product: Some(""),
        ..fields()
    }))
    .expect("parse");
    assert_eq!(neither.model(), None);
}

#[test]
fn u_parse_descriptor_shorter_than_the_header_is_an_error() {
    let full = descriptor(&fields());
    for len in 0..DESCRIPTOR_SIZE {
        assert!(matches!(
            parse_device_descriptor(&full[..len]),
            Err(ParseError::TooShort { .. })
        ));
    }
}

#[test]
fn u_parse_descriptor_size_field_must_fit_the_buffer_and_the_header() {
    let mut small = descriptor(&fields());
    put_u32(
        &mut small,
        DESCRIPTOR_OFFSET_SIZE,
        (DESCRIPTOR_SIZE - 1) as u32,
    );
    assert!(matches!(
        parse_device_descriptor(&small),
        Err(ParseError::Invalid { .. })
    ));
    let mut large = descriptor(&fields());
    let len = large.len() as u32;
    put_u32(&mut large, DESCRIPTOR_OFFSET_SIZE, len + 1);
    assert!(matches!(
        parse_device_descriptor(&large),
        Err(ParseError::Invalid { .. })
    ));
}

#[test]
fn u_parse_string_offset_at_or_past_the_declared_size_is_an_error() {
    let base = descriptor(&fields());
    let size = base.len();
    for offset in [size as u32, size as u32 + 1, u32::MAX] {
        let mut broken = base.clone();
        put_u32(&mut broken, DESCRIPTOR_OFFSET_SERIAL, offset);
        assert!(matches!(
            parse_device_descriptor(&broken),
            Err(ParseError::OutOfBounds { .. })
        ));
    }
}

#[test]
fn u_parse_unterminated_string_is_an_error_and_never_reads_past_the_declared_size() {
    let mut buffer = descriptor(&fields());
    let declared = buffer.len();
    buffer.extend_from_slice(b"TRAILING\0");
    let last = declared - 1;
    buffer[last] = b'X';
    assert!(matches!(
        parse_device_descriptor(&buffer),
        Err(ParseError::Unterminated { .. })
    ));
}

#[test]
fn u_parse_non_text_string_is_an_error() {
    let mut buffer = descriptor(&fields());
    let serial_offset = u32::from_le_bytes([
        buffer[DESCRIPTOR_OFFSET_SERIAL],
        buffer[DESCRIPTOR_OFFSET_SERIAL + 1],
        buffer[DESCRIPTOR_OFFSET_SERIAL + 2],
        buffer[DESCRIPTOR_OFFSET_SERIAL + 3],
    ]) as usize;
    buffer[serial_offset] = 0xFF;
    assert!(matches!(
        parse_device_descriptor(&buffer),
        Err(ParseError::NotText { .. })
    ));
}

#[test]
fn u_parse_geometry_reads_sector_size_and_disk_size() {
    let parsed = parse_geometry(&geometry(4096, 1_000_204_886_016)).expect("parse");
    assert_eq!(parsed.bytes_per_sector, 4096);
    assert_eq!(parsed.disk_size, 1_000_204_886_016);
}

#[test]
fn u_parse_geometry_refuses_zero_sector_size_negative_size_and_short_buffers() {
    assert!(matches!(
        parse_geometry(&geometry(0, 512)),
        Err(ParseError::Invalid { .. })
    ));
    assert!(matches!(
        parse_geometry(&geometry(512, -1)),
        Err(ParseError::Invalid { .. })
    ));
    let full = geometry(512, 1024);
    assert!(matches!(
        parse_geometry(&full[..GEOMETRY_END - 1]),
        Err(ParseError::TooShort { .. })
    ));
    assert!(parse_geometry(&full[..GEOMETRY_END]).is_ok());
}

#[test]
fn u_parse_length_info_reads_the_length_and_refuses_bad_input() {
    assert_eq!(parse_length_info(&512_000i64.to_le_bytes()), Ok(512_000));
    assert!(parse_length_info(&(-1i64).to_le_bytes()).is_err());
    assert!(parse_length_info(&[0u8; LENGTH_INFO_SIZE - 1]).is_err());
}

#[test]
fn u_parse_partition_style_maps_the_three_known_values() {
    assert_eq!(parse_partition_style(0), Ok(PartitionStyle::Mbr));
    assert_eq!(parse_partition_style(1), Ok(PartitionStyle::Gpt));
    assert_eq!(parse_partition_style(2), Ok(PartitionStyle::Unknown));
    assert!(parse_partition_style(3).is_err());
    assert!(parse_partition_style(u32::MAX).is_err());
}

#[test]
fn u_parse_disk_partition_style_needs_a_whole_entry() {
    let mut buffer = vec![0u8; PARTITION_ENTRY_SIZE];
    put_u32(&mut buffer, ENTRY_OFFSET_STYLE, STYLE_GPT);
    assert_eq!(parse_disk_partition_style(&buffer), Ok(PartitionStyle::Gpt));
    assert!(matches!(
        parse_disk_partition_style(&buffer[..PARTITION_ENTRY_SIZE - 1]),
        Err(ParseError::TooShort { .. })
    ));
}

#[test]
fn u_parse_layout_reads_gpt_entries_in_order() {
    let buffer = layout(
        STYLE_GPT,
        &[
            gpt(1_048_576, 104_857_600, 1, &ESP_TYPE),
            gpt(105_906_176, 1_000_000_000, 2, &BASIC_DATA_TYPE),
        ],
    );
    let parsed = parse_drive_layout(&buffer).expect("parse");
    assert_eq!(parsed.style, PartitionStyle::Gpt);
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(parsed.entries[0].starting_offset, 1_048_576);
    assert_eq!(parsed.entries[0].length, 104_857_600);
    assert_eq!(parsed.entries[0].number, 1);
    assert_eq!(
        parsed.entries[0].kind,
        EntryKind::Gpt {
            type_guid: ESP_TYPE,
            id: Guid::from_bytes([7u8; 16])
        }
    );
    assert_eq!(parsed.entries[1].number, 2);
    assert!(!layout_is_dynamic(&parsed));
}

#[test]
fn u_parse_layout_detects_ldm_on_gpt_and_on_mbr() {
    for kind in [LDM_METADATA_TYPE, LDM_DATA_TYPE] {
        let parsed = parse_drive_layout(&layout(
            STYLE_GPT,
            &[gpt(0, 1, 1, &BASIC_DATA_TYPE), gpt(1, 1, 2, &kind)],
        ))
        .expect("parse");
        assert!(layout_is_dynamic(&parsed));
    }
    let mbr = |type_byte: u8| entry(STYLE_MBR, 0, 1, 1, &[type_byte], &[0u8; 16]);
    let dynamic =
        parse_drive_layout(&layout(STYLE_MBR, &[mbr(0x07), mbr(MBR_TYPE_LDM)])).expect("parse");
    assert_eq!(dynamic.style, PartitionStyle::Mbr);
    assert!(layout_is_dynamic(&dynamic));
    let basic =
        parse_drive_layout(&layout(STYLE_MBR, &[mbr(0x07), mbr(0x0C), mbr(0x00)])).expect("parse");
    assert!(!layout_is_dynamic(&basic));
}

#[test]
fn u_parse_ldm_constants_equal_the_published_canonical_guids() {
    assert_eq!(
        Guid::parse("5808C8AA-7E8F-42E0-85D2-E1E90434CFB3").expect("guid"),
        LDM_METADATA_TYPE
    );
    assert_eq!(
        Guid::parse("AF9B60A0-1431-4F62-BC68-3311714A69AD").expect("guid"),
        LDM_DATA_TYPE
    );
}

#[test]
fn u_parse_raw_layout_with_no_entries_is_not_dynamic() {
    let parsed = parse_drive_layout(&layout(STYLE_RAW, &[])).expect("parse");
    assert_eq!(parsed.style, PartitionStyle::Unknown);
    assert!(parsed.entries.is_empty());
    assert!(!layout_is_dynamic(&parsed));
}

#[test]
fn u_parse_layout_count_beyond_the_buffer_is_an_error() {
    let mut buffer = layout(STYLE_GPT, &[gpt(0, 1, 1, &ESP_TYPE)]);
    put_u32(&mut buffer, LAYOUT_OFFSET_COUNT, 2);
    assert!(matches!(
        parse_drive_layout(&buffer),
        Err(ParseError::TooShort { .. })
    ));
}

#[test]
fn u_parse_layout_truncated_by_one_byte_is_an_error() {
    let buffer = layout(STYLE_GPT, &[gpt(0, 1, 1, &ESP_TYPE)]);
    assert!(parse_drive_layout(&buffer).is_ok());
    assert!(parse_drive_layout(&buffer[..buffer.len() - 1]).is_err());
    assert!(parse_drive_layout(&buffer[..LAYOUT_OFFSET_ENTRIES - 1]).is_err());
}

#[test]
fn u_parse_layout_absurd_partition_count_is_an_error() {
    let mut buffer = layout(STYLE_GPT, &[]);
    put_u32(
        &mut buffer,
        LAYOUT_OFFSET_COUNT,
        LAYOUT_MAX_PARTITIONS as u32 + 1,
    );
    assert!(matches!(
        parse_drive_layout(&buffer),
        Err(ParseError::Invalid { .. })
    ));
}

#[test]
fn u_parse_layout_negative_offsets_and_unknown_styles_are_errors() {
    let negative = entry(STYLE_GPT, -1, 1, 1, &ESP_TYPE.0, &[0u8; 16]);
    assert!(parse_drive_layout(&layout(STYLE_GPT, &[negative])).is_err());
    let unknown = entry(9, 0, 1, 1, &[0u8; 16], &[0u8; 16]);
    assert!(parse_drive_layout(&layout(STYLE_GPT, &[unknown])).is_err());
    assert!(parse_drive_layout(&layout(9, &[])).is_err());
}

#[test]
fn u_parse_bus_types_map_to_the_core_enum() {
    assert_eq!(bus_type_from_raw(BUS_NVME), BusType::Nvme);
    for raw in [BUS_SATA, BUS_ATA, BUS_ATAPI] {
        assert_eq!(bus_type_from_raw(raw), BusType::Sata);
    }
    assert_eq!(bus_type_from_raw(BUS_USB), BusType::Usb);
    assert_eq!(bus_type_from_raw(BUS_RAID), BusType::Raid);
    for raw in [BUS_VIRTUAL, BUS_FILE_BACKED_VIRTUAL] {
        assert_eq!(bus_type_from_raw(raw), BusType::Virtual);
    }
    for raw in [0u32, 1, 9, 10, BUS_SPACES, 18, 19, 20, u32::MAX] {
        assert_eq!(bus_type_from_raw(raw), BusType::Other);
    }
    assert!(bus_is_storage_spaces(BUS_SPACES));
    assert!(!bus_is_storage_spaces(BUS_SATA));
}

#[test]
fn u_parse_predict_failure_reads_the_flag_and_needs_the_whole_buffer() {
    let mut buffer = vec![0u8; PREDICT_FAILURE_SIZE];
    assert_eq!(parse_predict_failure(&buffer), Ok(false));
    put_u32(&mut buffer, 0, 1);
    assert_eq!(parse_predict_failure(&buffer), Ok(true));
    assert!(parse_predict_failure(&buffer[..PREDICT_FAILURE_SIZE - 1]).is_err());
}

#[test]
fn u_parse_error_messages_are_exact() {
    assert_eq!(
        ParseError::TooShort {
            what: "drive geometry",
            needed: 32,
            have: 8
        }
        .to_string(),
        "drive geometry: buffer of 8 bytes, 32 needed"
    );
    assert_eq!(
        ParseError::Unterminated {
            what: "serial number"
        }
        .to_string(),
        "serial number: string is not terminated"
    );
    assert_eq!(
        ParseError::Invalid {
            what: "bytes per sector",
            value: 0
        }
        .to_string(),
        "bytes per sector: invalid value 0"
    );
}

#[test]
fn u_parse_smart_unsupported_codes_are_exactly_invalid_function_and_not_supported() {
    assert!(smart_report_unsupported(1));
    assert!(smart_report_unsupported(50));
    for code in [0u32, 2, 5, 19, 49, 51, 1117, u32::MAX] {
        assert!(!smart_report_unsupported(code), "{code}");
    }
}

#[test]
fn u_parse_storage_spaces_constant_equals_the_published_canonical_guid() {
    assert_eq!(
        Guid::parse("E75CAF8F-F680-4CEE-AFA3-B001E56EFC2D").expect("guid"),
        STORAGE_SPACES_PARTITION_TYPE
    );
}

#[test]
fn u_parse_layout_detects_a_storage_spaces_member_only_on_gpt_with_that_type() {
    let member = parse_drive_layout(&layout(
        STYLE_GPT,
        &[
            gpt(0, 1, 1, &BASIC_DATA_TYPE),
            gpt(1, 1, 2, &STORAGE_SPACES_PARTITION_TYPE),
        ],
    ))
    .expect("parse");
    assert!(layout_has_storage_spaces_member(&member));
    let plain = parse_drive_layout(&layout(
        STYLE_GPT,
        &[gpt(0, 1, 1, &BASIC_DATA_TYPE), gpt(1, 1, 2, &ESP_TYPE)],
    ))
    .expect("parse");
    assert!(!layout_has_storage_spaces_member(&plain));
    let ldm =
        parse_drive_layout(&layout(STYLE_GPT, &[gpt(0, 1, 1, &LDM_DATA_TYPE)])).expect("parse");
    assert!(!layout_has_storage_spaces_member(&ldm));
    let mbr = parse_drive_layout(&layout(
        STYLE_MBR,
        &[entry(STYLE_MBR, 0, 1, 1, &[0x07], &[0u8; 16])],
    ))
    .expect("parse");
    assert!(!layout_has_storage_spaces_member(&mbr));
}

#[test]
fn u_parse_bitlocker_signature_is_read_at_byte_three() {
    let mut sector = vec![0u8; 512];
    sector[3..11].copy_from_slice(b"-FVE-FS-");
    assert_eq!(sector_is_bitlocker(&sector), Ok(true));
    let mut ntfs = vec![0u8; 512];
    ntfs[3..11].copy_from_slice(b"NTFS    ");
    assert_eq!(sector_is_bitlocker(&ntfs), Ok(false));
    assert_eq!(BITLOCKER_SIGNATURE_OFFSET, 3);
    assert_eq!(&BITLOCKER_SIGNATURE, b"-FVE-FS-");
}

#[test]
fn u_parse_bitlocker_signature_one_byte_off_either_side_is_not_encrypted() {
    let mut early = vec![0u8; 512];
    early[2..10].copy_from_slice(b"-FVE-FS-");
    assert_eq!(sector_is_bitlocker(&early), Ok(false));
    let mut late = vec![0u8; 512];
    late[4..12].copy_from_slice(b"-FVE-FS-");
    assert_eq!(sector_is_bitlocker(&late), Ok(false));
    let mut changed = vec![0u8; 512];
    changed[3..11].copy_from_slice(b"-FVE-FS.");
    assert_eq!(sector_is_bitlocker(&changed), Ok(false));
}

#[test]
fn u_parse_bitlocker_signature_needs_eleven_bytes_and_a_short_sector_is_an_error() {
    let mut exact = vec![0u8; 11];
    exact[3..11].copy_from_slice(b"-FVE-FS-");
    assert_eq!(sector_is_bitlocker(&exact), Ok(true));
    for len in [0usize, 1, 3, 10] {
        assert_eq!(
            sector_is_bitlocker(&vec![0u8; len]),
            Err(ParseError::TooShort {
                what: "volume boot sector",
                needed: 11,
                have: len,
            })
        );
    }
}

fn extents_buffer(count_field: u32, extents: &[(u32, i64, i64)]) -> Vec<u8> {
    let mut buffer = Vec::new();
    buffer.extend_from_slice(&count_field.to_le_bytes());
    buffer.extend_from_slice(&[0u8; 4]);
    for (disk, start, length) in extents {
        buffer.extend_from_slice(&disk.to_le_bytes());
        buffer.extend_from_slice(&[0u8; 4]);
        buffer.extend_from_slice(&start.to_le_bytes());
        buffer.extend_from_slice(&length.to_le_bytes());
    }
    buffer
}

#[test]
fn u_parse_volume_extents_reads_every_extent_in_order() {
    let buffer = extents_buffer(2, &[(3, 1_048_576, 4_194_304), (9, 512, 1024)]);
    assert_eq!(
        parse_volume_extents(&buffer),
        Ok(vec![
            VolumeExtent {
                disk_number: 3,
                offset_bytes: 1_048_576,
                len_bytes: 4_194_304
            },
            VolumeExtent {
                disk_number: 9,
                offset_bytes: 512,
                len_bytes: 1024
            },
        ])
    );
}

#[test]
fn u_parse_volume_extents_zero_extents_is_an_empty_list() {
    assert_eq!(
        parse_volume_extents(&extents_buffer(0, &[])),
        Ok(Vec::new())
    );
}

#[test]
fn u_parse_volume_extents_a_count_larger_than_the_buffer_is_an_error() {
    let buffer = extents_buffer(2, &[(0, 0, 1)]);
    assert_eq!(
        parse_volume_extents(&buffer),
        Err(ParseError::TooShort {
            what: "volume extents",
            needed: 8 + 2 * 24,
            have: 8 + 24
        })
    );
    assert!(matches!(
        parse_volume_extents(&extents_buffer(u32::MAX, &[])),
        Err(ParseError::TooShort { .. }) | Err(ParseError::Invalid { .. })
    ));
}

#[test]
fn u_parse_volume_extents_a_buffer_one_byte_short_names_the_exact_shortfall() {
    let mut buffer = extents_buffer(1, &[(0, 0, 1)]);
    buffer.pop();
    assert_eq!(
        parse_volume_extents(&buffer),
        Err(ParseError::TooShort {
            what: "volume extents",
            needed: 32,
            have: 31
        })
    );
}

#[test]
fn u_parse_volume_extents_a_buffer_shorter_than_the_count_field_is_an_error() {
    for len in 0..4usize {
        assert!(parse_volume_extents(&vec![0u8; len]).is_err(), "len {len}");
    }
}

#[test]
fn u_parse_volume_extents_negative_offsets_and_lengths_are_errors() {
    assert!(parse_volume_extents(&extents_buffer(1, &[(0, -1, 10)])).is_err());
    assert!(parse_volume_extents(&extents_buffer(1, &[(0, 10, -1)])).is_err());
}

#[test]
fn u_parse_volume_extents_extra_bytes_after_the_last_extent_are_ignored() {
    let mut buffer = extents_buffer(1, &[(4, 8, 16)]);
    buffer.extend_from_slice(&[0xEEu8; 40]);
    let extents = parse_volume_extents(&buffer).expect("parse");
    assert_eq!(extents.len(), 1);
    assert_eq!(extents[0].disk_number, 4);
}

#[test]
fn u_parse_volume_extent_layout_constants_are_the_documented_offsets() {
    assert_eq!(VOLUME_DISK_EXTENTS_HEADER_BYTES, 8);
    assert_eq!(DISK_EXTENT_BYTES, 24);
    assert_eq!(DISK_EXTENT_START_OFFSET, 8);
    assert_eq!(DISK_EXTENT_LENGTH_OFFSET, 16);
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[test]
fn u_parse_multi_sz_reads_each_string_up_to_the_empty_terminator() {
    let mut buffer = wide(r"C:\");
    buffer.push(0);
    buffer.extend(wide(r"D:\mount\"));
    buffer.push(0);
    buffer.push(0);
    assert_eq!(
        parse_multi_sz(&buffer),
        Ok(vec![r"C:\".to_string(), r"D:\mount\".to_string()])
    );
}

#[test]
fn u_parse_multi_sz_an_empty_list_has_no_strings() {
    assert_eq!(parse_multi_sz(&[0, 0]), Ok(Vec::new()));
    assert_eq!(parse_multi_sz(&[0]), Ok(Vec::new()));
}

#[test]
fn u_parse_multi_sz_without_the_final_empty_string_is_an_error() {
    let mut one_terminator = wide(r"C:\");
    one_terminator.push(0);
    assert_eq!(
        parse_multi_sz(&one_terminator),
        Err(ParseError::Unterminated {
            what: "multi string"
        })
    );
    assert_eq!(
        parse_multi_sz(&wide("abc")),
        Err(ParseError::Unterminated {
            what: "multi string"
        })
    );
    assert_eq!(
        parse_multi_sz(&[]),
        Err(ParseError::Unterminated {
            what: "multi string"
        })
    );
}

#[test]
fn u_parse_multi_sz_ignores_anything_after_the_terminator() {
    let mut buffer = wide("a");
    buffer.extend([0, 0, 0x41, 0x42]);
    assert_eq!(parse_multi_sz(&buffer), Ok(vec!["a".to_string()]));
}

#[test]
fn u_parse_multi_sz_an_unpaired_surrogate_is_not_text() {
    assert_eq!(
        parse_multi_sz(&[0xD800, 0, 0]),
        Err(ParseError::NotText {
            what: "multi string"
        })
    );
}

#[test]
fn u_parse_wide_until_nul_stops_at_the_first_nul() {
    let mut buffer = wide("NTFS");
    buffer.extend([0, 0x41, 0x41]);
    assert_eq!(wide_until_nul(&buffer, "fs"), Ok("NTFS".to_string()));
    assert_eq!(wide_until_nul(&[0], "fs"), Ok(String::new()));
}

#[test]
fn u_parse_wide_until_nul_without_a_nul_is_an_error() {
    assert_eq!(
        wide_until_nul(&wide("NTFS"), "fs"),
        Err(ParseError::Unterminated { what: "fs" })
    );
    assert_eq!(
        wide_until_nul(&[0xD800, 0], "fs"),
        Err(ParseError::NotText { what: "fs" })
    );
}

#[test]
fn u_parse_wide_returned_takes_exactly_the_returned_count() {
    let mut buffer = wide(r"C:\Windows\System32");
    let count = buffer.len() as u32;
    buffer.extend(std::iter::repeat(0x41).take(20));
    assert_eq!(
        wide_returned(&buffer, count, "dir"),
        Ok(r"C:\Windows\System32".to_string())
    );
}

#[test]
fn u_parse_wide_returned_zero_and_too_small_buffers_are_errors() {
    let buffer = vec![0u16; 8];
    assert_eq!(
        wide_returned(&buffer, 0, "dir"),
        Err(ParseError::Invalid {
            what: "dir",
            value: 0
        })
    );
    assert_eq!(
        wide_returned(&buffer, 8, "dir"),
        Err(ParseError::TooShort {
            what: "dir",
            needed: 9,
            have: 8
        })
    );
    assert_eq!(
        wide_returned(&buffer, 300, "dir"),
        Err(ParseError::TooShort {
            what: "dir",
            needed: 301,
            have: 8
        })
    );
    assert!(wide_returned(&[0x43u16; 8], 7, "dir").is_ok());
}

#[test]
fn u_parse_drive_root_keeps_the_letter_and_the_first_separator_only() {
    assert_eq!(drive_root(r"C:\Windows\System32"), Ok(r"C:\".to_string()));
    assert_eq!(drive_root(r"d:\"), Ok(r"d:\".to_string()));
    assert_eq!(drive_root(r"Z:\a"), Ok(r"Z:\".to_string()));
}

#[test]
fn u_parse_drive_root_refuses_anything_that_is_not_a_drive_letter_path() {
    for path in [
        "",
        "C",
        "C:",
        "C:Windows",
        r"\\server\share\x",
        r"\\?\C:\Windows",
        r"1:\x",
        "C/Windows",
        "C:/Windows",
    ] {
        assert!(drive_root(path).is_err(), "{path}");
    }
}

#[test]
fn u_parse_any_nonzero_removable_or_predict_failure_byte_counts_as_set() {
    let mut raw = descriptor(&fields());
    raw[DESCRIPTOR_OFFSET_REMOVABLE] = 2;
    assert!(parse_device_descriptor(&raw).expect("parse").removable);
    let mut buffer = vec![0u8; PREDICT_FAILURE_SIZE];
    put_u32(&mut buffer, 0, 2);
    assert_eq!(parse_predict_failure(&buffer), Ok(true));
}

#[test]
fn u_parse_layout_accepts_exactly_the_largest_partition_count() {
    let entries = vec![entry(STYLE_RAW, 0, 1, 1, &[0u8; 16], &[0u8; 16]); LAYOUT_MAX_PARTITIONS];
    let parsed = parse_drive_layout(&layout(STYLE_GPT, &entries)).expect("parse");
    assert_eq!(parsed.entries.len(), LAYOUT_MAX_PARTITIONS);
}

#[test]
fn u_parse_layout_entry_number_is_read_at_byte_24() {
    let mut raw = entry(STYLE_RAW, 0, 1, 0, &[0u8; 16], &[0u8; 16]);
    raw[24..28].copy_from_slice(&7u32.to_le_bytes());
    let parsed = parse_drive_layout(&layout(STYLE_GPT, &[raw])).expect("parse");
    assert_eq!(parsed.entries[0].number, 7);
}

#[test]
fn u_snap_tail_01_a_read_is_split_where_the_snapshot_data_ends() {
    assert_eq!(graft_winf::align::head_length(0, 4096, 8192), 4096);
    assert_eq!(graft_winf::align::head_length(4096, 4096, 8192), 4096);
    assert_eq!(graft_winf::align::head_length(4096, 8192, 8192), 4096);
    assert_eq!(graft_winf::align::head_length(8192, 4096, 8192), 0);
    assert_eq!(graft_winf::align::head_length(12288, 4096, 8192), 0);
}

#[test]
fn u_snap_tail_02_the_ntfs_data_ends_after_the_last_whole_cluster() {
    use graft_winf::parse::{
        parse_ntfs_data_end, NTFS_DATA_BYTES_PER_CLUSTER, NTFS_DATA_TOTAL_CLUSTERS,
    };
    let data = |clusters: i64, cluster: u32| {
        let mut buffer = vec![0u8; 96];
        buffer[NTFS_DATA_TOTAL_CLUSTERS..NTFS_DATA_TOTAL_CLUSTERS + 8]
            .copy_from_slice(&clusters.to_le_bytes());
        buffer[NTFS_DATA_BYTES_PER_CLUSTER..NTFS_DATA_BYTES_PER_CLUSTER + 4]
            .copy_from_slice(&cluster.to_le_bytes());
        buffer
    };
    assert_eq!(parse_ntfs_data_end(&data(179_199, 4096)), Ok(733_999_104));
    for (clusters, cluster) in [(0, 4096), (10, 0), (-1, 4096), (i64::MAX, 4096)] {
        assert!(
            parse_ntfs_data_end(&data(clusters, cluster)).is_err(),
            "{clusters} {cluster}"
        );
    }
    assert!(parse_ntfs_data_end(&[0u8; 20]).is_err());
}
