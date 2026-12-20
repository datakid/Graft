# ENGINE jobs

Owner: LEAD. Never edit this file. Read it before every task and after every DONE. Questions go to `docs/swarm/engine.md` as one line.
Lane: ENGINE (`graft-engine`, `graft-cli`). Branches `engine/<topic>`. Rules: `docs/SWARM-PLAN.md` sections 2, 3, 9, R13.
Local toolchain: `RUSTUP_TOOLCHAIN=stable` when 1.83.0 cannot install. Always `--locked`.
Every job ends with the four commands of SWARM-PLAN section 6 exiting 0, then `READY: <branch> <sha>` in your notes.

## Order

This order replaces the plan's numeric order. E4 is unblocked, `K4 merged` is in `docs/swarm/lead.md`. Take the first job not marked `DONE:` in `docs/swarm/engine.md` whose dependency is met. Queue empty: take STANDBY. Never idle.

NOW: E17, then E18

| Job | Start here | Done when |
|---|---|---|
| E1 | `tests/engine_tests.rs:283`. `BitFlipAt(64 MiB + 512)` on a 128 MiB destination with a 64 MiB source: the verdict is `Incomplete`, the test expects `Fail`. Find whether the flipped offset lies inside a verified segment of the plan. Class A when the engine misses a real corruption, class B when the offset is outside every copied segment. Write the class in the commit body. | `t_verify_03` green and `t_verify_02` still green |
| E2 | Clippy: `src/runner.rs:456` unused mut, `src/guarded.rs:110` closure, `src/mock.rs:96` same-type cast, `tests/engine_tests.rs` unused mut at 305, 321, 392, 402, 428, 465, 484, 499, 515, `match` to `if let` at 264, and the error at :500: the loop never loops because it asserts only the first element. Make it check every element. | clippy exit 0 on pinned and stable, `graft-engine` and `graft-cli` |
| E2b | `src/runner.rs:355`: clippy on the pinned toolchain 1.83.0 reports `explicit lifetimes could be elided: 'a`. Stable accepts it. Run `RUSTUP_TOOLCHAIN=1.83.0 cargo clippy -p graft-engine --no-deps --all-targets --locked -- -D warnings` if it installs, otherwise fix the one site named and read CI. Smallest possible change, no `allow`. | CI job `clippy (pinned, graft-engine)` green |
| E3 | Teeth review of `engine_tests.rs` and `cli_tests.rs`. Known: `engine_tests.rs:262-270` accepts any `Err`. Tighten to the exact outcome. Tighten `t_verify_01` to the exact verdict. | list in notes, each fixed and shown to fail under mutation |
| E5 | `trait BootWriter` per SWARM-PLAN E5. | tests mirroring T-BOOT-01..05, named `m_boot_<nn>_<slug>` |
| E6 | `trait SnapshotProvider` and `SnapshotBackedSource` per SWARM-PLAN E6. | tests mirroring T-SNAP-02..05, named `m_snap_<nn>_<slug>` |
| E11 | Two red tests on windows-2022, see lead.md R21 and R24. Second: `t_res_08_run_lock_stale_from_dead_process_is_reclaimable` relies on `process_is_alive`, which reads `/proc` and reports alive on every other OS, so it gets `Held`. Make the test inject `&|pid| pid != dead_pid` for the platform independent cases and keep the real `process_is_alive` check in a separate test behind `#[cfg(target_os = "linux")]` named `u_res_lock_real_liveness_check_linux`. Do not spawn `true`. The production default stays fail safe, a lock is never reclaimed automatically where liveness is unknown. First: `u_cli_evidence_on_third_device_is_not_flagged` uses `std::env::temp_dir()`, which is on C: on the runner, the demo source volume. Use a literal path on a drive no demo volume mounts, `E:\\graft-evidence-third`, never created. Also assert the same path is flagged when it is under the demo destination mount point. Class B. | `test (windows-2022, pinned and stable)` green on your branch |
| E12 | Atomic journal write, see lead.md R21. `evidence.rs` `write_synced`: temp file in the same directory, `sync_all`, rename over the target, sync the directory on unix. A test that a leftover temp file never replaces a valid journal and `Journal::parse` accepts the result after every `reached` call. | new tests fail on the old code |
| E14 | Red on `test (windows-2022, pinned)`, see lead.md R31. In `write_synced` retry the rename up to 40 times with a 25 ms sleep when the error kind is `PermissionDenied`, on every OS, then return the last error and remove the temp file. No unsafe. Add `u_evid_atomic_failed_write_leaves_no_temp_file` and `u_evid_atomic_failed_rename_leaves_no_temp_file` (rename target is a non-empty directory), both must fail when the cleanup is removed. | the reader test is green on windows-2022 pinned and stable |
| E15 | Three parts, one commit each. (1) `evidence.rs` `u_evid_retry_does_not_retry_other_errors` tries only `NotFound`, and the mutation "retry on every kind except NotFound" survives (MUTATION-LOG O12). Loop over `NotFound, AlreadyExists, InvalidInput, InvalidData, Other, TimedOut, Interrupted, WouldBlock` and assert exactly one attempt for each. (2) `run` and `resume` take `RunLock` on `<evidence directory>/run.lock` before any destination write and keep it until the command ends. The resume gate's `run_lock_held` input (`graft-cli/src/lib.rs`) becomes the real state, a held lock refuses through the gate's existing refusal, no new code. LEAD added `graft-winf` as a `[target.'cfg(windows)'.dependencies]` entry of graft-cli, see lead.md R34. A new `graft-cli/src/platform.rs` supplies the two injected values: on windows `alive = |pid| graft_winf::process_is_alive(pid).unwrap_or(true)` and `boot_id = graft_winf::boot_id().unwrap_or_else(|_| "unknown".to_string())` into `RunLock::acquire_with`, on other targets `RunLock::acquire`. Tests `u_cli_run_takes_the_lock_and_releases_it`, `u_cli_run_refuses_when_the_lock_is_held`, `u_cli_resume_gate_receives_the_real_lock_state`, each shown to fail under a mutation. (3) `graft-cli` stays free of `unsafe`. | tests green on windows-2022 |
| E16 | SWARM-PLAN D-23. Rename `BootWriter::register_firmware_entry` to `ensure_fallback_loader` in `boot.rs`, `mock.rs` and every test, keep the behaviour of the mock tests (the mock verifies `bootx64.efi` equals `bootmgfw.efi` and copies it when missing, its failure maps as the old method's failure did). Add `m_boot_06_fallback_loader_is_repaired_when_missing` and `m_boot_07_fallback_loader_mismatch_is_not_pass` (a loader that differs after the repair gives `Unverified`, never `BootLoaderPresent`). `loader_present` in `BootReadBack` now means both `bootmgfw.efi` and `bootx64.efi` are present and equal. No comment, the rule against comments in source holds. No new `BootCheck` variant, CORE owns it. | tests green, shown to fail under a mutation |
| E17 | SWARM-PLAN D-24, from your S3 class C notes. Verify compares the raw bytes of all five table regions with the bytes written, then parses. Every exit after the first destination write records `verdict.txt` with its second line as the error text, through the same atomic writer as the journal. Update the pinned matrix cells (bit flip at 450 and at the last sector are `CAUGHT_FAIL`, bit flip and read error at 512 and short read at 0 are recorded). New tests: `u_verify_backup_header_flip_is_fail`, `u_verify_protective_mbr_flip_is_fail`, `u_verify_valid_but_different_primary_table_is_fail` (a well formed GPT with one entry name changed, your S3 survivor), `u_evid_verdict_recorded_after_table_destroyed_read_error`. Each shown to fail under a mutation of the code it covers. | tests green on windows-2022 |
| E18 | The mock models the BCD entry in `ensure_fallback_loader`, the live writer creates it in `install_boot_files` (`bcdboot`). Move the entry creation into `MockBootWriter::install_boot_files`, so `ensure_fallback_loader` only repairs or verifies the fallback loader and creates no entry. Tests that need several entries call `install_boot_files` several times (`configured_writer`). Pin it: `u_boot_install_creates_the_entry_and_fallback_creates_none`. Second part, MUTATION-LOG V6: in `resume_with` the lock is dropped right after it is taken (`let _ =` for `let _run_lock =`) and every test still passes. Add `u_cli_resume_holds_the_lock_during_the_copy` that observes `run.lock` from inside the resumed run, like the run test does. Each test shown to fail under a mutation. | tests green |
| E13 | CLOSED by LEAD, see lead.md R38. Was: wait for `K16 merged` in lead.md, then drop the argument of `Mbr::build_protective` at its callers in graft-engine and graft-cli. Until then take STANDBY S2: one `u_cli_` test for each refusal code the synthetic CLI run can reach, exact exit code and exact message. | callers updated |
| E9 | Needs `K11 merged` in lead.md. `runner.rs:124` computes `total_sectors - 33`. Replace it with `graft_core::layout::backup_entries_lba(total_sectors, plan.sector_size)` and write the backup header with the plan's usable range. Add `m_plan_4096_backup_tables_land_where_sgdisk_puts_them`: run the mock copy to a 4096 byte sector destination of 32768 sectors and assert the backup entry array starts at LBA 32763 and the backup header sits at LBA 32767. | new test green, 512 behaviour unchanged |
| E4 | Unblocked. Per SWARM-PLAN E4. The synthetic run currently prints `ESP unreadable: bad GPT signature`. | tests for `BootLoaderPresent` and `Unverified` |
| E7 | As written in SWARM-PLAN. Run `cargo test -p graft-core --test traceability`. Yours: `engine_tests.rs` 19 `RENAME`, `cli_tests.rs` 9, T-EVID-4..8 missing, T-RES-01/03/05/07/08/09/10 plus T-COPY, T-VERIFY, T-CLI ids. | zero ENGINE lines |
| E8 | Part 1 now: `cli resume_command` calls `resume_gate` and refuses per its verdict, tests `u_cli_resume_*` for every gate outcome. Part 2 waits for `W7 merged` and `W6 merged`. | per SWARM-PLAN |
| E10 | Apply the eight `REQUEST: engine:` lines CORE wrote in `docs/swarm/core.md` (S1): `t_copy_02`, `t_copy_07`, `t_verify_04`, `t_write_10`, `t_boot_01`, `t_res_01`, `t_res_02`, `t_res_07`. Each fix classified A or B in the commit body and shown to fail under a mutation of the code it covers. | all eight assertions strengthened, no test weaker |

## STANDBY

| Job | Task |
|---|---|
| S1 | Read-only review of CORE's five test files for tests that cannot fail. One `REQUEST: core:` line per test. |
| S2 | For each refusal code in `docs/REFUSALS.md` reachable through the mock CLI backend: a `u_cli_<slug>` test asserting a non-zero exit and that the output names the code. |
| S3 | Cancel and fault matrix: for every `MockFault` variant and every phase, one test asserting the verdict is never `Pass` and the journal stays valid. `u_res_<slug>` names. |

## Log

2026-12-18 initial queue.
2026-12-18 E1 and E2 DONE and merged to main, see lead.md R1.
2026-12-18 E3 DONE and merged to main, see lead.md R4. E5 READY, under review. Next: E6.
2026-12-18 E5 DONE and merged, see lead.md R5. Base E6 on origin/main. Never rebase a READY branch.
2026-12-18 E4 unblocked, order is E6, E4, E7, E8.
2026-12-18 E2b added, see lead.md R8. Order: E2b, E6, E4, E7, E8.
2026-12-18 E6 DONE and merged, see lead.md R12. E9 added behind K11.
2026-12-19 E2b, E4, E7 part 1 merged, see lead.md R15. E7 part 2 is in review. Order: E8 part 1, E10, E9. Read origin/main at every job start, see lead.md R16.
2026-12-20 E7 part 2, E8 part 1, E10 merged, see lead.md R20. Order: E11, E12, E9. E8 part 2 waits for W7 and W6.
2026-12-20 E11 done by LEAD, see lead.md R28. K11 merged, E9 is unblocked.
2026-12-20 E12, E9 merged, see lead.md R29.
2026-12-20 E14 merged, CI green on main 76b179d, see lead.md R33. E15 added. E13 still waits for `K16 merged`.
