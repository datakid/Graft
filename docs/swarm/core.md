# core notes

Owner: core lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.

## CORE stopped, 2026-12-24

The owner moved this agent to other projects. CORE holds no job and has no uncommitted or unpushed work. LEAD owns everything below.

- K1 to K23 need nothing more from CORE, K21 to K23 are merged (R61).
- K24 is LEAD's (R67). My version is on core/k24-audit-findings at c6bb859, pushed and unmerged. lead/k24-planner at e847286 uses the same ordering rule, partition indices against LBA order, so mine can be deleted unless you want to compare.
- Ordering on real disks: the GPT entries are in LBA order in both fixtures/layouts/runner-system-layout.txt and the owner's layout, so index = GPT entry number refuses neither.
- user/real-layout (39aa988) holds the owner's Windows 11 disk layout, unmerged. I saw no job that reads it, and the real_layout row is still PENDING, so vectors-gate stays red.
- FR-P-08 does not define free-space delta. Check which meaning the merged K24 prints.
- Mutation scripts were never committed and do not outlive this chat.

DONE: K1
DONE: K2
DONE: K3
DONE: K4
DONE: K5
REQUEST: engine: K4 changed no reader code. The synthetic run's "bad GPT signature" is GraftError::BadSignature from fat32.rs:121 (boot sector 0x55AA check, shared Display text), so the destination ESP image the runner reads is not a FAT32 volume. Feed a real FAT32 tree (E4).
DONE: P0
READY: core/k1-k5 e913a4c
DONE: K6 (stacked on core/k1-k5) strengthened t_res_14, t_res_15, t_res_17, t_verdict_02, t_gpt_14, t_fat_08, t_plan_07, t_plan_15, t_pol_03 to t_pol_23, t_pol_33 to t_pol_37, t_pol_39, t_pol_40
READY: core/k6-teeth 33d0376
BLOCKED: T-GPT-01 needs tests/data/gpt512_header.hex with an independent CRC32 value, the file does not exist — need fixture from LEAD
BLOCKED: T-GPT-12 needs 50 captured diskpart GUID strings, none in the repo — need fixture from LEAD
BLOCKED: T-GPT-03 expects 92 Err(HeaderCrc) but GptHeader::parse checks signature, revision and header size before the CRC, so bytes 0 to 15 raise other errors — need decision: CRC first, or the test limited to bytes 16 to 91
BLOCKED: T-GPT-09 expects a 36 unit name rejected and 35 accepted, but GPT_NAME_UNITS is 36 and T-PLAN-01 copies source names verbatim — need decision on the limit
REQUEST: engine: rename t_res_02, t_res_04, t_res_06 in engine_tests.rs to u_res_<slug>; CORE holds T-RES-02, 04, 06 in durability_tests.rs at manifest and journal level, the file writer and the resume re-copy path need m_res_ mocks on your side
DONE: K7 (stacked on core/k6-teeth) CORE has zero RENAME lines, T-PLAN-09 fixed in guid.rs (version nibble 8), four T-GPT ids blocked above
READY: core/k7-trace cb8e2f3
BLOCKED: GPT entry names and FAT long names with unpaired UTF-16 surrogates decode lossily, so a name is not copied verbatim — need decision: reject with a new error, or keep lossy
DONE: K8 (stacked on core/k7-trace) negative tests for truncated, oversize, overflow, bad CRC, bad geometry, loops in gpt, mbr, fat32, manifest, journal; Fat32Corrupt added to GraftError
READY: core/k8-harden b749c51
REQUEST: lead: CI job for feature live-fat on ubuntu, needs apt packages dosfstools and mtools, command cargo test -p graft-core --features live-fat --test fat32_tests live
DONE: K9 (stacked on core/k8-harden) live-fat feature, two tests on real mkfs.fat and mcopy output cover NT lowercase flags, the long name for Microsoft and a directory chain
READY: core/k9-live-fat f7a2eba
REQUEST: engine: t_copy_02 sums segment lengths only, overlapping or gapped segments with the right total pass; assert offsets are contiguous and ascending from the partition start
REQUEST: engine: t_copy_07 asserts len <= chunk only, an empty segment list passes; assert the list is not empty and the lengths sum to copy_bytes
REQUEST: engine: t_verify_04 matches EntriesCrc with a wildcard; assert the stored and computed values and that the primary header CRC stays valid
REQUEST: engine: t_write_10 ends in is_ok(); assert_eq against Ok(()) and also corrupt backup_lba to see it fail
REQUEST: engine: t_boot_01 passes on any check list without BootLoaderPresent plus one Unverified; assert the exact list (E4 changes the expected value)
REQUEST: engine: t_res_01 tests phase names with contains, order and Snapshot are not checked; assert the exact ordered enter and exit sequence
REQUEST: engine: t_res_02 asserts destroyed true after a full run only; assert it is false in the journal prefix before PartitionTable
REQUEST: engine: t_res_07 passes when segments_verified and segments_total are both zero; assert segments_total is above zero and every manifest record is verified
DONE: S1 (eight requests above)
DONE: S2 boundary triples for R05, R12, W04, W06, W09
DONE: S3 sweeps, found and fixed protective MBR size (minus one)
READY: core/s3-sweeps afb1a98 STACKED core/s2-boundaries STACKED core/s1-review STACKED core/k9-live-fat
REQUEST: engine: runner.rs:124 use graft_core::layout::backup_entries_lba(total_sectors, plan.sector_size) instead of total_sectors - 33, and the primary and backup region sizes from gpt_entry_sectors; build_protective now ignores its argument (size is 0xFFFFFFFF per D-06), you may drop it at runner.rs:93 when core/k12-gpt-ids is merged
DONE: K10 protective MBR size is u32::MAX, vector test; supersedes the minus one change in S3 (core/s3-sweeps), the vector shows Windows writes 0xFFFFFFFF
DONE: K11 gpt_entry_sectors, gpt_reserved_sectors, backup_entries_lba, 4096 vector test
DONE: K12 T-GPT-01, 03, 09, 12 per D-08 to D-10, D-09 InvalidName; the seven ENGINE ids were already u_res in K7; trace gate shows zero CORE lines, six MISSING T-RES lines are ENGINE ids
DONE: fat32.rs FAT region bound now uses the boot sector volume size (K8 check broke u_vec_windows_fat32_boot_sector)
READY: core/k12-gpt-ids bae42af STACKED core/k10-mbr STACKED core/s3-sweeps STACKED core/s2-boundaries STACKED core/s1-review STACKED core/k9-live-fat STACKED core/k8-harden STACKED core/k7-trace STACKED core/k6-teeth
DONE: K13 FAT32 total sectors zero and region plus one cluster, triple boundary test, N5 and N8 now fail u_fat_total_sectors_boundary
DONE: K14 seven sweeps over the six parsers, found and fixed class A leniency in journal and manifest: unterminated final line, leading zero decimals, uppercase digests
DONE: K15 u_pol_code_r01 to w09 for all 29 codes (Code::ALL has R01 to R20, the task text says R17), matrix test ties tests, Code::ALL and REFUSALS.md
READY: core/k15-matrix 8275dc6 STACKED core/k14-sweeps STACKED core/k13-geometry
DONE: K16 Mbr::build_protective takes no argument; graft-core builds and is green, graft-engine runner.rs:148 stops compiling until the argument is dropped (ENGINE, one line, R29)
DONE: K17 planner sweep, 2000 generated layouts, six u_plan_sweep tests, no class A violation found, mutations on alignment, usable range, bounds, GUIDs, copy size, cursor, backup range and capacity gate all fail
READY: core/k17-planner-sweep 9923307 STACKED core/k16-mbr-arg STACKED core/k15-matrix STACKED core/k14-sweeps STACKED core/k13-geometry
REQUEST: lead: K18 named tests/reference_vectors.rs, which is not in the core ownership list (R3). The loader and the six u_real_runner_layout tests are in tests/layout_tests.rs, reference_vectors.rs is untouched. Move them if you want them next to the other vectors.
DONE: K18 six u_real_runner_layout tests on the runner disk layout, each fails under a mutation (CRC polynomial, backup entries LBA, entry type GUID offset, reserved sectors, protective size, last usable LBA)
READY: core/k18-real-layout ece306f
REQUEST: lead: JournalEntry::encode writes detail unescaped, so a newline in a detail gives a journal that parse rejects. Not a K19 change and no caller was checked for it, need decision.
DONE: K19 194 mutants, 190 killed by a named test, 4 equivalent with a proof below, none open
READY: core/k19-mutation-audit 8941b5a
DONE: K20 graft_core::fat32::read_file, u_fat_read_file_* tests, 21 mutants on the new code all fail a named test, clippy pinned green, cargo check green on 1.77. No lib.rs re-export, find_path has none. Every refusal is Fat32Corrupt so no new GraftError variant. A chain longer than the size is accepted and its whole length is validated.
DONE: K20 CI run 50988570864 on d934d54, every job green except vectors-gate, msrv and clippy stable included
READY: core/k20-read-file 2226c11 STACKED core/k19-mutation-audit
DONE: K21 D-27 in new and encode, F1 and refusal_codes_documented tests; size limit, both line break characters, both call sites and all to any each fail a named test, clippy pinned green
READY: core/k21-small-items defa2cb
DONE: K22 three commits. D-28 as SourceFacts::non_ntfs_mounted_volume; Manifest::parse_resumable; LayoutPlan::parse_json with source_first_lba and source_last_lba in render_json and a new GraftError::PlanCorrupt. Every new test group was run against mutations of the code it covers, clippy pinned green, cargo check green on 1.77
READY: core/k22-resume-inputs c71c094 STACKED core/k21-small-items
REQUEST: lead: K23 found two defects with no job I can see: FR-P-06 constant default seed in graft-cli, FR-P-03 unordered and past-the-disk source partitions accepted in graft-core, need owners. FR-W-05 is already in E27.
DONE: K23 66 FR rows, 30 MET, 36 NOT MET
READY: core/k23-fr-audit STACKED core/k22-resume-inputs, notes only

## K23 requirement audit

`graft` builds its disk facts from literals and runs the engine on two MockDevices. From graft-winf it calls only the process liveness and boot id used by the run lock (cli/platform.rs). So MET means the code that meets the requirement is executed by `graft` and a test proves it, never that it has run on a real disk. Paths are under crates/graft-*/src, line numbers as of core/k22-resume-inputs.

| id | state | file:line, or why not | test |
|---|---|---|---|
| FR-D-01 | NOT MET | disk facts are literals in cli/lib.rs:198-260, winf::enumerate_disk_facts is never called | - |
| FR-D-02 | NOT MET | disk facts are literals in cli/lib.rs:198-260, winf::enumerate_disk_facts is never called, no volume to disk mapping runs | - |
| FR-D-03 | NOT MET | disk facts are literals in cli/lib.rs:198-260, winf::enumerate_disk_facts is never called, disk 0 is assumed to be the system disk (cli/lib.rs:298) | - |
| FR-D-04 | NOT MET | cli/lib.rs:227-243 writes the partition kinds by hand, SourcePartition::classify is never called | - |
| FR-D-05 | NOT MET | policy would refuse (R08 to R10) but nothing detects, every flag is a literal | - |
| FR-D-06 | NOT MET | cli/lib.rs:223-225 hard codes UEFI, Secure Boot and elevation | - |
| FR-D-07 | NOT MET | there is no detection call that could fail | - |
| FR-P-01 | MET | core/layout.rs:542, called at cli/lib.rs:568 | t_plan_01_preserves_type_guid_attributes_and_name |
| FR-P-02 | MET | core/layout.rs:568 | t_plan_02_insufficient_capacity |
| FR-P-03 | NOT MET | core/layout.rs:516-540 checks overlap and empty only. PartitionsUnordered is never constructed and no source partition is checked against the source disk size | - |
| FR-P-04 | MET | core/layout.rs:11-20 and 542 | t_plan_04_gpt_reservations |
| FR-P-05 | NOT MET | core/layout.rs:215 text omits unique GUID, name, attributes, action and source bounds that JSON at 256 carries | - |
| FR-P-06 | NOT MET | cli/lib.rs:145 seeds with 32 zero bytes without --seed, so every migration gets the same disk and partition GUIDs, and migrating a disk GRAFT made duplicates its source identity | - |
| FR-P-07 | MET | core/layout.rs:591 | t_plan_07_out_of_bounds_one_sector_smaller |
| FR-P-08 | NOT MET | bytes and trailing free are in render_text, there is no duration class, and `run` prints no plan before writing | - |
| FR-C-01 | MET | core/policy.rs:281, called at cli/lib.rs:575 before engine::run | t_pol_24_everything_invalid_reports_all, u_cli_same_disk_refused |
| FR-C-02 | NOT MET | cli/lib.rs:568-574 returns on a plan error before evaluate, so only that one reason is shown | - |
| FR-C-03 | MET | core/policy.rs:291, engine/guarded.rs:98-105 | t_pol_02_same_disk, u_write_source_serial_equals_destination_refused |
| FR-C-04 | MET | core/policy.rs:305-313 | t_pol_03_mounted_volume, t_pol_04_page_file, t_pol_05_hibernation_file, t_pol_06_system_flag |
| FR-C-05 | MET | core/policy.rs:408, engine/runner.rs:626 | u_write_serial_change_refuses_run, t_pol_26_serial_changed_after_plan |
| FR-C-06 | NOT MET | no flag overrides a refusal (t_pol_27), but cli/lib.rs:581 prints findings only on refusal, so `run` neither shows nor acknowledges a warning | - |
| FR-C-07 | MET | docs/REFUSALS.md | t_pol_28_every_code_documented |
| FR-S-01 | NOT MET | SnapshotBackedSource and WinSnapshotProvider are never constructed, cli/lib.rs:589-596 passes a MockDevice as the source | - |
| FR-S-02 | NOT MET | SnapshotBackedSource and WinSnapshotProvider are never constructed, cli/lib.rs:589-596 passes a MockDevice as the source | - |
| FR-S-03 | NOT MET | SnapshotBackedSource and WinSnapshotProvider are never constructed, cli/lib.rs:589-596 passes a MockDevice as the source | - |
| FR-S-04 | NOT MET | SnapshotBackedSource and WinSnapshotProvider are never constructed, cli/lib.rs:589-596 passes a MockDevice as the source | - |
| FR-S-05 | NOT MET | SnapshotBackedSource and WinSnapshotProvider are never constructed, cli/lib.rs:589-596 passes a MockDevice as the source | - |
| FR-W-01 | MET | cli/lib.rs:558, engine/guarded.rs:37-55 and 95 | u_write_typed_confirmation_required, u_cli_run_without_serial_refuses |
| FR-W-02 | NOT MET | one confirmation only | - |
| FR-W-03 | NOT MET | AutoMountGuard is never used | - |
| FR-W-04 | NOT MET | lock_and_dismount is never called, phase LockDestination at engine/runner.rs:678-682 only writes the destroyed marker | - |
| FR-W-05 | NOT MET | engine/runner.rs:195-221 writes both backup GPT regions with the table, before the payloads copied at 708. u_write_write_order_documented orders the table writes only | - |
| FR-W-06 | MET | engine/guarded.rs:94-126 | u_write_out_of_plan_rejected |
| FR-W-07 | NOT MET | flushes exist at engine/runner.rs:232, 351 and 729 but no test asserts the engine calls them | - |
| FR-W-08 | MET | engine/runner.rs:335 only reads the source, writes go through GuardedWriter to the destination | u_write_source_untouched |
| FR-V-01 | MET | engine/runner.rs:340 | t_copy_01_source_digests_match_independent_hash |
| FR-V-02 | MET | engine/runner.rs:355-384 after the flush at 729 | t_verify_02_corruption_after_write_is_caught |
| FR-V-03 | MET | engine/runner.rs:375-381 | t_verify_03_mismatch_has_offset_and_digests |
| FR-V-04 | MET | core/verdict.rs:168-175 | t_verify_03_mismatch_has_offset_and_digests |
| FR-V-05 | MET | engine/runner.rs:246-272 | t_verify_04_table_crc_checked_on_destination |
| FR-V-06 | MET | engine/runner.rs:386-428 | t_verify_05_table_equality_field_by_field |
| FR-V-07 | MET | core/verdict.rs:97-99 | t_verify_06_no_downgrade_to_warning |
| FR-B-01 | NOT MET | no BootWriter is called, engine/runner.rs:786 only reads the destination | - |
| FR-B-02 | MET | engine/runner.rs:448-471 | u_boot_missing_boot_loader_is_not_claimed |
| FR-B-03 | NOT MET | boot_checks_from_read_back is never called, engine/runner.rs:482-485 always records Unverified | - |
| FR-B-04 | MET | nothing on the path writes the source or any boot store, holds only because no boot step runs | u_write_source_untouched |
| FR-B-05 | MET | core/verdict.rs:116-122 | u_boot_unverifiable_boot_means_not_pass |
| FR-R-01 | NOT MET | engine/runner.rs:68-89 persists at each boundary only with --evidence, which is optional (cli/lib.rs:606-615) | - |
| FR-R-02 | NOT MET | engine/runner.rs:712-715 records after the whole copy and saves at 815 | - |
| FR-R-03 | NOT MET | engine/runner.rs:973-984 compares serial, capacity and sector size, the model is neither recorded nor compared | - |
| FR-R-04 | NOT MET | cli/lib.rs:541-544 prints that resume is permitted and copies nothing | - |
| FR-R-05 | MET | engine/runner.rs:985-987, called at cli/lib.rs:541 | t_res_05_resume_rereads_and_refuses_corrupt_partition_table |
| FR-R-06 | NOT MET | journal and table inconsistencies refuse, but resume never opens manifest.tsv | - |
| FR-E-01 | NOT MET | cli/lib.rs:20 fixes the run id to cli-run, so runs overwrite each other, and without --evidence there is no directory | - |
| FR-E-02 | MET | core/verdict.rs:50 | t_evid_02_verdict_tokens_are_exact |
| FR-E-03 | MET | core/verdict.rs:96-136 | u_verdict_pass_requires_everything, u_verdict_both_proofs_are_needed |
| FR-E-04 | MET | cli/lib.rs:642-656 | t_evid_04_environment_has_serial_model_capacity_sector |
| FR-E-05 | MET | engine/evidence.rs:118-141 writes plan, outcome and counts only | t_evid_05_report_contains_no_user_file_names |
| FR-E-06 | MET | cli/lib.rs:324-338 to R17, matched against the demo volumes | u_cli_refusal_r17_evidence_on_source_disk_exact_output |
| FR-U-01 | NOT MET | cli/lib.rs:402 runs `verify` as `report`, it re-reads nothing | - |
| FR-U-02 | MET | cli/lib.rs:558, core/policy.rs:408 | u_cli_run_with_wrong_serial_refuses, u_cli_run_without_serial_refuses |
| FR-U-03 | MET | cli/lib.rs:22-26, listed in HELP | u_cli_exit_codes_are_stable |
| FR-U-04 | NOT MET | no GUI in the repo, index.html is a web page about the project | - |
| FR-U-05 | NOT MET | no GUI in the repo, index.html is a web page about the project | - |
| FR-U-06 | NOT MET | no GUI in the repo, index.html is a web page about the project | - |
| FR-U-07 | NOT MET | no GUI in the repo, index.html is a web page about the project | - |

## K19 mutation audit

Each mutant ran alone against `cargo test -p graft-core --locked --no-fail-fast`. vector_gate_complete fails without any mutation and is not counted. Scripts are outside the repo. The J, M, T and B batches were rewritten, the first lists did not survive the change of session.

| id | file | line | mutation | result |
|---|---|---|---|---|
| V1 | src/verdict.rs | 97 | negate mismatch check | KILLED u_verdict_no_boot_checks_incomplete,u_verdict_not_run_boot_is_incomplete,u_verdict_one_mismatch_defeats_success (+4) |
| V2 | src/verdict.rs | 100 | segments_total zero test inverted | KILLED u_verdict_failed_boot_is_fail,u_verdict_no_boot_checks_incomplete,u_verdict_not_run_boot_is_incomplete (+3) |
| V3 | src/verdict.rs | 103 | verified less-than to less-equal | KILLED u_verdict_failed_boot_is_fail,u_verdict_no_boot_checks_incomplete,u_verdict_not_run_boot_is_incomplete (+2) |
| V4 | src/verdict.rs | 109 | failed check negated | KILLED u_verdict_not_run_boot_is_incomplete,u_verdict_pass_requires_everything,u_verdict_unverified_boot_is_incomplete |
| V5 | src/verdict.rs | 63 | fail exit code | KILLED u_verdict_pass_requires_everything |
| V6 | src/verdict.rs | 65 | aborted exit code | KILLED u_verdict_no_boot_checks_incomplete,u_verdict_refused_exit_code,u_verdict_unverified_segments_abort |
| V7 | src/verdict.rs | 36 | required_for_pass wrong variant | KILLED u_verdict_required_check_is_the_bcd_reference |
| V8 | src/verdict.rs | 128 | and to or | KILLED u_verdict_both_proofs_are_needed |
| V9 | src/verdict.rs | 130 | all to any | EQUIVALENT: Failed, Unverified and NotRun have returned before line 128, the other variants are all satisfied, and proven_destination implies a non-empty list, so any and all are both true. |
| V10 | src/verdict.rs | 170 | first mismatch becomes last | KILLED u_verdict_text_shows_details_and_the_first_mismatch |
| V11 | src/verdict.rs | 30 | BootEntryWritten not satisfied | KILLED u_verdict_pass_requires_everything |
| V12 | src/verdict.rs | 163 | detail empty negated | KILLED u_verdict_text_shows_details_and_the_first_mismatch |
| V13 | src/verdict.rs | 64 | refused exit code | KILLED u_verdict_refused_exit_code |
| V14 | src/verdict.rs | 70 | incomplete counted as success | KILLED u_verdict_refused_exit_code |
| V15 | src/verdict.rs | 116 | NotRun dropped from incomplete | EQUIVALENT: a NotRun entry that passes line 116 is unsatisfied at line 130, so the result is still Incomplete. |
| P1 | src/progress.rs | 40 | write fraction zero total negated | KILLED u_progress_bar_width_respected,u_progress_fractions |
| P2 | src/progress.rs | 47 | verify fraction zero total negated | KILLED u_progress_verify_fraction_preferred |
| P3 | src/progress.rs | 28 | written not capped at total | KILLED u_progress_fractions |
| P4 | src/progress.rs | 33 | verified not capped at total | KILLED u_progress_verified_is_capped_at_total |
| P5 | src/progress.rs | 54 | elapsed operands swapped | KILLED u_progress_rate_and_eta |
| P6 | src/progress.rs | 59 | rate zero guard constant | KILLED u_progress_zero_elapsed_no_division_error |
| P7 | src/progress.rs | 62 | rate millis factor | KILLED u_progress_rate_and_eta |
| P8 | src/progress.rs | 66 | remaining uses verified | KILLED u_progress_rate_and_eta,u_progress_saturating_advance |
| P9 | src/progress.rs | 71 | eta zero rate guard | KILLED u_progress_zero_elapsed_no_division_error |
| P10 | src/progress.rs | 74 | eta factor | KILLED u_progress_rate_and_eta |
| P11 | src/progress.rs | 78 | bar always verify fraction | KILLED u_progress_bar_width_respected |
| P12 | src/progress.rs | 83 | bar round to floor | KILLED u_progress_bar_rounds_to_nearest |
| P13 | src/progress.rs | 86 | bar fill boundary | KILLED u_progress_bar_width_respected,u_progress_verify_fraction_preferred |
| P14 | src/progress.rs | 109 | format_bytes 1024 boundary | KILLED u_progress_format_bytes |
| P15 | src/progress.rs | 114 | format_bytes unit boundary | KILLED u_progress_format_bytes |
| P16 | src/progress.rs | 128 | format_duration minutes boundary | KILLED u_progress_format_duration |
| P17 | src/progress.rs | 124 | minutes modulus | KILLED u_progress_format_duration |
| P18 | src/progress.rs | 100 | summary MiB divisor | KILLED u_progress_summary_rate_is_in_mebibytes |
| P19 | src/progress.rs | 126 | hours branch dead | KILLED u_progress_format_duration |
| C1 | src/crc32.rs | 9 | polynomial | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C2 | src/crc32.rs | 8 | table branch negated | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C3 | src/crc32.rs | 7 | table bit loop | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C4 | src/crc32.rs | 24 | crc init | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C5 | src/crc32.rs | 29 | crc final xor dropped | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C6 | src/crc32.rs | 33 | continue init xor dropped | KILLED u_gpt_crc32_continue_matches_one_pass |
| C7 | src/crc32.rs | 4 | table last entry missing | KILLED u_real_runner_layout_backup_header_mirrors_the_primary,u_real_runner_layout_entry_type_guids_classify,u_real_runner_layout_primary_header_and_entries_parse_with_both_crcs (+3) |
| C8 | src/crc32.rs | 27 | shift in crc32 | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C9 | src/crc32.rs | 26 | index mask | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_03_crc_rejects_every_single_bit_flip,u_gpt_crc32_reference_vectors (+12) |
| C10 | src/crc32.rs | 38 | continue final xor dropped | KILLED u_gpt_crc32_continue_matches_one_pass |
| C11 | src/crc32.rs | 36 | shift in continue | KILLED u_gpt_crc32_continue_matches_one_pass |
| E1 | src/error.rs | 101 | BadSignature text | KILLED u_pol_error_text_is_exact |
| E2 | src/error.rs | 104 | HeaderCrc fields swapped | KILLED u_pol_error_text_is_exact |
| E3 | src/error.rs | 106 | InvalidBounds fields swapped | KILLED u_pol_error_text_is_exact |
| E4 | src/error.rs | 107 | BackupMismatch fields swapped | KILLED u_pol_error_text_is_exact |
| E5 | src/error.rs | 131 | Refused join separator | KILLED u_pol_error_text_is_exact |
| E6 | src/error.rs | 115 | ShortRead fields swapped | KILLED u_pol_error_text_is_exact |
| E7 | src/error.rs | 120 | OutOfBounds fields swapped | KILLED u_pol_error_text_is_exact |
| E8 | src/error.rs | 123 | JournalCorrupt prefix | KILLED u_pol_error_text_is_exact,u_res_exit_of_another_phase_is_rejected,u_res_reentering_completed_phase_is_named |
| E9 | src/error.rs | 121 | SectorSizeMismatch fields swapped | KILLED u_pol_error_text_is_exact |
| E10 | src/error.rs | 102 | revision hex case | KILLED u_pol_error_text_is_exact |
| E11 | src/error.rs | 105 | EntriesCrc text | KILLED u_pol_error_text_is_exact |
| E12 | src/error.rs | 119 | InsufficientCapacity fields swapped | KILLED u_pol_error_text_is_exact |
| E13 | src/error.rs | 135 | LockHeld text | KILLED u_pol_error_text_is_exact |
| E14 | src/error.rs | 129 | SegmentMismatch offset and len swapped | KILLED u_pol_error_text_is_exact |
| G1 | src/guid.rs | 16 | group count | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_02_header_roundtrip_4096,t_gpt_03_crc_rejects_every_single_bit_flip (+50) |
| G2 | src/guid.rs | 19 | last group length | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_02_header_roundtrip_4096,t_gpt_03_crc_rejects_every_single_bit_flip (+50) |
| G3 | src/guid.rs | 42 | from_canonical second field order | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G4 | src/guid.rs | 50 | to_canonical second field order | KILLED t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity,u_gpt_guid_text_forms (+2) |
| G5 | src/guid.rs | 87 | lowercase hex value | KILLED u_gpt_guid_text_forms |
| G6 | src/guid.rs | 88 | uppercase hex value | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G7 | src/guid.rs | 34 | nibble order | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G8 | src/guid.rs | 78 | version nibble | KILLED t_plan_09_deterministic_guid_derivation |
| G9 | src/guid.rs | 79 | variant mask | KILLED t_plan_09_deterministic_guid_derivation |
| G10 | src/guid.rs | 74 | counter endianness | KILLED u_gpt_guid_derive_matches_independent_blake3 |
| G11 | src/guid.rs | 68 | is_zero negated | KILLED t_plan_06_new_uuids_are_unique,u_gpt_sweep_type_guids_counts_and_sector_sizes,u_real_runner_layout_entry_type_guids_classify (+2) |
| G12 | src/guid.rs | 14 | closing brace not trimmed | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_12_guid_text_parity,u_gpt_guid_text_forms (+1) |
| G13 | src/guid.rs | 64 | braced string without braces | KILLED t_gpt_12_guid_text_parity,u_gpt_guid_text_forms,u_vec_fifty_diskpart_disk_guids_match_graft_text_for_the_same_bytes (+1) |
| G14 | src/guid.rs | 73 | seed not hashed | KILLED t_plan_09_deterministic_guid_derivation,u_plan_two_plans_same_seed_identical |
| G15 | src/guid.rs | 100 | ESP type constant | KILLED t_gpt_11_guid_wire_order,u_real_runner_layout_entry_type_guids_classify |
| G16 | src/guid.rs | 77 | digest slice offset | KILLED u_gpt_guid_derive_matches_independent_blake3 |
| G17 | src/guid.rs | 32 | low nibble index | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G18 | src/guid.rs | 104 | MSR type constant | KILLED u_real_runner_layout_entry_type_guids_classify |
| G19 | src/guid.rs | 112 | WinRE type constant | KILLED u_real_runner_layout_entry_type_guids_classify |
| F1 | src/facts.rs | 100 | sectors zero guard | KILLED u_plan_volume_helpers |
| F2 | src/facts.rs | 110 | mounted negated | KILLED t_pol_03_mounted_volume,t_pol_04_page_file,t_pol_05_hibernation_file (+3) |
| F3 | src/facts.rs | 116 | page file or to and | KILLED t_pol_04_page_file,t_pol_05_hibernation_file,u_pol_code_r03 |
| F4 | src/facts.rs | 120 | encrypted negated | KILLED t_pol_10_encrypted_source,t_pol_24_everything_invalid_reports_all,t_pol_27_no_override_of_refusal (+1) |
| F5 | src/facts.rs | 129 | describe GB divisor | KILLED u_pol_disk_description_is_exact |
| F6 | src/facts.rs | 156 | sector_len empty boundary | KILLED u_pol_partition_helpers_boundaries |
| F7 | src/facts.rs | 159 | sector_len inclusive | KILLED t_plan_07_out_of_bounds_one_sector_smaller,u_plan_equal_size_destination_accepts_end_at_last_usable,u_real_runner_layout_source_layout_plans_onto_three_sizes |
| F8 | src/facts.rs | 168 | required attribute bit | KILLED u_pol_partition_helpers_boundaries |
| F9 | src/facts.rs | 176 | WinRE classify | KILLED u_pol_partition_classification_and_labels |
| F10 | src/facts.rs | 186 | reclassify precondition | KILLED u_pol_reclassify_needs_index_and_basic_kind |
| F11 | src/facts.rs | 221 | last used lba min | KILLED t_plan_02_insufficient_capacity,t_pol_02_same_disk,t_pol_03_mounted_volume (+56) |
| F12 | src/facts.rs | 232 | non-ntfs negation dropped | KILLED t_pol_01_baseline_passes,t_pol_02_same_disk,t_pol_03_mounted_volume (+72) |
| F13 | src/facts.rs | 245 | ratio plus one | KILLED u_plan_windows_used_ratio,u_pol_used_ratio_boundary_w04 |
| F14 | src/facts.rs | 238 | ratio zero guard | KILLED u_plan_windows_used_ratio |
| F15 | src/facts.rs | 245 | ratio percent factor | KILLED t_pol_32_many_warnings_allowed,u_plan_windows_used_ratio,u_pol_code_w04 (+2) |
| F16 | src/facts.rs | 23 | bus label | KILLED u_pol_disk_description_is_exact |
| F17 | src/facts.rs | 215 | windows partition index negated | KILLED t_pol_32_many_warnings_allowed,u_plan_windows_used_ratio,u_pol_code_w04 (+2) |
| F18 | src/facts.rs | 209 | esp lookup kind | KILLED t_pol_08_no_esp,u_pol_code_r06 |
| F19 | src/facts.rs | 57 | kind label | KILLED u_pol_partition_classification_and_labels |
| F20 | src/facts.rs | 172 | ESP classify | KILLED u_pol_partition_classification_and_labels |
| J1 | src/journal.rs | 63 | removed: Phase::Copy \|  | KILLED u_res_every_boundary_classified,u_res_interrupted_copy_is_resumable,u_res_resume_phases_are_exact_set |
| J2 | src/journal.rs | 63 | removed:  \| Phase::Report | KILLED u_res_every_boundary_classified,u_res_resume_phases_are_exact_set |
| J3 | src/journal.rs | 68 | Phase::Snapshot -> Phase::Confirm | KILLED u_res_only_snapshot_may_be_omitted |
| J4 | src/journal.rs | 73 | index + 1 -> index | KILLED crash |
| J5 | src/journal.rs | 144 | != 4 -> < 3 | KILLED u_res_journal_decode_rejects_each_class,u_sweep_journal_parse_full_run |
| J6 | src/journal.rs | 143 | trim_end_matches('\n') -> trim_end() | KILLED u_res_exit_without_enter,u_res_journal_decode_rejects_each_class,u_res_journal_roundtrip (+3) |
| J7 | src/journal.rs | 143 | splitn(4,  -> splitn(5,  | KILLED u_res_detail_keeps_tabs |
| J8 | src/journal.rs | 167 | end <= start -> end < start | EQUIVALENT: the only caller, state(), returns at line 262 when the entered phase is not after the completed one, so end > start always and both tests are false. |
| J9 | src/journal.rs | 170 | start + 1..end -> start..end | KILLED u_res_complete_run_state,u_res_destroyed_flag_recorded,u_res_every_boundary_classified (+3) |
| J10 | src/journal.rs | 173 | !phase.is_skippable() -> phase.is_skippable() | KILLED u_res_only_snapshot_may_be_omitted |
| J11 | src/journal.rs | 210 | += 1 -> += 0 | KILLED u_res_journal_roundtrip |
| J12 | src/journal.rs | 216 | removed: !text.is_empty() &&  | KILLED u_res_parse_accepts_empty_and_blank_lines |
| J13 | src/journal.rs | 224 | line.trim().is_empty() -> line.is_empty() | KILLED u_res_parse_accepts_empty_and_blank_lines |
| J14 | src/journal.rs | 228 | entry.seq != expected -> entry.seq > expected | KILLED t_res_06_inconsistent_journal,u_res_duplicate_sequence_detected |
| J15 | src/journal.rs | 237 | removed: journal.next_seq = expected; | KILLED u_res_append_after_parse_continues_the_sequence |
| J16 | src/journal.rs | 254 | entered.is_some() -> false | KILLED u_res_nested_enter_detected |
| J17 | src/journal.rs | 262 | entry.phase <= last_completed -> entry.phase < last_completed | KILLED u_res_reentering_completed_phase_is_named |
| J18 | src/journal.rs | 282 | open == entry.phase -> open >= entry.phase | KILLED u_res_exit_of_another_phase_is_rejected |
| J19 | src/journal.rs | 297 | removed: entered = None; | KILLED u_res_complete_run_state,u_res_destroyed_flag_recorded,u_res_every_boundary_classified (+3) |
| J20 | src/journal.rs | 300 | == Phase::Done -> >= Phase::Report | KILLED u_res_only_done_completes_the_run |
| J21 | src/journal.rs | 304 | destroyed = true, -> {} | KILLED u_res_destroyed_flag_recorded |
| J22 | src/journal.rs | 310 | None => false, -> None => true, | KILLED u_res_complete_run_state |
| M1 | src/manifest.rs | 20 | "v" } else { "u" -> "u" } else { "v" | KILLED t_res_04_untrusted_segment_records,u_res_manifest_roundtrip,u_sweep_manifest_parse_records |
| M2 | src/manifest.rs | 26 | != 5 -> < 5 | KILLED u_res_manifest_decode_rejects_each_class |
| M3 | src/manifest.rs | 43 | offset.checked_add(len).is_none() -> offset.checked_mul(len).is_none() | KILLED u_res_manifest_decode_rejects_each_class |
| M4 | src/manifest.rs | 49 | != 64 -> < 64 | KILLED u_res_manifest_decode_rejects_each_class |
| M5 | src/manifest.rs | 52 | 'a'..='f' -> 'a'..='g' | KILLED u_res_manifest_decode_rejects_each_class |
| M6 | src/manifest.rs | 52 | '0'..='9' -> '1'..='9' | KILLED t_res_02_manifest_durability,t_res_04_untrusted_segment_records,u_res_manifest_roundtrip |
| M7 | src/manifest.rs | 61 | other => return Err(GraftError::ManifestCorrupt(format!("bad state `{other}`"))), -> _ => false, | KILLED u_res_manifest_decode_rejects_each_class,u_res_manifest_rejects_bad_state,u_sweep_manifest_parse_records |
| M8 | src/manifest.rs | 91 | removed:  && candidate.offset == record.offset | KILLED u_res_manifest_roundtrip |
| M9 | src/manifest.rs | 91 | removed: candidate.partition == record.partition &&  | KILLED u_res_manifest_keys_on_partition_and_offset |
| M10 | src/manifest.rs | 93 | removed: *existing = record; | KILLED u_res_manifest_record_is_idempotent |
| M11 | src/manifest.rs | 103 | removed:  && candidate.offset == offset | KILLED u_res_manifest_keys_on_partition_and_offset |
| M12 | src/manifest.rs | 113 | && record.len == len -> && record.len >= len | KILLED u_res_manifest_completion_needs_the_exact_length |
| M13 | src/manifest.rs | 114 | removed: && record.verified | KILLED t_res_04_untrusted_segment_records,u_res_manifest_detects_unverified |
| M14 | src/manifest.rs | 120 | removed:  && !record.verified | KILLED u_res_manifest_detects_unverified |
| M15 | src/manifest.rs | 125 | removed: !text.is_empty() &&  | KILLED t_res_02_manifest_durability |
| M16 | src/manifest.rs | 132 | line.trim().is_empty() -> line.is_empty() | KILLED u_res_parse_accepts_empty_and_blank_lines |
| M17 | src/manifest.rs | 145 | record.verified -> !record.verified | KILLED u_res_manifest_keys_on_partition_and_offset |
| M18 | src/manifest.rs | 151 | hasher.update(record.encode().as_bytes()); -> hasher.update(record.digest.as_bytes()); | KILLED u_res_manifest_digest_covers_whole_records |
| M19 | src/manifest.rs | 164 | text.len() == 1 -> text.len() <= 2 | KILLED u_res_journal_decode_rejects_each_class,u_res_manifest_decode_rejects_each_class |
| M20 | src/manifest.rs | 162 | !text.is_empty() -> true | EQUIVALENT: for empty text every caller then runs str::parse, which fails on empty input and yields the same error. |
| T1 | src/gpt.rs | 56 | < GPT_HEADER_SIZE -> <= GPT_HEADER_SIZE | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_02_header_roundtrip_4096,t_gpt_03_crc_rejects_every_single_bit_flip (+18) |
| T2 | src/gpt.rs | 56 | > sector_size -> >= sector_size | KILLED u_gpt_header_size_may_fill_the_sector |
| T3 | src/gpt.rs | 63 | &0u32 -> &1u32 | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_02_header_roundtrip_4096,t_gpt_08_entry_array_roundtrip (+12) |
| T4 | src/gpt.rs | 64 | self.reserved -> 0u32 | KILLED u_gpt_header_keeps_the_reserved_field |
| T6 | src/gpt.rs | 91 | revision != GPT_REVISION -> revision < GPT_REVISION | KILLED t_gpt_03_crc_rejects_every_single_bit_flip,t_gpt_05_revision_rejection |
| T7 | src/gpt.rs | 95 | < GPT_HEADER_SIZE -> < GPT_HEADER_SIZE - 1 | KILLED t_gpt_06_header_size_bounds |
| T8 | src/gpt.rs | 95 | > buffer.len() -> >= buffer.len() | KILLED t_gpt_02_header_roundtrip_4096,t_gpt_06_header_size_bounds |
| T9 | src/gpt.rs | 107 | ..=GPT_MAX_ENTRY_SIZE -> ..GPT_MAX_ENTRY_SIZE | KILLED u_gpt_entry_size_bounds |
| T10 | src/gpt.rs | 110 | removed: entry_count == 0 \|\|  | KILLED u_gpt_entry_count_bounds |
| T11 | src/gpt.rs | 110 | > 1024 -> >= 1024 | KILLED u_gpt_entry_count_bounds |
| T12 | src/gpt.rs | 110 | > 1024 -> > 1025 | KILLED u_gpt_entry_count_bounds |
| T13 | src/gpt.rs | 117 | read_u32(buffer, 20) -> 0 | KILLED u_gpt_header_keeps_the_reserved_field |
| T14 | src/gpt.rs | 128 | > header.last_usable_lba -> >= header.last_usable_lba | KILLED u_gpt_header_accepts_one_usable_sector |
| T15 | src/gpt.rs | 171 | take(GPT_NAME_UNITS) -> take(GPT_NAME_UNITS - 1) | KILLED t_gpt_09_entry_name_length,u_sweep_gpt_decode_entries_vector |
| T16 | src/gpt.rs | 181 | > GPT_NAME_UNITS -> >= GPT_NAME_UNITS | KILLED t_gpt_09_entry_name_length |
| T18 | src/gpt.rs | 202 | == 0 -> <= 32 | KILLED u_gpt_entry_name_keeps_trailing_space |
| T19 | src/gpt.rs | 229 | take(GPT_ENTRY_COUNT as usize) -> take(GPT_ENTRY_COUNT as usize - 1) | KILLED t_gpt_08_entry_array_roundtrip |
| T20 | src/gpt.rs | 239 | < needed -> < needed - 1 | KILLED u_sweep_gpt_decode_entries_vector |
| T21 | src/gpt.rs | 247 | < GPT_ENTRY_COUNT as usize -> < GPT_ENTRY_COUNT as usize - 1 | KILLED u_gpt_decode_entries_reads_the_last_slot |
| T22 | src/gpt.rs | 262 | < needed -> < needed - 1 | KILLED u_gpt_table_truncated_entries,u_sweep_gpt_table_parse_vectors |
| T23 | src/gpt.rs | 268 | removed: [0..needed] | KILLED u_gpt_table_parse_ignores_bytes_past_the_array |
| T24 | src/gpt.rs | 269 | computed != header.entries_crc -> false | KILLED t_gpt_10_entries_crc,u_sweep_gpt_table_parse_vectors |
| T25 | src/gpt.rs | 290 | entry.is_used() -> true | KILLED u_gpt_sweep_type_guids_counts_and_sector_sizes,u_real_runner_layout_entry_type_guids_classify,u_real_runner_layout_primary_header_and_entries_parse_with_both_crcs (+1) |
| T26 | src/gpt.rs | 300 | needed != entries.len() -> needed > entries.len() | KILLED u_gpt_table_encode_rejects_other_array_sizes |
| T27 | src/gpt.rs | 303 | removed: header.entries_crc = crc32(&entries); | KILLED u_gpt_sweep_type_guids_counts_and_sector_sizes |
| T28 | src/gpt.rs | 309 | saturating_sub(1) -> saturating_sub(2) | KILLED t_gpt_13_usable_bounds,t_gpt_14_backup_relationship,u_vec_windows_backup_header_mirrors_the_primary (+1) |
| T29 | src/gpt.rs | 310 | == 1 -> <= 1 | KILLED u_gpt_backup_relationship_names_the_wrong_field |
| T30 | src/gpt.rs | 318 | != 1 -> == 0 | KILLED u_gpt_backup_relationship_names_the_wrong_field |
| T31 | src/gpt.rs | 324 | != expected_backup -> > expected_backup | KILLED t_gpt_14_backup_relationship |
| T32 | src/gpt.rs | 331 | >= device_sectors -> > device_sectors | KILLED t_gpt_13_usable_bounds |
| T5 | src/gpt.rs | 81 | < GPT_HEADER_SIZE as usize -> < 88 | KILLED t_gpt_07_truncated_buffer |
| T17 | src/gpt.rs | 188 | < GPT_ENTRY_SIZE as usize -> < 127 | KILLED u_gpt_table_truncated_entries |
| B1 | src/mbr.rs | 44 | < 512 -> < 511 | KILLED u_sweep_mbr_parse_protective_vector |
| B2 | src/mbr.rs | 44 | < 512 -> <= 512 | KILLED t_gpt_15_protective_mbr,u_gpt_mbr_parse_rejects_no_signature,u_gpt_protective_mbr_is_constant_and_parses (+3) |
| B3 | src/mbr.rs | 50 | removed:  \|\| buffer[511] != MBR_SIGNATURE[1] | KILLED u_sweep_mbr_parse_protective_vector |
| B4 | src/mbr.rs | 50 | removed: buffer[510] != MBR_SIGNATURE[0] \|\|  | KILLED u_sweep_mbr_parse_protective_vector |
| B5 | src/mbr.rs | 55 | < MBR_MAX_PRIMARY -> < MBR_MAX_PRIMARY - 1 | KILLED u_gpt_mbr_parse_reads_every_field_of_every_entry |
| B6 | src/mbr.rs | 58 | buffer[offset], -> buffer[offset + 1], | KILLED u_gpt_mbr_parse_reads_every_field_of_every_entry |
| B7 | src/mbr.rs | 59 | offset + 4 -> offset + 3 | KILLED t_gpt_15_protective_mbr,u_gpt_protective_mbr_is_constant_and_parses,u_real_runner_layout_protective_mbr_is_the_ffffffff_form (+1) |
| B8 | src/mbr.rs | 61 | buffer[offset + 8], -> buffer[offset + 9], | KILLED t_gpt_15_protective_mbr,u_gpt_protective_mbr_is_constant_and_parses,u_real_runner_layout_protective_mbr_is_the_ffffffff_form (+1) |
| B9 | src/mbr.rs | 70 | buffer[offset + 15], -> 0, | KILLED t_gpt_15_protective_mbr,u_gpt_protective_mbr_is_constant_and_parses,u_real_runner_layout_protective_mbr_is_the_ffffffff_form (+1) |
| B10 | src/mbr.rs | 76 | buffer[443] -> 0 | KILLED u_gpt_mbr_parse_reads_every_field_of_every_entry |
| B11 | src/mbr.rs | 28 | != 0 -> == 0xEE | KILLED u_gpt_mbr_parse_reads_every_field_of_every_entry |
| B12 | src/mbr.rs | 32 | removed:  \| 0x85 | KILLED u_gpt_mbr_extended_types |
| B13 | src/mbr.rs | 32 | removed: 0x05 \|  | KILLED u_gpt_mbr_extended_types |
| B14 | src/mbr.rs | 84 | entries[0] -> entries[1] | KILLED t_gpt_15_protective_mbr,u_gpt_protective_mbr_is_constant_and_parses,u_real_runner_layout_protective_mbr_is_the_ffffffff_form (+1) |
| B15 | src/mbr.rs | 88 | any( -> all( | KILLED u_gpt_mbr_extended_types |
| B16 | src/mbr.rs | 100 | 0x02 -> 0x01 | KILLED u_gpt_protective_mbr_matches_windows_vector,u_real_runner_layout_protective_mbr_is_the_ffffffff_form |
| B17 | src/mbr.rs | 103 | 0xFF -> 0xFE | KILLED u_gpt_protective_mbr_entry_bytes_are_exact |
| B18 | src/mbr.rs | 104 | 0xFF -> 0xFE | KILLED u_gpt_protective_mbr_entry_bytes_are_exact |
| B19 | src/mbr.rs | 105 | 0xFF -> 0xFE | KILLED u_gpt_protective_mbr_entry_bytes_are_exact |
| B20 | src/mbr.rs | 106 | 0x01 -> 0x02 | KILLED t_gpt_15_protective_mbr,u_gpt_protective_mbr_is_constant_and_parses,u_gpt_protective_mbr_matches_windows_vector (+1) |
| B21 | src/mbr.rs | 96 | 512 -> 520 | KILLED t_gpt_15_protective_mbr |
| B22 | src/mbr.rs | 113 | removed: buffer[511] = MBR_SIGNATURE[1]; | KILLED t_gpt_15_protective_mbr,u_gpt_protective_mbr_is_constant_and_parses,u_gpt_protective_mbr_matches_windows_vector (+1) |
