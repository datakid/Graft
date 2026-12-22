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
