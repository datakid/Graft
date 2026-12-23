# Mutation log

Owner: LEAD. Each row is a change made to a scratch copy of main, the test run, and what failed. The copy was restored and compared to main after every row. A row with no failing test is a hole and gets a job.

Toolchain: stable, separate `CARGO_TARGET_DIR` per scratch copy so no stale test binary is reused.

## Gate scanners

| Id | Mutation | Where | Run | Failed |
|---|---|---|---|---|
| A1 | trailing `// note` appended | `crates/graft-core/src/guid.rs` | `cargo test -p graft-core --test suite_audit` | `audit_01_no_code_comments_in_sources` |
| A2 | `[dependencies.surf]` table added | `crates/graft-cli/Cargo.toml` | same, without `--locked` because the lockfile changes | `audit_13_no_network_crates_in_manifest` |
| A3 | `Code::W01` added to the refusal arm | `crates/graft-core/src/policy.rs:141` | same | `audit_08_refusal_severity_partition_is_exact` |
| A4 | `const PROBE: &str = "--force";` appended | `crates/graft-cli/src/lib.rs` | same | `audit_07_no_override_flags_exist` |
| A5 | `fn t_pol_99_bogus` added | `crates/graft-core/tests/policy_tests.rs` | `cargo test -p graft-core --test traceability` | `trace_gate_complete`, rename count 95 to 96 |

Baseline before every row: audit 14 of 14 pass.

## Engine tests

| Id | Mutation | Where | Failed |
|---|---|---|---|
| M1 | `SegmentDigest::matches` returns true | `crates/graft-engine` | `t_verify_01`, `t_verify_02`, `t_verify_03`, `t_verify_06` |
| M2 | resume serial check disabled with `if false && ...` | `crates/graft-engine/src/runner.rs` | `t_res_03` |
| B1 | missing store maps to `Unverified` instead of `Failed` | `crates/graft-engine/src/boot.rs` | `m_boot_05_unverifiable_means_not_pass` |
| B2 | entry count test `!= 1` becomes `== 0` | same | `m_boot_03_bcd_content` |
| B3 | disk GUID comparison removed | same | `m_boot_03_bcd_content` |
| B4 | partition GUID comparison removed | same | `m_boot_03_bcd_content` |
| B5 | source BCD digest change ignored | same | `m_boot_04_source_bcd_untouched` |
| B6 | loader always reported present | same | `m_boot_02_boot_loader_present` |
| B7 | unreadable store maps to `BcdReferencesDestination` | same | `m_boot_05_unverifiable_means_not_pass` |
| B8 | mock ignores the loader flag | `crates/graft-engine/src/mock.rs` | `m_boot_02_boot_loader_present` |
| B9 | mock digest flag constant true | same | `m_boot_04_source_bcd_untouched` |

## Core tests

| Id | Mutation | Where | Failed |
|---|---|---|---|
| C1 | last usable LBA back to `N - 35` | `crates/graft-core/src/layout.rs` | `t_plan_04_gpt_reservations`, `u_plan_equal_size_destination_accepts_end_at_last_usable` |
| C2 | last usable LBA `N - 33` | same | same two |
| C3 | GUID bytes 6 and 7 swapped in `to_canonical` | `crates/graft-core/src/guid.rs` | `t_gpt_11_guid_wire_order`, `t_gpt_12_guid_text_parity`, `t_gpt_18_guid_derive_stability` |
| C4 | zero used bytes no longer gives `None` | `crates/graft-core/src/facts.rs` | `t_plan_20_windows_used_ratio` |
| C5 | long name entries no longer parsed | `crates/graft-core/src/fat32.rs` | `t_fat_02_boot_loader_found`, `t_fat_09_cache_of_paths_is_exact`, `t_fat_11_cluster_chain_followed` |
| F1 | Verify removed from the resumable phases | `crates/graft-core/src/journal.rs` | `t_res_14_every_boundary_classified`, `t_res_16_resume_phases_are_exact_set` |
| F2 | destroyed flag starts true | same | `t_res_15_destroyed_flag_recorded` |
| F3 | `Phase::next` skips a phase | same | `t_res_17_phase_next_chain` |
| F4 | R03 raised together with R02 | `crates/graft-core/src/policy.rs` | `t_pol_03_mounted_volume` |

## Winf tests

| Id | Mutation | Where | Failed |
|---|---|---|---|
| D1 | maximum sector size 8192 | `crates/graft-winf/src/align.rs` | `u_align_unsupported_sector_sizes_are_refused` |
| D2 | partial sector length accepted | same | `u_align_partial_sector_lengths_are_refused`, `u_align_whole_sector_check_returns_the_sector_count` |
| D3 | round up adds a whole sector | same | `u_align_round_up_overflow_edges`, `u_align_round_up_reaches_the_next_whole_sector` |
| D4 | buffer alignment 512 | same | `u_align_every_buffer_address_is_4096_aligned` |
| D5 | write protect code 20 | `crates/graft-winf/src/error.rs` | `u_error_win32_codes_are_the_published_values`, `u_error_write_protect_becomes_read_only`, `u_error_codes_adjacent_to_the_mapped_ones_are_not_mapped` |
| D6 | no such device code unmapped | same | `u_error_vanished_device_codes_become_disconnected_with_the_full_message` |
| D7 | mutable view one byte short | `crates/graft-winf/src/align.rs` | `u_align_writes_are_visible_through_the_shared_view_and_stay_in_bounds` |
| D8 | allocation not zeroed | same | same |
| D9 | zero length accepted | same | `u_align_buffer_is_never_empty`, `u_align_whole_sector_check_returns_the_sector_count` |

## Engine snapshot

| Id | Mutation | Where | Failed |
|---|---|---|---|
| S1 | drop no longer releases the snapshot | `crates/graft-engine/src/snapshot.rs` | `m_snap_04_snapshot_release_on_every_path` |
| S2 | extent read from the raw disk | same | `u_snap_reads_route_by_extent`, `u_snap_snapshot_read_error_never_falls_back` |
| S3 | extent read one byte too far | same | `u_snap_reads_route_by_extent` |
| S4 | write succeeds | same | `u_snap_source_is_read_only` |
| S5 | source reports writable | same | `u_snap_source_is_read_only` |
| S6 | undersized snapshot accepted | same | `u_snap_undersized_snapshot_device_released_and_refused` |
| S7 | read straddling the extent start goes to the raw disk | same | `u_snap_reads_route_by_extent` |
| S8 | explicit release then drop releases twice | same | `m_snap_04_snapshot_release_on_every_path` |
| S9 | timeout message loses VSS | same | `m_snap_03_snapshot_timeout` |

## Vectors

| Id | Mutation | Where | Failed |
|---|---|---|---|
| V1 | FAT32 reserved sector count read from the wrong offset | `crates/graft-core/src/fat32.rs` | `u_vec_windows_fat32_boot_sector_parses_to_the_recorded_layout` |
| V2 | GUID bytes 6 and 7 swapped in `to_canonical` | `crates/graft-core/src/guid.rs` | `u_vec_guid_text_matches_what_windows_printed_for_the_same_bytes`, `u_vec_fifty_diskpart_disk_guids_match_graft_text_for_the_same_bytes` |

## Engine ESP and evidence

| Id | Mutation | Where | Failed |
|---|---|---|---|
| G1 | ESP window not rounded up to the sector alignment | `crates/graft-engine/src/runner.rs` | `t_evid_05`, three `u_esp_*` |
| G2 | evidence path prefix match without a separator | `crates/graft-engine/src/evidence.rs` | `t_evid_06` |
| G3 | CLI never checks the evidence target | `crates/graft-cli/src/lib.rs` | `u_cli_evidence_on_source_volume_is_refused_before_any_write` |

## Core hardening

| Id | Mutation | Where | Failed |
|---|---|---|---|
| H1 | FAT chain loop check removed | `crates/graft-core/src/fat32.rs` | `u_fat_chain_loop_rejected` |
| H2 | cluster range check removed | `crates/graft-core/src/fat32.rs` | `u_fat_cluster_outside_fat_rejected` |
| H3 | long name checksum not compared | `crates/graft-core/src/fat32.rs` | `u_fat_long_name_checksum_mismatch_ignored` |
| H4 | derived GUID version nibble 4 instead of 8 | `crates/graft-core/src/guid.rs` | `t_plan_09_deterministic_guid_derivation` |
| H5 | GPT entry size cap removed | `crates/graft-core/src/gpt.rs` | `u_gpt_entry_size_bounds` |
| H6 | manifest segment end overflow accepted | `crates/graft-core/src/manifest.rs` | `u_res_manifest_decode_rejects_each_class` |
| H7 | FAT region allowed beyond the volume | `crates/graft-core/src/fat32.rs` | `u_fat_geometry_classes_rejected`, `u_fat_truncated_image_reports_short_read` |

## Core policy boundaries

| Id | Mutation | Where | Failed |
|---|---|---|---|
| J1 | R05 capacity compare `<` to `<=` | `crates/graft-core/src/policy.rs` | `u_pol_capacity_boundary_r05`, `u_pol_single_code_helper_is_exact` |
| J2 | R12 build compare `<` to `<=` | `crates/graft-core/src/policy.rs` | `u_pol_windows_build_boundary_r12` |
| J3 | W04 ratio `> 80` to `>= 80` | `crates/graft-core/src/policy.rs` | `u_pol_used_ratio_boundary_w04` |
| J4 | W09 build `>` to `>=` | `crates/graft-core/src/policy.rs` | `u_pol_windows_build_boundary_w09` |
| J5 | W06 capacity `>` to `>=` | `crates/graft-core/src/policy.rs` | `u_pol_capacity_boundary_w06` |

## Engine resume, lock and failpoints

| Id | Mutation | Where | Failed |
|---|---|---|---|
| I1 | journal not persisted at a phase boundary | `crates/graft-engine/src/runner.rs` | `t_res_01`, `t_res_03`, `t_res_05` x2, `t_res_07`, `t_res_09` |
| I2 | failpoint ignores the boundary | `crates/graft-engine/src/runner.rs` | `t_res_05` x2, `t_res_07` |
| I3 | `classify_journal` treats a destroyed destination as restartable | `crates/graft-engine/src/runner.rs` | `t_res_03`, `t_res_05` x2, `t_res_07`, `t_res_09` |
| I4 | `resume_gate` skips the table comparison | `crates/graft-engine/src/runner.rs` | `t_res_05_resume_refuses_valid_table_that_differs_from_plan` |
| I5 | `resume_gate` ignores a capacity change | `crates/graft-engine/src/runner.rs` | `t_res_09_resume_against_shrunken_destination_refused` |
| I6 | lock held when boot id matches or pid alive | `crates/graft-engine/src/lock.rs` | `t_res_08_run_lock_stale_from_dead_process_is_reclaimable` |
| I7 | lock file not removed on drop | `crates/graft-engine/src/lock.rs` | `t_res_08_run_lock_refuses_second_holder_and_records_pid_and_boot` |
| I8 | lock created with truncate instead of create_new | `crates/graft-engine/src/lock.rs` | three `t_res_08` tests |

Equivalent: persisting the journal inside `Stage::destroyed` is also done by the `close` that follows it with no code between, so removing the first write changes nothing observable.

## Core geometry and GPT names

| Id | Mutation | Where | Failed |
|---|---|---|---|
| N1 | protective MBR size field 0 | `crates/graft-core/src/mbr.rs` | `t_gpt_15`, `u_gpt_protective_mbr_matches_windows_vector`, `u_gpt_sweep_protective_mbr_sizes` |
| N2 | reserved sectors `1 +` instead of `2 +` entry sectors | `crates/graft-core/src/layout.rs` | five plan tests |
| N3 | backup entries LBA one sector too early | `crates/graft-core/src/layout.rs` | eleven engine and core tests |
| N4 | GPT name decoded lossily | `crates/graft-core/src/gpt.rs` | `u_gpt_entry_name_rejects_unpaired_surrogates` |
| N6 | writable table range fixed at 33 sectors | `crates/graft-core/src/layout.rs` | `u_plan_4096_geometry_matches_sgdisk_vector` |
| N7 | entry sector count fixed to 512 byte sectors | `crates/graft-core/src/layout.rs` | `u_plan_4096_geometry_matches_sgdisk_vector`, `u_plan_gpt_geometry_by_sector_size` |

Survived, open as K13: N5 FAT region `>` to `>=` total sectors, N8 the `total_sectors != 0` guard removed. The FAT32 geometry boundary has no test. Closed by K13, see the next section.

## Core K13 to K14 and engine E14

| Id | Mutation | Where | Failed |
|---|---|---|---|
| O1 | total sectors zero check removed | `crates/graft-core/src/fat32.rs` | `u_fat_total_sectors_boundary` |
| O2 | FAT region plus first cluster `>` to `>=` the volume | `crates/graft-core/src/fat32.rs` | `u_fat_total_sectors_boundary` |
| O3 | first cluster dropped from the FAT region bound | `crates/graft-core/src/fat32.rs` | `u_fat_total_sectors_boundary` |
| O4 | leading zero rule removed from `canonical_decimal` | `crates/graft-core/src/manifest.rs` | `u_res_journal_decode_rejects_each_class`, `u_res_manifest_decode_rejects_each_class`, `u_sweep_manifest_parse_records` |
| O5 | unterminated final line accepted in the journal | `crates/graft-core/src/journal.rs` | `u_res_journal_decode_rejects_each_class`, `u_sweep_journal_parse_full_run` |
| O6 | unterminated final line accepted in the manifest | `crates/graft-core/src/manifest.rs` | `u_res_manifest_decode_rejects_each_class`, `u_sweep_manifest_parse_records` |
| O7 | cleanup of the temp file removed after a failed rename | `crates/graft-engine/src/evidence.rs` | `u_evid_atomic_failed_rename_leaves_no_temp_file` |
| O8 | cleanup of the temp file removed after a failed write | `crates/graft-engine/src/evidence.rs` | `u_evid_atomic_failed_write_leaves_no_temp_file` |
| O9 | one retry more, `attempt <=` for `attempt <` | `crates/graft-engine/src/evidence.rs` | `u_evid_retry_gives_up_after_forty_permission_denied`, `u_evid_retry_sleeps_between_attempts` |
| O10 | retry budget 39 instead of 40 | `crates/graft-engine/src/evidence.rs` | `u_evid_retry_budget_is_forty_attempts_of_25_ms` |
| O11 | retry sleep removed | `crates/graft-engine/src/evidence.rs` | `u_evid_retry_sleeps_between_attempts` |

Equivalent: `canonical_decimal` accepting hex digits or a leading zero past 20 digits, the next `parse::<u64>` rejects the same inputs with the same error.

Survived, open as E15: O12, retry on every error kind except `NotFound`. `u_evid_retry_does_not_retry_other_errors` tries `NotFound` only.

## Core planner sweep

| Id | Mutation | Where | Failed |
|---|---|---|---|
| T1 | last partition may end on the last usable LBA plus one | `crates/graft-core/src/layout.rs` | `u_plan_equal_size_destination_accepts_end_at_last_usable`, `u_plan_sweep_refusal_matches_fit_oracle` |
| T2 | partition start not aligned | `crates/graft-core/src/layout.rs` | `u_plan_alignment`, `u_plan_sweep_alignment_one_mib`, `u_plan_sweep_refusal_matches_fit_oracle`, two more |
| T3 | source partitions not sorted | `crates/graft-core/src/layout.rs` | `t_plan_11_unsorted_partitions_produce_same_geometry` |
| T4 | one spare sector after each partition | `crates/graft-core/src/layout.rs` | `t_plan_07_out_of_bounds_one_sector_smaller`, `t_plan_08_required_and_trailing`, one more |
| T5 | copy length one sector short | `crates/graft-core/src/layout.rs` | `u_plan_sweep_source_lbas_map_once` |
| T6 | MSR rule applied to the ESP | `crates/graft-core/src/layout.rs` | `u_plan_mbr_partitions_are_copied` |
| T7 | type GUID replaced by a derived one | `crates/graft-core/src/layout.rs` | `t_plan_01_preserves_type_guid_attributes_and_name`, `u_plan_sweep_type_guids_preserved` |

T1 and T5 are caught only or also by the K17 sweep.

## CLI run lock

| Id | Mutation | Where | Failed |
|---|---|---|---|
| V1 | resume gate always sees the lock free | `crates/graft-cli/src/lib.rs` | `u_cli_run_refuses_when_the_lock_is_held` |
| V2 | a held lock read as stale | `crates/graft-cli/src/lib.rs` | `u_cli_run_refuses_when_the_lock_is_held` |
| V3 | resume looks at another lock file name | `crates/graft-cli/src/lib.rs` | `u_cli_resume_gate_receives_the_real_lock_state` |
| V4 | a held lock aborts the run instead of refusing | `crates/graft-cli/src/lib.rs` | `u_cli_run_refuses_a_stale_lock_without_reclaiming_it` |
| V5 | the run lock is dropped at once | `crates/graft-cli/src/lib.rs` | `u_cli_run_takes_the_lock_and_releases_it` |
| V7 | a held lock aborts resume instead of refusing | `crates/graft-cli/src/lib.rs` | `u_cli_resume_gate_receives_the_real_lock_state` |

Survived, open as E18: V6, the resume lock dropped right after it is taken.

## W10 boot_id, E17 verify and failed exit, E18 mock boot entry (LEAD, 2026-12-21)

Caught:

| Id | Mutation | File | Caught by |
|---|---|---|---|
| Y1 | boot_id in upper case hex | `crates/graft-winf/src/liveness.rs` | `u_liveness_*` format tests |
| Y2 | FILETIME high word shifted by 31 | `crates/graft-winf/src/liveness.rs` | `u_liveness_*` filetime tests |
| Y3 | System process id 8 instead of 4 | `crates/graft-winf/src/liveness.rs` | `u_liveness_*` constant test |
| Y4 | boot_id padded to 16 digits | `crates/graft-winf/src/liveness.rs` | `u_liveness_*` format tests |
| Y5 | FILETIME low word shifted by one | `crates/graft-winf/src/liveness.rs` | `u_liveness_*` filetime tests |
| Z1 | the backup header region is not written or verified | `crates/graft-engine/src/runner.rs` | `u_verify_backup_header_flip_is_fail`, `u_verify_every_table_region_flip_is_fail` |
| Z2 | the backup entries region holds no bytes | `crates/graft-engine/src/runner.rs` | the copy and write tests |
| Z3 | region compare by length only | `crates/graft-engine/src/runner.rs` | `u_verify_*_flip_is_fail` |
| Z4 | the parse step after the raw compare never reports | `crates/graft-engine/src/runner.rs` | `u_verify_table_parse_step_flags_a_table_that_disagrees_with_the_plan` |
| Z5 | a failed exit is recorded although no write was attempted | `crates/graft-engine/src/runner.rs` | `u_evid_verdict_absent_when_the_run_fails_before_its_first_write` |
| Z7 | an aborted error gives `INCOMPLETE` | `crates/graft-engine/src/runner.rs` | `u_evid_verdict_failpoint_in_a_read_phase_is_aborted_not_incomplete` |
| Z8 | the failed exit is never recorded | `crates/graft-engine/src/runner.rs` | `u_evid_verdict_recorded_*` |
| Z10 | the write attempt counter is never raised | `crates/graft-engine/src/guarded.rs` | `u_evid_verdict_recorded_*` |
| Z11 | a table mismatch carries partition 0 | `crates/graft-engine/src/runner.rs` | `u_verify_*_flip_is_fail` |
| Z12 | the primary entries are written one sector late | `crates/graft-engine/src/runner.rs` | the copy and write tests |
| Z13 | a verify failure gives `ABORTED` | `crates/graft-engine/src/runner.rs` | `u_evid_verdict_recorded_after_table_destroyed_read_error` |
| Z14 | the protective MBR region is zeroes | `crates/graft-engine/src/runner.rs` | `u_plan_4096_backup_tables_land_where_sgdisk_puts_them` |
| A1 | the resume lock is dropped right after it is taken (V6) | `crates/graft-cli/src/lib.rs` | `u_cli_resume_holds_the_lock_during_the_copy` |
| A2 | `install_boot_files` creates no entry | `crates/graft-engine/src/mock.rs` | `m_boot_01_boot_entry`, `m_boot_03_bcd_content` |
| A3 | the entry is never created | `crates/graft-engine/src/mock.rs` | `m_boot_01_boot_entry` |
| A4 | the mock writer starts without entry creation | `crates/graft-engine/src/mock.rs` | `m_boot_01_boot_entry` |
| A6 | `install_boot_files` creates two entries | `crates/graft-engine/src/mock.rs` | `m_boot_01_boot_entry`, `u_boot_install_creates_the_entry_and_fallback_creates_none` |
| A7 | boot files not marked installed | `crates/graft-engine/src/mock.rs` | `m_boot_02_boot_loader_present` |

Survived, open as E19:

| Id | Mutation | File |
|---|---|---|
| Z6 | a last journal phase `Report` no longer gives `INCOMPLETE` | `crates/graft-engine/src/runner.rs` |
| Z6b | a last journal phase `BootConfig` no longer gives `INCOMPLETE` | `crates/graft-engine/src/runner.rs` |
| Z9a | `record_failed_exit` does not write the manifest | `crates/graft-engine/src/runner.rs` |
| Z9b | `record_failed_exit` does not write the journal | `crates/graft-engine/src/runner.rs` |

## Windows only code, live mutations (LEAD, 2026-12-21)

Run by the workflow `live-mutations` (`scripts/live-mutations.json`) on `windows-2022` with the live VHDs, run 50897643346. Caught means a live test failed.

Caught:

| Id | Mutation | File | Caught by |
|---|---|---|---|
| LS4 | release step timeout of zero | `crates/graft-winf/src/snapshot.rs` | `w_snap_01`, `w_snap_02`, `w_snap_03`, `w_snap_04` |
| LS5 | a second create while one is held is allowed | `crates/graft-winf/src/snapshot.rs` | `w_snap_04_a_second_create_while_one_is_held_is_refused` |
| LB3 | a differing fallback loader is accepted | `crates/graft-winf/src/boot.rs` | `w_boot_01_a_missing_fallback_loader_is_copied_and_a_differing_one_is_refused` |
| LB4 | the source store is always reported unchanged | `crates/graft-winf/src/boot.rs` | `w_boot_04_the_source_store_digest_is_unchanged_and_a_change_is_detected` |
| LB6 | partition lookup one sector off | `crates/graft-winf/src/boot.rs` | `w_boot_01` to `w_boot_03` |
| LB7 | a missing store reported as unreadable | `crates/graft-winf/src/boot.rs` | `w_boot_06_an_esp_without_a_store_is_missing_never_unverified` |
| LB8 | the fallback copy writes other bytes | `crates/graft-winf/src/boot.rs` | `w_boot_01_a_missing_fallback_loader_is_copied_and_a_differing_one_is_refused` |

Survived, equivalent (no observable difference):

| Id | Mutation | Why |
|---|---|---|
| LS1 | release never calls `DeleteSnapshots` | the set is released with the components right after, a backup context snapshot is deleted on release of the components |
| LS2 | dropping a held snapshot does not delete it | same drop |
| LB9 | the fallback copy is not read back | the read back cannot differ on a healthy file system |

Survived, open as W13:

| Id | Mutation | File |
|---|---|---|
| LS3 | release accepts any set id | `crates/graft-winf/src/snapshot.rs` |
| LB1 | a failing `bcdboot` is not an error | `crates/graft-winf/src/boot.rs` |
| LB2 | an empty boot manager counts as present | `crates/graft-winf/src/boot.rs` |
| LB5 | zero Windows loaders in the store index the first element | `crates/graft-winf/src/boot.rs` |

## E20 LEAD sample, 46 mutations on engine/e20-audit

21 caught (S5, `cursor <= self.extent_end` in `snapshot.rs`, hangs the tests), 25 survived. Open as E21.

| Id | Mutation that survived | File |
|---|---|---|
| G2 | zero length write is accepted | `guarded.rs` |
| G6 | `verify_destination` ignores the sector size | `guarded.rs` |
| G8 | `read` skips the alignment check | `guarded.rs` |
| G9 | a cancelled read is `Io`, not `Aborted` | `guarded.rs` |
| G10 | a disconnected device is `Io`, not `Aborted` | `guarded.rs` |
| G11 | `ShortRead` fields swapped | `guarded.rs` |
| G12 | `flush` never calls the device | `guarded.rs` |
| V1 | `DigestAccumulator` does not count bytes | `verify.rs` |
| V2 | the report prints the segment count as the mismatch count | `verify.rs` |
| V3 | the report swaps the source and destination digests | `verify.rs` |
| L2 | `reclaim_stale` removes a held lock | `lock.rs` |
| L5 | a lock that cannot be read counts as free | `lock.rs` |
| S1 | an empty Windows extent is accepted | `snapshot.rs` |
| B3 | a plan with no Windows partition is `Unverified`, not `Failed` | `boot.rs` |
| C2 | the resume gate treats a stale lock as held | `graft-cli/src/lib.rs` |
| C5 | `run` accepts a blank `--confirm-serial` at the first check | `graft-cli/src/lib.rs` |
| C7 | `report` exits 0 on a `FAIL` verdict | `graft-cli/src/lib.rs` |
| C8 | `report` exits 0 on a `REFUSED` verdict | `graft-cli/src/lib.rs` |
| C9 | `report` exits 0 on `ABORTED` or `INCOMPLETE` | `graft-cli/src/lib.rs` |
| C10 | `report` exits 0 on an unknown verdict line | `graft-cli/src/lib.rs` |
| C11 | `--source` is ignored | `graft-cli/src/lib.rs` |
| C13 | `resume` exits 2 instead of 3 on a corrupt journal | `graft-cli/src/lib.rs` |
| C14 | `resume` exits 0 on an unreadable recorded verdict | `graft-cli/src/lib.rs` |
| C15 | `run` carries on when `environment.txt` cannot be written | `graft-cli/src/lib.rs` |
| C16 | `run` exits 0 when the engine returns an error | `graft-cli/src/lib.rs` |

## K19 and K20 LEAD sample, 32 mutations on core/k20-read-file

31 caught by a named test. F1 survived (`read_file` accepts a file one byte over `max_bytes`, only `vector_gate_complete` fails), open as K21. W13 is closed: LS3, LB1, LB2, LB5 are caught in live-mutations run 50989878769.

## W11 LEAD sample, 27 mutations on winf/w11-snapshot-tests

25 caught by a named test. V1 (`0..=5` to `0..=6` in `writer_verdict`) is equivalent, 6 is matched by the arm above. V3 survived (`async_outcome` reports `TimedOut` for a failed status once the deadline passed), open in W12.

## Open

| Id | Gap | Owner |
|---|---|---|
| E21 | the 25 survivors of the E20 LEAD sample | ENGINE E21 |
| K21 F1 | size limit boundary of `fat32::read_file` | CORE K21 |
| W11 V3 | failed VSS status after the deadline | WINF W12 |

## E21 LEAD sample

28 mutations of `guarded.rs`, `verify.rs` and `graft-cli/src/lib.rs`, none taken from the E21 list, on `main` with E21 merged: 27 caught, 1 survived. N27, the unknown command branch of `execute` returning `EXIT_PASS`, outside the E21 scope, carried by E28. E21 is closed.


## K24 LEAD sample

10 mutations of the K24 changes in `layout.rs` on `core/k24-audit-findings`: bounds comparison, order comparison, the 4096 sector arm, both duration boundaries, the free space delta, the last usable value, two text fields and the create label. All 10 caught.
