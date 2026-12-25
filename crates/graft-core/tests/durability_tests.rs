use graft_core::journal::{Event, Journal, JournalEntry, Phase};
use graft_core::manifest::{digest_bytes, Manifest, SegmentRecord};
use graft_core::progress::{format_bytes, format_duration, Transfer};
use graft_core::verdict::{BootCheck, Mismatch, RunOutcome, Verdict};
use graft_core::GraftError;

fn full_run() -> Journal {
    let mut journal = Journal::new();
    for phase in Phase::ORDERED {
        journal.append(phase, Event::Enter, "");
        journal.append(phase, Event::Exit, "");
    }
    journal
}

#[test]
fn u_res_journal_roundtrip() {
    let journal = full_run();
    let rendered = journal.render();
    let parsed = Journal::parse(&rendered).unwrap();
    assert_eq!(parsed.entries(), journal.entries());
    assert_eq!(parsed.render(), rendered);
}

#[test]
fn u_res_sequence_gap_detected() {
    let text = "0\tPreflight\tenter\t\n2\tPreflight\texit\t\n";
    assert!(matches!(
        Journal::parse(text),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_duplicate_sequence_detected() {
    let text = "0\tPreflight\tenter\t\n0\tPreflight\texit\t\n";
    assert!(matches!(
        Journal::parse(text),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_unknown_phase_detected() {
    let text = "0\tTeleport\tenter\t\n";
    assert!(matches!(
        Journal::parse(text),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_unknown_event_detected() {
    let text = "0\tPreflight\tsneeze\t\n";
    assert!(matches!(
        Journal::parse(text),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_exit_without_enter() {
    let text = "0\tPreflight\texit\t\n";
    let journal = Journal::parse(text).unwrap();
    assert!(matches!(
        journal.state(),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_nested_enter_detected() {
    let text = "0\tPreflight\tenter\t\n1\tPlan\tenter\t\n";
    let journal = Journal::parse(text).unwrap();
    assert!(matches!(
        journal.state(),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_mismatched_exit_detected() {
    let text = "0\tPreflight\tenter\t\n1\tPlan\texit\t\n";
    let journal = Journal::parse(text).unwrap();
    assert!(matches!(
        journal.state(),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_out_of_order_phase_entered() {
    let text = "0\tPreflight\tenter\t\n1\tPreflight\texit\t\n2\tCopy\tenter\t\n";
    let journal = Journal::parse(text).unwrap();
    assert!(matches!(
        journal.state(),
        Err(GraftError::JournalCorrupt(_))
    ));
}

#[test]
fn u_res_complete_run_state() {
    let state = full_run().state().unwrap();
    assert!(state.complete);
    assert_eq!(state.interrupted_phase, None);
    assert_eq!(state.last_completed_phase, Phase::Done);
    assert!(!state.resume_allowed);
}

#[test]
fn u_res_interrupted_copy_is_resumable() {
    let mut journal = Journal::new();
    for phase in [
        Phase::Preflight,
        Phase::Plan,
        Phase::Confirm,
        Phase::Snapshot,
        Phase::LockDestination,
        Phase::PartitionTable,
    ] {
        journal.append(phase, Event::Enter, "");
        journal.append(phase, Event::Exit, "");
    }
    journal.append(Phase::Copy, Event::Enter, "");
    let state = journal.state().unwrap();
    assert_eq!(state.interrupted_phase, Some(Phase::Copy));
    assert!(state.resume_allowed);
    assert!(!state.complete);
}

#[test]
fn u_res_interrupted_partition_table_not_resumable() {
    let mut journal = Journal::new();
    for phase in [
        Phase::Preflight,
        Phase::Plan,
        Phase::Confirm,
        Phase::Snapshot,
        Phase::LockDestination,
    ] {
        journal.append(phase, Event::Enter, "");
        journal.append(phase, Event::Exit, "");
    }
    journal.append(Phase::PartitionTable, Event::Enter, "");
    let state = journal.state().unwrap();
    assert_eq!(state.interrupted_phase, Some(Phase::PartitionTable));
    assert!(!state.resume_allowed);
}

#[test]
fn u_res_interrupted_bootconfig_not_resumable() {
    let mut journal = Journal::new();
    for phase in Phase::ORDERED
        .iter()
        .take_while(|phase| **phase != Phase::BootConfig)
    {
        journal.append(*phase, Event::Enter, "");
        journal.append(*phase, Event::Exit, "");
    }
    journal.append(Phase::BootConfig, Event::Enter, "");
    assert!(!journal.state().unwrap().resume_allowed);
}

#[test]
fn u_res_every_boundary_classified() {
    for boundary in Phase::ORDERED {
        let mut journal = Journal::new();
        for phase in Phase::ORDERED
            .iter()
            .take_while(|phase| **phase != boundary)
        {
            journal.append(*phase, Event::Enter, "");
            journal.append(*phase, Event::Exit, "");
        }
        journal.append(boundary, Event::Enter, "");
        let state = journal.state().unwrap();
        assert_eq!(state.interrupted_phase, Some(boundary));
        let expected = matches!(
            boundary,
            Phase::Copy | Phase::Flush | Phase::Verify | Phase::Report
        );
        assert_eq!(
            state.resume_allowed,
            expected,
            "boundary {}",
            boundary.as_str()
        );
    }
}

#[test]
fn u_res_destroyed_flag_recorded() {
    let mut journal = Journal::new();
    journal.append(Phase::Preflight, Event::Enter, "");
    journal.append(Phase::Preflight, Event::Exit, "");
    journal.append(
        Phase::PartitionTable,
        Event::DestinationDestroyed,
        "serial=SER001",
    );
    let state = journal.state().unwrap();
    assert!(state.destroyed);
    assert!(!full_run().state().unwrap().destroyed);
}

#[test]
fn u_res_resume_phases_are_exact_set() {
    let resumable: Vec<&str> = Phase::ORDERED
        .iter()
        .filter(|phase| phase.is_resumable())
        .map(|phase| phase.as_str())
        .collect();
    assert_eq!(resumable, vec!["Copy", "Flush", "Verify", "Report"]);
}

#[test]
fn u_res_phase_next_chain() {
    let mut phase = Phase::Preflight;
    let mut visited = vec![phase.as_str()];
    while let Some(next) = phase.next() {
        phase = next;
        visited.push(phase.as_str());
    }
    assert_eq!(
        visited,
        vec![
            "Preflight",
            "Plan",
            "Confirm",
            "Snapshot",
            "LockDestination",
            "PartitionTable",
            "Copy",
            "Flush",
            "Verify",
            "BootConfig",
            "Report",
            "Done"
        ]
    );
    assert_eq!(phase, Phase::Done);
}

#[test]
fn u_res_manifest_roundtrip() {
    let mut manifest = Manifest::new();
    for index in 0..64u64 {
        manifest.record(SegmentRecord {
            partition: 2,
            offset: index * 1024 * 1024,
            len: 1024 * 1024,
            digest: digest_bytes(&index.to_le_bytes()),
            verified: index % 2 == 0,
        });
    }
    let rendered = manifest.render();
    let parsed = Manifest::parse(&rendered).unwrap();
    assert_eq!(parsed.records().len(), 64);
    assert_eq!(parsed.render(), rendered);
    assert_eq!(parsed.verified_count(), 32);
    assert_eq!(parsed.digest(), manifest.digest());
}

#[test]
fn u_res_manifest_detects_unverified() {
    let mut manifest = Manifest::new();
    manifest.record(SegmentRecord {
        partition: 2,
        offset: 0,
        len: 1024,
        digest: digest_bytes(b"x"),
        verified: false,
    });
    assert!(manifest.recorded_but_unverified(2, 0));
    assert!(!manifest.is_complete(2, 0, 1024));
    manifest.mark_verified(2, 0);
    assert!(manifest.is_complete(2, 0, 1024));
    assert!(!manifest.recorded_but_unverified(2, 0));
}

#[test]
fn u_res_manifest_rejects_bad_digest() {
    let text = "2\t0\t1024\tnotahash\tv\n";
    assert!(matches!(
        Manifest::parse(text),
        Err(GraftError::ManifestCorrupt(_))
    ));
    let short = "2\t0\t1024\tdeadbeef\tv\n";
    assert!(matches!(
        Manifest::parse(short),
        Err(GraftError::ManifestCorrupt(_))
    ));
}

#[test]
fn u_res_manifest_rejects_bad_state() {
    let digest = digest_bytes(b"y");
    let text = format!("2\t0\t1024\t{digest}\tmaybe\n");
    assert!(matches!(
        Manifest::parse(&text),
        Err(GraftError::ManifestCorrupt(_))
    ));
}

#[test]
fn u_res_manifest_rejects_short_line() {
    assert!(matches!(
        Manifest::parse("2\t0\n"),
        Err(GraftError::ManifestCorrupt(_))
    ));
}

#[test]
fn u_res_manifest_record_is_idempotent() {
    let mut manifest = Manifest::new();
    let record = SegmentRecord {
        partition: 1,
        offset: 0,
        len: 512,
        digest: digest_bytes(b"a"),
        verified: false,
    };
    manifest.record(record.clone());
    manifest.record(record.clone());
    assert_eq!(manifest.records().len(), 1);
    let mut updated = record;
    updated.verified = true;
    manifest.record(updated);
    assert_eq!(manifest.records().len(), 1);
    assert!(manifest.is_complete(1, 0, 512));
}

#[test]
fn u_res_manifest_digest_changes_with_content() {
    let mut first = Manifest::new();
    first.record(SegmentRecord {
        partition: 1,
        offset: 0,
        len: 512,
        digest: digest_bytes(b"a"),
        verified: true,
    });
    let mut second = Manifest::new();
    second.record(SegmentRecord {
        partition: 1,
        offset: 0,
        len: 512,
        digest: digest_bytes(b"b"),
        verified: true,
    });
    assert_ne!(first.digest(), second.digest());
}

fn passing_outcome() -> RunOutcome {
    RunOutcome {
        segments_total: 100,
        segments_verified: 100,
        mismatches: Vec::new(),
        boot_checks: vec![
            (BootCheck::BootLoaderPresent, "bootmgfw.efi".to_string()),
            (BootCheck::BootEntryWritten, "GRAFT".to_string()),
            (BootCheck::BcdReferencesDestination, "guid".to_string()),
        ],
        copy_millis: 1000,
        verify_millis: 500,
        bytes_written: 1024,
        bytes_verified: 1024,
    }
}

#[test]
fn u_verdict_pass_requires_everything() {
    let mut outcome = passing_outcome();
    assert_eq!(outcome.verdict(), Verdict::Pass);
    assert_eq!(outcome.verdict().exit_code(), 0);
    outcome.mismatches.push(Mismatch {
        partition: 2,
        offset: 4096,
        len: 512,
        source_digest: digest_bytes(b"s"),
        destination_digest: digest_bytes(b"d"),
    });
    assert_eq!(outcome.verdict(), Verdict::Fail);
    assert_eq!(outcome.verdict().exit_code(), 1);
}

#[test]
fn u_verdict_one_mismatch_defeats_success() {
    let mut outcome = passing_outcome();
    outcome.mismatches.push(Mismatch {
        partition: 2,
        offset: 0,
        len: 512,
        source_digest: "aa".to_string(),
        destination_digest: "bb".to_string(),
    });
    let text = outcome.render_text();
    assert!(text.contains("FAIL"));
    assert!(text.contains("first mismatch"));
    assert!(!text.contains("PASS"));
}

#[test]
fn u_verdict_unverified_segments_abort() {
    let mut outcome = passing_outcome();
    outcome.segments_verified = 99;
    assert_eq!(outcome.verdict(), Verdict::Aborted);
    assert_eq!(outcome.verdict().exit_code(), 3);
}

#[test]
fn u_verdict_zero_segments_aborts() {
    let mut outcome = passing_outcome();
    outcome.segments_total = 0;
    outcome.segments_verified = 0;
    assert_eq!(outcome.verdict(), Verdict::Aborted);
}

#[test]
fn u_verdict_no_boot_checks_incomplete() {
    let mut outcome = passing_outcome();
    outcome.boot_checks.clear();
    assert_eq!(outcome.verdict(), Verdict::Incomplete);
    assert_eq!(outcome.verdict().exit_code(), 3);
}

#[test]
fn u_verdict_unverified_boot_is_incomplete() {
    let mut outcome = passing_outcome();
    outcome
        .boot_checks
        .push((BootCheck::Unverified, "bcd read denied".to_string()));
    assert_eq!(outcome.verdict(), Verdict::Incomplete);
}

#[test]
fn u_verdict_failed_boot_is_fail() {
    let mut outcome = passing_outcome();
    outcome
        .boot_checks
        .push((BootCheck::Failed, "no esp".to_string()));
    assert_eq!(outcome.verdict(), Verdict::Fail);
}

#[test]
fn u_verdict_not_run_boot_is_incomplete() {
    let mut outcome = passing_outcome();
    outcome.boot_checks = vec![(BootCheck::NotRun, String::new())];
    assert_eq!(outcome.verdict(), Verdict::Incomplete);
}

#[test]
fn u_verdict_refused_exit_code() {
    assert_eq!(Verdict::Refused.exit_code(), 2);
    assert_eq!(Verdict::Aborted.exit_code(), 3);
    assert!(Verdict::Pass.is_success());
    assert!(!Verdict::Fail.is_success());
    assert!(!Verdict::Incomplete.is_success());
    assert!(!Verdict::Refused.is_success());
    assert!(!Verdict::Aborted.is_success());
}

#[test]
fn u_verdict_outcome_render_contains_fields() {
    let outcome = passing_outcome();
    let text = outcome.render_text();
    for token in [
        "verdict",
        "segments total",
        "segments verified",
        "bytes written",
        "boot checks",
    ] {
        assert!(text.contains(token), "missing {token}");
    }
}

#[test]
fn u_progress_fractions() {
    let mut transfer = Transfer::new(1000, 100);
    assert_eq!(transfer.write_fraction(), 0.0);
    transfer.advance_written(250);
    assert!((transfer.write_fraction() - 0.25).abs() < 1e-9);
    transfer.advance_written(10_000);
    assert_eq!(transfer.written_bytes, 1000);
    assert_eq!(transfer.write_fraction(), 1.0);
}

#[test]
fn u_progress_rate_and_eta() {
    let mut transfer = Transfer::new(1000, 100);
    transfer.started_millis = 0;
    transfer.now_millis = 1000;
    transfer.advance_written(500);
    assert!((transfer.bytes_per_second() - 500.0).abs() < 1e-6);
    assert_eq!(transfer.eta_millis(), Some(1000));
    transfer.total_bytes = 0;
    assert_eq!(transfer.write_fraction(), 1.0);
}

#[test]
fn u_progress_zero_elapsed_no_division_error() {
    let transfer = Transfer::new(1000, 100);
    assert_eq!(transfer.bytes_per_second(), 0.0);
    assert_eq!(transfer.eta_millis(), None);
}

#[test]
fn u_progress_bar_width_respected() {
    let mut transfer = Transfer::new(100, 10);
    transfer.advance_written(50);
    let bar = transfer.render_progress_bar(20);
    assert_eq!(bar.chars().count(), 20);
    assert_eq!(
        bar.chars().filter(|character| *character == '#').count(),
        10
    );
    transfer.advance_written(100);
    assert_eq!(
        transfer
            .render_progress_bar(20)
            .chars()
            .filter(|c| *c == '#')
            .count(),
        20
    );
}

#[test]
fn u_progress_verify_fraction_preferred() {
    let mut transfer = Transfer::new(100, 10);
    transfer.advance_written(100);
    transfer.advance_verified(40);
    assert!((transfer.verify_fraction() - 0.4).abs() < 1e-9);
    assert_eq!(
        transfer
            .render_progress_bar(10)
            .chars()
            .filter(|c| *c == '#')
            .count(),
        4
    );
}

#[test]
fn u_progress_format_bytes() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(1023), "1023 B");
    assert_eq!(format_bytes(1024), "1.00 KiB");
    assert_eq!(format_bytes(1024 * 1024), "1.00 MiB");
    assert_eq!(format_bytes(1024u64.pow(3)), "1.00 GiB");
    assert_eq!(format_bytes(1024u64.pow(4)), "1.00 TiB");
}

#[test]
fn u_progress_format_duration() {
    assert_eq!(format_duration(0), "0s");
    assert_eq!(format_duration(999), "0s");
    assert_eq!(format_duration(65_000), "1m 05s");
    assert_eq!(format_duration(3_725_000), "1h 02m");
}

#[test]
fn u_progress_summary_contains_units() {
    let mut transfer = Transfer::new(1024 * 1024 * 100, 1024 * 1024);
    transfer.started_millis = 0;
    transfer.now_millis = 2000;
    transfer.advance_written(1024 * 1024 * 50);
    let summary = transfer.render_summary();
    assert!(summary.contains("MiB/s"));
    assert!(summary.contains("written"));
    assert!(summary.contains("remaining"));
}

#[test]
fn u_progress_saturating_advance() {
    let mut transfer = Transfer::new(u64::MAX, 1);
    transfer.advance_written(u64::MAX);
    transfer.advance_written(u64::MAX);
    assert_eq!(transfer.written_bytes, u64::MAX);
    assert_eq!(transfer.remaining_bytes(), 0);
}

fn load_journal(text: &str) -> Result<graft_core::journal::JournalState, GraftError> {
    Journal::parse(text).and_then(|journal| journal.state())
}

#[test]
fn t_res_06_inconsistent_journal() {
    let exit_before_enter = "0\tPreflight\texit\t\n";
    let duplicate_sequence = "0\tPreflight\tenter\t\n0\tPreflight\texit\t\n";
    let unknown_phase = "0\tTeleport\tenter\t\n";
    for text in [exit_before_enter, duplicate_sequence, unknown_phase] {
        assert!(
            matches!(load_journal(text), Err(GraftError::JournalCorrupt(_))),
            "accepted {text:?}"
        );
    }
}

struct FailingSink {
    written: String,
    remaining: usize,
}

impl FailingSink {
    fn write_record(&mut self, record: &SegmentRecord) -> Result<(), ()> {
        if self.remaining == 0 {
            return Err(());
        }
        self.remaining -= 1;
        self.written.push_str(&record.encode());
        Ok(())
    }
}

#[test]
fn u_res_manifest_a_failing_sink_keeps_whole_records() {
    let total = 12u64;
    for fail_after in 0..=total as usize {
        let mut sink = FailingSink {
            written: String::new(),
            remaining: fail_after,
        };
        let mut attempted = 0u64;
        for index in 0..total {
            attempted += 1;
            let data = vec![index as u8; 4096];
            let record = SegmentRecord {
                partition: 1,
                offset: index * 4096,
                len: 4096,
                digest: digest_bytes(&data),
                verified: true,
            };
            if sink.write_record(&record).is_err() {
                break;
            }
        }
        let restored = Manifest::parse(&sink.written).unwrap();
        let missing = attempted - restored.records().len() as u64;
        assert!(missing <= 1, "fail_after {fail_after}: {missing} missing");
        assert_eq!(restored.records().len(), fail_after.min(total as usize));
        for record in restored.records() {
            let data = vec![(record.offset / 4096) as u8; 4096];
            assert_eq!(record.digest.len(), 64);
            assert_eq!(record.digest, digest_bytes(&data));
        }
    }
}

#[test]
fn u_res_manifest_only_verified_records_of_the_exact_length_count() {
    let honest_data = vec![1u8; 4096];
    let forged_data = vec![2u8; 4096];
    let honest = SegmentRecord {
        partition: 1,
        offset: 0,
        len: 4096,
        digest: digest_bytes(&honest_data),
        verified: true,
    };
    let unverified = SegmentRecord {
        partition: 1,
        offset: 4096,
        len: 4096,
        digest: digest_bytes(&forged_data),
        verified: false,
    };
    let wrong_len = SegmentRecord {
        partition: 1,
        offset: 8192,
        len: 512,
        digest: digest_bytes(&forged_data),
        verified: true,
    };
    let text = format!(
        "{}{}{}",
        honest.encode(),
        unverified.encode(),
        wrong_len.encode()
    );
    let manifest = Manifest::parse(&text).unwrap();
    let planned = [(1u32, 0u64, 4096u64), (1, 4096, 4096), (1, 8192, 4096)];
    let to_copy: Vec<(u32, u64, u64)> = planned
        .iter()
        .copied()
        .filter(|(partition, offset, len)| !manifest.is_complete(*partition, *offset, *len))
        .collect();
    assert_eq!(to_copy, vec![(1, 4096, 4096), (1, 8192, 4096)]);
    assert!(manifest.recorded_but_unverified(1, 4096));
}

#[test]
fn u_res_manifest_decode_rejects_each_class() {
    let digest = "a".repeat(64);
    let cases = [
        (format!("1\t0\t4096\t{digest}\n"), "malformed line"),
        (
            format!("1\t0\t4096\t{digest}\tv\textra\n"),
            "malformed line",
        ),
        (
            format!("4294967296\t0\t4096\t{digest}\tv\n"),
            "bad partition",
        ),
        (format!("1\t-1\t4096\t{digest}\tv\n"), "bad offset"),
        (
            format!("1\t18446744073709551616\t4096\t{digest}\tv\n"),
            "bad offset",
        ),
        (format!("1\t0\tx\t{digest}\tv\n"), "bad length"),
        (format!("1\t0\t4096\t{}\tv\n", "a".repeat(63)), "bad digest"),
        (format!("1\t0\t4096\t{}\tv\n", "a".repeat(65)), "bad digest"),
        (format!("1\t0\t4096\t{}\tv\n", "g".repeat(64)), "bad digest"),
        (format!("1\t0\t4096\t{digest}\tx\n"), "bad state"),
        (format!("1\t00\t4096\t{digest}\tv\n"), "bad offset"),
        (format!("+1\t0\t4096\t{digest}\tv\n"), "bad partition"),
        (format!("1\t0\t4096\t{}\tv\n", "A".repeat(64)), "bad digest"),
        (
            format!("1\t0\t4096\t{digest}\tv"),
            "unterminated final line",
        ),
        (
            format!("1\t18446744073709551615\t1\t{digest}\tv\n"),
            "segment end overflows",
        ),
    ];
    for (text, needle) in cases {
        match Manifest::parse(&text) {
            Err(GraftError::ManifestCorrupt(message)) => {
                assert!(message.contains(needle), "{message} for {text:?}")
            }
            other => panic!("accepted {text:?}: {other:?}"),
        }
    }
}

#[test]
fn u_res_journal_decode_rejects_each_class() {
    let cases = [
        ("0\tPreflight\tenter\n", "malformed line"),
        ("x\tPreflight\tenter\t\n", "bad sequence"),
        ("-1\tPreflight\tenter\t\n", "bad sequence"),
        ("18446744073709551616\tPreflight\tenter\t\n", "bad sequence"),
        ("1\tPreflight\tenter\t\n", "sequence gap"),
        ("00\tPreflight\tenter\t\n", "bad sequence"),
        ("0\tPreflight\tenter\t", "unterminated final line"),
    ];
    for (text, needle) in cases {
        match Journal::parse(text) {
            Err(GraftError::JournalCorrupt(message)) => {
                assert!(message.contains(needle), "{message} for {text:?}")
            }
            other => panic!("accepted {text:?}: {other:?}"),
        }
    }
}

fn sweep_text<T>(
    name: &str,
    text: &str,
    parse: &dyn Fn(&str) -> Result<T, GraftError>,
    render: &dyn Fn(&T) -> String,
) -> usize {
    let bytes = text.as_bytes();
    let mut accepted = 0;
    let mut attempt = |candidate: &[u8], why: String| {
        if let Ok(candidate_text) = std::str::from_utf8(candidate) {
            if let Ok(value) = parse(candidate_text) {
                accepted += 1;
                assert_eq!(
                    render(&value),
                    candidate_text,
                    "{name}: {why} accepted but not canonical"
                );
            }
        }
    };
    for length in 0..=bytes.len() {
        attempt(&bytes[..length], format!("truncated to {length}"));
    }
    for index in 0..128.min(bytes.len()) {
        for bit in 0..8u32 {
            let mut damaged = bytes.to_vec();
            damaged[index] ^= 1u8 << bit;
            attempt(&damaged, format!("byte {index} bit {bit}"));
        }
    }
    accepted
}

#[test]
fn u_sweep_journal_parse_full_run() {
    let text = full_run().render();
    let accepted = sweep_text("journal", &text, &|text| Journal::parse(text), &|journal| {
        journal.render()
    });
    assert!(accepted >= 1, "the unmodified text must be accepted");
}

#[test]
fn u_sweep_manifest_parse_records() {
    let mut manifest = Manifest::new();
    for index in 0..4u64 {
        manifest.record(SegmentRecord {
            partition: 1,
            offset: index * 4096,
            len: 4096,
            digest: digest_bytes(&[index as u8; 4096]),
            verified: index % 2 == 0,
        });
    }
    let text = manifest.render();
    let accepted = sweep_text(
        "manifest",
        &text,
        &|text| Manifest::parse(text),
        &|manifest| manifest.render(),
    );
    assert!(accepted >= 1, "the unmodified text must be accepted");
}

fn journal_message(text: &str) -> String {
    Journal::parse(text)
        .and_then(|journal| journal.state().map(|_| ()))
        .unwrap_err()
        .to_string()
}

#[test]
fn u_res_only_snapshot_may_be_omitted() {
    for phase in Phase::ORDERED {
        assert_eq!(phase.is_skippable(), phase == Phase::Snapshot);
    }
    for omitted in Phase::ORDERED.into_iter().take(11).skip(1) {
        let mut journal = Journal::new();
        for phase in Phase::ORDERED {
            if phase != omitted {
                journal.append(phase, Event::Enter, "");
                journal.append(phase, Event::Exit, "");
            }
        }
        assert_eq!(
            journal.state().is_ok(),
            omitted == Phase::Snapshot,
            "{omitted:?}"
        );
    }
}

#[test]
fn u_res_reentering_completed_phase_is_named() {
    let text = "0\tPreflight\tenter\t\n1\tPreflight\texit\t\n2\tPreflight\tenter\t\n";
    assert_eq!(
        journal_message(text),
        "journal corrupt: phase Preflight entered after Preflight"
    );
}

#[test]
fn u_res_exit_of_another_phase_is_rejected() {
    for (open, closed) in [("Copy", "Plan"), ("Plan", "Copy")] {
        let text = format!("0\t{open}\tenter\t\n1\t{closed}\texit\t\n");
        assert_eq!(
            journal_message(&text),
            format!("journal corrupt: phase {closed} exited while {open} was open")
        );
    }
}

#[test]
fn u_res_only_done_completes_the_run() {
    let mut journal = Journal::new();
    for phase in Phase::ORDERED {
        journal.append(phase, Event::Enter, "");
        journal.append(phase, Event::Exit, "");
        assert_eq!(journal.state().unwrap().complete, phase == Phase::Done);
    }
}

#[test]
fn u_res_parse_accepts_empty_and_blank_lines() {
    assert!(Journal::parse("").unwrap().entries().is_empty());
    let journal = Journal::parse("  \n0\tPreflight\tenter\t\n\t\n").unwrap();
    assert_eq!(journal.entries().len(), 1);
    assert!(Manifest::parse("").unwrap().records().is_empty());
    assert!(Manifest::parse("  \n\t\n").unwrap().records().is_empty());
}

#[test]
fn u_res_append_after_parse_continues_the_sequence() {
    let mut journal = Journal::parse(&full_run().render()).unwrap();
    let count = journal.entries().len() as u64;
    let entry = journal.append(Phase::Done, Event::Note, "resumed");
    assert_eq!(entry.seq, count);
    assert_eq!(
        Journal::parse(&journal.render()).unwrap().entries(),
        journal.entries()
    );
}

#[test]
fn u_res_detail_keeps_tabs() {
    let mut journal = Journal::new();
    journal.append(Phase::Preflight, Event::Note, "a\tb");
    let parsed = Journal::parse(&journal.render()).unwrap();
    assert_eq!(parsed.entries()[0].detail, "a\tb");
}

fn segment(partition: u32, offset: u64, verified: bool) -> SegmentRecord {
    SegmentRecord {
        partition,
        offset,
        len: 4096,
        digest: digest_bytes(&offset.to_le_bytes()),
        verified,
    }
}

#[test]
fn u_res_manifest_keys_on_partition_and_offset() {
    let mut manifest = Manifest::new();
    manifest.record(segment(1, 0, false));
    manifest.record(segment(2, 0, false));
    manifest.record(segment(2, 4096, false));
    assert_eq!(manifest.records().len(), 3);
    manifest.mark_verified(2, 4096);
    let verified: Vec<bool> = manifest.records().iter().map(|r| r.verified).collect();
    assert_eq!(verified, [false, false, true]);
    assert_eq!(manifest.verified_count(), 1);
}

#[test]
fn u_res_manifest_completion_needs_the_exact_length() {
    let mut manifest = Manifest::new();
    manifest.record(segment(1, 0, true));
    assert!(manifest.is_complete(1, 0, 4096));
    assert!(!manifest.is_complete(1, 0, 4095));
    assert!(!manifest.is_complete(1, 0, 4097));
}

#[test]
fn u_res_manifest_digest_covers_whole_records() {
    let mut manifest = Manifest::new();
    manifest.record(segment(1, 0, false));
    manifest.record(segment(1, 4096, true));
    assert_eq!(
        manifest.digest(),
        digest_bytes(manifest.render().as_bytes())
    );
}

fn proven_outcome() -> RunOutcome {
    RunOutcome {
        segments_total: 1,
        segments_verified: 1,
        boot_checks: vec![
            (BootCheck::BootLoaderPresent, String::new()),
            (BootCheck::BcdReferencesDestination, "store".to_string()),
        ],
        ..RunOutcome::default()
    }
}

#[test]
fn u_verdict_required_check_is_the_bcd_reference() {
    for check in [
        BootCheck::NotRun,
        BootCheck::BootLoaderPresent,
        BootCheck::BootEntryWritten,
        BootCheck::BcdReferencesDestination,
        BootCheck::Unverified,
        BootCheck::Failed,
    ] {
        assert_eq!(
            check.required_for_pass(),
            check == BootCheck::BcdReferencesDestination
        );
    }
}

#[test]
fn u_verdict_both_proofs_are_needed() {
    assert_eq!(proven_outcome().verdict(), Verdict::Pass);
    for removed in 0..2 {
        let mut outcome = proven_outcome();
        outcome.boot_checks.remove(removed);
        assert_eq!(outcome.verdict(), Verdict::Incomplete);
    }
}

#[test]
fn u_verdict_one_unrun_check_defeats_the_pass() {
    let mut outcome = proven_outcome();
    outcome.boot_checks.push((BootCheck::NotRun, String::new()));
    assert_eq!(outcome.verdict(), Verdict::Incomplete);
    outcome.boot_checks.remove(0);
    assert_eq!(outcome.verdict(), Verdict::Incomplete);
}

#[test]
fn u_verdict_text_shows_details_and_the_first_mismatch() {
    let mut outcome = proven_outcome();
    for partition in [3, 4] {
        outcome.mismatches.push(Mismatch {
            partition,
            offset: 0,
            len: 1,
            source_digest: "a".to_string(),
            destination_digest: "b".to_string(),
        });
    }
    let text = outcome.render_text();
    assert!(text.contains("\n  BOOT-LOADER-PRESENT\n"));
    assert!(text.contains("\n  BCD-REFERENCES-DESTINATION — store\n"));
    assert!(text.contains("first mismatch         partition 3 "));
    assert!(!text.contains("partition 4 "));
}

#[test]
fn u_progress_verified_is_capped_at_total() {
    let mut transfer = Transfer::new(10, 1);
    transfer.advance_verified(25);
    assert_eq!(transfer.verified_bytes, 10);
}

#[test]
fn u_progress_bar_rounds_to_nearest() {
    let mut transfer = Transfer::new(100, 1);
    transfer.advance_written(19);
    assert_eq!(transfer.render_progress_bar(10), "##........");
}

#[test]
fn u_progress_summary_rate_is_in_mebibytes() {
    let mut transfer = Transfer::new(200 << 20, 1);
    transfer.advance_written(100 << 20);
    transfer.now_millis = 1000;
    assert!(transfer.render_summary().contains(" 100.0 MiB/s "));
}

#[test]
fn u_res_journal_detail_with_line_breaks_round_trips() {
    for (detail, flat) in [("a\rb", "a b"), ("a\nb", "a b"), ("a\r\nb\n", "a  b ")] {
        let new = JournalEntry::new(0, Phase::Preflight, Event::Failure, detail);
        assert_eq!(new.detail, flat);
        assert_eq!(JournalEntry::decode(&new.encode()).unwrap(), new);
        let built = JournalEntry {
            seq: 0,
            phase: Phase::Preflight,
            event: Event::Failure,
            detail: detail.to_string(),
        };
        assert_eq!(built.encode(), new.encode());
        let parsed = Journal::parse(&built.encode()).unwrap();
        assert_eq!(parsed.entries()[0].detail, flat);
    }
}

#[test]
fn u_res_resumable_manifest_drops_only_an_unterminated_line() {
    let first = segment(1, 0, true).encode();
    let second = segment(1, 4096, false).encode();
    for cut in [1, second.len() / 2, second.len() - 1] {
        let text = format!("{first}{}", &second[..cut]);
        let manifest = Manifest::parse_resumable(&text).unwrap();
        assert_eq!(manifest.records(), [segment(1, 0, true)]);
        assert!(Manifest::parse(&text).is_err());
    }
    assert!(Manifest::parse_resumable(&first[..5])
        .unwrap()
        .records()
        .is_empty());
    assert!(Manifest::parse_resumable("").unwrap().records().is_empty());
    assert_eq!(
        Manifest::parse_resumable(&format!("{first}{second}"))
            .unwrap()
            .records()
            .len(),
        2
    );
}

#[test]
fn u_res_resumable_manifest_rejects_other_bad_lines() {
    let good = segment(1, 0, true).encode();
    for text in [
        format!("bad\n{good}"),
        format!("{good}bad\n"),
        format!("{good}bad\n{}", &good[..3]),
    ] {
        assert!(matches!(
            Manifest::parse_resumable(&text),
            Err(GraftError::ManifestCorrupt(_))
        ));
    }
}

#[test]
fn u_res_resumable_manifest_keeps_the_later_record() {
    let text = [
        segment(1, 0, false),
        segment(2, 0, false),
        segment(1, 0, true),
    ]
    .map(|record| record.encode())
    .concat();
    let manifest = Manifest::parse_resumable(&format!("\n{text}  \n")).unwrap();
    assert_eq!(
        manifest.records(),
        [segment(1, 0, true), segment(2, 0, false)]
    );
    assert_eq!(Manifest::parse(&text).unwrap().records().len(), 3);
}

#[test]
fn u_res_manifest_a_repeated_segment_keeps_the_last_line_in_place() {
    let line = |offset: u64, len: u64, verified: bool| {
        SegmentRecord {
            partition: 1,
            offset,
            len,
            digest: digest_bytes(&[7u8; 4]),
            verified,
        }
        .encode()
    };
    let text = format!(
        "{}{}{}",
        line(0, 4096, true),
        line(4096, 4096, false),
        line(0, 512, false)
    );
    let mut strict = Manifest::parse(&text).unwrap();
    strict.record(SegmentRecord::decode(line(4096, 1024, true).trim_end()).unwrap());
    assert_eq!(strict.records().len(), 3);
    assert!(strict.is_complete(1, 4096, 1024));
    let mut manifest = Manifest::parse_resumable(&text).unwrap();
    assert_eq!(
        manifest.render(),
        format!("{}{}", line(0, 512, false), line(4096, 4096, false))
    );
    assert!(manifest.recorded_but_unverified(1, 0));
    assert!(!manifest.recorded_but_unverified(2, 0));
    manifest.mark_verified(1, 4096);
    assert!(manifest.is_complete(1, 4096, 4096));
    assert!(!manifest.is_complete(1, 4096, 512));
    assert!(!manifest.is_complete(1, 0, 512));
    assert!(!manifest.recorded_but_unverified(1, 4096));
}
