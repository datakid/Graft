# WINF jobs

Owner: LEAD. Never edit this file. Read it before every task and after every DONE. Questions go to `docs/swarm/winf.md` as one line.
Lane: WINF (`graft-winf`). Branches `winf/<topic>`. Rules: `docs/SWARM-PLAN.md` sections 2, 3, 8, 9, R13. Contract: `docs/WINF-CONTRACT.md`.
This sandbox is Linux. Windows code is proven by the `windows-2022` CI job after push. Pure modules are tested locally.
Crate root has no crate-level `cfg`. `align.rs` and `error.rs` hold no FFI and build on every platform with their tests. Every FFI module is declared `#[cfg(windows)]` in `lib.rs`.
Enabling the SWARM-PLAN section 8 features in `crates/graft-winf/Cargo.toml` is allowed. A new crate is a `REQUEST` to LEAD.
Every job ends with the four commands of SWARM-PLAN section 6 exiting 0, then `READY: <branch> <sha>` in your notes.

## Order

W7 is unblocked, `E5 merged` is in lead.md. `E6 merged` is in lead.md, W6 still waits for LEAD's approval of the `windows` crate. Take the first job not marked `DONE:` in `docs/swarm/winf.md` whose dependency is met. Queue empty: take STANDBY. Never idle.

NOW: W3e, then W3f, then W9, then W7

| Job | Start here | Done when |
|---|---|---|
| W1 | `error.rs`: `WinError` with api name, code, context, and conversion to `graft_engine::DeviceError`. `align.rs`: 4096-aligned buffer through `std::alloc::Layout`, whole-sector length check. `handle.rs`: RAII, one close, no raw escape. | unit tests for `align` and `error` pass on Linux and Windows |
| W2 | `privilege.rs` per SWARM-PLAN W2. | `w_priv_01` on `windows-2022` |
| W3 | `parse.rs` first, see lead.md R9, then `disk.rs` per SWARM-PLAN W3 and WINF-CONTRACT section 5. | `u_parse_*` on Linux, `w_enum_01`, `w_enum_05` |
| W8 | `docs/SAFETY.md` section 8: one row per file that contains `unsafe`, count equal to the code. Keep it equal after every commit. | LEAD audit passes |
| W4 | `io.rs`, `device.rs` per SWARM-PLAN W4. | `w_io_01..05`, `w_src_01` behind `live-vhd` |
| W5 | `volume.rs` per SWARM-PLAN W5. | `w_lock_01..03` behind `live-vhd` |
| W4c | SWARM-PLAN D-15. Under `live-vhd` add `open_destination_vhd(index, expected_bytes)`: bus type must be `FileBackedVirtual`, capacity must equal `expected_bytes`, no serial check. `device_live_tests.rs` opens through it with `GRAFT_LIVE_VHD_BYTES`. Add a live test that `open_destination(index, "")` and `open_destination(index, "X")` both return `EmptySerial` on the VHD. Production `open_destination` is unchanged. | `winf-live` device tests green |
| W3e | SWARM-PLAN D-17, D-18, D-19. Treat error 32 as present in `read_volume_flags`, skip and keep volumes per D-17 in `enumerate_disk_facts`, portable `u_assemble_` and `u_parse_` tests for every rule, live `u_facts_` tests stay green on the real runner volume that holds the active page file. | `winf-live` green incl. `u_facts_01..06` |
| W3f | Red on `test (windows-2022, pinned)`, see lead.md R31. Find which test in the `graft-winf` lib test binary changes the same token privilege as `u_priv_guard_restores_the_previous_state_on_drop` and serialise them with one `static` mutex in the test module, or move the guard test to a privilege no other test touches. Prove the race with the mutation: remove the mutex and run `cargo test -p graft-winf --lib -- --test-threads=8` in a loop of 20 on the runner or by reasoning in the notes. | workspace test run green on windows-2022 pinned and stable |
| W3c | See lead.md R26 and R27 (read 4096 bytes in `first_sector_is_encrypted`). `volume_flags_live_tests.rs` plants and removes files only on the scratch volume (`GRAFT_LIVE_VHD_SCRATCH_LETTER`, disk `GRAFT_LIVE_VHD_SCRATCH_DISK`). | `u_lock_01` green on winf-live |
| W3b | `page_file`, `hibernation_file`, `encrypted`, `storage_spaces` per SWARM-PLAN D-11, D-12, D-13, tests `u_parse_*` for every pure part. | `w_enum_*` for the four fields |
| W4b | `w_io_05` against the disposable VHD from `GRAFT_LIVE_VHD_DISPOSABLE_FILE` and `GRAFT_LIVE_VHD_DISPOSABLE_DISK`. `w_io_01` on 4096 is dropped, SWARM-PLAN D-14. | `w_io_05` behind `live-vhd` |
| W9 | `process.rs`: `pub fn process_is_alive(pid: u32) -> Result<bool, WinError>` with `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` and `GetExitCodeProcess` (`STILL_ACTIVE` is 259, an access denied error means alive), and `pub fn boot_id() -> Result<String, WinError>` from `GetTickCount64` subtracted from the current FILETIME, rounded to a minute, hex. Section 8 feature list gets `Win32_System_Threading` if missing, say so in notes. | `w_proc_01` alive for the test process, dead for a child waited on, `w_proc_02` boot id stable across two calls |
| W7 | Needs `E5 merged`. `boot.rs` per SWARM-PLAN W7. | `w_boot_01..06` |
| W6 | `E6 merged` is in lead.md and the `windows` crate is approved by SWARM-PLAN D-20. `snapshot.rs` per SWARM-PLAN W6. | `w_snap_01..05` |

## STANDBY

| Job | Task |
|---|---|
| S1 | In `docs/swarm/winf.md`: a table `WINF-CONTRACT clause, W job, test id`. A clause with no job or no test is a `REQUEST: lead:` line. |
| S2 | In `docs/swarm/winf.md`: a table of every Win32 call you will make, its failure value, and the `WinError` context text. Pure design, no code. |
| S3 | Pure-logic tests that run on Linux: sector-length arithmetic with overflow edges, `WinError` formatting, serial-mismatch decision function. `u_winf_<slug>` names. |

## Log

2026-12-18 initial queue.
2026-12-18 W1 DONE and merged, see lead.md R7. Next: W2, then W3, W8, W7, W4, W5. A READY job does not block the next one, see lead.md B1.
2026-12-18 W3 decision answered in lead.md R9. W2 and W8 are in review.
2026-12-19 D-11 to D-14 and the winf-live job answer the W3 and W4 blockers, see lead.md R18. W2 rework gates the stack, see lead.md R19. Read origin/main at every job start, see lead.md R16.
2026-12-20 W2 rework accepted, the stack W2, W8, W5, W3, W4 merged, see lead.md R22. Order: W4c, W3b, W4b, W7.
2026-12-20 W3c, W3d, W4b merged, see lead.md R29. D-17 to D-19 answer the W3d blockers, see lead.md R30. Order: W3e, W9, W7.
