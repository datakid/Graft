# core notes

Owner: core lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.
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

## K19 mutation audit, partial (stopped by LEAD request)

Files done: verdict.rs, progress.rs, crc32.rs, error.rs, guid.rs, facts.rs. Not yet run: journal.rs (J1-J20 written), manifest.rs (M1-M19 written), gpt.rs (T1-T32 written), mbr.rs (B1-B20 written). Scripts are not committed (K19 rule). They are in /home/claude/audit-scratch/ outside the repo, with results.tsv.

| id | file | line | mutation | result |
|---|---|---|---|---|
| V1 | src/verdict.rs | 97 | negate mismatch check | KILLED u_verdict_no_boot_checks_incomplete,u_verdict_not_run_boot_is_incomplete,u_verdict_one_mismatch_defeats_success (+4) |
| V2 | src/verdict.rs | 100 | segments_total zero test inverted | KILLED u_verdict_failed_boot_is_fail,u_verdict_no_boot_checks_incomplete,u_verdict_not_run_boot_is_incomplete (+3) |
| V3 | src/verdict.rs | 103 | verified less-than to less-equal | KILLED u_verdict_failed_boot_is_fail,u_verdict_no_boot_checks_incomplete,u_verdict_not_run_boot_is_incomplete (+2) |
| V4 | src/verdict.rs | 109 | failed check negated | KILLED u_verdict_not_run_boot_is_incomplete,u_verdict_pass_requires_everything,u_verdict_unverified_boot_is_incomplete |
| V5 | src/verdict.rs | 63 | fail exit code | KILLED u_verdict_pass_requires_everything |
| V6 | src/verdict.rs | 65 | aborted exit code | KILLED u_verdict_no_boot_checks_incomplete,u_verdict_refused_exit_code,u_verdict_unverified_segments_abort |
| V7 | src/verdict.rs | 36 | required_for_pass wrong variant | SURVIVED |
| V8 | src/verdict.rs | 128 | and to or | SURVIVED |
| V9 | src/verdict.rs | 130 | all to any | SURVIVED |
| V10 | src/verdict.rs | 170 | first mismatch becomes last | SURVIVED |
| V11 | src/verdict.rs | 30 | BootEntryWritten not satisfied | KILLED u_verdict_pass_requires_everything |
| V12 | src/verdict.rs | 163 | detail empty negated | SURVIVED |
| V13 | src/verdict.rs | 64 | refused exit code | KILLED u_verdict_refused_exit_code |
| V14 | src/verdict.rs | 70 | incomplete counted as success | KILLED u_verdict_refused_exit_code |
| V15 | src/verdict.rs | 116 | NotRun dropped from incomplete | SURVIVED |
| P1 | src/progress.rs | 40 | write fraction zero total negated | KILLED u_progress_bar_width_respected,u_progress_fractions |
| P2 | src/progress.rs | 47 | verify fraction zero total negated | KILLED u_progress_verify_fraction_preferred |
| P3 | src/progress.rs | 28 | written not capped at total | KILLED u_progress_fractions |
| P4 | src/progress.rs | 33 | verified not capped at total | SURVIVED |
| P5 | src/progress.rs | 54 | elapsed operands swapped | KILLED u_progress_rate_and_eta |
| P6 | src/progress.rs | 59 | rate zero guard constant | KILLED u_progress_zero_elapsed_no_division_error |
| P7 | src/progress.rs | 62 | rate millis factor | KILLED u_progress_rate_and_eta |
| P8 | src/progress.rs | 66 | remaining uses verified | KILLED u_progress_rate_and_eta,u_progress_saturating_advance |
| P9 | src/progress.rs | 71 | eta zero rate guard | KILLED u_progress_zero_elapsed_no_division_error |
| P10 | src/progress.rs | 74 | eta factor | KILLED u_progress_rate_and_eta |
| P11 | src/progress.rs | 78 | bar always verify fraction | KILLED u_progress_bar_width_respected |
| P12 | src/progress.rs | 83 | bar round to floor | SURVIVED |
| P13 | src/progress.rs | 86 | bar fill boundary | KILLED u_progress_bar_width_respected,u_progress_verify_fraction_preferred |
| P14 | src/progress.rs | 109 | format_bytes 1024 boundary | KILLED u_progress_format_bytes |
| P15 | src/progress.rs | 114 | format_bytes unit boundary | KILLED u_progress_format_bytes |
| P16 | src/progress.rs | 128 | format_duration minutes boundary | KILLED u_progress_format_duration |
| P17 | src/progress.rs | 124 | minutes modulus | KILLED u_progress_format_duration |
| P18 | src/progress.rs | 100 | summary MiB divisor | SURVIVED |
| P19 | src/progress.rs | 126 | hours branch dead | KILLED u_progress_format_duration |
| C1 | src/crc32.rs | 9 | polynomial | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C2 | src/crc32.rs | 8 | table branch negated | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C3 | src/crc32.rs | 7 | table bit loop | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C4 | src/crc32.rs | 24 | crc init | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C5 | src/crc32.rs | 29 | crc final xor dropped | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C6 | src/crc32.rs | 33 | continue init xor dropped | SURVIVED |
| C7 | src/crc32.rs | 4 | table last entry missing | KILLED u_real_runner_layout_backup_header_mirrors_the_primary,u_real_runner_layout_entry_type_guids_classify,u_real_runner_layout_primary_header_and_entries_parse_with_both_crcs (+3) |
| C8 | src/crc32.rs | 27 | shift in crc32 | KILLED t_gpt_01_header_matches_windows_vector,u_gpt_crc32_reference_vectors,u_plan_4096_geometry_matches_sgdisk_vector (+11) |
| C9 | src/crc32.rs | 26 | index mask | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_03_crc_rejects_every_single_bit_flip,u_gpt_crc32_reference_vectors (+12) |
| C10 | src/crc32.rs | 38 | continue final xor dropped | SURVIVED |
| C11 | src/crc32.rs | 36 | shift in continue | SURVIVED |
| E1 | src/error.rs | 101 | BadSignature text | SURVIVED |
| E2 | src/error.rs | 104 | HeaderCrc fields swapped | SURVIVED |
| E3 | src/error.rs | 106 | InvalidBounds fields swapped | SURVIVED |
| E4 | src/error.rs | 107 | BackupMismatch fields swapped | SURVIVED |
| E5 | src/error.rs | 131 | Refused join separator | SURVIVED |
| E6 | src/error.rs | 115 | ShortRead fields swapped | SURVIVED |
| E7 | src/error.rs | 120 | OutOfBounds fields swapped | SURVIVED |
| E8 | src/error.rs | 123 | JournalCorrupt prefix | SURVIVED |
| E9 | src/error.rs | 121 | SectorSizeMismatch fields swapped | SURVIVED |
| E10 | src/error.rs | 102 | revision hex case | SURVIVED |
| E11 | src/error.rs | 105 | EntriesCrc text | SURVIVED |
| E12 | src/error.rs | 119 | InsufficientCapacity fields swapped | SURVIVED |
| E13 | src/error.rs | 135 | LockHeld text | SURVIVED |
| E14 | src/error.rs | 129 | SegmentMismatch offset and len swapped | SURVIVED |
| G1 | src/guid.rs | 16 | group count | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_02_header_roundtrip_4096,t_gpt_03_crc_rejects_every_single_bit_flip (+50) |
| G2 | src/guid.rs | 19 | last group length | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_02_header_roundtrip_4096,t_gpt_03_crc_rejects_every_single_bit_flip (+50) |
| G3 | src/guid.rs | 42 | from_canonical second field order | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G4 | src/guid.rs | 50 | to_canonical second field order | KILLED t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity,u_gpt_guid_text_forms (+2) |
| G5 | src/guid.rs | 87 | lowercase hex value | KILLED u_gpt_guid_text_forms |
| G6 | src/guid.rs | 88 | uppercase hex value | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G7 | src/guid.rs | 34 | nibble order | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G8 | src/guid.rs | 78 | version nibble | KILLED t_plan_09_deterministic_guid_derivation |
| G9 | src/guid.rs | 79 | variant mask | KILLED t_plan_09_deterministic_guid_derivation |
| G10 | src/guid.rs | 74 | counter endianness | SURVIVED |
| G11 | src/guid.rs | 68 | is_zero negated | KILLED t_plan_06_new_uuids_are_unique,u_gpt_sweep_type_guids_counts_and_sector_sizes,u_real_runner_layout_entry_type_guids_classify (+2) |
| G12 | src/guid.rs | 14 | closing brace not trimmed | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_12_guid_text_parity,u_gpt_guid_text_forms (+1) |
| G13 | src/guid.rs | 64 | braced string without braces | KILLED t_gpt_12_guid_text_parity,u_gpt_guid_text_forms,u_vec_fifty_diskpart_disk_guids_match_graft_text_for_the_same_bytes (+1) |
| G14 | src/guid.rs | 73 | seed not hashed | KILLED t_plan_09_deterministic_guid_derivation,u_plan_two_plans_same_seed_identical |
| G15 | src/guid.rs | 100 | ESP type constant | KILLED t_gpt_11_guid_wire_order,u_real_runner_layout_entry_type_guids_classify |
| G16 | src/guid.rs | 77 | digest slice offset | SURVIVED |
| G17 | src/guid.rs | 32 | low nibble index | KILLED t_gpt_01_header_matches_windows_vector,t_gpt_11_guid_wire_order,t_gpt_12_guid_text_parity (+4) |
| G18 | src/guid.rs | 104 | MSR type constant | KILLED u_real_runner_layout_entry_type_guids_classify |
| G19 | src/guid.rs | 112 | WinRE type constant | KILLED u_real_runner_layout_entry_type_guids_classify |
| F1 | src/facts.rs | 100 | sectors zero guard | KILLED u_plan_volume_helpers |
| F2 | src/facts.rs | 110 | mounted negated | KILLED t_pol_03_mounted_volume,t_pol_04_page_file,t_pol_05_hibernation_file (+3) |
| F3 | src/facts.rs | 116 | page file or to and | KILLED t_pol_04_page_file,t_pol_05_hibernation_file,u_pol_code_r03 |
| F4 | src/facts.rs | 120 | encrypted negated | KILLED t_pol_10_encrypted_source,t_pol_24_everything_invalid_reports_all,t_pol_27_no_override_of_refusal (+1) |
| F5 | src/facts.rs | 129 | describe GB divisor | SURVIVED |
| F6 | src/facts.rs | 156 | sector_len empty boundary | SURVIVED |
| F7 | src/facts.rs | 159 | sector_len inclusive | KILLED t_plan_07_out_of_bounds_one_sector_smaller,u_plan_equal_size_destination_accepts_end_at_last_usable,u_real_runner_layout_source_layout_plans_onto_three_sizes |
| F8 | src/facts.rs | 168 | required attribute bit | SURVIVED |
| F9 | src/facts.rs | 176 | WinRE classify | SURVIVED |
| F10 | src/facts.rs | 186 | reclassify precondition | SURVIVED |
| F11 | src/facts.rs | 221 | last used lba min | KILLED t_plan_02_insufficient_capacity,t_pol_02_same_disk,t_pol_03_mounted_volume (+56) |
| F12 | src/facts.rs | 232 | non-ntfs negation dropped | KILLED t_pol_01_baseline_passes,t_pol_02_same_disk,t_pol_03_mounted_volume (+72) |
| F13 | src/facts.rs | 245 | ratio plus one | KILLED u_plan_windows_used_ratio,u_pol_used_ratio_boundary_w04 |
| F14 | src/facts.rs | 238 | ratio zero guard | KILLED u_plan_windows_used_ratio |
| F15 | src/facts.rs | 245 | ratio percent factor | KILLED t_pol_32_many_warnings_allowed,u_plan_windows_used_ratio,u_pol_code_w04 (+2) |
| F16 | src/facts.rs | 23 | bus label | SURVIVED |
| F17 | src/facts.rs | 215 | windows partition index negated | KILLED t_pol_32_many_warnings_allowed,u_plan_windows_used_ratio,u_pol_code_w04 (+2) |
| F18 | src/facts.rs | 209 | esp lookup kind | KILLED t_pol_08_no_esp,u_pol_code_r06 |
| F19 | src/facts.rs | 57 | kind label | SURVIVED |
| F20 | src/facts.rs | 172 | ESP classify | SURVIVED |

Open survivors (need a test or an equivalence proof): V7 V8 V9 V10 V12 V15 P4 P12 P18 C6 C10 C11 E1-E14 G10 G16 F5 F6 F8 F9 F10 F16 F19 F20.

Next steps for a new chat: run the remaining batches (journal, manifest, gpt, mbr) with the harness in audit-scratch (it edits one mutant at a time, runs cargo test -p graft-core --locked, restores the file, appends to results.tsv); then write a test or a one line equivalence proof per survivor; then re-run the table; then READY.
