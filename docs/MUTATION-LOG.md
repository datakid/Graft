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

## Open

| Id | Gap | Owner |
|---|---|---|
| none | | |
