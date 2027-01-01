# GRAFT — Status

Document ID: GRAFT-STATUS
Version: 1.0.0
Generated for the current commit.

This is the only file that describes what exists. Every other document describes what is
required. If this file and any other document disagree, this file is correct.

---

## Summary

| Layer | State | Evidence |
|---|---|---|
| Specification, gates, test plan, refusal register | Complete | Reviewed by reading |
| `graft-core` | Written, builds, suite runs in CI | `ubuntu-24.04` and `windows-2022`, pinned 1.83.0 and stable. Parsers are checked against bytes captured from Windows (`diskpart`) and `sgdisk` |
| `graft-engine`, `graft-cli` | Written, build, suites run in CI against mock devices. On Windows the CLI acts on real disks. A failed read or write is tried three times and the run says how many were retried, tested with mock devices only | Never run against a physical disk |
| Windows device layer (`graft-winf`) | Written and called by the CLI | Built and linted on `windows-2022`. Live tests run against `diskpart` VHDs in the `winf-live` job, one of them probes, plans, runs and verifies through the CLI between two VHDs. Never run against a physical disk |
| VSS snapshot provider | Written, not verified on hardware | Creates, reads and releases a snapshot of a scratch NTFS volume on `windows-2022` in the `winf-live` job. Never run against a physical machine |
| BCD and boot-entry writer | Written, booted in a virtual machine only | The `boot-test` workflow installs Windows 11 in QEMU, migrates it and boots the copy alone; the copy has Windows RE enabled and automatic mounting on, and an unlocked BitLocker volume on the source disk is refused (run 52065723255). Never booted a physical machine |
| Graphical interface (`graft-gui`) | On Windows drives the real engine and asks for administrator rights; a simulation elsewhere | The release build opens without a console and shows start-up errors and run warnings itself. It can refresh the disk list, browse for a folder and resume a stopped run; resuming through the window has not been run on real disks. Tests run in the `gui` job. One run through the window between two virtual disks on a probe branch (run 52290226809). The download carries `graft-gui.exe` (boot-test run 52685097613). Never run against a physical disk |
| Reference vectors | 8 of 8 captured and locked | Windows, `sgdisk`, and the partition table of one Windows 11 machine with its identifiers replaced |
| Physical hardware qualification | Not started | |
| Independent boot verification | Not started | |

**Gates closed: 0 of 15.**
**Releases: none.**
**The product does not work yet.**

---

## What the evidence is, and what it is not

- CI builds the workspace and runs every suite on each push. The result is on the CI page, it is
  not copied into this file.
- Tests were reviewed for teeth. Tests that could not fail were strengthened, and
  `docs/MUTATION-LOG.md` records each deliberate breakage of the code a test guards, with the test
  that caught it. Mutations that survived are listed there as open.
- Running the code against bytes captured from Windows found real defects in the first
  implementation, among them the GPT backup geometry, the protective MBR size field, the derived
  GUID version bits, FAT32 reads of an ESP and a journal written once at the end of a run. Each is
  recorded as a class A fix in the commit that made it.
- A mock device run and a `diskpart` VHD run are not hardware. They show that the code does what
  the tests say. They say nothing about a motherboard, a firmware or a real disk.
- Nothing here has booted a physical machine from a destination disk.

---

## What is not proven yet

### VSS snapshot capture of a real system volume

The provider is written. The interface is declared by hand from `docs/WINF-VSS-ABI.md` (SWARM-PLAN D-22) because the `windows` crate has no `IVssBackupComponents`. A snapshot of a scratch NTFS volume is created, read and released on `windows-2022`. A snapshot of a running system volume with its writers, and of a volume of a physical machine, has not been taken.

### The boot configuration writer

`run` and `resume` call it on Windows. What it wrote has booted a virtual machine and no physical
one.

The first whole run found that the copy inherited the source boot store and held three Windows
entries (SWARM-PLAN D-53, fixed). The second passed: the copy started with the source removed, 24 of
24 test files matched, `chkdsk /scan` found no problems and Secure Boot was on. A later run
(52685097613) has the Windows recovery environment enabled on the copy. Run 53039741117 added a data
partition and two hidden manufacturer partitions to the source: the copy booted alone with the same
partition layout, the data volume kept its drive letter, and the test files on the data and hidden
partitions matched. Windows wrote to one hidden partition of the copy after the run had compared it,
and `graft verify` named it as not checked (SWARM-PLAN D-66).

`graft repair-boot` runs the boot step alone on a copy whose verify passed but whose boot step did
not finish. Its `PASS` rests on the recorded verify: the copy is not read again. It is tested against
mock devices and once between two virtual disks (`w_cli_05`), and not from the window.

The engine reports `BOOT-CONFIG-UNVERIFIED` when it cannot assert the boot configuration, and the
verdict is then `INCOMPLETE`, never `PASS`. Test `t_boot_02` asserts that.

A `bcdboot` and `bcdedit` capture from `windows-2022` is in `fixtures/bcd/`. It shows that
`bcdboot /s` leaves the firmware boot order of the PC untouched and writes the UEFI fallback loader
`\EFI\Boot\bootx64.efi`. GRAFT therefore writes no firmware variable (SWARM-PLAN D-23): a
destination is started from the firmware boot menu.

### The command line on a real Windows 11 machine

The whole run through the CLI has been done between two virtual disks, with source facts read from a
virtual disk (SWARM-PLAN D-51). A run whose source is the running system of a physical PC, with its
VSS writers, its drivers and its firmware, has not been made.

---

## What is genuinely complete

1. **The specification** (`docs/SPEC.md`). 10 functional requirement groups, 12 non-functional
   requirements, 20 refusal codes, 9 warning codes, an explicit out-of-scope list.
2. **The definition of done** (`docs/DEFINITION-OF-DONE.md`). 15 gates, 3 of them non-waivable
   and hardware-only, with a signature block.
3. **The test plan** (`docs/TEST-PLAN.md`). Roughly 130 named tests, each with a procedure and an
   expected result, each mapped to a requirement.
4. **The refusal register** (`docs/REFUSALS.md`). Every code documented, with operator remedy.
5. **The safety model** (`docs/SAFETY.md`). Four destructive operations, one guarded writer,
   an `unsafe` inventory requirement.
6. **The environment specification** (`docs/ENVIRONMENT.md`). Three tiers, hardware bill of
   materials, destruction discipline, a list of shortcuts that are forbidden.
7. **The architecture** (`docs/ARCHITECTURE.md`). Phase machine, resume rules, error model.

A specification this precise is the expensive part of a disk tool. It is also the part that can
be reviewed without hardware.

---

## First commands on a machine with a toolchain

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p graft-cli -- selfcheck
```

The synthetic run, `graft run --confirm-serial DST-SYNTH-001`, ends `INCOMPLETE` with exit code 3.

---

## Honest next steps, in order

1. On a physical Windows 11 PC, run `graft probe` and `graft plan`, which write nothing, and check the
   output against Disk Management.
2. Drive the real session from the graphical interface.
3. Run the whole path against an expendable physical disk and close G3 to G10.
4. Buying or borrowing the hardware in `docs/ENVIRONMENT.md` section 4.2 is the entry price for
   G11 to G13.
5. Only after a machine boots with the source disk physically removed does this product exist.

---

## Claims that must never appear before G13 is signed

- "works", "tested", "verified", "production ready"
- "clone any drive", "any Windows", "any computer"
- "safe", when describing an unverified run
- a download link for a binary that does not exist
- a test count presented as a pass count
