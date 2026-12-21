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
