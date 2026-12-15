# GRAFT — Build and Test Environment

Document ID: GRAFT-ENV
Version: 1.0.0-draft

This document defines the only environment in which GRAFT may be built and the only environment
in which its gates may be closed. Anything outside it produces unverified software.

---

## 1. Why this document exists

GRAFT writes raw sectors to physical disks. It cannot be validated by reasoning, by reading code,
by a passing unit test, or by a virtual machine. Its central acceptance test requires powering a
machine off, removing a disk, and watching Windows boot.

An agent working in a text-only environment can produce the entire source tree and its pure-logic
tests. It cannot produce a single piece of evidence for the gates marked NON-WAIVABLE. Anyone
claiming otherwise is misrepresenting the state of the project.

---

## 2. Tier A — Authoring environment

Sufficient to write code and run pure-logic tests. Insufficient to close any hardware gate.

| Item | Requirement |
|---|---|
| OS | Any modern OS capable of running Rust 1.77 or newer |
| Rust | 1.83.0 stable (see `rust-toolchain.toml`) |
| Components | `rustfmt`, `clippy` |
| Commands | `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test -p graft-core -p graft-engine` |
| Network | Only to fetch crates; none at runtime |

What Tier A can prove: GPT and MBR encoding, CRC32 correctness, GUID formatting, layout planning,
the policy register, journal ordering, manifest durability semantics, mock-device copy and verify
behaviour, evidence file shape, CLI argument handling, and the comment-free style rule.

What Tier A cannot prove: anything that touches a device, a snapshot, a boot configuration, or a
physical machine.

## 3. Tier B — Windows development environment

Required for `graft-winf`, `graft-gui`, and every live test.

| Item | Requirement |
|---|---|
| OS | Windows 11 x64, build 22621 or newer, physical machine |
| Rust target | `x86_64-pc-windows-msvc` |
| Toolchain link | Visual Studio 2022 Build Tools, Desktop C++ workload, Windows 11 SDK 10.0.22621 or newer |
| Shell | PowerShell 7, run as Administrator |
| Elevation | Required for enumeration, raw I/O, locks, boot configuration |
| Debugger | WinDbg or Visual Studio, attached to a test build for fault injection |
| Instrumentation | `diskspd` for throughput baseline, `vssadmin`, `bcdedit`, `diskpart`, `Get-Disk`, `mountvol` |
| Fault injection | A powered USB hub with a physical switch, or a SATA power switch, for repeatable device removal |

Tier B can close G3, G4, G5, G6, G8, G10 and G12 when driven with expendable hardware.

## 4. Tier C — Hardware qualification bench

Required for G11, G13 and G14. This is the only tier that can release the product.

### 4.1 Machines

| Count | Purpose |
|---|---|
| 3 | Primary qualification, three distinct motherboard vendors, mixed TPM presence |
| 1 | Legacy-firmware machine, to prove the R13 refusal on real hardware |
| 1 | Spare, for destructive drills |

### 4.2 Disks

| Count | Spec | Purpose |
|---|---|---|
| 6 | 512 GB NVMe | source images |
| 3 | 1 TB NVMe | destination |
| 2 | 1 TB SATA SSD | destination, cross-bus |
| 2 | 2 TB NVMe | destination, capacity growth |
| 1 | 1 TB SATA HDD | destination, slow target |
| 1 | 4 TB NVMe | destination, large growth |
| 1 | 512 GB NVMe, equal size | destination, equal-size path |
| 1 | USB 3 enclosure | removable destination drill |
| 1 | 4Kn sector disk | refusal verification |
| 2 | Deliberately failing disks | T-HW negative rows and drill G12 |

Every disk in this bench is expendable. No disk on this bench may ever contain the only copy of
anything.

### 4.3 Procedure for each T-HW row

1. Install Windows 11 from current media on the source disk. Apply all updates.
2. Install a representative software set: a browser, an office suite, a development toolchain, a
   game runtime, a printer driver, and an application installed to a non-default path.
3. Create two user accounts; set a non-default ACL on a folder; create a file with a hardlink, a
   symlink, a junction, an alternate data stream, a compressed file, a sparse file and an
   encrypted file.
4. Record `Get-Disk`, `Get-Partition`, `Get-Volume`, `bcdedit /enum all`, and a `robocopy /L`
   listing to `evidence/<row>/before/`.
5. Run GRAFT with the destination attached and the source untouched.
6. Record the full evidence bundle to `evidence/<row>/run/`.
7. Power off. Physically disconnect the source disk.
8. Boot. Photograph the desktop with a visible timestamp.
9. Verify: applications launch, second user account logs in, the ACL folder behaves, the ADS
   survives, the compressed and sparse files report correct sizes, the encrypted file opens.
10. Run Windows Update. Enter the recovery environment. Reboot three times.
11. Record `after/` captures and compare with `before/`.
12. Sign the row.

### 4.4 Destruction discipline

- The source disk of every row is a disposable Windows installation. Never a production machine.
- Before any destructive drill, the bench must hold a verified image of the source disk and the
  drill must record that image's digest.
- A drill is invalid if the source disk was not proven unchanged afterwards.

## 5. Tier C calibration

Before G11 begins, one full run must be performed on a non-qualifying machine to validate the
harness itself. If the harness cannot detect a deliberately injected 1-byte corruption, the
harness is wrong and no row may be executed.

## 6. Continuous integration

| Job | Runner | Proves |
|---|---|---|
| `fmt` | any | formatting |
| `clippy` | any | lint cleanliness |
| `test-core` | any | GPT, plan, policy, journal, manifest, copy, verify with mocks |
| `style-no-comments` | any | NFR-09 |
| `licenses` | any | NFR-11 |
| `build-windows` | `windows-2022` | graft-winf and graft-gui compile |
| `check-refusal-parity` | any | code, docs and site refusal registers match |

CI can never close a gate. CI only prevents regressions in Tier A evidence.

## 7. What is required from the project owner

To move from authoring to qualification, the owner must provide:

1. A Windows 11 x64 physical machine with Administrator access.
2. Visual Studio 2022 Build Tools and the Windows 11 SDK.
3. Rust with the `x86_64-pc-windows-msvc` target.
4. At least two expendable physical disks for the first live run.
5. The hardware bench in section 4.2 before G11 may be attempted.
6. An independent reviewer to sign each gate in `docs/DEFINITION-OF-DONE.md`.
7. A code-signing certificate before G14.

Until items 1 to 5 exist, the project's honest status is: source complete for the portable tiers,
unverified for everything that writes to a device.

## 8. Explicit refusal to shortcut

Not permitted, under any pressure, at any time:

- Closing a hardware gate using a virtual machine.
- Closing G13 without physically disconnecting the source disk.
- Closing a gate with a signed statement instead of an artifact.
- Accepting a partial T-HW row because the harness "looks right".
- Shipping with a refusal register that has unreachable codes.
- Publishing a release with any NON-WAIVABLE gate open.
