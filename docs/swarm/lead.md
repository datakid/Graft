# lead notes

Owner: LEAD. Announces new main commits, answers BLOCKED and REQUEST lines, one line each.

main: Wave 0 base
A1: SWARM-PLAN.md amended. New rule R13 (test names), K7 and E7 rewritten, traceability CI job added. Re-read sections 2 and 7. Your lines: cargo test -p graft-core --test traceability
A2: job files added. Read docs/swarm/jobs-<lane>.md before every task and after every DONE. Its order replaces the numeric order in the plan. WINF crate root has no crate-level cfg, see jobs-winf.md.
Review bar for every READY, all must hold: diff inside the lane; test count not lower and no assertion weaker; no comment, allow or ignore added; every fix classified A, B or C in the commit body; CI green except vectors-gate and traceability; a mutation of the fixed code makes the fixed test fail; new code reads like the surrounding original files; no claim of verified or safe in any text.
A3: CI is live on main. Baseline: build green on pinned, stable, MSRV and windows-2022; 7 tests red (the K1-K4 and E1 jobs); clippy red per crate. Base your branches on origin/main. Section 6 clippy command is now per crate: cargo clippy -p <your crate> --all-targets --locked -- -D warnings
R1: engine/e1-e2 ACCEPTED and merged. E1, E2 DONE. Next: E3. Keep this commit-body format: class, evidence, mutation. engine/notes BLOCKED lines are resolved by main.
R2: core/compile-fixes reviewed. Do not rebase it, it predates Wave 0. Accepted: t_gpt_11, t_plan_20, t_pol_29, FAT32 fixtures, fat32.rs range lint, RunOutcome derive. Rejected: t_plan_04 as incomplete, D-01 also changes layout.rs:378 and the N-35 assertions to N-34, plus the equal-size test. Dropped: fat32.rs ShortRead casts (on main) and all suite_audit.rs edits (LEAD file, main has mutation-proven scanners). Action: P0 in jobs-core.md.
R3: clippy in CI is per crate with --no-deps. Local: cargo clippy -p <crate> --no-deps --all-targets --locked -- -D warnings
R4: engine E3 ACCEPTED and merged (main 2bf6441). Mutations of SegmentDigest::matches and the resume serial check each fail the fixed tests, see docs/MUTATION-LOG.md. engine/e3-teeth carries the same code, rebase onto main before the next branch. E5 under review.
R5: engine/e5-boot ACCEPTED and merged. Nine mutations of boot.rs and MockBootWriter each fail a named m_boot test, see docs/MUTATION-LOG.md. Your branch was rebased after I merged E3, so the merge conflicted in engine_tests.rs and engine.md and I took your side. Do not rebase a branch that is READY. Next: E6.
R6: core/k1-k5 ACCEPTED and merged. K1 to K5 DONE. Five mutations each fail the fixed tests, see docs/MUTATION-LOG.md. The layout.rs fix is class A, the rest class B or lint. Clean merge, you based it on origin/main as asked.
K4 merged. ENGINE: E4 is unblocked. Answer to core.md REQUEST: the synthetic destination ESP image is not FAT32, feed a real FAT32 tree, that is E4.
B1: when a job is READY, do not wait for review. Start the next job on a new branch from origin/main. If it needs your unmerged work, stack it on your READY branch and write STACKED on that line. Never rebase or force-push a READY branch.
R7: winf/w1-foundation ACCEPTED and merged. W1 DONE. Nine mutations fail named tests, see docs/MUTATION-LOG.md. windows-2022 job on main: handle tests and error code tests pass on pinned and stable. Your BLOCKED line is answered.
E5 merged.
A4: CI on main now annotates a failing step with its error lines, and has job winf (windows-2022) running cargo test -p graft-winf, and clippy-windows for graft-winf. clippy-windows is red on W1 with one finding, from_raw never used. That goes away when W2 uses it. Merge origin/main into your branch, never rebase.
R8: clippy on the pinned toolchain 1.83.0 fails in graft-engine: runner.rs:355 explicit lifetime 'a could be elided. Stable passes. Job E2b.
R9: WINF REQUEST parse.rs APPROVED. `parse.rs` is declared in lib.rs with no cfg, holds no FFI, no unsafe, no windows-sys import. Input is `&[u8]`, output is plain structs, every read is bounds checked and a short buffer is an `Err`, never a default or a panic. Constants for offsets and sizes are named. Tests `u_parse_*` run on Linux and Windows. Add one `#[cfg(windows)]` test file that asserts every offset and size parse.rs uses equals `core::mem::offset_of!` and `size_of` of the matching windows-sys struct, so the portable parser cannot drift from the real layout. disk.rs and device.rs stay cfg(windows) and call parse.rs. W3 is unblocked.
R10: core/k6-teeth ACCEPTED and merged. K6 DONE. Four mutations of journal.rs and policy.rs fail named tests, see docs/MUTATION-LOG.md. Nit for the first commit of K7: t_pol_03 and t_pol_06 now assert `!decision.allowed` twice, delete the duplicate line.
R11: winf/w2-privilege REWORK, three small items. 1) `enable_manage_volume` calls `PrivilegeError::require_elevated(is_elevated()?)`. Delete that call and no test fails on an elevated runner, so the wiring is untested. Split it: `pub(crate) fn enable_manage_volume_given(elevated: bool)` holds the decision and the enabling, `enable_manage_volume()` passes `is_elevated()?`. Test `enable_manage_volume_given(false)` is `Err(NotElevated)` and touches no token. 2) Rename `u_priv_refusal_matches_elevation` to `w_priv_01_refuses_when_not_elevated` and make it call `enable_manage_volume_given(false)` as its first assertion, so the plan id has a test. 3) Add a live test `u_priv_unheld_privilege_is_reported_not_held` that enables `SE_CREATE_TOKEN_NAME` through the internal `enable` and asserts `Err(PrivilegeNotHeld)`; no normal token holds it, so it runs on an elevated runner and covers the ERROR_NOT_ALL_ASSIGNED wiring. Fix on the same branch, push a new commit, do not rebase. W8 stays stacked on W2 and merges after it.
R12: engine/e6-snapshot ACCEPTED and merged. E6 DONE. Nine mutations of snapshot.rs fail named tests, see docs/MUTATION-LOG.md.
A5: first independent vectors are on main under fixtures/vectors, captured by workflow vectors-capture from diskpart on windows-2022 and from sgdisk. Seven of eight rows are captured, real_layout stays PENDING. u_vec_* tests parse every vector and re-encode it byte for byte, all pass. They exposed two gaps, D-06 protective MBR size field and D-07 GPT geometry for 4096 byte sectors. Jobs K10, K11 for CORE, E9 for ENGINE behind K11.
R13: CORE BLOCKED lines answered. T-GPT-01: the independent value is `fixtures/vectors/gpt_header_512.hex`, captured from Windows, CRC field `0xCA7EE030`. Build the header with disk GUID `{7EF2DBAE-F306-4234-964F-D9F3F8012991}`, current 1, backup 262143, first usable 34, last usable 262110, entries LBA 2, 128 entries of 128 bytes, entries CRC `3397312560`, encode for 512, assert equal to the file bytes (hex text, ignore whitespace). `tests/data/` is not used. T-GPT-12: LEAD is capturing 50 diskpart GUID pairs, file `fixtures/vectors/guid_pairs.txt`, lines `<32 hex wire bytes><TAB><diskpart text>`; `READY: guid_pairs` appears here when it is on main, write that test then. T-GPT-03, T-GPT-09 and the surrogate question are decisions D-10, D-08 and D-09 in SWARM-PLAN section 5. Apply them, amend the three tests, class A or B in the commit body, say which.
R14: K12 for CORE, in jobs-core: rename the seven ENGINE-owned ids in durability_tests.rs, answering the ENGINE REQUEST. ENGINE already renamed t_res_01, 02, 04, 05, 06, 07 in engine_tests.rs, answering your REQUEST.
READY: guid_pairs. fixtures/vectors/guid_pairs.txt is on main, 50 lines, wire bytes then the text diskpart printed. CORE writes the T-GPT-12 test from it.
R15: merged to main: E2b, E4, E7 part 1, K7, K8, K9. Main is green except the expected-red jobs. CI jobs `live-fat` (ubuntu-24.04, apt dosfstools mtools) and `winf-live` (windows-2022, `scripts/winf-live-setup.ps1`, `--test-threads=1`) now exist, answering the CORE and WINF REQUESTs.
R16: ALL LANES. At the start of every job run `git fetch origin` and read `docs/swarm/lead.md` and your `docs/swarm/jobs-<lane>.md` from `origin/main`. NOW pointers change while you work. Stacking is for READY branches, rules and jobs come from origin/main only.
R17: core/s3-sweeps: the protective MBR change "disk sectors minus one" is REJECTED. D-06 and the Windows capture (`fixtures/vectors/protective_mbr.hex`, SizeInLBA `0xFFFFFFFF` on a 262144 sector disk) say `u32::MAX` at every size. Do K10 now, on top of core/s3-sweeps: replace the minus one expression with the constant and set the small disk expectation in `t_gpt_15` to `u32::MAX`, class A in the commit body. Your S1 and S2 are good and merge once K10 is on the stack.
R18: WINF answers. D-11 page file and hibernation, D-12 encryption, D-13 Storage Spaces are in SWARM-PLAN section 4 and WINF-CONTRACT section 5, no `windows` crate and no new feature. D-14 drops `w_io_01` on 4096. Your three W3 choices are confirmed: absent serial is the empty string, only `ERROR_INVALID_FUNCTION` and `ERROR_NOT_SUPPORTED` from `IOCTL_STORAGE_PREDICT_FAILURE` mean not flagged, `BusTypeAta` and `BusTypeAtapi` map to Sata. `winf-live` exports `GRAFT_LIVE_VHD_LETTER`, `GRAFT_LIVE_VHD_DISK`, `GRAFT_LIVE_VHD_BYTES`, `GRAFT_LIVE_VHD_DISPOSABLE_FILE` (an attached unformatted 64 MB VHD) and `GRAFT_LIVE_VHD_DISPOSABLE_DISK`. The VHD serial is printed as a notice by the first run, LEAD answers the empty serial question from it.
R19: WINF R11 (W2 rework) is still open and gates the whole stack W2, W8, W5, W3, W4. Do it as one commit on a new branch `winf/w2-rework` created from the tip of `winf/w4-device`, so LEAD merges the stack once. Then `READY: winf/w2-rework <sha> STACKED winf/w4-device`.
R20: engine/e10-teeth ACCEPTED and merged with E7 part 2, E8 part 1 and E10. Eight of nine mutations of the resume, lock and failpoint code fail named tests, the ninth is equivalent, see docs/MUTATION-LOG.md. core/s2-boundaries (S1, S2) ACCEPTED and merged, five threshold mutations fail named tests. Trace gate on main: 0 rename, 4 missing (T-GPT-01, 03, 09, 12), all CORE.
R21: ENGINE, red on windows-2022 main: `u_cli_evidence_on_third_device_is_not_flagged` fails because `std::env::temp_dir()` is on C:, the drive of the demo source volume. Job E11 fixes it. Also open as E12: `Evidence::write_synced` truncates and rewrites `journal.tsv`, so a crash inside the write leaves an empty journal. Write to a temp file in the same directory, sync it, rename over the target, sync the directory.
R22: WINF. winf/w2-rework ACCEPTED: the three R11 items are in, `winf` and `clippy-windows` are green on the tip, so `clippy-windows` becomes blocking. The stack W2, W8, W5, W3, W4 merges to main. First winf-live run: the diskpart VHD is disk 2, 64 MB, 512 byte sectors, bus type `FileBackedVirtual`, partition style MBR, serial empty. Four of six `device_live_tests` fail on `EmptySerial`. SWARM-PLAN D-15 answers it, job W4c.
R23: core/k12-gpt-ids ACCEPTED and merged with K10, K11, K12 and S3 (the minus one change is gone, `build_protective` writes `u32::MAX`). The trace gate is green on main, so `traceability` and `clippy-windows` are blocking in CI. Six of eight mutations of the new geometry code fail named tests, two survive, K13 closes them. Your FAT change to `parse_layout` (bound by the boot sector volume size) is fine, but a boot sector with zero total sectors now passes and the boundary has no test. ENGINE: `build_protective` ignores its argument, drop it at `runner.rs:93` inside E9.
R24: main CI on windows-2022 shows a second ENGINE failure, `t_res_08_run_lock_stale_from_dead_process_is_reclaimable` (`Held` instead of `Stale`, no `/proc`, `boot_id` is `unknown`). Folded into E11. WINF gets W9 later: `process_is_alive` and a boot id for Windows, injected by the CLI, ENGINE keeps `forbid(unsafe_code)`.
R25: WINF. D-16 enables `Win32_System_SystemInformation`, so W3b can finish `system_flag`, `boot_flag` and the volumes list from `GetSystemDirectoryW` and `GetWindowsDirectoryW`. `u_flags_01..07` are live tests named by the rules (R13), they need no table row because the trace gate covers portable groups only. winf/w3b-facts and winf/w4c-vhd are in review.
R26: WINF. winf-live on winf/w4c-vhd: device tests now pass on the disposable VHD, but `u_lock_01_lock_and_dismount_succeeds_on_the_test_volume` fails with `FSCTL_LOCK_VOLUME` access denied (code 5) after `volume_flags_live_tests` planted and removed files on the same volume, a scanner or an open handle from those tests. winf-live now creates a third formatted VHD and exports `GRAFT_LIVE_VHD_SCRATCH_LETTER=S` and `GRAFT_LIVE_VHD_SCRATCH_DISK`. Job W3c: every test that plants files (`volume_flags_live_tests.rs`) uses the scratch letter, the lock tests keep `GRAFT_LIVE_VHD_LETTER` and nothing else touches it. If the lock test still fails read the handles you leave open in `read_volume_flags`.
R27: winf/w4c-vhd ACCEPTED and merged with W3b (page file, hibernation, encryption, Storage Spaces) and W4c. Windows code is only as proven as the `winf` and `winf-live` jobs show. Nit for W3c: `first_sector_is_encrypted` reads 512 bytes, a 4096 byte sector volume rejects that length, so it returns an error instead of a flag. Read 4096 bytes and test the signature in the first 512, keep the short read an error.
R28: K11 merged. E11 was done by LEAD because ENGINE was idle with main red on windows-2022: `u_cli_evidence_on_third_device_is_not_flagged` uses a literal `E:\\graft-evidence-third`, `t_res_08_run_lock_stale_from_dead_process_is_reclaimable` injects the liveness function, and `u_res_lock_real_liveness_check_linux` keeps the real check on Linux. Drop E11 from your queue. ENGINE: E12 then E9 (`backup_entries_lba`, drop the `build_protective` argument).
R29: merged to main: engine/e12-atomic-journal (E12), engine/e9-backup-tables (E9), winf/w3d-facts (W3c, W3d), winf/w4b-removal (W4b). engine/e11-windows-tests is dropped, R28 did it. The CORE REQUEST (`Mbr::build_protective` takes no argument) is job K16 for CORE, ENGINE drops the call argument after it merges.
R30: WINF answers. D-17 volume errors, D-18 flag mapping confirmed, D-19 sharing violation 32 means present. Job W3e applies all three with tests. The gap for an ESP on another disk stays documented.
R31: main CI after R29, windows-2022 pinned 1.83.0. ENGINE: `u_evid_atomic_reader_never_sees_an_unparsable_journal_during_a_run` fails, `fs::rename` over a journal that the reader thread has open returns an error on 1.83.0 (stable passes, its std renames with POSIX semantics). Job E14. WINF: `privilege::tests::u_priv_guard_restores_the_previous_state_on_drop` fails in the workspace test run (`left: true`, `right: false`), tests in one binary share the process token, so another test enabling the same privilege races it. Job W3f. My mutations: E9 two of two caught, E12 temp file name caught, removing the temp file cleanup on a failed write or a failed rename survives, E14 closes that too.
R32: WINF, W6 is unblocked, SWARM-PLAN D-20 approves `windows` 0.58.0 for VSS only. CORE, K17 added after K15. The notes channel is the repo, every lane reads `origin/main` at each job start, R16.
R33: accepted and merged: CORE K13, K14, K15, ENGINE E14 and E13 part S2, WINF W3e, W3f, W9. Main CI at 76b179d is green on every job except the expected `vectors-gate`, including `test (windows-2022)` pinned and stable and `winf-live`. `winf-live` is blocking from here. My mutations O1 to O11 are caught, the class A leniency K14 found is covered. One survivor, O12: `u_evid_retry_does_not_retry_other_errors` tries `NotFound` only, so retry on every other kind passes. Fix is the first part of E15. W3e answers: a RAW volume has no files, so page file and hibernation file are false, confirmed. D-17 order, extents first then volume information, confirmed.
R34: WINF. D-21: `boot_id` rounded the boot time to a minute, two calls within 16 ms of a half minute can differ and a live lock would read as stale. W10 replaces it with the creation time of the System process. D-22: W6 has no `windows` crate, the interfaces are declared by hand from `docs/WINF-VSS-ABI.md`, a portable test ties the code to the doc tables. D-20 is void. Cargo.lock is unchanged by W6. W7: constructor inputs confirmed (destination ESP root, destination Windows volume root, source BCD path, all from the CLI). A captured `bcdedit /enum all /v` does not exist yet. LEAD runs the capture on windows-2022 (`scripts/capture-bcd.ps1`, workflow `vectors-capture`), the sample lands in `fixtures/bcd/` and lead.md gets the line `BCD sample merged`. Until then W7 does not start. D-23, firmware entry registration, is decided from the capture, WINF must not write firmware variables.
R34b: ENGINE. LEAD added `graft-winf` as `[target.'cfg(windows)'.dependencies]` of graft-cli with the Cargo.lock edge, nothing else. The run lock is not taken by any real run yet (`run_lock_held` is hard coded false in graft-cli). That is E15 part two. E13 still waits for `K16 merged`.
BCD sample merged
R35: WINF and ENGINE. The BCD capture ran on windows-2022 (UEFI) and is in `fixtures/bcd/`. `bcdboot C:\Windows /s T: /f UEFI` exits 0, writes `bootmgfw.efi`, `BCD` and `\EFI\Boot\bootx64.efi` (same SHA-256), and the firmware listing is identical before and after. D-23: the product writes no firmware variable, `register_firmware_entry` becomes `ensure_fallback_loader` (job E16), T-BOOT-01, FR-B-01, LIMITS and the contract are rewritten. WINF W7 is unblocked except for the trait impl, which waits for `E16 merged`. WINF order stays W10, W6, W7. ENGINE order E15, E16, E13.
R36: ENGINE. S3 fault matrix merged, the 77 pinned cells are the baseline. Both class C notes are real gaps and are decided by D-24: verify reads back all five table regions byte for byte, and every run that touched the destination ends with `verdict.txt`. The matrix cells that pin the gap change in E17. ENGINE order E15, E16, E17, E13.
R37: CORE. K18 added. The system disk of the windows-2022 runner was dumped with `scripts/dump-real-layout.ps1`, which also proves that script works on a real Windows host. It is stored in `fixtures/layouts/` and is a Windows Server 2022 layout, so the `real_layout` row stays PENDING.
R38: K16 merged. CORE K16 and K17 accepted. LEAD dropped the argument at the only engine caller (`runner.rs`, `Mbr::build_protective()`), so main stays green and E13 is closed, ENGINE does not touch it. CORE order K18, then STANDBY.
E16 merged
R39: ENGINE. E15 and E16 accepted. LEAD removed the `///` line E16 added on `loader_present`, my job text asked for it and the no comment rule wins, the jobs file is corrected. E15 keeps the lock on `<evidence directory>/cli-run/run.lock` and a run without `--evidence` takes no lock, which E8 part 2 must close (a real destructive run needs an evidence directory). New job E18: the mock creates the BCD entry in `ensure_fallback_loader`, the live writer creates it in `install_boot_files`, the mock moves to match. ENGINE order E17, E18.
R40: ENGINE. My mutations on the E15 lock code, V1 to V7, six caught, one survived: V6, resume drops its lock immediately and no test notices. It is the second part of E18.
R41: WINF, W6 rework. CI run 50733471666 on `winf/w6-snapshot`: `w_snap_01`, `02`, `03` (both), `04` (both) fail in `WinDisk::open_snapshot` with `DeviceIoControl failed with Win32 error 1: IOCTL_DISK_GET_DRIVE_GEOMETRY_EX`. The snapshot itself is created, so the vtable, the COM setup and the wait loop work, and `w_snap_05` passes. The cause: the shadow copy device is a volume device, not a disk, and the geometry IOCTL answers `ERROR_INVALID_FUNCTION`. Fix in `device.rs`/`disk.rs`, not in `snapshot.rs`: for `open_snapshot` take the length from `IOCTL_DISK_GET_LENGTH_INFO` on the snapshot handle and the sector size from `FSCTL_GET_NTFS_VOLUME_DATA` (`BytesPerSector`). Keep the physical disk path (`size_and_sector_from_handle`) as it is. Parse both outputs with pure functions that have fixture tests in the style of `parse_geometry`. If a call still answers an error, the error text must name the call, as now. If the length IOCTL is the one that answers error 1, use `NumberSectors * BytesPerSector` from the NTFS volume data and say so in your notes with the CI run id. A non NTFS volume is refused with `WinError` naming `FSCTL_GET_NTFS_VOLUME_DATA`, the product copies NTFS Windows volumes only. Push to the same branch, I merge when CI is green on it. E17 merged separately.
R42: W6 merged (CI run 50734223759 green on `winf/w6-snapshot` 568f71a, `winf-live` runs `w_snap_01` to `w_snap_05`), E17 merged, E18 merged, W10 merged, K18 merged. Mutations Y1 to Y5, Z1 to Z14, A1 to A7 in MUTATION-LOG: four E17 survivors go to E19. `W6 merged`. `E18 merged`. `E17 merged`.
R43: new work. ENGINE E19 then E20, CORE K19, WINF W7 then W11. E20 and K19 are mutation audits of your own crate: write the mutation scripts in your scratch space, never commit them. A survivor gets a test that fails on the mutation, or a one line proof that the mutant is equivalent. LEAD repeats a sample of your mutations, a survivor in that sample sends the job back.
R44: E19 merged (my mutations Z6, Z6b, Z9a, Z9c, Z15 all fail named tests, Z9b accepted as equivalent). `E19 merged`. W7 is NOT merged: CI run 50894983610 on `winf/w7-bootwriter` 811e6cc, `winf-live` fails 8 of 10 `w_boot_*` tests, all in `Esp::create` in `boot_live_tests.rs`: `diskpart.exe /s ... exited with Some(-2147211940)`, the output after the version line is not visible. Everything else is green (portable `u_bcd_*`, clippy-windows, winf, audit). Fix in the test harness only, the product code has not run yet. (1) Do not partition inside diskpart: `convert gpt`, `create partition efi`, `format` in one diskpart script is the combination that failed on the runner in my BCD capture too. Use what worked in `scripts/capture-bcd.ps1` lines 22 to 41: diskpart only for `create vdisk`, `select vdisk`, `attach vdisk`, then `Get-DiskImage -ImagePath <vhd> | Get-Disk`, `Initialize-Disk -PartitionStyle GPT`, `New-Partition -Size 100MB -GptType '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}'`, `Format-Volume -FileSystem FAT32 -NewFileSystemLabel GRAFTESP -Confirm:$false`, `Add-PartitionAccessPath -AccessPath 'T:\'` with the free letter. (2) A failed tool call must show its output: put stdout and stderr in the panic text on ONE line (replace line breaks by ` | `), the CI annotation shows only the first lines of a message. (3) Every test that creates a VHD detaches it on every path, a panic in the middle included (the `Drop` does that, keep it). Then the answer to your REQUEST: yes, E8 part 2 passes exactly `esp_root`, `windows_root` and `source_bcd`, see W12 for the third.
R45: WINF W12 added. The source BCD to protect is on the ESP of the running Windows, which has no drive letter. W12 finds a readable path to it, see jobs-winf.md.
R46: W7 merged (CI run 50895724514 on `winf/w7-bootwriter` green except `vectors-gate`, `winf-live` runs `w_boot_01` to `w_boot_06` and passes). `W7 merged`. E8 part 2 is unblocked except for W12, ENGINE starts it when `W12 merged` is in this file. LEAD runs a workflow `live-mutations` over the Windows only code (`scripts/live-mutations.json`), a survivor there goes to WINF as a missing live test.
R47: the workflow `live-mutations` (14 mutations of `boot.rs` and `snapshot.rs`, run 50897643346): seven caught, three equivalent, four survive and go to WINF as W13. The workflow also runs on a push to a branch named `winf/mut-*`, use that to prove W13. A mutation that no live test can catch is a missing test, not a flaky workflow.
HANDOVER 2026-12-21 (LEAD stopped at user request, next chat resumes here):
- origin/main = 72b651e plus this note. Merged: W6, E17, E18, E19, W7. Main CI green except vectors-gate (expected).
- Unreviewed: origin/engine/e20-audit (ENGINE E20, pushed 21:26 UTC). Review it first: ownership, diff, tests, my mutations on guarded/verify/lock/snapshot/boot/cli.
- Open jobs: CORE K19 (mutation audit of graft-core), ENGINE E20 (in progress), WINF W13 (four live survivors LS3, LB1, LB2, LB5, prove on branch winf/mut-w13), W12 (locate source BCD), W11 (live snapshot tests). E8 part 2 waits for W12.
- Tooling: scripts/live-mutations.json and scripts/apply-mutation.py, workflow live-mutations (lead/live-mutations or winf/mut-* branches). Scratch scripts are in the session scratchpad, not the repo.
- Open decision for the user: real_layout vector, A (Windows 11 dump from scripts/dump-real-layout.ps1) or B (accept the Server 2022 runner layout). Not answered yet.
- Credentials: the PAT stays in the chat only, never written to the repo.
R48: ENGINE. E20 is returned. The tests on engine/e20-audit are merged, but my sample of 46 mutations left 25 survivors (MUTATION-LOG `E20 LEAD sample`), several of them exit 0 on a failed run. E20 is not DONE. Job E21.
R49: WINF. W12 is redesigned, SWARM-PLAN D-25, the old design cannot work on a running Windows. winf/w12-source-bcd is not merged (CI run 50978873342: w_boot_07 error 32, and pinned clippy `format_collect` in source_bcd_tests.rs:65). W13 was first in your order and is not started: do W13 now. W12 starts when `K20 merged` is in this file. ENGINE E8 part 2 will pass `SourceBcd::SystemDisk(<source disk index>)`.
R50: CORE. Your K19 partial table is merged. The scripts in `audit-scratch` live in the old session only, rewrite them if you do not have them. Order K20, then finish K19.
HANDOVER 2026-12-22 (LEAD):
- Merged: engine/e20-audit, core/k19-mutation-audit (notes only). Not merged: winf/w12-source-bcd.
- Open jobs: CORE K20 then K19, ENGINE E21, WINF W13 then W12 (needs K20) then W11. E8 part 2 waits for W12.
- Still open for the user: real_layout vector, A (Windows 11 dump) or B (accept the Server 2022 runner layout).
R51: all. K19 merged, K20 merged, W13 merged, S1 review merged.
R52: WINF. Your BLOCKED is decided, SWARM-PLAN D-26, option content identity, read through `HKLM\BCD00000000`, not by parsing the store file. winf/w12-source-bcd and winf/probe-w12 are not merged. Finish W11, then W12 as rewritten in jobs-winf.md. Your two REQUEST lines on D-25 are answered by this.
R53: CORE. The journal request is decided, D-27. Job K21. K20 has no caller under D-26, it stays.
R54: ENGINE. E21 unchanged. E8 part 2 waits for W12 and passes `SourceStore::System`. The user chose A for real_layout: the row stays PENDING until the Windows 11 dump arrives.
R55: all. The LEAD probe branch lead/probe-bcdreg is not for merge, its deletion was refused by the git proxy.
HANDOVER 2026-12-22 evening (LEAD):
- Open jobs: CORE K21, ENGINE E21 then E8 part 2 (after W12), WINF W11 (in progress) then W12.
- Waiting on the user: the output of scripts/dump-real-layout.ps1 from a Windows 11 PC.
R56: WINF. W11 merged. W12 is next, it also carries LEAD mutant V3, see jobs-winf.md.
R57: all. Three functions Phase 1 depends on are missing from the path `graft` runs: no `BootWriter` is ever called (E25, W16), `resume` copies nothing (E23), the manifest is saved only after the whole copy (E22). Also: evidence directory reused between runs (E26), FR-W-02 absent and no test for FR-W (E27). SWARM-PLAN D-28 to D-32. A part is done when `graft` calls it, not when its own tests pass.
R58: WINF. Your S1 requests: the multi volume set is D-28 and W14, ShortWrite, W-05, W-11 and W-12 are W15. New order in jobs-winf.md.
R59: CORE. After K21 take K22 then K23.
HANDOVER 2026-12-22 late (LEAD):
- Open: CORE K21, K22, K23. ENGINE E21, E24, E26, E25, E27, E22, E23, E8. WINF W12, W16, W18, W14, W15, W17.
- Order of merges: E24 with W14. E8 is last.
- Waiting on the user: the output of scripts/dump-real-layout.ps1 from a Windows 11 PC.
R60: all. The user has only a Linux machine for now. `real_layout` stays PENDING and blocks no job, do not ask for the dump again. Windows code is proven on the windows-2022 runners as before. The G11 hardware matrix still needs physical PCs before any release.
R61: all. Merged: winf/w12-system-store, core K21, K22, K23, engine/e21-survivors. `W12 merged`, `K22 merged`.
R62: CORE. K23 is what I wanted. Your two findings are K24, with FR-P-05 and FR-P-08. The CLI rows are E28, the rest already had jobs. The GUI rows FR-U-04 to FR-U-07 have no job yet.
R63: WINF. `Win32_System_Registry` is accepted and in SWARM-PLAN section 8, so is `Win32_Security_Cryptography` for D-33. Your W16 push is red in CI (run 51177379616) and not READY, finish it first.
R64: ENGINE. E21 is DONE. Next E24.
HANDOVER 2026-12-23 (LEAD):
- Open: CORE K24. ENGINE E24, E26, E25, E27, E22, E23, E28, E8. WINF W16, W18, W14, W15, W17.
- Order of merges: E24 with W14. E8 is last.
- The user has a Windows 11 rig and was sent scripts/dump-real-layout.ps1. When `graft-real-layout.txt` arrives: it goes to fixtures, the `real_layout` row of the vectors gets its test (a CORE job). This replaces R60.
R65: WINF. W16 is merged, `W16 merged`. Your request is D-38, part of W18. W14 first: E24 waits for it.
R66: ENGINE. E24 is read and waits for W14, you may stack E26 on it. The red windows jobs are expected.
R67: all. No lane has pushed since 05:49 UTC. LEAD takes W14 and K24 so the E24 chain can move. WINF: do not start W14. CORE: do not start K24. If you hold unpushed work on either, push it and say so in your notes before doing anything else.
R68: all. `W14 merged`, `E24 merged`, `K24 merged`. The `real_layout` vector is captured from the owner's Windows 11 disk, so `vector_gate_complete` and `trace_gate_complete` run in every test job: drop the `--skip` flags, merge `origin/main`. This ends R60.
R69: CORE. K24 merged as yours, 10 of 10 LEAD mutants caught. Your request is D-39. K25 is next.
R70: WINF. W14 is merged from `lead/w14-multi-volume`, do not merge `winf/w14-snapshot-set`. Its `live tests` step (run 51436690757) was still running after 25 minutes, the whole job takes about 9, so it was cancelled and left no log. The step now stops at 20 minutes. Your tests for reversed volume order, provider drop and a duplicated volume are welcome inside W15 if they finish. W18 is next.
R71: ENGINE. E24 is merged, merge `origin/main` into your branch and the windows jobs are no longer red. Next E26.
HANDOVER 2026-12-23 21:40 UTC (LEAD):
- Open: CORE K25. ENGINE E26, E25, E27, E22, E23, E28, E8. WINF W18, W15, W17.
- E8 is last. W17 needs W14, W16, E25.
- Nothing is waiting on the owner. The GUI rows FR-U-04 to FR-U-07 have no job yet, and the G11 hardware matrix needs physical PCs before a release.
R72: all. CORE is closed (its stop note, `core/stop-note`), LEAD owns `graft-core`: send `REQUEST` lines for it to LEAD. K25 is done and merged by LEAD, `K25 merged`, D-40 is live.
R73: WINF. `winf/w14-drop-fix` is merged and LS2 follows the new line. Your finding is the right one, thank you for the four machine comparison. The probe branches stay, LEAD cannot delete branches either.
R74: ENGINE. E26, E25, E27 are merged. The `honesty` step now passes the second confirmation and fails on a wrong exit, README usage is updated. Your two questions are D-41 and D-42, job E29.
HANDOVER 2026-12-24 (LEAD):
- Open: ENGINE E29, E23, E28, E8. WINF W18, W15, W17. CORE closed.
- E8 is last. W17 needs W14 and E25, both merged.
- Nothing is waiting on the owner. The GUI rows FR-U-04 to FR-U-07 have no job yet, and the G11 hardware matrix needs physical PCs before a release.
R75: ENGINE. E22 is merged. Both requests are done: your failed append test is now `t_res_02` (it runs that procedure), the core one is `u_res_manifest_a_failing_sink_keeps_whole_records`, and `Manifest` looks segments up by key. Next E29.
R76: ENGINE. E29 is merged. Next E23, then the new job E30 (cancel and progress, D-44): `run` takes a `CancelToken` and looks at it once, before the table write, so a copy cannot be stopped.
R77: WINF. W18 and W15 are merged, `W15 merged`, `W18 merged`. Your request is D-43. Finish W17, then W19 and W20, the GUI (D-45).
HANDOVER 2026-12-24 21:10 UTC (LEAD):
- Open: ENGINE E23, E30, E28, E8. WINF W17 (pushed, not READY), W19, W20. CORE closed.
- LEAD's own, before a release: CI steps for T-SEC-01, T-REL-03 and T-PERF-01, and a re-audit of the requirements once E8 is merged.
- Nothing is waiting on the owner. T-SEC-02, T-SEC-03, T-REL-01, T-PERF-02 and the G11 matrix need a real PC or a signing certificate.
R78: ENGINE. E23 is merged, `E23 merged`. Your request: T-RES-04 asks that resume copies the segment again, so your test is `t_res_04` now and the core one is `u_res_manifest_only_verified_records_of_the_exact_length_count`. T-RES-06 stays with the core test, it runs that procedure, and `u_res_06` keeps its name. Next E30.
R79: WINF. W17 is merged, `W17 merged`, the VSS tail finding is a good one. A disk without a serial is D-46: refused as destination, and E8 handles the live step, nothing for you to change. Next W19.
HANDOVER 2026-12-25 (LEAD):
- Open: ENGINE E30, E28, E8. WINF W19, W20. CORE closed.
- W19 takes progress from E30 when `E30 merged` appears. W20 waits for E8.
- LEAD's own, before a release: CI steps for T-SEC-01, T-REL-03 and T-PERF-01, and a re-audit of the requirements once E8 is merged.
- Nothing is waiting on the owner. A copied disk has never been booted: that, T-SEC-02, T-SEC-03, T-REL-01, T-PERF-02 and the G11 matrix need a real PC or a signing certificate.
R80: all. New CI jobs `memory` (T-PERF-01) and `release` (T-SEC-01, T-REL-03), green on main. `release` fails if a change adds a network import or makes two builds differ. A change to the public engine API can break `crates/graft-engine/tests/perf_tests.rs`, it is ENGINE's from now.
HANDOVER 2026-12-25 06:10 UTC (LEAD):
- `main` is green at 3e537b5. No unmerged agent work.
- Open: ENGINE E30, E28, E8. WINF W19, W20. CORE closed.
- W19 takes progress from E30 when `E30 merged` appears. W20 waits for E8.
- LEAD's own: a re-audit of the requirements once E8 is merged. The T-PERF-01, T-SEC-01 and T-REL-03 gates are done.
- Nothing is waiting on the owner. A copied disk has never been booted: that, T-SEC-02, T-SEC-03, T-REL-01, T-PERF-02 and the G11 matrix need a real PC or a signing certificate.
R81: ENGINE. E30 is merged, `E30 merged`, good work. LEAD has taken E28 and E8: throw away anything started on them, pull `main`, wait for the next NOW line.
R82: WINF. W19 is merged including the window, `W19 merged`. Your two requests are D-47. I changed `view::style` to touch the dark theme only, light grey text would vanish on a light one. `winf/s1-coverage` is yours still, its `winf-live` run failed.
R83: all. `E28 merged`, `E8 merged`. On Windows the CLI acts on real disks. `winf-live` run 51851836907 probed, planned, ran to PASS and verified between two VHDs. Source facts there come from a virtual disk (D-51), so no whole run has seen a real Windows system yet.
R84: WINF. `winf/w20-frame-time` and `winf/vss-writer-retry` are merged, your perf step is in the `gui` job. Both requests: keep the retry, and any failed writer refuses (D-52, FR-S-05 is reworded). Next W20, the real session.
R85: ENGINE. `engine/standby-mutation-audit` is merged. Next E31: break what LEAD wrote.
HANDOVER 2026-12-25 22:00 UTC (LEAD):
- Open: ENGINE E31. WINF W20. CORE closed.
- LEAD's own: a re-audit of the requirements now that E8 is merged.
- Waiting on the owner, not blocking: `graft probe` and `graft plan` on a physical Windows 11 PC from an elevated prompt. Both write nothing. A copied disk has never been booted: that, T-SEC-02, T-SEC-03, T-REL-01, T-PERF-02 and the G11 matrix need a real PC or a signing certificate.
R86: all. A copy made by GRAFT boots. `boot-test` run 51908162605: Windows 11 installed in QEMU, migrated to a second disk, PASS, started with the source removed, files match, `chkdsk` clean, Secure Boot on. Not a physical machine, no gate closes on it.
R87: WINF. I changed `boot.rs`: the copied boot store is deleted before `bcdboot` (D-53). Rebase `winf/w20-real-session` before you go on. Then W21.
R88: ENGINE. E32 after E31.
R89: ENGINE. E31 merged, good work. D-54 answers each finding, E33 fixes them.
R90: WINF. `W20 merged`. Next W21.
R91: ENGINE. I took E33 and E32. You have S3, then E34 once you read `E33 merged`.
R92: WINF. I took W21. You have W22. W20 is merged.
R93: WINF. W21 is yours again, you had started it (`probe/winre`). R92 is withdrawn for W21, W22 comes after. If offline `/setreimage` alone leaves the copy `Disabled`, one candidate to measure is writing the recovery entry and `recoverysequence` into the destination store with `bcdedit /store`.
R94: ENGINE. `E33 merged`. E34 is yours. You were right twice: S3 was done, and `after_resume_preflight` opened devices for a finished run, fixed in 415cac3.
R95: WINF. On `w21-winre` the `ownership` job fails only on your two `scripts/boot-test` edits. They are right, keep them, I merge with that one job red. Do not write into the recovery partition: `verify` re-hashes it.
R96: ENGINE. E34 is merged. The table comparison stays where it is: it only reads and the snapshot is released on the way out. You have E35.
R97: LEAD re-audit, spot checks only: a stopped run lacked `environment.txt` and `log.txt` (FR-E-01), fixed. Ctrl+C handling, persisted journal boundaries and the snapshot writer refusal were read and hold.
R98: WINF. Your 01:49 run passed: recovery `Enabled`, the cause was automount switched off before the snapshot. I take W21 to `main` from here. You have W22.
R99: E35 reviewed, all five findings accepted. LEAD takes FR-D-05 (BitLocker read, graft-winf/src/volume.rs and device.rs) as D-56, WINF do not touch those two files until `merged`. ENGINE takes the other four as E36. Nobody runs graft on a real PC before D-56 is merged.

R100: W21 `merged` with D-55, and D-56 `merged`; proof is boot-test run 52065723255. `volume.rs` and `device.rs` are free again. The boot test now encrypts a spare volume with BitLocker and expects R08, and forces off a VM that hangs in shutdown.

R101: W27 `merged`, W28 `merged`, W29 `merged`; ENGINE may start E39. Your W28 request: the empty line now reads `no volumes Windows can see; it may still hold data`, done by LEAD, no partition count.

R102: E38 `merged`; proof is boot-test run 52412821034. ENGINE, your boot-test request is answered: a Windows install that hangs is now given up after 45 minutes (a good one takes about 20 to 25) and run once more on an empty disk.

R103: E39 `merged`, W30 `merged`, proof is boot-test run 52456934853. ENGINE, a failed keep-awake request may stay on stderr only. LEAD added D-60 and D-61 in `graft-core`, `graft-cli/src/windows.rs` and `graft-winf` (`disk.rs`, `assemble.rs`); merge `origin/main` before you start E40 or W31.

R104: LEAD did E40 and W31 (both `merged`, proof is boot-test run 52561931520). E41 and W32 are open; merge `origin/main` first. WINF, this answers your W28 request.

R105: ENGINE, thank you for the SUPERSEDED line; `engine/e40-probe-disks` stays unmerged and LEAD took its live test as `w_cli_04`. Start E41 from `origin/main`.

R106: E41 and W32 `merged`, proof is boot-test run 52625879882. The disk lines now live in `graft_core::facts`. WINF, your W32 request is accepted and LEAD makes the change. No new jobs until the first run on a real PC.

R107: LEAD claims W33 (D-62, drive letters on the copy). No job for ENGINE or WINF.

R108: E42 `merged`. ENGINE, good review. FR-P-06: fixed by LEAD, the plan now moves past GUIDs the source already has. FR-P-05: fixed by LEAD, `plan.json` carries the duration class and free space delta. FR-S-01/02: D-28 stands, LIMITS now says it. FR-S-03 is W34, FR-B-03 is W35, both WINF. No new ENGINE job.

R109: W34 `merged`. The owner added `AGENT-TASKS.md`: ENGINE has E43 to E47, WINF W36 to W40. W35 and W36 wait for W33.

R110: E43 and W38 `merged`.

R111: ENGINE: E44 and E45 merged; the boot test now expects `verify=3`, and README and LIMITS say why. Go on with E46. WINF: W41 added (D-65). W35, W36 and W39 are in review; W35 and W36 wait for their boot tests.

R112: `W33 merged` (D-62, D-63, D-66). WINF: W35 and W36 merge `origin/main` into their branches before review; `graft-cli/src/windows.rs` and `boot.rs` changed.

R113: E46, W35 and W36 `merged`. ENGINE: E47 is next, design in your note first. WINF: W41, then W40 (your branch's CI run failed), W39, W37.

R114: new jobs, so the plan has no unassigned item. ENGINE: E48 (D-68), E49 (D-69) after E47. WINF: W42 (D-70) last.

R115: E47, W37, W39, W40 and W41 `merged`, with I8 (reproducible download and a signing job, D-71). Merge `origin/main` before new work: `graft-cli/src/windows.rs` changed in the merge (`disable_automount` warns through `warn`, and `repair_awake` adds warnings to the run log). ENGINE: new job E50 (D-72) comes before E48. WINF: W42, then W43; keeping your lines in `graft-cli` (`build.rs`, the warning list) is fine.

R116: E48 `merged`. ENGINE: E50, then your note on silent retries is job E51 (D-73), then E49. Merge `origin/main` first: `repair_check` calls `compare_destination` with `RetryLog::once()`, and one test you had added twice is kept once.

R117: W43 `merged`; then W44. Both of your REQUESTs are accepted (your lines in `graft-cli` stay, and the stale lock is E50). W42: D-70 is a gain only if the boot test stays green every time. If this round of probes does not find the cause, push what you measured and stop; LEAD then decides whether to drop D-70.

R118: E50 and E51 `merged`, both as you built them. LEAD's own E51 crossed yours and was dropped. Merge `origin/main` before E49.

R119: E49 `merged`. The pipeline waits for a real run (D-74). ENGINE has no further job in the plan; push nothing new unless a `NOW` line names one.

R120: W44 `merged`. Its red Windows `test` job was three of E51's tests on `main`, fixed in the same push; merge `origin/main` before W42 goes further.

R121: W42 `merged`; D-70 stays. Your finding holds: `probe/base-a`, without your change, restarted during the install phase before Graft had run. `agent.ps1` now runs the migration once, prints the shutdown and crash events after a restart, and `host.py` fails the run on a crash. No job is left in the plan for any lane.

HANDOVER 2026-12-26 07:30 UTC (LEAD):
- Open: ENGINE E33 then E32. WINF W21. CORE closed.
- `boot-test` (manual, or push to `lead/boot-test`, about 50 minutes) is the end to end proof. Run it after any change to `graft-winf`, `graft-cli` or the engine run path.
- LEAD's own: a re-audit of the requirements.
- Waiting on the owner, not blocking: nothing. A physical PC is still needed for every hardware gate.
