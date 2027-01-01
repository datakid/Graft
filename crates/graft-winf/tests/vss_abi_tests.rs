use graft_winf::vss_abi::*;
use std::mem::{offset_of, size_of};
use std::time::{Duration, Instant};

const DOC: &str = include_str!("../../../docs/WINF-VSS-ABI.md");

fn snake(name: &str) -> String {
    let mut out = String::new();
    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

fn doc_slots(interface: &str) -> Vec<(usize, String)> {
    let start = format!("SLOTS {interface}\n");
    let begin = DOC.find(&start).expect("slot block in the doc") + start.len();
    let block = &DOC[begin..];
    let block = &block[..block.find("\nEND").expect("END marker")];
    block
        .lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let slot = cells.get(1)?.parse::<usize>().ok()?;
            Some((slot, cells.get(2)?.to_string()))
        })
        .collect()
}

fn check_table(interface: &str, table: &[(&str, usize)]) -> usize {
    let rows = doc_slots(interface);
    assert_eq!(rows.len(), table.len(), "{interface} slot count");
    for (position, (slot, name)) in rows.iter().enumerate() {
        assert_eq!(*slot, position, "{interface} slot number order");
        assert_eq!(snake(name), table[position].0, "{interface} slot {slot}");
        assert_eq!(
            table[position].1 / size_of::<usize>(),
            *slot,
            "{interface} offset of {name}"
        );
        assert_eq!(
            table[position].1 % size_of::<usize>(),
            0,
            "{interface} {name}"
        );
    }
    rows.len()
}

#[test]
fn u_vss_abi_slots_match_the_doc_tables() {
    assert_eq!(
        check_table("IVssBackupComponents", BACKUP_COMPONENTS_SLOTS),
        51
    );
    assert_eq!(check_table("IVssAsync", ASYNC_SLOTS), 6);
}

#[test]
fn u_vss_abi_the_vtables_have_exactly_the_documented_sizes() {
    assert_eq!(
        size_of::<IVssBackupComponentsVtbl>(),
        51 * size_of::<usize>()
    );
    assert_eq!(size_of::<IVssAsyncVtbl>(), 6 * size_of::<usize>());
}

#[test]
fn u_vss_abi_the_methods_the_job_calls_sit_at_the_documented_slots() {
    let slot = |name: &str| {
        BACKUP_COMPONENTS_SLOTS
            .iter()
            .position(|(field, _)| *field == name)
            .expect(name)
    };
    assert_eq!(slot("initialize_for_backup"), 5);
    assert_eq!(slot("set_backup_state"), 6);
    assert_eq!(slot("gather_writer_metadata"), 9);
    assert_eq!(slot("prepare_for_backup"), 14);
    assert_eq!(slot("abort_backup"), 15);
    assert_eq!(slot("gather_writer_status"), 16);
    assert_eq!(slot("get_writer_status_count"), 17);
    assert_eq!(slot("free_writer_status"), 18);
    assert_eq!(slot("get_writer_status"), 19);
    assert_eq!(slot("backup_complete"), 27);
    assert_eq!(slot("set_context"), 35);
    assert_eq!(slot("start_snapshot_set"), 36);
    assert_eq!(slot("add_to_snapshot_set"), 37);
    assert_eq!(slot("do_snapshot_set"), 38);
    assert_eq!(slot("delete_snapshots"), 39);
    assert_eq!(slot("get_snapshot_properties"), 42);
    let async_slot = |name: &str| {
        ASYNC_SLOTS
            .iter()
            .position(|(field, _)| *field == name)
            .expect(name)
    };
    assert_eq!(async_slot("cancel"), 3);
    assert_eq!(async_slot("wait"), 4);
    assert_eq!(async_slot("query_status"), 5);
}

#[cfg(target_pointer_width = "64")]
#[test]
fn u_vss_abi_snapshot_prop_layout() {
    assert_eq!(size_of::<VssGuid>(), 16);
    assert_eq!(size_of::<VssSnapshotProp>(), 128);
    assert_eq!(offset_of!(VssSnapshotProp, snapshot_id), 0);
    assert_eq!(offset_of!(VssSnapshotProp, snapshot_set_id), 16);
    assert_eq!(offset_of!(VssSnapshotProp, snapshots_count), 32);
    assert_eq!(offset_of!(VssSnapshotProp, snapshot_device_object), 40);
    assert_eq!(offset_of!(VssSnapshotProp, original_volume_name), 48);
    assert_eq!(offset_of!(VssSnapshotProp, originating_machine), 56);
    assert_eq!(offset_of!(VssSnapshotProp, service_machine), 64);
    assert_eq!(offset_of!(VssSnapshotProp, exposed_name), 72);
    assert_eq!(offset_of!(VssSnapshotProp, exposed_path), 80);
    assert_eq!(offset_of!(VssSnapshotProp, provider_id), 88);
    assert_eq!(offset_of!(VssSnapshotProp, snapshot_attributes), 104);
    assert_eq!(offset_of!(VssSnapshotProp, creation_timestamp), 112);
    assert_eq!(offset_of!(VssSnapshotProp, status), 120);
}

#[test]
fn u_vss_abi_constants_match_the_doc_table() {
    assert_eq!(VSS_CTX_BACKUP, 0);
    assert_eq!(VSS_BT_COPY, 5);
    assert_eq!(VSS_OBJECT_SNAPSHOT_SET, 2);
    assert_eq!(VSS_OBJECT_SNAPSHOT, 3);
    assert_eq!(VSS_WS_STABLE, 1);
    assert_eq!(VSS_WS_FAILED_AT_IDENTIFY, 6);
    assert_eq!(VSS_WS_FAILED_AT_BACKUPSHUTDOWN, 15);
    assert_eq!(VSS_WS_COUNT, 16);
    assert_eq!(VSS_S_ASYNC_PENDING, 0x0004_2309);
    assert_eq!(VSS_S_ASYNC_FINISHED, 0x0004_230A);
    assert_eq!(VSS_S_ASYNC_CANCELLED, 0x0004_230B);
}

#[test]
fn u_vss_writer_state_failed_range() {
    assert_eq!(writer_verdict(5), WriterVerdict::NotFailed);
    assert_eq!(writer_verdict(6), WriterVerdict::Failed);
    assert_eq!(writer_verdict(10), WriterVerdict::Failed);
    assert_eq!(writer_verdict(15), WriterVerdict::Failed);
    assert_eq!(writer_verdict(16), WriterVerdict::Invalid);
}

#[test]
fn u_vss_writer_state_healthy_and_out_of_range_values() {
    for state in 0..=5 {
        assert_eq!(writer_verdict(state), WriterVerdict::NotFailed, "{state}");
    }
    for state in [-1, 17, 100, i32::MAX, i32::MIN] {
        assert_eq!(writer_verdict(state), WriterVerdict::Invalid, "{state}");
    }
}

#[test]
fn u_vss_async_outcome_pending_before_the_deadline() {
    assert_eq!(
        async_outcome(0, VSS_S_ASYNC_PENDING, false),
        AsyncOutcome::Pending
    );
}

#[test]
fn u_vss_async_outcome_finished() {
    assert_eq!(
        async_outcome(0, VSS_S_ASYNC_FINISHED, false),
        AsyncOutcome::Finished
    );
    assert_eq!(
        async_outcome(0, VSS_S_ASYNC_FINISHED, true),
        AsyncOutcome::Finished
    );
}

#[test]
fn u_vss_async_outcome_cancelled() {
    assert_eq!(
        async_outcome(0, VSS_S_ASYNC_CANCELLED, false),
        AsyncOutcome::Cancelled
    );
}

#[test]
fn u_vss_async_outcome_failed_status_keeps_the_hresult() {
    let status = 0x8004_230Fu32 as i32;
    assert_eq!(
        async_outcome(0, status, false),
        AsyncOutcome::Failed(status)
    );
    assert_eq!(async_outcome(0, 0, false), AsyncOutcome::Failed(0));
}

#[test]
fn u_vss_async_outcome_failed_query_wins_over_any_status() {
    assert_eq!(
        async_outcome(-1, VSS_S_ASYNC_FINISHED, false),
        AsyncOutcome::Failed(-1)
    );
    assert_eq!(
        async_outcome(i32::MIN, VSS_S_ASYNC_PENDING, true),
        AsyncOutcome::Failed(i32::MIN)
    );
    assert_eq!(
        async_outcome(1, VSS_S_ASYNC_FINISHED, false),
        AsyncOutcome::Finished
    );
    let query = 0x8004_2308u32 as i32;
    assert_eq!(
        async_outcome(query, VSS_S_ASYNC_FINISHED, false),
        AsyncOutcome::Failed(query)
    );
}

#[test]
fn u_vss_async_outcome_timeout_only_while_pending() {
    assert_eq!(
        async_outcome(0, VSS_S_ASYNC_PENDING, true),
        AsyncOutcome::TimedOut
    );
}

#[test]
fn u_vss_async_outcome_a_failed_status_past_the_deadline_is_failed_not_timed_out() {
    let status = 0x8004_230Fu32 as i32;
    assert_eq!(async_outcome(0, status, true), AsyncOutcome::Failed(status));
}

#[test]
fn u_vss_guid_text_round_trips_and_uses_braced_upper_case() {
    let guid = VssGuid {
        data1: 0x1234_ABCD,
        data2: 0x0F0E,
        data3: 0x0D0C,
        data4: [1, 2, 3, 4, 5, 6, 7, 0xFF],
    };
    let text = guid.to_braced();
    assert_eq!(text, "{1234ABCD-0F0E-0D0C-0102-0304050607FF}");
    assert_eq!(VssGuid::parse_braced(&text), Some(guid));
}

#[test]
fn u_vss_guid_parse_rejects_malformed_text() {
    for text in [
        "",
        "1234ABCD-0F0E-0D0C-0102-0304050607FF",
        "{1234ABCD-0F0E-0D0C-0102-0304050607F}",
        "{1234ABCD-0F0E-0D0C-0102-0304050607FG}",
        "{1234ABCD0F0E-0D0C-0102-0304050607FF}",
        "{1234ABCD-0F0E-0D0C-0102-0304050607FF-00}",
        "{+234ABCD-0F0E-0D0C-0102-0304050607FF}",
        "{1234ABCD-0F0E-0D0C-0102-0304050607FF",
        "{1234ABCD-0F0E-0D0C-0102-0304050607FF}}",
    ] {
        assert_eq!(VssGuid::parse_braced(text), None, "{text}");
    }
    assert_eq!(
        VssGuid::parse_braced("{00000000-0000-0000-0000-000000000000}"),
        Some(VssGuid::NULL)
    );
}

#[test]
fn u_vss_volume_root_accepts_only_a_drive_root_and_upper_cases_the_letter() {
    assert_eq!(snapshot_volume_root("S:\\"), Some("S:\\".to_string()));
    assert_eq!(snapshot_volume_root("s:\\"), Some("S:\\".to_string()));
}

#[test]
fn u_vss_volume_root_refuses_everything_else() {
    for text in [
        "",
        "S:",
        "S",
        "S:/",
        "S:\\x",
        "\\\\?\\Volume{1}\\",
        "1:\\",
        "::\\",
        "SS:\\",
        "S:\\\\",
    ] {
        assert_eq!(snapshot_volume_root(text), None, "{text}");
    }
}

#[test]
fn u_vss_hresult_text_is_eight_upper_case_hex_digits() {
    assert_eq!(hresult_text(0x8004_230Fu32 as i32), "0x8004230F");
    assert_eq!(hresult_text(0), "0x00000000");
    assert_eq!(hresult_text(-1), "0xFFFFFFFF");
}

#[test]
fn u_vss_volume_device_path_is_the_raw_volume_of_the_drive_letter() {
    assert_eq!(volume_device_path("S:\\"), Some("\\\\.\\S:".to_string()));
    assert_eq!(volume_device_path("s:\\"), Some("\\\\.\\S:".to_string()));
    assert_eq!(volume_device_path("S:"), None);
    assert_eq!(volume_device_path(""), None);
}

#[test]
fn u_vss_a_volume_name_is_a_drive_root_or_a_volume_guid_path() {
    let path = r"\\?\Volume{0a1B2c3d-0000-1111-2222-333344445555}";
    let with_slash = format!(r"{path}\");
    assert_eq!(snapshot_volume_name("s:\\"), Some("S:\\".to_string()));
    assert_eq!(snapshot_volume_name(path), Some(with_slash.clone()));
    assert_eq!(snapshot_volume_name(&with_slash), Some(with_slash.clone()));
    assert_eq!(volume_device_path(&with_slash), Some(path.to_string()));
    for text in [
        "S:",
        r"S:\folder",
        r"\\?\Volume{}\",
        r"\\?\Volume{0a1b2c3d-0000-1111-2222-33334444555}\",
        r"\\?\Volume{0a1b2c3d-0000-1111-2222-33334444555g}\",
        r"\\?\Volume{0a1b2c3d00000-1111-2222-333344445555}\",
        r"\\?\Volume{0a1b2c3d-0000-1111-2222-333344445555}\folder",
        r"\\.\Volume{0a1b2c3d-0000-1111-2222-333344445555}\",
    ] {
        assert_eq!(snapshot_volume_name(text), None, "{text}");
        assert_eq!(volume_device_path(text), None, "{text}");
    }
}

#[test]
fn u_winf_writer_retry_only_the_transient_codes_and_only_three_attempts() {
    let retryable = Some(0x8004_23F3u32 as i32);
    assert!(retries_writer(retryable, 1));
    assert!(retries_writer(retryable, 2));
    assert!(!retries_writer(retryable, 3));
    assert!(!retries_writer(retryable, u32::MAX));
    for other in [0x8004_23F0u32, 0x8004_23F4, 0] {
        assert!(!retries_writer(Some(other as i32), 1), "{other:#x}");
    }
    assert!(!retries_writer(None, 1));
}

#[test]
fn w34_each_step_gets_only_what_is_left_of_the_one_deadline() {
    let started = Instant::now();
    let deadline = Deadline::new(started, Duration::from_secs(300));
    let after = |secs| deadline.left(started + Duration::from_secs(secs));
    assert_eq!(after(0), Duration::from_secs(300));
    assert_eq!(after(200), Duration::from_secs(100));
    assert_eq!(after(299), Duration::from_secs(1));
    assert_eq!(after(300), Duration::ZERO);
    assert_eq!(after(900), Duration::ZERO);
}

#[test]
fn w34_an_overrun_names_the_step_and_the_timeout() {
    let deadline = Deadline::new(Instant::now(), Duration::from_secs(300));
    assert_eq!(
        deadline.overrun("DoSnapshotSet"),
        "DoSnapshotSet did not finish within the 300 s snapshot timeout"
    );
}

#[test]
fn w41_a_writer_timeout_is_retried_within_the_attempts() {
    let failure = Some(0x8004_23F2u32 as i32);
    assert!(retries_writer(failure, 1));
    assert!(retries_writer(failure, 2));
    assert!(!retries_writer(failure, 3));
}

#[test]
fn w41_a_writer_out_of_resources_is_retried_within_the_attempts() {
    let failure = Some(0x8004_23F1u32 as i32);
    assert!(retries_writer(failure, 1));
    assert!(retries_writer(failure, 2));
    assert!(!retries_writer(failure, 3));
}

#[test]
fn w41_a_writer_that_cannot_be_retried_still_refuses() {
    for code in [0x8004_23F0u32, 0x8004_23F4] {
        assert!(!retries_writer(Some(code as i32), 1), "{code:#x}");
    }
}
