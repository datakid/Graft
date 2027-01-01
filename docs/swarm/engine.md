# engine notes

Owner: engine lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.

DONE: E1 (class B, flip at 64 MiB + 512 was past the last copied byte; now 62 MiB + 512 inside WinRe)
DONE: E2 (clippy clean on graft-engine and graft-cli on stable; t_write_11 loop now checks every slot)
DONE: E3 all class B, each fails under mutation: t_verify_01 (flip was overwritten by the copy, now BitFlipAt, exact Fail), t_res_03 (passed on JournalCorrupt, now DestinationChanged), exact errors in t_copy_03, t_copy_04, t_copy_05, t_copy_08, t_verify_04, t_verify_05, t_verify_07, t_write_04, t_write_05, t_write_06, t_write_07, t_res_04, t_res_06, t_device_01, t_device_02, t_device_03, t_device_04, t_cli_01
READY: engine/e3-teeth 9953d35
DONE: E5 stacked on engine/e3-teeth, merge that first; boot.rs BootWriter, BootReadBack, BootError, boot_checks_from_read_back, MockBootWriter; m_boot_01..05; eight mutations of the mapping and mock each fail a named test
READY: engine/e5-boot e6a9c66
DONE: E6 snapshot.rs SnapshotProvider, SnapshotError, SnapshotBackedSource, MockSnapshotProvider; m_snap_02..05 and 5 u_snap tests; 16 of 17 mutations fail a named test, the 17th is equivalent on the mock
READY: engine/e6-snapshot 42a66ba
DONE: E2b runner.rs DeviceWindow impl elides the lifetime (class A, lint); fmt, clippy graft-engine and graft-cli, tests, ownership all exit 0 on stable
READY: engine/e2b-clippy-pinned 5edf494
DONE: E4 runner.rs DeviceWindow read_into rounds the staging buffer to whole sectors (real FAT32 ESP was always unreadable, class A); m_esp_01..04 real FAT32 tree gives BootLoaderPresent and Unverified BCD, missing loader Failed, corrupt boot sector Unverified, run Incomplete exit 3; six mutations each fail a named test
READY: engine/e4-esp 6b799a8
DONE: E7 part 1, stacked on engine/e4-esp (merged in): 28 tests renamed to u_ (cli 9, boot 2, device 5, env 1, write 11), m_esp_* to u_esp_, t_res_01/02/04/05/06/07 to u_res_*; T-EVID-04..08 added as t_evid_04..08; evidence.rs path_is_on_disk and refuse_evidence_on_target (R17; the CLI passed false before and now computes it); runner.rs write_full_environment (environment.txt had no model, class A); ENGINE gate lines 0 missing, 0 rename, 1 split (T-RES-3); nine mutations each fail a named test
REQUEST: core: durability_tests.rs rename t_res_01, t_res_03, t_res_05, t_res_07, t_res_08, t_res_09, t_res_10 to u_res_<slug>; ENGINE implements them (T-RES-03 now splits). Their TEST-PLAN procedures (fsync order, kill at each phase boundary, run lock, shrunken destination, resume after Done) are not implemented by the current core tests, so those ids are gate-green but not covered

DONE: E6 snapshot.rs SnapshotProvider, SnapshotError, SnapshotBackedSource, MockSnapshotProvider; m_snap_02..05 and 5 u_snap tests; 16 of 17 mutations fail a named test, the 17th is equivalent on the mock
READY: engine/e6-snapshot 42a66ba
DONE: E7 part 2: journal persisted per record (class A, was written once at the end); RunConfig.failpoint, classify_journal, resume_gate, recorded_verdict, lock.rs RunLock; t_res_01, 03, 05 x2, 07 (10 phases x Enter and Exit), 08 x3, 09, 10; 14 mutations each fail a named test; cli resume_command is not wired to resume_gate yet, that is E8
READY: engine/e7-trace dd52966 STACKED on engine/e4-esp
DONE: E8 part 1 cli resume_command uses resume_gate and recorded_verdict_text; u_cli_resume_* x11; eight mutations each fail a named test; part 2 waits for W6 and W7
READY: engine/e8-resume d38e853 STACKED on engine/e7-trace
READY: engine/e8-resume 86b929f STACKED on engine/e7-trace (supersedes d38e853, which had two clippy errors in cli_tests.rs)
DONE: E10 all eight REQUEST lines applied as class B; ten mutations each fail the named test (t_copy_02 x2, t_copy_07 x2, t_verify_04 x2 on runner.rs read_partition_table, u_write_backup, u_boot_missing, u_res_journal, u_res_destroyed, u_res_manifest); t_res_02 text says false before PartitionTable but the marker is written in LockDestination before any write, the test pins that
READY: engine/e10-teeth 23a05e8 STACKED on engine/e8-resume
DONE: E12 write_synced writes a temp file in the same directory, syncs, renames over the target, syncs the directory on unix (class A); u_evid_atomic_* x4, three fail on the old code; windows-2022 not seen here
READY: engine/e12-atomic-journal 9363501
DONE: E9 backup_entries_lba in write_partition_table; protective MBR padded to the sector size (class A, a 4096 byte sector destination refused it as Unaligned); u_plan_4096_backup_tables_land_where_sgdisk_puts_them (the job text says m_, the gate requires u_ for ids not in TEST-PLAN) and u_plan_512_*; four mutations each fail the new test
REQUEST: core: Mbr::build_protective takes no argument, then ENGINE drops it at runner.rs:148 (R23 and R28 ask for the drop but the signature on main still has one)
NOTE: engine/e11-windows-tests is superseded by LEAD's R28 commit 4926b0f, do not merge it
READY: engine/e9-backup-tables 7149ac0
READY: engine/e9-backup-tables 3c21648 (supersedes 7149ac0, which failed the trace gate on the m_ name)
READY: engine/e9-backup-tables 0544eef (supersedes 3c21648 and 7149ac0, which failed the trace gate on the test name)
DONE: E14 rename retried up to 40 x 25 ms on PermissionDenied (class A); u_evid_atomic_failed_write_leaves_no_temp_file, u_evid_atomic_failed_rename_leaves_no_temp_file, five evidence::tests unit tests; both cleanup removals now fail a named test; plain fs::rename in place of the retry is equivalent on Linux, windows-2022 is the check
READY: engine/e14-rename-retry f6f5cfa
DONE: E13 standby part (S2) u_cli_refusal_* x5 through the real binary, reachable refusals are R01, R17, R18 only; five mutations each fail named tests; the build_protective argument drop waits for K16 merged
READY: engine/e13-refusals 0ddb62b (S2 part only, E13 proper still waits for K16)
DONE: S3 u_res_every_destination_fault_*, u_res_every_source_fault_*, u_res_cancel_at_every_phase_boundary_*: 45 destination cells, 12 source cells, 20 failpoint cells, outcome pinned per cell, journal parses, never complete, never PASS; 9 of 10 mutations fail named tests, the survivor (table read-back compare removed) needs a valid but different table, t_res_05 covers it
NOTE: run() cannot reach PASS on the mock, BCD stays Unverified until E8 part 2, so "never PASS" is only meaningful after that; the pinned outcomes carry the weight now
NOTE: class C, FR-V-05 names "the destination GPT header": a flipped byte in the backup header or the protective MBR (offsets 450, last sector) is not detected, verdict stays INCOMPLETE; decision needed whether verify reads back the backup GPT and the MBR
NOTE: class C, a failed table read-back after the destination is destroyed (bit flip at 512, read error at 512, short read at 0) returns an error with journal.tsv but no verdict.txt; T-EVID-01 only requires verdict.txt on complete runs
READY: engine/s3-fault-matrix 9e42ae2
DONE: E15 part 1 retry test over eight kinds, three mutations of the retry predicate fail it
DONE: E15 parts 2 and 3 run and resume take the run lock, platform.rs, R19 from the real lock state; eight mutations fail named tests, graft-cli keeps forbid(unsafe_code)
NOTE: the windows branches of platform.rs (graft_winf::process_is_alive, boot_id) are not compiled here, only windows-2022 CI shows them; u_cli_run_* execute tests are cfg(unix) because the windows temp dir is the demo source volume and R17 refuses first
NOTE: run without --evidence takes no lock, there is no directory to put it in
READY: engine/e15-lock 22c83a5
DONE: E16 BootWriter::ensure_fallback_loader, mock repairs a missing bootx64.efi, a different one is never overwritten and reads back Unverified; six mutations of the mock fail named tests
NOTE: tests are u_boot_fallback_loader_is_repaired_when_missing and u_boot_fallback_loader_mismatch_is_not_pass, not m_boot_06 and 07: the ids are not in TEST-PLAN and the trace gate rejects m_ names; ask LEAD to add T-BOOT-06 and 07 if the m_ names are wanted
NOTE: the mock still creates the Windows BCD entry inside ensure_fallback_loader, kept so m_boot_01 and m_boot_03 stay as they were; the real bcdboot writes the BCD in install_boot_files, WINF W7 should not copy this
NOTE: the doc line on BootReadBack.loader_present is the only comment added, ordered by E16
READY: engine/e16-fallback-loader c5e69a7
DONE: E17 verify reads back and compares all five table regions, verdict.txt recorded on every exit after the first destination write attempt with the error on line 2; 14 of 14 mutations fail named tests after one extra test for the failpoint class
NOTE: table mismatches reuse Mismatch with partition 4294967295 (TABLE_REGION_PARTITION), core has no table field, so render_text prints that number; ask CORE if a name is wanted
NOTE: the parse step after the raw compare cannot fail when bytes are equal and the plan is the one the bytes were built from, it is covered by u_verify_table_parse_step_flags_a_table_that_disagrees_with_the_plan on the pure check_table_regions only
NOTE: recording the failed exit is best effort, an evidence write error there is dropped and the original error is returned
NOTE: S3 class C notes on backup GPT and MBR and on a missing verdict.txt are closed by this job
READY: engine/e17-verify-regions 6c722ea
DONE: E18 install_boot_files creates the BCD entry in the mock, ensure_fallback_loader creates none; six mutations fail named tests including V6
NOTE: the resume test observes the lock from the destination reads the gate makes, resume does not copy yet; it keeps its name and will observe the copy once E8 part 2 lands
NOTE: new MockBootWriter::without_bcd_entry for a store with no entry, used by configured_writer for zero entries
READY: engine/e18-mock-entry 8e22d9d
DONE: E19 Z6, Z6b, Z9a closed by u_evid_failed_exit_* tests, Z9b proven equivalent and the journal line removed: every journal append is followed by a persist before an error can return; five mutations fail named tests
NOTE: Report is reachable by a non abort error: the final write_manifest, write_journal or write_verdict after the Report exit fail on a bad evidence directory, the last journal phase is Report; the arm stays and is tested
NOTE: the job text says manifest.txt, the file is manifest.tsv
NOTE: record_failed_exit now writes the manifest best effort, so an unwritable manifest.tsv still leaves verdict.txt
READY: engine/e19-survivors 7cb93f8
DONE: E20 mutation audit, 71 valid mutations over seven files (at least nine each), 20 survived, 18 closed by tests, 2 equivalent with proof; table below
NOTE: the generator is mechanical (operators, constants, negated conditions, early returns, dropped calls, plus hand mutations in boot.rs); the audit ran on stable only
NOTE: u_res_liveness_defaults_to_alive_where_it_cannot_be_checked and the Linux only boot id test are the only platform split tests, windows-2022 runs the first
READY: engine/e20-audit 5977637

E20 AUDIT TABLE (stable, cargo test -p graft-engine -p graft-cli --locked per mutation; BUILD mutants not counted)
| file | line | mutation | result |
| --- | --- | --- | --- |
| graft-engine/src/guarded.rs | 33 | op false -> true | killed by u_write_guarded_writer_rejects_unarmed |
| graft-engine/src/guarded.rs | 38 | trim dropped | SURVIVED, then killed by u_write_arm_error_messages_name_the_trimmed_serial_and_the_empty_case |
| graft-engine/src/guarded.rs | 44 | trim dropped | SURVIVED, then killed by u_write_arm_trims_and_compares_the_serial_case_insensitively |
| graft-engine/src/guarded.rs | 45 | eq_ignore_ascii_case -> ends_with | SURVIVED, then killed by u_write_arm_trims_and_compares_the_serial_case_insensitively |
| graft-engine/src/guarded.rs | 49 | trim dropped | SURVIVED, then killed by u_write_arm_error_messages_name_the_trimmed_serial_and_the_empty_case |
| graft-engine/src/guarded.rs | 53 | op true -> false | killed by u_cli_resume_gate_receives_the_real_lock_state |
| graft-engine/src/guarded.rs | 57 | early return return true; | SURVIVED, then killed by u_write_arm_trims_and_compares_the_serial_case_insensitively |
| graft-engine/src/guarded.rs | 61 | early return return 0; | SURVIVED, then killed by u_write_counters_follow_the_writes |
| graft-engine/src/guarded.rs | 65 | early return return true; | killed by u_evid_verdict_absent_when_the_run_fails_before_its_first_write |
| graft-engine/src/verify.rs | 13 | early return return true; | killed by t_verify_01_single_bit_corruption_detected |
| graft-engine/src/verify.rs | 14 | op == -> != | killed by u_cli_selfcheck_has_no_failures |
| graft-engine/src/verify.rs | 33 | saturating_add -> saturating_sub | SURVIVED, then killed by u_verify_report_counts_sums_and_orders_mismatches |
| graft-engine/src/verify.rs | 37 | early return return Vec::new(); | killed by t_verify_01_single_bit_corruption_detected |
| graft-engine/src/verify.rs | 40 | filter negation removed | killed by u_cli_selfcheck_has_no_failures |
| graft-engine/src/verify.rs | 44 | early return return true; | SURVIVED, then killed by u_verify_report_counts_sums_and_orders_mismatches |
| graft-engine/src/verify.rs | 48 | early return return None; | SURVIVED, then killed by u_verify_report_counts_sums_and_orders_mismatches |
| graft-engine/src/verify.rs | 49 | first -> last | SURVIVED, then killed by u_verify_report_counts_sums_and_orders_mismatches |
| graft-engine/src/verify.rs | 52 | early return return 0; | SURVIVED, then killed by u_verify_report_counts_sums_and_orders_mismatches |
| graft-engine/src/lock.rs | 25 | early return return String::new(); | SURVIVED, then killed by u_res_boot_id_is_the_kernel_boot_id_without_the_newline |
| graft-engine/src/lock.rs | 27 | trim dropped | killed by u_cli_platform_lock_round_trip_reports_this_process |
| graft-engine/src/lock.rs | 31 | early return return true; | killed by u_res_lock_real_liveness_check_linux |
| graft-engine/src/lock.rs | 32 | negate condition | killed by u_res_lock_real_liveness_check_linux |
| graft-engine/src/lock.rs | 35 | op true -> false | SURVIVED, equivalent: the branch is reached only where target_os is not linux, the Linux test binary never takes it; u_res_liveness_defaults_to_alive_where_it_cannot_be_checked pins it on windows-2022 |
| graft-engine/src/lock.rs | 39 | early return return String::new(); | killed by u_cli_platform_lock_round_trip_reports_this_process |
| graft-engine/src/lock.rs | 43 | early return return None; | killed by u_cli_platform_lock_round_trip_reports_this_process |
| graft-engine/src/lock.rs | 48 | trim dropped | SURVIVED, then killed by u_res_lock_text_is_read_with_padding_around_the_values |
| graft-engine/src/lock.rs | 49 | trim dropped | SURVIVED, then killed by u_res_lock_text_is_read_with_padding_around_the_values |
| graft-engine/src/snapshot.rs | 76 | op <= -> < | SURVIVED, then killed by u_snap_extent_ending_exactly_at_the_disk_end_is_accepted |
| graft-engine/src/snapshot.rs | 83 | op < -> <= | killed by m_snap_03_snapshot_timeout |
| graft-engine/src/snapshot.rs | 92 | op false -> true | killed by u_snap_source_is_read_only |
| graft-engine/src/snapshot.rs | 101 | op false -> true | killed by m_snap_04_snapshot_release_on_every_path |
| graft-engine/src/snapshot.rs | 110 | op true -> false | killed by m_snap_04_snapshot_release_on_every_path |
| graft-engine/src/snapshot.rs | 111 | drop call | killed by m_snap_04_snapshot_release_on_every_path |
| graft-engine/src/snapshot.rs | 118 | negate condition | killed by m_snap_04_snapshot_release_on_every_path |
| graft-engine/src/snapshot.rs | 119 | op true -> false | SURVIVED, equivalent: dead store in Drop, the value is never read after the assignment; the same assignment in release() (line 110) is killed by u_snap_release_then_drop_releases_the_shadow_copy_once |
| graft-engine/src/snapshot.rs | 138 | op < -> <= | killed by unknown (-9) |
| graft-engine/src/boot.rs | 54 | negate condition | killed by m_boot_02_boot_loader_present |
| graft-engine/src/boot.rs | 69 | op == -> != | killed by m_boot_03_bcd_content |
| graft-engine/src/boot.rs | 76 | op != -> == | killed by m_boot_03_bcd_content |
| graft-engine/src/boot.rs | 76 | negate condition | killed by m_boot_03_bcd_content |
| graft-engine/src/boot.rs | 84 | op != -> == | killed by m_boot_03_bcd_content |
| graft-engine/src/boot.rs | 92 | op != -> == | killed by m_boot_03_bcd_content |
| graft-engine/src/boot.rs | 112 | negate condition | killed by m_boot_03_bcd_content |
| graft-engine/src/device.rs | 85 | early return return 0; | killed by u_cli_resume_command_on_blank_demo_destination_is_refused |
| graft-engine/src/device.rs | 89 | early return return 0; | killed by u_cli_resume_gate_receives_the_real_lock_state |
| graft-engine/src/device.rs | 95 | op == -> != | killed by u_cli_resume_gate_receives_the_real_lock_state |
| graft-engine/src/device.rs | 95 | negate condition | killed by u_cli_resume_gate_receives_the_real_lock_state |
| graft-engine/src/device.rs | 100 | op != -> == | killed by u_cli_resume_gate_receives_the_real_lock_state |
| graft-engine/src/device.rs | 100 | op /\/ -> && | killed by t_copy_03_unaligned_chunk_rejected |
| graft-engine/src/device.rs | 100 | negate condition | killed by u_cli_resume_gate_receives_the_real_lock_state |
| graft-engine/src/device.rs | 117 | op > -> >= | killed by u_cli_resume_refused_when_phase_is_unsafe |
| graft-engine/src/device.rs | 117 | negate condition | killed by u_cli_resume_gate_receives_the_real_lock_state |
| graft-cli/src/lib.rs | 24 | const 2 -> 3 | killed by u_cli_exit_codes_are_stable |
| graft-cli/src/lib.rs | 26 | const 4 -> 5 | killed by u_cli_exit_codes_are_stable |
| graft-cli/src/lib.rs | 77 | first -> last | killed by u_cli_evidence_on_source_volume_is_refused_before_any_write |
| graft-cli/src/lib.rs | 95 | op + -> - | killed by t_cli_03_missing_flag_value_is_usage_error |
| graft-cli/src/lib.rs | 113 | const 2 -> 3 | killed by u_cli_refusal_r01_same_disk_exact_output |
| graft-cli/src/lib.rs | 121 | const 2 -> 3 | SURVIVED, then killed by u_cli_parse_every_value_flag_consumes_exactly_its_value |
| graft-cli/src/lib.rs | 129 | const 2 -> 3 | SURVIVED, then killed by u_cli_parse_every_value_flag_consumes_exactly_its_value |
| graft-cli/src/lib.rs | 155 | const 512 -> 513 | killed by u_cli_plan_reports_decision |
| graft-cli/src/lib.rs | 158 | op false -> true | killed by u_cli_plan_reports_decision |
| graft-cli/src/lib.rs | 160 | op false -> true | killed by u_cli_plan_reports_decision |
| graft-cli/src/lib.rs | 162 | op false -> true | killed by u_cli_plan_reports_decision |
| graft-cli/src/lib.rs | 189 | op == -> != | killed by u_cli_plan_reports_decision |
| graft-cli/src/lib.rs | 206 | op true -> false | SURVIVED, then killed by u_cli_demo_source_is_the_running_system_disk |
| graft-engine/src/boot.rs | 46 | store missing reported Unverified | killed by m_boot_05_unverifiable_means_not_pass |
| graft-engine/src/boot.rs | 49 | store unreadable reported Failed | killed by m_boot_05_unverifiable_means_not_pass |
| graft-engine/src/boot.rs | 84 | disk guid compared with partition guid | killed by m_boot_03_bcd_content |
| graft-engine/src/boot.rs | 56 | loader check kind swapped | killed by m_boot_02_boot_loader_present |
| graft-engine/src/boot.rs | 92 | partition guid compared with disk guid | killed by m_boot_03_bcd_content |
| graft-engine/src/boot.rs | 113 | source digest change reported Unverified | killed by m_boot_04_source_bcd_untouched |
AUDIT COUNT: lib.rs 13, boot.rs 13, device.rs 9, guarded.rs 9, lock.rs 9, snapshot.rs 9, verify.rs 9, build failures skipped 0
READY: engine/e20-audit a3713e1 (merge of main f907f94, supersedes 5977637)
DONE: S1 read-only review of durability, fat32, gpt, layout and policy tests, no test found that cannot fail: 218 of 220 fail under at least one cargo-mutants 27.1.0 mutant of graft-core (945 mutants, 759 caught, 127 missed, 7 timeouts, 52 unviable), the two live-fat tests fail under mutants of fat32.rs with --features live-fat; loop and sweep tests read by hand for empty-input guards; this shows each test can fail, not that every assertion in it matters
REQUEST: core: policy.rs refusal_codes_documented has no caller and no test, both constant-return mutants survive; call it from t_pol_28 or remove it
NOTE: the 127 missed mutants were measured against the five S1 test files only (no lib tests, no reference_vectors), so K19 can expect that number or fewer
READY: engine/s1-review STACKED on engine/e20-audit
NOTE: lead: the user chose A for the real_layout vector on 2026-12-22, a Windows 11 dump from scripts/dump-real-layout.ps1; the dump file is not captured yet, keep the row PENDING
DONE: E21 all 25 survivors of the E20 LEAD sample re-applied by hand and caught; C13 applied at each of its three readers
NOTE: execute_run now reports through the public finish_run so the second environment.txt write can be failed in a test; no behaviour change
E21 TABLE (cargo test -p graft-engine -p graft-cli --locked per mutation)
| Id | Killed by |
|---|---|
| G2 | u_guard_zero_length_write_never_reaches_the_device |
| G6 | u_guard_verify_destination_checks_serial_and_sector_size |
| G8 | u_guard_unaligned_read_never_reaches_the_device |
| G9 | u_guard_every_device_error_arm_is_mapped |
| G10 | u_guard_every_device_error_arm_is_mapped |
| G11 | u_guard_every_device_error_arm_is_mapped |
| G12 | u_guard_flush_reaches_the_device_and_reports_its_failure |
| V1 | u_verify_accumulator_counts_every_byte |
| V2 | u_verify_report_text_is_exact |
| V3 | u_verify_report_text_is_exact |
| L2 | u_lock_reclaim_leaves_a_held_lock_in_place |
| L5 | u_lock_that_cannot_be_read_is_not_free |
| S1 | u_snapshot_empty_extent_is_refused_before_a_snapshot_exists |
| B3 | u_boot_plan_without_windows_partition_is_failed |
| C2 | u_cli_exit_run_stale_lock_is_not_reported_as_held |
| C5 | u_cli_exit_run_blank_serial_stops_at_the_first_check |
| C7 | u_cli_exit_report_and_verify_every_verdict_line |
| C8 | u_cli_exit_report_and_verify_every_verdict_line |
| C9 | u_cli_exit_report_and_verify_every_verdict_line |
| C10 | u_cli_exit_report_and_verify_every_verdict_line |
| C11 | u_cli_source_and_destination_flags_reach_the_disks |
| C13 | u_cli_exit_resume_corrupt_journal_in_each_reader |
| C14 | u_cli_exit_resume_recorded_verdicts |
| C15 | u_cli_exit_finish_run_follows_the_verdict_and_the_environment_write |
| C16 | u_cli_exit_run_engine_error |
NOTE: cargo-mutants 27.1.0 over guarded, verify, lock, snapshot, boot and graft-cli lib.rs, 242 mutants: first run 185 caught, 19 missed, 12 timeouts (test hang), 26 unviable; 17 of the missed now have tests (rerun of the affected functions: 35 caught, 2 missed, 3 unviable)
NOTE: the 2 left are selfcheck `failures += 1` to -= or *=; equivalent under test because every selfcheck input is a constant and no check fails, so the line never runs
NOTE: the plan-error exits of run and resume (2) have no test: build_plan gets fixed demo disks and no flag changes their geometry, so the branch is unreachable from the command line
READY: engine/e21-survivors STACKED on engine/s1-review
NOTE: CI run 51193712239 was red on the windows test jobs (three run tests put evidence in the temp dir, on C:, which the demo source owns, so R17 refuses first; now cfg(unix) like the lock tests) and on ownership (two merge bases, fixed by merging origin/main)
READY: engine/e21-survivors (supersedes 77d3e4e)
DONE: E24 SnapshotSet holds one device per extent and SnapshotBackedSource::open takes &[(start, len)] with devices in the order of the extents; reads are split at every extent edge; m_snap_01 added, m_snap_02 to 05 now run with two extents
NOTE: empty, zero length, out of disk and overlapping extents are refused before create, so no set exists; a device count or size mismatch releases the set
NOTE: winf: E24 changes SnapshotSet.device to devices: Vec<D>; graft-winf snapshot.rs and snapshot_live_tests.rs do not compile until W14. MockSnapshotProvider::with_volume adds a second mock volume
NOTE: cargo-mutants 27.1.0 over snapshot.rs: 49 mutants, 36 caught, 0 missed, 5 timeouts (read_at loop, test hang), 8 unviable
READY: engine/e24-snapshot-set STACKED on engine/e21-survivors, merge with W14: windows jobs that build graft-winf are red on this branch alone
DONE: E26 each run writes to <evidence>/run-<yyyymmdd>T<hhmmss>Z-<pid>, with -2, -3 when the name is taken (Evidence::create_new); run and resume lock <evidence>/run.lock, resume finds it two levels above --journal; run takes the lock before it creates the run directory; an aborted run prints the run directory
NOTE: a journal moved out of its evidence directory locks two levels above where it now lies
NOTE: u_cli_exit_run_engine_error calls end_run with an error, the run directory name is no longer known in advance, so no test can plant a journal.tsv directory in it
NOTE: for LEAD, README usage of report and verify takes the run directory, `<dir>` could read `<run dir>` as in graft --help
NOTE: cargo-mutants 27.1.0 over the E26 diff: 93 mutants, 92 caught, 0 missed, 1 unviable
NOTE: E24 and E26 both append to this file, the later merge conflicts here: keep both blocks
READY: engine/e26-run-ids
DONE: E25 run takes Option<&mut dyn BootWriter> as its last argument; with a writer BootConfig calls install_boot_files, ensure_fallback_loader and read_back and takes the checks from them only; a failed step stops the sequence, Install and StoreMissing are Failed, StoreUnreadable is Unverified (read_back Install was Unverified before); m_boot_01..05 now also go through run, u_boot_run_* pin the call order
NOTE: graft still passes no writer: run and selfcheck use mock devices and a mock writer would report a false PASS. WinBootWriter is called by graft only after E8 connects the Windows devices
NOTE: for LEAD, D-30 puts no condition on the boot step, so the writer also runs after verification found mismatches (verdict is FAIL but the destination may be made bootable); say if BootConfig should skip it then
NOTE: cargo-mutants 27.1.0 over the E25 diff: 14 mutants, 7 caught, 0 missed, 7 unviable
READY: engine/e25-boot-writer STACKED on engine/e26-run-ids
NOTE: CI run 51447279485 was red on traceability, the new tests had ids m_boot_06..10 that TEST-PLAN does not have; fixed
READY: engine/e25-boot-writer (supersedes 7563172)
DONE: E27 run and resume require --confirm-destroy "ERASE <destination serial>" (D-32), exact match, checked by the CLI and again by run before the first write; RunConfig gained confirm_destroy
DONE: E27 FR-W-05: the backup GPT was written before the payloads; PartitionTable now writes the protective MBR, primary header and entries, Flush writes the backup entries and header after Copy
DONE: E27 FR-W-07: run flushes the destination once more in Report, T-WRITE-07 asks for a flush at completion; m_write_01, 02, 05, 06, 07, 08 added, each fails under a hand mutation; 03 and 04 stay with E8
NOTE: for LEAD, ci.yml honesty step is not testing what it says: after `set +e` only its last line sets the step result, so it passed on CI run 51453235026 with the run refused (exit 2, no INCOMPLETE). It needs --confirm-destroy "ERASE DST-SYNTH-001" on the run line and `set -e` again after STATUS=$?. README usage needs the flag too
NOTE: for LEAD, until Flush the end of the destination still holds whatever backup GPT the disk had before the run; FR-W-05 has no step that clears it
NOTE: E23: an interrupted Copy leaves only the primary table, compare that and let Flush write the backup. t_res_01 now expects writes in PartitionTable, Copy and Flush
NOTE: a segment that runs past its partition into the next planned partition is inside the plan ranges, the guard checks the union of ranges, not the partition of the segment
NOTE: cargo-mutants 27.1.0 over the E27 diff: 19 mutants, 16 caught, 1 timeout (parse loop, test hang), 2 unviable
READY: engine/e27-write-confirm STACKED on engine/e25-boot-writer
DONE: E22 FR-R-02: each segment is appended to manifest.tsv and synced before the next source read; copy_partition hands each SegmentRecord to a callback; Copy starts with an empty manifest.tsv; the failed-exit rewrite now keeps the completed segments
REQUEST: LEAD, the E22 job asks for t_res_02 but graft-core durability_tests has that id and tests a fake sink, not run; a second one is SPLIT. Mine are u_res_02_*. If yours is renamed to u_res_<slug>, I rename the order test to t_res_02
NOTE: on the previous runner.rs three of the four u_res_02 tests fail; the stop at the end of Copy passed there already
REQUEST: LEAD, Manifest::record and mark_verified search the whole list, so a copy costs time in the square of the segment count
NOTE: cargo-mutants 27.1.0 over the E22 diff: 2 mutants, 1 caught, 0 missed, 1 unviable
READY: engine/e22-manifest-append STACKED on engine/e27-write-confirm
READY: engine/e22-manifest-append, origin/main merged, no longer stacked
DONE: E29 D-41: with a writer and a verification mismatch BootConfig records Unverified with the reason and calls no writer step; D-42: PartitionTable zeroes the backup entry and header ranges and flushes before the protective MBR (clear_backup_table), 512 and 4096 byte sectors
DONE: E29 class B: m_write_05 and m_write_07 now expect the two zero writes and their flush, u_res_02 counts five table writes
NOTE: E23: clear_backup_table belongs to PartitionTable only, a resume past it must not call it
NOTE: on the previous runner.rs m_write_05, m_write_07 and both new tests fail
NOTE: cargo-mutants 27.1.0 over the E29 diff: 5 mutants, 4 caught, 0 missed, 1 unviable
READY: engine/e29-verify-gate
DONE: E23 D-29: graft_engine::resume runs every phase in a new run directory from the frozen plan.json; PartitionTable only compares the table, Copy writes a segment only when the destination bytes differ; refusals for journal class, serial, size, model, source partition bounds, table, plan.json, manifest and a record that matches no segment; graft resume calls it and exits with the verdict
DONE: E23 the identity note ends with model=, RunConfig.destination_model is new, resume_gate takes the model, graft_cli::resume_with(options, Machine, boot) is the library entry E8 can reuse
DONE: E23 class B: the resume tests now copy instead of printing resume permitted, so a resume with no boot writer is INCOMPLETE, exit 3; t_res_03 and both t_res_05 go through resume
REQUEST: LEAD: t_res_04 and t_res_06 live in graft-core durability_tests, the engine tests through resume are u_res_04 and u_res_06 because a t_ id cannot span two files; rename if the ids should mean the resume path
NOTE: a resume run stopped before Copy leaves a journal that is Restartable or Unsafe, the operator resumes from the older journal
NOTE: graft resume on the mock destination always refuses with a table mismatch, the blank device holds no table; the copy path is tested through resume_with until E8 brings real devices
NOTE: cargo-mutants 27.1.0 over the E23 diff: 59 mutants, every one caught or unviable
READY: engine/e23-resume
DONE: E30 D-44: the CancelToken is tested before each Copy and Verify segment and before BootConfig; a cancelled run ends ABORTED with journal, manifest, verdict, environment and log written and can be resumed; RunConfig.progress publishes the phase and the total, written and verified bytes
DONE: E30 class B: a cancel before the table write now writes manifest, environment and log too; copy_partition takes CopyOptions, verify_records takes the token and the progress value
NOTE: WINF W19: graft_engine::Progress is cloneable, read() returns ProgressSnapshot {phase, total_bytes, written_bytes, verified_bytes}; written counts every segment Copy has passed, including the ones resume leaves unchanged
NOTE: a cancel before BootConfig leaves Verify open in the journal so resume accepts it; BootConfig and Report do not look at the token
NOTE: cargo-mutants 27.1.0 over the E30 diff: 40 mutants, the first run missed 4 (Stage::cancel and the mark_verified match), tests added, all 4 caught on rerun, the rest caught or unviable
READY: engine/e30-cancel
DONE: standby mutation audit of graft-engine on 129c41c, runner.rs and mock.rs left out: 327 mutants, 280 caught, 33 unviable, 9 timeouts (hangs), 5 missed
DONE: the 5 missed now fail a test: u_cancel_check_fails_only_after_cancel, u_evid_exists_is_true_only_for_a_written_file, u_evid_dot_dot_is_resolved_before_the_disk_check
NOTE: LEAD, an E28 of mine was written before R81 was read, it is on no remote branch
NOTE: LEAD, D-34 and D-35 need --evidence "$RUNNER_TEMP/graft-evidence" --accept-warnings DST-SYNTH-001 in the honesty step, it still exits 3 INCOMPLETE
NOTE: LEAD, demo-size mock copies take about 1 GB each, more of them in cli_tests got the test binary killed for memory and cargo-mutants counted the kill as caught
READY: engine/standby-mutation-audit
DONE: standby mutation audit of runner.rs on 7155b64: 182 mutants, 154 caught, 20 unviable, 2 timeouts (hangs), 6 missed, all 6 now fail a test
DONE: the tests are u_boot_windows_entry_must_match_the_plan_exactly, u_esp_a_read_that_ends_at_the_partition_end_is_allowed, u_verify_reads_a_record_longer_than_one_chunk
NOTE: the audit ran before E8 was merged, E31 covers what E8 changed
READY: engine/standby-runner-audit

## E31: attack on E28 and E8

REQUEST: lead: graft-cli/src/lib.rs:959 resume takes the run lock, which creates a file beside the journal, before the typed serial check (963) and the R17 check (1000), so a refused resume can write on the source disk
REQUEST: lead: graft-cli/src/windows.rs:336 resume takes the VSS snapshot, locks the destination volumes and opens it for writing before policy and --accept-warnings are settled (lib.rs:1008, 1025), run settles them first
REQUEST: lead: graft-cli/src/windows.rs:274 the boot writer always compares SourceStore::System, with --source naming another disk the source BCD check reads the running PC's store and never the source's
REQUEST: lead: graft-cli/src/windows.rs:58 Disk::new overwrites the serial read from the handle with the enumerated one, so open_reading (202) and the serial check in verify_destination never compare the disk that was opened
REQUEST: lead: graft-cli/src/windows.rs:254 AutoMountGuard is restored only by Drop, which discards the error, so automount can stay off with no message
REQUEST: lead: graft-engine/src/recheck.rs:198 the content check holds when it re-hashed nothing (a plan with no WinRE or data partition), and verify exits 0
REQUEST: lead: graft-engine/src/runner.rs:1198 resume compares source index and bounds only (D-29), another source disk with the same bounds is accepted now that disks are real
NOTE: no path found where run writes a partition before every refusal, confirmation and warning is settled; the snapshot is released on early returns by Drop
NOTE: findings are from reading the code, windows.rs was not run, this machine is Linux

DONE: E31 mutation audit, 49 viable mutants (23 in recheck.rs, 26 in the named lib.rs functions), 7 survived, none open, 9 more were unviable

| file | line | mutation | result |
| --- | --- | --- | --- |
| graft-cli/src/lib.rs | 545 | delete ! in preflight | killed |
| graft-cli/src/lib.rs | 545 | replace match guard !value.trim().is_empty() with false in preflight | killed |
| graft-cli/src/lib.rs | 545 | replace match guard !value.trim().is_empty() with true in preflight | killed |
| graft-cli/src/lib.rs | 563 | delete ! in preflight | killed |
| graft-cli/src/lib.rs | 678 | delete ! in load_run_record | killed |
| graft-cli/src/lib.rs | 693 | replace verify_destination -> i32 with -1 | killed |
| graft-cli/src/lib.rs | 693 | replace verify_destination -> i32 with 0 | killed |
| graft-cli/src/lib.rs | 693 | replace verify_destination -> i32 with 1 | killed |
| graft-cli/src/lib.rs | 694 | delete ! in verify_destination | killed |
| graft-cli/src/lib.rs | 700 | replace * with + in verify_destination | survived, now killed by u_cli_verify_reads_only_a_disk_of_the_planned_size |
| graft-cli/src/lib.rs | 700 | replace * with / in verify_destination | survived, now killed by u_cli_verify_reads_only_a_disk_of_the_planned_size |
| graft-cli/src/lib.rs | 701 | replace != with == in verify_destination | killed |
| graft-cli/src/lib.rs | 701 | replace < with <= in verify_destination | killed |
| graft-cli/src/lib.rs | 701 | replace < with == in verify_destination | killed |
| graft-cli/src/lib.rs | 701 | replace < with > in verify_destination | survived, now killed by u_cli_verify_reads_only_a_disk_of_the_planned_size |
| graft-cli/src/lib.rs | 701 | replace \|\| with && in verify_destination | survived, now killed by u_cli_verify_reads_only_a_disk_of_the_planned_size |
| graft-cli/src/lib.rs | 718 | replace == with != in verify_destination | killed |
| graft-cli/src/lib.rs | 718 | replace \|= with &= in verify_destination | killed |
| graft-cli/src/lib.rs | 719 | replace == with != in verify_destination | killed |
| graft-cli/src/lib.rs | 719 | replace \|= with &= in verify_destination | killed |
| graft-cli/src/lib.rs | 925 | replace resume_cancellable -> i32 with -1 | killed |
| graft-cli/src/lib.rs | 925 | replace resume_cancellable -> i32 with 0 | killed |
| graft-cli/src/lib.rs | 925 | replace resume_cancellable -> i32 with 1 | killed |
| graft-cli/src/lib.rs | 955 | replace == with != in resume_cancellable | killed |
| graft-cli/src/lib.rs | 963 | delete ! in resume_cancellable | killed |
| graft-cli/src/lib.rs | 1021 | delete ! in resume_cancellable | killed |
| graft-engine/src/recheck.rs | 44 | replace recheck -> Vec<Check> with vec![] | killed |
| graft-engine/src/recheck.rs | 75 | replace != with == in table_check | survived, now killed by u_cli_verify_names_the_part_that_differs |
| graft-engine/src/recheck.rs | 100 | replace copied -> impl Iterator<Item =&TargetPartition> with ::std::iter::empty() | killed |
| graft-engine/src/recheck.rs | 102 | replace == with != in copied | killed |
| graft-engine/src/recheck.rs | 106 | replace * with + in planned | killed |
| graft-engine/src/recheck.rs | 106 | replace * with / in planned | killed |
| graft-engine/src/recheck.rs | 106 | replace planned -> Vec<(u64, u64)> with vec![(0, 0)] | killed |
| graft-engine/src/recheck.rs | 106 | replace planned -> Vec<(u64, u64)> with vec![(0, 1)] | killed |
| graft-engine/src/recheck.rs | 106 | replace planned -> Vec<(u64, u64)> with vec![(1, 0)] | killed |
| graft-engine/src/recheck.rs | 106 | replace planned -> Vec<(u64, u64)> with vec![(1, 1)] | killed |
| graft-engine/src/recheck.rs | 106 | replace planned -> Vec<(u64, u64)> with vec![] | killed |
| graft-engine/src/recheck.rs | 109 | replace + with * in planned | killed |
| graft-engine/src/recheck.rs | 109 | replace + with - in planned | killed |
| graft-engine/src/recheck.rs | 118 | replace += with *= in manifest_check | killed |
| graft-engine/src/recheck.rs | 118 | replace += with -= in manifest_check | killed |
| graft-engine/src/recheck.rs | 119 | delete ! in manifest_check | killed |
| graft-engine/src/recheck.rs | 120 | replace += with *= in manifest_check | killed |
| graft-engine/src/recheck.rs | 120 | replace += with -= in manifest_check | killed |
| graft-engine/src/recheck.rs | 124 | replace == with != in manifest_check | killed |
| graft-engine/src/recheck.rs | 126 | replace == with != in manifest_check | killed |
| graft-engine/src/recheck.rs | 142 | replace label -> String with "xyzzy".into() | survived, now killed by u_cli_verify_names_the_part_that_differs |
| graft-engine/src/recheck.rs | 142 | replace label -> String with String::new() | survived, now killed by u_cli_verify_names_the_part_that_differs |
| graft-engine/src/recheck.rs | 183 | replace != with == in content_check | killed |

READY: engine/e31-attack

NOTE: lead: R91 gives S3, it has been DONE since `engine/s3-fault-matrix`; `MockFault` still has six variants and the three S3 tests pass on main b8352a9. E34 waits for `E33 merged`, the standby queue is otherwise done
NOTE: lead: I began E33 before R91 reached me, that branch is not pushed and is dropped
NOTE: lead: seen on `lead/e33` 5b46509 ahead of E34, not tested: `after_resume_preflight` calls `open_devices` when preflight returns `Complete`; `graft` does not reach it because `resume()` calls `completed_resume` first
READY: engine/queue-note

## E34: attack on E33 and E32

REQUEST: lead: graft-engine/src/runner.rs:1353 a resume whose destination table differs from plan.json is refused only after graft-cli/src/windows.rs has taken the snapshot (258), locked the destination volumes (262) and opened it for writing (263), and lib.rs has taken the run lock (1142); nothing is written, D-54 (a) does not list this refusal, the comparison only reads so it could be settled first
NOTE: D-54 (b) a destination serial mismatch is likewise found at windows.rs:263, after the snapshot and the volume locks, nothing is written
NOTE: windows.rs is not compiled here, so no test or mutation of mine covers its wiring of after_resume_preflight, Named and RestoreOnDrop, the 11 mutants in that file all survive for that reason
NOTE: E32 is tested with an injected clock, I did not run a real migration to read the durations
NOTE: no other path found that writes, locks or snapshots before a D-54 (a) refusal

DONE: E34, cargo-mutants on the E33 and E32 source diff at 415cac3: 44 mutants, 21 caught, 9 unviable, 14 missed (11 in windows.rs, 3 in lib.rs); two fixes or parts of fixes had no test, both closed by u_cli_resume_refusals_come_before_the_run_lock_is_taken and u_cli_a_named_disk_passes_reads_writes_and_flushes_to_the_disk_it_wraps

| hand mutation | result |
| --- | --- |
| resume_cancellable takes the run lock before the preflight | survived, now killed |
| Named read_at, write_at, flush do nothing (cargo-mutants) | survived, now killed |
| preflight without the destroy phrase check | killed |
| preflight without the run lock inspection | killed |
| preflight without R17 | killed |
| preflight without the warnings check | killed |
| preflight without resume_admit | killed |
| Named accepts any serial | killed |
| Named stand-in accepts a non-blank serial | killed |
| content check holds with nothing re-hashed | killed |
| source model not compared | killed |
| copy duration left at zero | killed |
| verify duration left at zero | killed |

READY: engine/e34-attack

## E35: FR-D, FR-C, FR-V, FR-R and FR-E against the code

REQUEST: lead: FR-D-05 (and R08) not met: graft-winf/src/volume.rs:368 reads sector 0 through the volume device, where an unlocked BitLocker volume shows decrypted NTFS, so `-FVE-FS-` is not seen; the running source Windows volume is always unlocked, so an encrypted system disk would be accepted and cloned as plaintext. Reading that sector from the physical disk at the volume offset sees the signature locked or not; D-12 names the volume device and needs amending. Reasoned from the BitLocker filter driver decrypting volume reads, not reproduced, no encrypted machine here
REQUEST: lead: FR-V-04 and FR-V-07 not met: runner.rs:442 and :449, a cancel or a destination read error during Verify drops the partial report, so mismatches already found are lost: verdict.txt says ABORTED or INCOMPLETE with `segments mismatched 0` and no first mismatch. Probe: bit flip in the first ESP segment, then cancel or a read error on a later segment
REQUEST: lead: FR-V-07 not met: runner.rs:1107 failed_exit_verdict ignores outcome.mismatches, so an error after Verify (the Report flush, a journal write) puts ABORTED or INCOMPLETE above a body that says `verdict FAIL`, and `graft report` exits 3, not 1. Probe: bit flip plus a failpoint at Exit of Verify
REQUEST: lead: FR-E-06 not met: evidence.rs:269 compares path text, so `\\localhost\C$\runs` or `\\?\UNC\localhost\C$\runs` is not on `C:\` and the run directory lands on the source disk. Probe: path_is_on_disk is false for both; that canonicalize keeps the UNC form is from reading, not run on Windows
REQUEST: lead: FR-R-01 not met for Phase::Snapshot: no journal entry carries it, the snapshot is taken at graft-cli/src/windows.rs:260 before the run directory and journal exist. No destination write comes before it; journal it or amend the requirement

NOTE: the runner.rs and evidence.rs items are ENGINE files, ENGINE takes them if queued
NOTE: read and found met: FR-C-01 to C-07, FR-D-01 to D-04, D-06 and D-07 (with D-17 and D-46), FR-V-01, V-02, V-03, V-05, V-06, FR-R-02 to R-06, FR-E-01 to E-05
NOTE: FR-E-04 is met by environment.txt (T-EVID-04); verdict.txt, all that `graft report` prints, has no serial, model, capacity or sector size
NOTE: a REFUSED verdict.txt reads `verdict ABORTED` on line 3, the body computes its own verdict from an empty outcome
NOTE: REFUSALS.md says a failed detection call surfaces as REFUSED, windows.rs:98 reports a failed enumeration as ABORTED, exit 3
NOTE: FR-C-02, without elevation only the elevation refusal is printed, the other findings cannot be gathered
NOTE: FR-R-02, the destination is flushed only after the last segment (runner.rs:429), safe because resume compares bytes and never skips on a record
NOTE: the engine's own refusal returns leave no manifest.tsv or log.txt; graft makes the same checks before the run directory exists, so it does not reach them

DONE: E35, five requirements not met: FR-D-05, FR-V-04, FR-V-07, FR-E-06, FR-R-01
READY: engine/e35-reaudit

## E36: the E35 findings

- (a) mismatches found before a cancel or read error are kept. With any mismatch, `run` and `resume` return FAIL (verdict.txt, printed summary, exit 1, `graft report`) whatever fails later; `RunReport.stopped` carries the later error
- (b) the run directory must be under a mount point of a disk that is neither source nor destination, longest mount point wins, checked on the typed and the canonical path before anything is created
- (c) the snapshot is taken by `BlockDevice::prepare`, inside a journalled Phase::Snapshot; automount is switched off after the snapshot, not before
- (d) a failed detection call is REFUSED; line 3 of verdict.txt states the recorded verdict
- (e) verdict.txt carries serial, model, capacity and sector size of both disks
- every new test fails with its fix removed; the calls in windows.rs are cfg(windows) and have no unit test

NOTE: lead: R17 now needs a third disk for evidence, REFUSALS.md and LIMITS.md do not say so
NOTE: lead: `main` with D-56 is merged into this branch, the windows.rs conflict is resolved to the hook, so automount still goes off after the snapshot
NOTE: winf: graft-gui does not show `RunReport.stopped`

DONE: E36
READY: engine/e36-findings

## Standby: audit of E36

STACKED on engine/e36-findings

- cargo-mutants over the E36 lines, windows.rs left out: 51 mutants, 43 caught, 8 unviable, 0 missed
- hand mutations found five that survived: the failed verdict dropping identity or taking its verdict line from the outcome, a partial verify counting only what it read, a failed after-snapshot step being ignored, a refusal without `stopped`; each now fails a test
- fixed: a snapshot step that failed with anything but a refusal left a run directory without verdict.txt, it now records ABORTED
- source reads before the snapshot: none found, resume_check and `verify` read only the destination

DONE: standby audit of E36
READY: engine/e36-survivors

## E37: automounting already off

STACKED on engine/e36-survivors

- D-58: `run` and `resume` ask `auto_mount_enabled()` before the snapshot; off prints one warning naming `mountvol /E` and writes it as the first line of log.txt, a failed query is REFUSED
- the line is written when the run directory is made, so a run the engine refuses keeps it
- every new test fails with its part of the change removed; the query call in windows.rs is cfg(windows) and has no unit test

NOTE: winf: in the GUI the warning reaches only log.txt, `graft-gui` calls `run_on_this_machine` and has no console

DONE: E37
READY: engine/e37-automount

## E38: resume against real virtual disks

- `w_cli_02`: a run cancelled during Copy resumes to PASS, payload equal. With resume copying nothing (probe/e38-resume-copies-nothing, run 52390283689) it fails: verdict ABORTED, bcdboot cannot load from the empty volume
- `w_cli_03`: the destination is detached and reattached with automounting on. Windows mounts it at `E:\` and `resume` refuses, unchanged. Exact output (run 52395461435):
  `R02  REFUSAL   Destination is in use — E:\`
  `resume refused: no device was written`
- the user removes that letter, `mountvol E:\ /D` from an administrator prompt (or Remove in Disk Management), and runs the same `resume` again: PASS, payload equal
- found by `w_cli_03` and fixed: after the letter was removed, resume copied and verified 238 of 238 segments and then ended FAIL, `boot install failed: FindFirstFileW failed with Win32 error 21` (run 52390269126). `with_devices` held the destination volume locks while the boot writer mounted the same volume. They are now released when the boot writer is first called (`UnlockedForBoot`), every raw write is done by then

NOTE: winf: `run_live_tests.rs` also holds its volume locks across `run`; it never reaches a volume that keeps its GUID, so it does not see this

REQUEST: lead: boot-test failed with `phase install did not finish in 100 minutes`, before graft runs, in runs 52185893981, 52231394041 and 52395555132; E38 passed on the rerun 52412585880

DONE: E38
READY: engine/e38-live-resume

## E39: the machine is kept awake

- D-59: `run_on_this_machine`, `resume_on_this_machine` and `verify` hold `graft_winf::KeepAwake` from entry to return, so the command line and the window both do. A failed request is one warning on stderr, never a stop
- `u_cli_the_machine_*` take the guard around a mock run that passes, fails and is cancelled; they fail if it is dropped early or never released. The three calls in windows.rs are cfg(windows) and no test sees them

NOTE: lead: in the window a failed request cannot be seen, it goes to stderr only and not to log.txt; say if it should, as D-58 does

DONE: E39
READY: engine/e39-keep-awake

## E41: probe lists what is on each disk

- `disks_report` prints, between each disk and its verdict, one line per volume (letter or `no letter`, label, file system, size) in disk order, or `blank, no partition table` or `no volumes Windows can see; it may still hold data`
- `u_cli_probe_*` cover a disk with volumes, a blank one and a partitioned one without volumes; they fail with the listing, the order or either sentence removed
- `w_cli_04` reads the lines under a disk, and now expects the sentence for a partitioned disk without volumes before the verdict: the test disk is GPT and empty

NOTE: winf: `volume_line` and the two sentences repeat `graft-gui/src/request.rs`; the window could take them from graft-cli

DONE: E41
READY: engine/e41-probe-volumes

## E42: the requirements E35 did not trace

Standby review asked for by the owner while the queue says wait. FR-P, FR-S, FR-W, FR-B and FR-U read against `main` at 051485c. No code changed.

REQUEST: lead: FR-P-06 not met with `--seed`: `build_plan` derives every GUID from the seed and never compares them with the source's. A source that is itself a copy made with the same seed gets identical GUIDs on the destination. Probe: source `unique_guid`s set to `Guid::derive(seed, n)`, 4 of 4 planned GUIDs equal the source's. `run` accepts `--seed`
REQUEST: lead: FR-S-01 and FR-S-02 against D-28: a volume with no drive letter or folder mount point is read live from the raw disk (graft-cli/src/windows.rs `mounted_copies`). SPEC and LIMITS do not say so. A data volume whose letter was removed can change during the copy, and verify compares with what was read, so it would not show
REQUEST: lead: FR-S-03 not met: the 300 s timeout applies to each asynchronous VSS step (graft-winf/src/snapshot.rs `wait`), not to creating the snapshot, which can take several times that without an abort. From reading
REQUEST: lead: FR-B-03 partly met: the loader's `device` element is compared with the destination, `osdevice` is not (graft-winf/src/boot.rs `read_destination`, `BootReadBack` has no field for it). `bcdboot` writes both alike, so no failing run is known. From reading
NOTE: lead: FR-P-05, `plan.json` has no duration class and no free-space delta, which the text has (probe), and `graft plan` prints no JSON
NOTE: read and found met: FR-P-01 to P-04, P-07, P-08, FR-S-04, S-05, FR-W-01 to W-08 (W-08 with the store rewrite D-26 records), FR-B-01, B-02, B-04, B-05, FR-U-01 to U-07
NOTE: for the first real PC, `validate_source` refuses a source whose partition numbers are not in the order of their positions on disk (FR-P-03); if `plan` reports it, that is this rule

DONE: E42 review
READY: engine/e42-reaudit

## B1 from AGENT-TASKS.md

NOTE: lead: the owner uploaded AGENT-TASKS.md to main (ff34e14). ENGINE takes B1 now, on `engine/b1-failed-phase`. B2, B4, B5, B6, B7 and B8 are also in this lane, none started

## E43: AGENT-TASKS B1 and B6

B1: a failed table write, copy or verification now ends its phase with `failure` and persists it, so the phase stays open. Before: a failed copy was classified `Resumable(Flush)`, a failed verification `Unsafe` at BootConfig. A table comparison refused on resume is treated the same, so that new journal is `Unsafe`; the earlier run directory is unchanged. Tests `u_jrn_a_failed_*`, `u_jrn_a_refused_*`.
B6: a fresh run checks cancel before the snapshot and again before the destroyed mark. Resume keeps the mark, its destination is already written. Tests `u_jrn_a_cancel_*`.
Each new test fails with its fix removed. The branch keeps the name it was claimed under.
REQUEST: lead: STATUS and the website if they describe either behaviour.

DONE: E43
READY: engine/b1-failed-phase 893032d

## E44: AGENT-TASKS B2, first half (D-64)

`graft verify` now ends "partly checked, not every copied partition was re-read" with exit 3 when a copied partition was skipped. A failed check still exits 1. With an ESP or Windows partition in the plan it can no longer exit 0. Tests `u_cli_verify_never_passes_a_changed_windows_partition`, `u_cli_verify_of_a_run_is_partly_checked_and_writes_nothing`; `w_cli_01` now expects 3.

REQUEST: lead: `scripts/boot-test/host.py` passes on `GRAFT-MIGRATED run=0 verify=0`, which is now `verify=3`. `boot-test` fails on this branch until that line changes, so it was not run here
REQUEST: lead: STATUS, README and the website if they describe `verify`

DONE: E44
READY: engine/e44-partly-checked 69f05c2

## E45: AGENT-TASKS B4 and B8

`selfcheck` exits 1 when a check fails, on both builds. `--help`, `-h` and `help` as the first argument exit 0. `--version` prints the package version and the 12-digit commit, which the new `graft-cli/build.rs` reads from git (`unknown` outside a checkout). Both help texts say exit 3 is ABORTED or INCOMPLETE. Tests `u_cli_selfcheck_with_a_failed_check_exits_one`, `u_cli_help_is_accepted_first_and_exits_zero`, `u_cli_version_names_the_release_and_the_commit`.
NOTE: lead: the CI selfcheck step needs no change for the exit code. It runs under `shell: bash`, which stops on a failing command substitution.
REQUEST: lead: STATUS, README and the website if they list the command line.

DONE: E45
READY: engine/e45-selfcheck-help a7d17a5

## E46: AGENT-TASKS B7

`GuardedWriter::write` and `flush` use `map_device_error`, as `read` does. A removed disk is now `Aborted` whichever operation meets it, a short write is `GraftError::ShortWrite`, and a device cancel during a write is a cancel. One visible change: a disk removed at the Report phase flush ends ABORTED, it was INCOMPLETE. Tests `u_guard_every_device_error_arm_is_mapped` (all three operations) and `t_copy_04_short_write_detected`, which now asserts the `ShortWrite` variant (T-COPY-04).

DONE: E46
READY: engine/e46-error-kinds 9db0dc5

## E47: design of `graft repair-boot` (AGENT-TASKS B5), sent before the code

Command: `graft repair-boot --journal <run>/journal.tsv --confirm-serial <s> --confirm-destroy "ERASE <s>"`, plus `--source`, `--destination`, `--accept-warnings` as `resume`.
Refused, with nothing written, unless all hold: the run lock is free; both confirmations; the policy check and accepted warnings as `resume`; evidence on neither disk; destination serial, capacity, sector and model and source serial and model match the journal; the journal is not complete; its last `Verify` entry is an exit with `0 mismatches`; `manifest.tsv` marks every planned segment verified; the destination table matches `plan.json`; the destination has no mounted volume.
Writes: the boot step and read-back only, through the existing `BootWriter`. The disk handle Graft itself holds is opened for reading. No snapshot, no copy, no table write.
Runner change: `manifest.tsv` is saved with its verified marks before `Verify` is journaled as exited, so a run killed in the boot step can be repaired.
Evidence: a new run directory. Its journal is the earlier one up to the `Verify` exit, then `BootConfig`, `Report` and, on PASS, `Done`, so a second repair works from either.
Limit: PASS rests on the recorded verify. The copy is not read again, so writes made to it since (booting it, mounting it) are not seen.

## E47: built as designed above

Engine `repair_admit`, `repair_check`, `repair_boot`; `graft repair-boot` on both builds. A refused `resume` of a verified copy now names `repair-boot`. Tests `u_repair_*` (8), `u_cli_repair_boot_*`, `u_cli_resume_points_at_repair_boot_after_a_failed_boot_step`, live `w_cli_05_a_run_left_at_the_boot_step_is_repaired_to_pass`.
NOTE: lead: like `resume`, `repair-boot` refuses a destination with a mounted volume. After a restart Windows can give the copy drive letters, which must be removed first. Worth a line in LIMITS.
REQUEST: lead: STATUS, README, LIMITS and the website list the new command and say its PASS rests on the recorded verify.

NOTE: lead: CI on this branch is red only in `w_cli_01`: `VSS writer MSMQ Writer failed, HRESULT 0x800423F2`, as on `main` at 3426448. `w_cli_05` passed and the boot test passed (run 53103876727). W41 retries this writer timeout.
DONE: E47
READY: engine/e47-repair-boot 480a117

## E48: D-68, bounded retries

Source reads, and every destination read and write the run makes, including the table and `kept` reads of a resume, are tried three times, 500 ms apart, on `DeviceError::Io` only. Flush, disconnect, short transfers and cancel are tried once. Each retry is a line in the run's `retries.tsv` (operation, offset, length, attempt, error). A retry that cannot be recorded is not made.
Not retried, because there is no run directory yet or none at all: the checks `resume` and `repair-boot` make before it creates one, and `graft verify`.
Tests `u_retry_*` (6). `u_guard_write_accounting_follows_the_device` and `u_guard_every_device_error_arm_is_mapped` now expect three attempts for `Io`.
NOTE: lead: a run can reach PASS after retries and nothing on screen says so. A disk that needs them may be failing, so a line in the command line and the window is worth a job.
REQUEST: lead: STATUS, LIMITS and the website on retries.

DONE: E48
NOTE: lead: E48 was already built when R115 put E50 first. CI before this merge was red only in `w_cli_01`, on the writer timeout W41 has since fixed.
READY: engine/e48-retries f210c8b

## E50: D-72, a stale run lock is taken over

`run`, `resume` and `repair-boot` take over a lock whose process is gone, or that was written before this boot, once their confirmations pass, and warn with the process id. A live lock is refused. An unreadable lock is refused as `run lock unusable:` with its path. A run refused by a confirmation leaves the stale lock as it was. Two programs started over one stale lock are serialised by `run.lock.takeover`. A lock from another boot id is not taken while its process is alive and either boot id is `unknown`.
Tests `u_cli_run_goes_on_past_a_stale_lock`, `u_cli_resume_goes_on_past_a_stale_lock`, `u_cli_repair_boot_goes_on_past_a_stale_lock`, `u_cli_repair_boot_refuses_a_live_lock`, `u_cli_resume_refuses_an_unreadable_lock_and_names_it`, `u_lock_takeover_*`.
REQUEST: lead: STATUS, LIMITS and the website on the takeover, where they say a stale lock must be deleted by hand.
DONE: E50
READY: engine/e50-stale-lock 97cf636

## E51: D-73, a run that needed retries says so

When a run, a resume or a repair-boot leaves `retries.tsv` with lines, `graft_cli::warn` says how many reads and how many writes were retried, that a disk may be failing, and where the file is. The verdict is unchanged.
Tests `u_cli_run_says_that_a_read_was_retried`, `u_cli_run_without_retries_says_nothing_about_them`, `u_cli_resume_says_that_a_write_was_retried`.
NOTE: lead: `repair-boot` makes no retried device read or write today, its table reads are checks made once, so the line is wired there but cannot appear and has no test.
REQUEST: lead: STATUS, LIMITS and the website on the warning.
DONE: E51
READY: engine/e51-retry-warning bf9f783

## E49: D-69, the copy and verify loop, measured

`m_perf_02_the_copy_and_verify_loop_is_measured` (release, Linux, so the CI memory job prints it) runs 676 MiB in 169 segments between two file-backed devices on a 2 core cloud VM. Reads come from the page cache and `fsync` is nearly free there, so these are not disk speeds.

| | MB/s or ms |
|---|---|
| source read | about 7000 MB/s |
| BLAKE3 | about 6000 MB/s |
| write | about 4500 MB/s |
| manifest sync | 0.07 to 0.10 ms a segment |

Median of 12 runs, before and after reusing the segment buffers:

| | before | after |
|---|---|---|
| copy phase, with the device flush | 658 ms | 631 ms |
| verify phase | 240 ms (234 to 250) | 210 ms (204 to 219) |
| whole run | 911 ms | 847 ms |

Kept: the buffer reuse. Not done: batched manifest sync, 169 syncs cost about 17 ms here. A USB stick holding the evidence may be far slower, which only a real machine can show.
Not done: a reader and writer pipeline. Disks are much slower than the hash, so the gain is in overlapping the source read with the destination write, and neither Windows device can move to another thread (`graft-winf` `Handle` is a raw pointer, the snapshot provider is COM). By arithmetic, not measurement, two equally fast disks would copy nearly twice as fast.
REQUEST: lead: decide whether the pipeline is worth a WINF job to make the devices `Send`, best after one real run shows `copy_millis`.
DONE: E49
READY: engine/e49-throughput aa57141
