# CORE jobs

Owner: LEAD. Never edit this file. Read it before every task and after every DONE. Questions go to `docs/swarm/core.md` as one line.
Lane: CORE. Branches `core/<topic>`. Rules: `docs/SWARM-PLAN.md` sections 2, 3, 9, R13.
Local toolchain: `RUSTUP_TOOLCHAIN=stable` when 1.83.0 cannot install. Always `--locked`.
Every job ends with the four commands of SWARM-PLAN section 6 exiting 0, then `READY: <branch> <sha>` in your notes.

## Order

Take the first job not marked `DONE:` in `docs/swarm/core.md`. Queue empty: take STANDBY. Never idle. Order now: K13, K16, K14, K15, K17, then STANDBY. K1 to K12 and S1 to S3 are merged. A READY job does not block the next one, see lead.md B1.

NOW: K19, then STANDBY

| Job | Start here | Done when |
|---|---|---|
| P0 | `origin/core/compile-fixes` was started before Wave 0 and must not be rebased. Create `core/k1-k5` from `origin/main` and port by hand. Port as is: `t_gpt_11` fix (K1), `t_plan_20` fix (K3), `t_pol_29` never-loop fix, the FAT32 fixture fixes (K4, class B accepted, `fat32.rs` reader unchanged), `fat32.rs:156` range contains and `RunOutcome` derive Default (K5). Do K2 properly: `layout.rs:378` becomes `N - GPT_RESERVED_SECTORS`, the three assertions in `t_plan_04` use `N - 34` for last usable and `N - 33` for `backup_start`, plus the equal-size acceptance test. Finish K5: `policy.rs:484`. Do not port the compile fixes (already on main) or any edit to `suite_audit.rs` (LEAD file, fixed on main). | `core/k1-k5` READY, core clippy `--no-deps` green, `gpt_tests` `layout_tests` `fat32_tests` `policy_tests` green |
| K1 | `tests/gpt_tests.rs:230`. Code output `F8 1F 11 D2` is the canonical order of `C12A7328-F81F-11D2-...`. The expected array has `D2 11` at indices 6 and 7. Fix the expected array only. Class B. | `t_gpt_11` green, `src/guid.rs` untouched |
| K2 | D-01. `src/layout.rs:378` computes `N - 34 - 1`; correct is `N - GPT_RESERVED_SECTORS`. The backup range at `layout.rs:190` already starts at `N - 33`. In `tests/layout_tests.rs:174-190` replace the three `N - 35` with `N - 34` for last usable and `N - 33` for `backup_start`. Add one test: equal-size destination accepts a source whose last partition ends at `N - 34`. Keep T-PLAN-07 green. | `layout_tests` green except `t_plan_20` |
| K3 | `tests/layout_tests.rs:450`. `win11_source()` already has non-zero `used_bytes`, so `is_none()` is wrong. Set the partition's `used_bytes` to 0 first, then assert `None`; keep the 50 percent assertion. Class B. | `t_plan_20` green |
| K4 | `tests/fat32_tests.rs`: `t_fat_02` :114, `t_fat_09` :192 (`EFI` is found, `EFI\Microsoft` is not), `t_fat_11` :238 (second cluster of a directory chain). Code: `src/fat32.rs` `find_path` :281, `find_boot_loader` :335. Decide A or B from evidence and write it in the commit body. When the reader is right, tell ENGINE with `REQUEST`. | `fat32_tests` green |
| K5 | Clippy: `src/fat32.rs:156` range contains, `src/policy.rs:484` sort_by_key, `src/verdict.rs:95` derivable Default. No `allow`. | clippy exit 0 on pinned and stable, `graft-core` |
| K6 | Teeth review of `durability_tests.rs`, `fat32_tests.rs`, `gpt_tests.rs`, `layout_tests.rs`, `policy_tests.rs`: tests that cannot fail (`is_ok()` only, `Err(_) => {}`, constants). Strengthen each. List in notes. | every listed test fails when its code is mutated |
| K7 | As written in SWARM-PLAN. Run `cargo test -p graft-core --test traceability`. 95 `RENAME` lines in total across both lanes. Yours: `durability_tests.rs` 33, `fat32_tests.rs` 12, `policy_tests.rs` 10, `layout_tests.rs` 9, `gpt_tests.rs` 3, plus T-GPT, T-PLAN, T-POL, T-RES-02/04/06 ids. | zero CORE lines |
| K10 | D-06. `src/mbr.rs` `build_protective`: `sector_count` is `u32::MAX` at every size. `t_gpt_15` line 340 to 341 expects 1024 for a small disk, change that expectation to `u32::MAX` and say class A in the commit body with the vector as the reason. Add `u_gpt_protective_mbr_matches_windows_vector`: read `fixtures/vectors/protective_mbr.hex` (hex text, whitespace ignored), build `Mbr::build_protective(262144)`, assert equal to the vector at bytes 446 to 449 and 450 and 454 to 461 and 510 to 511. | the new test fails on the old code and passes on the new |
| K11 | D-07. `src/layout.rs`: add `pub fn gpt_entry_sectors(sector_size: u32) -> u64`, `pub fn gpt_reserved_sectors(sector_size: u32) -> u64`, `pub fn backup_entries_lba(total_sectors: u64, sector_size: u32) -> u64`. Replace `GPT_RESERVED_SECTORS`, the `33 *` at lines 183 and 191 and the `saturating_sub(33)` at line 190 with them. Tests: for 512 every number is unchanged. Add `u_plan_4096_geometry_matches_sgdisk_vector`: parse `fixtures/vectors/gpt_header_4096.hex`, build a plan for a destination of 32768 sectors of 4096 bytes, assert first usable 6, last usable 32762, backup entries LBA 32763 and the backup writable range is the last 5 sectors. Then REQUEST: engine: use `backup_entries_lba` at `runner.rs:124`. | `t_plan_04` unchanged and green, new test green |
| K12 | Rename `t_res_01`, `t_res_03`, `t_res_05`, `t_res_07`, `t_res_08`, `t_res_09`, `t_res_10` in `durability_tests.rs` to `u_res_<slug>`. These ids belong to ENGINE. Rename only, no assertion changes, one commit. Then the T-GPT-01, 03, 09, 12 tests per lead.md R13. | zero CORE lines in the trace gate, gate lines for T-GPT closed |
| K13 | Mutations N5 and N8 in docs/MUTATION-LOG.md survived. `fat32.rs` `parse_layout`: total sectors zero is `Fat32Corrupt`. The FAT region plus one cluster must fit in the volume, so `reserved + fat_count * fat_size + sectors_per_cluster > total_sectors` is `Fat32Corrupt`. Triple test at the boundary: one sector short, exact, one sector over, exact error text asserted. Class A in the commit body. | the two mutations fail a named test |
| K19 | Mutation audit of `verdict.rs`, `journal.rs`, `manifest.rs`, `gpt.rs`, `mbr.rs`, `crc32.rs`, `facts.rs`, `progress.rs`, `error.rs`, `guid.rs`. At least eight mutations per file: boundary operators, constants, negated conditions, early returns, swapped arguments, dropped calls. Run `cargo test -p graft-core --locked` for each. Table in your notes: file, line, mutation, test that failed or SURVIVED. Every survivor gets a test or a one line equivalence proof. | table in notes, no open survivor |
| K16 | `Mbr::build_protective` takes no argument, update every caller in graft-core and its tests, ENGINE drops the argument at `runner.rs` after this merges (lead.md R29). | callers compile, tests green |
| K14 | No-panic sweeps. For `Mbr::parse`, `GptHeader::parse`, `GptTable::decode_entries`, `parse_layout`, `Journal::parse`, `Manifest::parse`: truncate a valid vector to every length from 0 to its size, and flip every bit of the first 128 bytes, assert each call returns without panic and that a returned `Ok` re-encodes or re-reads to the same value. Vectors from `fixtures/vectors`. Any panic or any accepted corruption is class A with the fix. `u_sweep_<parser>_<slug>` names. | all sweeps green |
| K15 | Refusal and warning coverage matrix. For every `Code` in `policy.rs` (R01 to R17, W01 to W09) one test `u_pol_code_<code>` that builds the smallest request producing exactly that one finding and asserts the code, the severity and `allowed`. One more test that the list of codes the tests cover equals `Code::ALL`. Check `docs/REFUSALS.md` names every code. | a new `Code` without a test fails the suite |
| K18 | `fixtures/layouts/runner-system-layout.txt` is a real Windows GPT disk (PROVENANCE.txt next to it, MSR first, then Recovery, ESP, C:). Write a loader in `tests/reference_vectors.rs` for its two hex sections. Tests `u_real_runner_layout_*`: the primary header and entry array parse and both CRCs match, the backup header in the tail section mirrors the primary (current LBA, backup LBA, entries LBA, CRCs), the entry type GUIDs classify as MSR, Recovery, ESP and Basic, `first_usable_lba` and `last_usable_lba` agree with `gpt_reserved_sectors` and `backup_entries_lba`, the protective MBR is the 0xFFFFFFFF form of D-06, and a source layout built from these four partitions (used bytes you choose, state them in the test) plans onto destinations of three sizes (smaller than the sum of used bytes refuses, just enough succeeds, much larger succeeds) with partitions that do not overlap and stay inside the usable range. Do not touch the PENDING `real_layout` row. | tests green, each shown to fail under a mutation |
| K17 | Planner invariant sweep. A deterministic xorshift generator with a fixed seed builds 2000 source layouts (1 to 6 partitions, sector size 512 or 4096, random sizes and used bytes, ESP and MSR present or absent) and destination sizes from just enough to far more. For each plan that is returned assert: partitions do not overlap, all lie inside first and last usable LBA of `gpt_reserved_sectors`, each is 1 MiB aligned (or the sector equivalent), type GUIDs preserved, `writable_ranges` cover exactly the table areas plus the partition extents, every used source LBA maps to exactly one destination LBA, and a refusal is returned instead for every layout that does not fit. A violation is class A with the fix. `u_plan_sweep_<invariant>` names. | all invariants asserted on the 2000 layouts |
| K8 | Parser hardening per SWARM-PLAN. | negative test per malformed class |
| K9 | Feature `live-fat` per SWARM-PLAN. The fixtures so far are hand-built. Real ESPs use NT lowercase case flags (`bootmgfw.efi` is stored as `BOOTMGFWEFI`) and long names for `Microsoft`. Cover both with `mkfs.fat` and `mcopy` output. | `REQUEST` to LEAD sent |

## STANDBY

| Job | Task |
|---|---|
| S1 | Read-only review of `crates/graft-engine/tests/engine_tests.rs` for tests that cannot fail. One `REQUEST: engine:` line per test. |
| S2 | Boundary triples for every numeric threshold in `src/policy.rs`: one test just below, at, and just above, asserting the exact `Code` and `Severity`. `u_pol_<slug>` names. |
| S3 | Round-trip property sweeps over small domains: every GPT entry type GUID, every partition count 1 to 8, every sector size 512 and 4096. `u_gpt_<slug>` names. |

## Log

2026-12-18 initial queue.
2026-12-18 P0 added after review of core/compile-fixes, see lead.md R2.
2026-12-18 P0, K1 to K5 DONE and merged, see lead.md R6. Next: K6.
2026-12-18 K6 DONE and merged, see lead.md R10. Next: K7. Base it on origin/main.
2026-12-18 K10 and K11 added from the captured vectors, see SWARM-PLAN D-06 and D-07. Order: K7, K10, K11, K8, K9.
2026-12-18 K12 added, see lead.md R13 and R14. Decisions D-08, D-09, D-10 are in SWARM-PLAN section 5.
2026-12-19 K7, K8, K9 merged, see lead.md R15. core/s3-sweeps minus one rejected, see lead.md R17. Order: K10, K11, K12. Read origin/main at every job start, see lead.md R16.
2026-12-20 K10, K11, K12 merged, see lead.md R23. Order: K13, K14, K15.
2026-12-20 K16 added from the ENGINE REQUEST, see lead.md R29.
2026-12-20 K13, K14, K15 merged, see lead.md R33. Order: K16, K17, then STANDBY.
2026-12-21 K18 merged, see lead.md R42. K19 added.
