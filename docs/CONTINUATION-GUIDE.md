# GRAFT — Continuation Guide

Document ID: GRAFT-CONTINUATION
Version: 1.0.0

Audience: an AI agent or engineer continuing this repository.
Purpose: make every step falsifiable, and make cheating detectable.

Read this file completely before writing a line. Then read `docs/STATUS.md`.
Read `docs/SPEC.md` before changing behaviour. Read `docs/SAFETY.md` before touching the writer.

---

## 0. The one rule

**Never make a test pass by weakening the test.**

A test that was weakened to go green is worse than a failing test, because it converts a known
gap into a false claim. If a test is genuinely wrong, change it in the same commit and say so in
the commit message, naming the specification clause that justifies the change.

Everything else in this guide is procedure. This is the ethics.

---

## 1. What you are inheriting

| Item | State |
|---|---|
| Specification, gates, test plan, refusal register | Complete and frozen |
| `graft-core` source | Written, builds, suite runs in CI |
| `graft-engine` source | Written, builds, suite runs in CI against mock devices |
| `graft-cli` source | Written, builds, runs against a synthetic backend only |
| Windows device layer `graft-winf` | Partly written, exercised on VHDs only |
| Boot configuration writer | Written, exercised on a scratch VHD only, not called by the CLI |
| VSS snapshot provider | Written, exercised on a scratch volume only, not called by the CLI |
| Gates closed | 0 of 15 |

The specification is frozen. You may not add requirements to close a gate. You may only satisfy
the requirements that exist.

---

## 2. Your authority

You are authorised to:

- Compile the workspace and fix every compile error.
- Fix genuine logic defects in `graft-core` and `graft-engine`.
- Write `graft-winf` against `docs/WINF-CONTRACT.md`.
- Write the boot configuration layer.
- Add tests.
- Correct a test whose expectation is provably wrong, with justification.

You are **not** authorised to:

- Change `docs/SPEC.md`, `docs/TEST-PLAN.md` or `docs/REFUSALS.md` to make life easier.
- Add a flag, environment variable or config key that bypasses a refusal.
- Add a `--force`, `--yes`, `--ignore-verification` or equivalent.
- Downgrade a `FAIL` or `INCOMPLETE` to a warning.
- Delete or `#[ignore]` a test to get green.
- Close a non-waivable gate from a virtual machine.
- Write a claim of working software into `README.md`, `docs/STATUS.md` or the website before
  Gate G13 is signed.
- Add a dependency that performs network access.

---

## 3. Phase map

| Phase | Goal | Can an agent do it alone | Exit gate |
|---|---|---|---|
| P0 | It compiles | Yes | `cargo build` clean |
| P1 | Tests run and pass | Yes | `cargo test` green |
| P2 | Tests are proven to have teeth | Yes | audit suite green |
| P3 | Reference vectors captured from real tools | Partly | vectors complete |
| P4 | `graft-winf` device layer | Partly, needs Windows | W-01..W-12 |
| P5 | Boot configuration writer | Partly, needs Windows | G8 |
| P6 | VSS snapshot provider | Partly, needs Windows | G5 |
| P7 | Live Windows gates | No, needs hardware | G3, G4, G6, G7, G9, G10, G12 |
| P8 | Physical hardware matrix | No, needs 17 disks | G11, G13 |
| P9 | Release | No, needs signing + humans | G14 |

An agent alone can finish P0 through P3 fully, and P4 through P6 mechanically. It cannot produce
one byte of evidence for P7 through P9. Do not pretend otherwise.

---

## Phase 0 — Make it compile

### Entry criteria

A Rust toolchain and a checkout.

### Tasks

1. Run `cargo build --workspace` and read the first error only. Fix it. Repeat.
2. Do not attempt to fix errors in bulk. The compiler's first error is frequently the cause of
   ten others.
3. Known areas likely to need attention, in the order they will probably appear:

| Area | Likely issue |
|---|---|
| `crates/graft-engine/src/runner.rs` | Borrow conflicts around the `Stage` guard holding `&mut Journal` |
| `crates/graft-engine/src/runner.rs` | Unused imports after refactors |
| `crates/graft-core/src/fat32.rs` | `ByteSource` trait object mutual borrows |
| `crates/graft-engine/src/guarded.rs` | Unused `DeviceError` mapping arms |
| `crates/graft-cli/src/lib.rs` | `blake3` dependency present in manifest, confirm it resolves |
| `crates/graft-core/src/layout.rs` | `PartitionKind` import paths |

4. When the build succeeds, run `cargo clippy --workspace --all-targets -- -D warnings` and fix
   every lint. Clippy warnings are treated as errors by design.

### Exit criteria

```
cargo build --workspace --all-targets     exit 0
cargo clippy --workspace --all-targets -- -D warnings    exit 0
cargo fmt --all --check                   exit 0
```

### Do not

- Add `#[allow(dead_code)]` or `#[allow(unused)]` to silence lints. Delete the unused code.
- Add `#![allow(clippy::all)]`. Fix the lint.

---

## Phase 1 — Make the tests pass

### Entry criteria

Phase 0 complete.

### Tasks

1. `cargo test --workspace` and enumerate every failure.
2. Classify each failure into exactly one of these three buckets before fixing it:

| Bucket | Meaning | Action |
|---|---|---|
| **A — code wrong** | The test encodes the specification; the code does not | Fix the code |
| **B — test wrong** | The test asserts something the specification does not require | Fix the test, cite the clause |
| **C — both wrong** | The specification is ambiguous | Stop. Resolve the ambiguity in `docs/ARCHITECTURE.md`, then fix both |

Write the classification down. A commit that fixes five failures without labelling them is not
reviewable.

3. Known-probable bucket A failures, based on the code as delivered:

| Test | Probable cause |
|---|---|
| `t_plan_03_overlapping_partitions` | `validate_source` sorts by `first_lba` before comparing, so `first`/`second` indices in the error may not match the fixture's expectation order |
| `t_res_09_out_of_order_phase_entered` | The journal now permits skipping `Snapshot`; verify the fixture's skipped phase is not `Snapshot` |
| `t_pol_31_no_partition_table_and_large_destination` | `W06` triggers on `capacity > required * 2`; a 4000 GB destination against a 500 MB extent will also fire `W06`, confirm that is intended |
| `t_copy_03_unaligned_chunk_rejected` | The error may surface from `plan.segments_for` rather than the device layer, changing the message |
| `t_verify_01_single_bit_corruption_detected` | Written permissively (`Err(_) => {}`); tighten once the real behaviour is known |
| `t_boot_02_unverifiable_boot_means_not_pass` | Depends on `check_boot_configuration` returning `Unverified`, which depends on FAT32 parsing finding nothing on a zero-filled ESP |

4. `t_verify_01` is currently too weak. Rewrite it to assert the exact verdict. A test that accepts
   any error is not a test. This is bucket B.

### Exit criteria

```
cargo test --workspace            exit 0, zero failures, zero ignored
cargo run -p graft-cli -- selfcheck   prints "0 failure(s)"
```

### Do not

- Add `#[ignore]`.
- Change an `assert_eq!` to `assert!` to dodge a formatting mismatch.
- Replace a specific assertion with `is_ok()` or `is_err()`.
- Comment out a test.

---

## Phase 2 — Prove the tests have teeth

Green tests prove nothing if the tests cannot fail. This phase exists because the most likely
failure mode of an AI continuation is a suite that reports success without measuring anything.

### Tasks

1. Run the built-in audit suite:

```
cargo test -p graft-core --test suite_audit
```

This suite scans the repository and fails if:

- any Rust source contains a code comment (the owner requires none),
- any `#[test]` function body contains no assertion,
- any test is marked `#[ignore]`,
- the total test count falls below the recorded floor,
- `docs/REFUSALS.md` is missing a register code,
- a fixture row lacks provenance,
- source contains `todo!()`, `unimplemented!()` or `unreachable!()` in non-test code.

2. Perform three manual mutations. For each, break the code, run the suite, confirm **at least one
   named test fails**, then revert. Record the result in `docs/MUTATION-LOG.md`.

| Mutation | File | Change | Must be caught by |
|---|---|---|---|
| M1 | `crates/graft-core/src/crc32.rs` | change the polynomial from `0xEDB88320` | `t_gpt_17_crc32_reference_vectors` |
| M2 | `crates/graft-engine/src/guarded.rs` | remove the `allowed` range check in `validate` | `t_write_05_out_of_plan_rejected` |
| M3 | `crates/graft-core/src/verdict.rs` | make `verdict()` return `Verdict::Pass` unconditionally | `t_verdict_01_pass_requires_everything`, `t_verify_06_no_downgrade_to_warning`, `t_boot_02_unverifiable_boot_means_not_pass` |

If a mutation is not caught, the guarding test is fake. Fix the test before continuing.

3. Add mutation M4 and M5 of your own choosing, aimed at the boot configuration and policy layers.

### Exit criteria

- `cargo test -p graft-core --test suite_audit` green.
- `docs/MUTATION-LOG.md` exists with five rows, each naming the test that caught the mutation.

---

## Phase 3 — Reference vectors

Tests that compare the implementation against its own output prove nothing. The vectors in
`fixtures/reference-vectors.tsv` must come from an independent source.

### Tasks

1. Inspect the fixture. Rows with `PENDING` provenance are capture tasks.
2. Capture each pending vector using the named tool on a real Windows machine, and record the tool
   and version in the provenance column.

| Vector kind | Capture method |
|---|---|
| GPT header bytes | `dd` or `hxd` the first 512 bytes of a real GPT disk, plus its `diskpart` output |
| GPT entry array | the sector at LBA 2, plus `Get-Partition` output for the same disk |
| Real partition tables | 24 disks, exported with `Get-Disk`, `Get-Partition` and a raw LBA 0..33 dump |
| Protective MBR | raw LBA 0 of a GPT disk |
| BCD store | not portable, do not capture for these fixtures |

3. Never hand-construct a GPT header vector. If the bytes did not come from a real disk, they are
   not evidence.
4. Scrub serial numbers and machine identifiers before committing a fixture.

### Exit criteria

```
cargo test -p graft-core --test reference_vectors
```

green, with zero `PENDING` rows remaining and at least the minimum row counts the test demands.

---

## Phase 4 — The Windows device layer

### Read first

`docs/WINF-CONTRACT.md` in full. It is the acceptance criteria for this phase.

### Structure

Create `crates/graft-winf` with `#![deny(unsafe_op_in_unsafe_fn)]` and document every `unsafe`
block in `docs/SAFETY.md` section 8. The `unsafe-audit` test fails when a block lacks a row.

| Module | Responsibility |
|---|---|
| `ffi.rs` | Hand-written or `windows-sys` bindings, nothing else |
| `handle.rs` | RAII handle with explicit close, no double close |
| `disk.rs` | Enumeration, geometry, storage descriptor |
| `io.rs` | Sector-aligned overlapped read and write |
| `volume.rs` | Enumerate volumes, lock, dismount, automount policy |
| `privilege.rs` | Enable `SeManageVolumePrivilege`, restore on drop |
| `snapshot.rs` | VSS, Phase 6 |
| `device.rs` | `impl BlockDevice for WinDisk` |

### Non-negotiables

1. `open_source` returns a handle with `GENERIC_READ` only. There must be no code path that adds
   write access to a source disk.
2. `open_destination` takes the expected serial and returns an error if the on-disk serial differs.
3. Every buffer reaching `ReadFile` or `WriteFile` is 4096-byte aligned and a whole number of
   sectors long.
4. A short read or short write is an error, never a silent success.
5. Every `unsafe` block carries a `SAFETY` rationale in `docs/SAFETY.md`, not in a code comment.

### Tests you must write

These run on Windows only. Gate them with `#[cfg(windows)]`.

| Test | Assertion |
|---|---|
| `w_enum_01` | index, model, serial, bus, capacity, sector size match `Get-Disk` on the same machine |
| `w_enum_02` | a 4Kn disk reports sector size 4096 |
| `w_enum_03` | a read-only disk reports read-only |
| `w_enum_04` | a USB disk reports removable |
| `w_enum_05` | a failing call returns `Err`, never a default value |
| `w_io_01` | aligned read and write succeed on 512 and 4096 sector devices |
| `w_io_02` | an unaligned request is rejected before reaching the device |
| `w_io_03` | a write past the end returns an error and leaves the device unchanged |
| `w_io_04` | `flush` returns only after `FlushFileBuffers` succeeds |
| `w_io_05` | removing the device mid-write returns an error, does not panic |
| `w_src_01` | the source handle carries no write access, verified by attempting a write and expecting access denied |
| `w_lock_01` | locking and dismounting a destination volume succeeds |
| `w_lock_02` | a volume held by another process causes a clean refusal |
| `w_lock_03` | automount is restored after a run, including after an abort |
| `w_priv_01` | the process refuses to proceed when not elevated |

### Exit criteria

- Every row in `docs/WINF-CONTRACT.md` section 8 has a recorded result.
- `t_write_08_source_untouched` passes against a real source disk.
- No leaked handles after a run, checked with `handle.exe` or Process Explorer.

---

## Phase 5 — Boot configuration

This is the difference between a copy and a migration. Without it, `verdict()` returns
`Incomplete` forever, which is the correct behaviour but not a product.

### Tasks

1. Mount the destination ESP at a temporary mount point.
2. Place `\EFI\Microsoft\Boot\bootmgfw.efi`, `\EFI\Microsoft\Boot\BCD` and the fonts directory,
   sourced from the copied ESP contents.
3. Rewrite the destination BCD so its device element points at the destination disk GUID and
   destination partition GUID from the plan.
4. Make sure `\EFI\Boot\bootx64.efi` on the destination ESP equals `\EFI\Microsoft\Boot\bootmgfw.efi`. No firmware variable is written, see SWARM-PLAN D-23.
5. Verify: re-open the destination BCD and assert exactly one Windows entry, referencing the
   destination identifiers.
6. Assert the source boot configuration is content identical before and after (SWARM-PLAN D-26).
7. Change `check_boot_configuration` to return `BootCheck::BcdReferencesDestination` only when the
   read-back proves it. Anything less returns `Unverified`.

### Tests you must write

| Test | Assertion |
|---|---|
| `w_boot_01` | `bootmgfw.efi` exists on the destination ESP with non-zero length |
| `w_boot_02` | the destination BCD has exactly one Windows entry |
| `w_boot_03` | that entry's device element matches the plan's destination GUIDs |
| `w_boot_04` | the source boot configuration is unchanged |
| `w_boot_05` | revoking read access to the destination BCD yields `Incomplete`, never `Pass` |
| `w_boot_06` | a destination ESP with no BCD yields `Failed`, never `Unverified` passed as success |

`w_boot_05` is the honesty test. Do not delete it.

---

## Phase 6 — VSS snapshot

### Tasks

1. Implement `IVssBackupComponents` using `windows` crate COM interop.
2. Wrap the release in a `Drop` guard and also release explicitly on the success path.
3. Refuse to continue when snapshot creation fails. Never fall back to live volume reads.

### Tests you must write

| Test | Assertion |
|---|---|
| `w_snap_01` | snapshot set created for the Windows volume |
| `w_snap_02` | reads are served from the snapshot device path, not from `C:` |
| `w_snap_03` | stopping the VSS service causes a refusal with zero writes |
| `w_snap_04` | a one second timeout causes a refusal, not a live read |
| `w_snap_05` | after success, cancel and panic, `vssadmin list shadows` shows none left behind |

---

## Phase 7 — Live Windows gates

Requires a Windows 11 machine with **two expendable physical disks**.

This phase is destructive. Before the first run:

1. Image the source disk to a third device.
2. Verify the image digest.
3. Record the digest in `evidence/`.

### Gate checklist

Work through `docs/DEFINITION-OF-DONE.md` G3, G4, G6, G7, G9, G10, G12. For each item, produce a
file in `evidence/<gate>/`. An item without a file is not closed.

### The five drills that must pass before anything else

| Drill | Procedure | Required result |
|---|---|---|
| D-1 | unplug the destination mid-copy | `ABORTED`, source intact, no false `PASS` |
| D-2 | cut power mid-copy | on restart, unsafe resume refused |
| D-3 | unplug during partition table write | state detected as destroyed, not resumed |
| D-4 | type the wrong serial | zero device operations |
| D-5 | exit 0 and re-inspect | source partition table digest unchanged |

---

## Phase 8 — Physical hardware matrix

Requires the bench in `docs/ENVIRONMENT.md` section 4.2. Seventeen expendable disks.

An agent cannot do this phase. Do not let one claim it.

The only acceptance test that matters:

> Power off. Disconnect the source disk. Boot. Windows reaches the desktop.

Photograph it. Store it in `evidence/G13/`.

---

## Phase 9 — Release

Requires G0 to G13 signed by a human, a code-signing certificate, and a reproducible build verified
on a clean machine.

---

## 4. Definition of done for the continuation

You are finished when **all** of the following are true, and not before:

### Build and static analysis

- [ ] `cargo build --workspace --all-targets` exits 0
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` exits 0
- [ ] `cargo fmt --all --check` exits 0
- [ ] zero code comments in `crates/**/*.rs`
- [ ] no `#[allow(...)]` used to silence a lint

### Tests

- [ ] `cargo test --workspace` exits 0
- [ ] zero tests marked `#[ignore]`
- [ ] total test count at or above the recorded floor in `fixtures/suite-baseline.tsv`
- [ ] `graft-core --test suite_audit` green
- [ ] `graft-core --test reference_vectors` green with zero `PENDING` rows
- [ ] five mutations in `docs/MUTATION-LOG.md`, each caught by a named test
- [ ] `graft selfcheck` prints `0 failure(s)`

### Windows layer

- [ ] every row of `docs/WINF-CONTRACT.md` section 8 recorded
- [ ] `t_write_08_source_untouched` passes against a real disk
- [ ] no leaked handles
- [ ] no service, task or autorun entry created

### Evidence

- [ ] `docs/STATUS.md` updated to reflect reality, not aspiration
- [ ] every closed gate has files in `evidence/<gate>/`
- [ ] no gate closed without an artifact

### Honesty

- [ ] `README.md` makes no claim of working software before G13
- [ ] the website still reports the true gate count
- [ ] no `--force`, `--yes` or `--ignore-*` flag exists anywhere

---

## 5. The five ways this goes wrong

Read these before you start. They are the failure modes that already exist in this repository's
history.

| Failure | How it looks | How it is caught |
|---|---|---|
| A test written to match the code instead of the specification | the assertion is `is_err()` with no error kind | `suite_audit` requires an assertion; review requires specificity |
| A verdict that always succeeds | `verdict()` returns `Pass` | mutation M3 |
| A boot check that claims success without proving it | a string is returned and treated as `BootPresent` | `t_boot_01`, `w_boot_05` |
| A refusal quietly widened into a warning | `Severity::Warning` on a register code | `t_pol_38_severity_partition` counts 20 refusals and 9 warnings exactly |
| A claim of hardware verification that never happened | a closed gate with no `evidence/` file | the signature block requires an evidence path |

---

## 6. Commands, in order

```
cargo build --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo test --workspace
cargo test -p graft-core --test suite_audit
cargo test -p graft-core --test reference_vectors
cargo run -p graft-cli -- selfcheck
cargo run -p graft-cli -- probe
cargo run -p graft-cli -- plan
cargo run -p graft-cli -- run --confirm-serial DST-SYNTH-001
```

The last command must end in `INCOMPLETE`, not `PASS`, until Phase 5 is done. If it says `PASS`,
something is lying.
