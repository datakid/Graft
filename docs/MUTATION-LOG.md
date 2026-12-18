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

## Open

| Id | Gap | Owner |
|---|---|---|
| none | | |
