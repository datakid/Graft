<h1>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="logo/graft-lockup-dark.svg">
  <img src="logo/graft-lockup.svg" alt="GRAFT" height="72">
</picture>
</h1>

Move an installed Windows 11 system from one physical disk to another so that the destination
boots on its own, with the source disk physically removed. Applications, accounts, permissions
and files intact. No reinstall.

MIT licensed. No network, no telemetry, no accounts, no driver, no service.

---

## Read this before anything else

This repository is a **specification with a reference implementation that is partly written**.
The portable code builds and its suites run in CI against mock devices and bytes captured from
Windows. The Windows layer is written and has only ever touched `diskpart` VHDs. Nothing
has been run against a physical disk, and no physical machine has booted from a destination disk. A virtual
machine has, once.

| | |
|---|---|
| Gates closed | **0 of 15** |
| Windows device layer | **written, VHD only** |
| Command line on real disks | **wired on Windows, run between two VHDs only** |
| Releases | **none** |

The accurate sentence is: **the product does not work yet**.

`docs/STATUS.md` is the only file that describes what exists. Everything else describes what is
required.

---

## The claim this project makes

> The machine is powered off, the source disk is physically disconnected, and the machine boots
> Windows from the destination disk.

That is the entire product. Every requirement exists either to make it true or to make its failure
impossible to hide.

## What is in scope for 1.0

- Single-disk Windows 11 x64, UEFI firmware, GPT partition table, NTFS.
- Preserving the EFI System Partition, Microsoft Reserved Partition, Windows partition and Windows
  Recovery partition.
- NTFS metadata fidelity: ACLs, alternate data streams, junctions, symlinks, hardlinks, sparse
  files, compressed files, EFS records.
- Volume Shadow Copy capture of the running system.
- Per-segment BLAKE3 verification of every byte written, before any success claim.
- Destination boot configuration, verified.
- Crash safety through a journal, a manifest and a resumable copy phase.
- An auditable evidence bundle for every run.

## What is out of scope, and refused at preflight

Shrinking to a smaller disk. Growing the Windows partition. BitLocker sources. Dynamic disks,
Storage Spaces, RAID, LDM. BIOS/MBR boot. Windows spanning multiple disks. Windows running
permanently from USB. Migration between different machines. 512e to 4Kn sector conversion.

Third-party boot managers are unsupported and are not detected.

See `docs/REFUSALS.md` for all 20 refusal codes and 9 warnings.

---

## Repository layout

```
docs/
  SPEC.md                 10 requirement groups, 12 non-functional requirements
  DEFINITION-OF-DONE.md   15 gates, 3 non-waivable, with a signature block
  TEST-PLAN.md            ~130 named tests, each with a procedure
  REFUSALS.md             20 refusals, 9 warnings, exit codes
  SAFETY.md               4 destructive operations, 1 guarded writer, unsafe inventory
  ARCHITECTURE.md         phase machine, resume rules, error model
  ENVIRONMENT.md          three tiers, hardware bill of materials, forbidden shortcuts
  LIMITS.md               shipped inside every artifact
  WINF-CONTRACT.md        the Windows device layer interface
  STATUS.md               what actually exists
crates/
  graft-core/             pure logic: GPT, MBR, FAT32, layout, policy, journal, manifest
  graft-engine/           phase machine, guarded writer, copy, verify, evidence, mock devices
  graft-cli/              command surface, exit codes, self check
  graft-winf/             Windows devices, snapshots, boot writer
  graft-gui/              graphical interface, real devices on Windows, simulation elsewhere
index.html, css/, js/     the specification website
```

---

## Build and test

Requires Rust 1.77 or newer. `rust-toolchain.toml` pins 1.83.0.

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p graft-cli -- selfcheck
```

The release binaries for Windows are built with `scripts/build-release.ps1`, which gives the same bytes
from any checkout directory.

The live Windows tests need `--features live-vhd`, an elevated shell and `scripts/winf-live-setup.ps1`.
Run them only on a disposable machine.

### The CLI, as designed

```
graft probe
graft plan    --source 0 --destination 1
graft run     --source 0 --destination 1 --confirm-serial <destination serial> \
              --confirm-destroy "ERASE <destination serial>" --evidence <dir>
graft resume  --journal <file> --destination 1 --confirm-serial <serial> \
              --confirm-destroy "ERASE <serial>"
graft repair-boot --journal <file> --destination 1 --confirm-serial <serial> \
              --confirm-destroy "ERASE <serial>"
graft verify  --evidence <run dir> --destination 1
graft report  --evidence <run dir>
graft selfcheck
```

Exit codes: `0` PASS, `1` FAIL, `2` REFUSED, `3` ABORTED or INCOMPLETE, `4` usage error.
There is no exit code that means "probably fine". `graft verify` does not re-read the partitions that
change when the copy is set up to boot, so after a good run it says `partly checked` and ends with `3`.

`graft repair-boot` is for a run whose copy verified and whose boot step then failed or was cut off.
It runs the boot step alone. Its `PASS` rests on the verify the run recorded; the copy is not read again.

`--evidence` is required for `run`, and the folder must not be on the destination. A preflight warning
stops the run until `--accept-warnings <destination serial>` is given.

On Windows, from an elevated prompt, these commands act on real disks. `run` erases the disk named by
`--destination`. This has been done between two virtual disks and nowhere else, so use it only on a
disk you can afford to lose. On every other system the binary has **no device access**: it runs the
engine against in-memory devices, migrates nothing, and must never be presented as if it did. The
graphical interface drives the same engine on Windows and is a simulation everywhere else; on
Windows it asks for administrator rights when it starts.

---

## How the tool is prevented from destroying data

1. **The writer is a type, not a check.** `GuardedWriter` owns an allowlist of byte ranges derived
   from the confirmed plan. Every write is validated against it. A bug in a phase cannot write
   outside the plan, because the writer refuses.
2. **The source is never writable.** The source handle carries read access only, and the writer
   additionally refuses when the destination serial equals the source serial.
3. **Two human confirmations.** A rendered plan, then a typed destination serial. A mismatch
   performs zero device operations. There is no `--force`.
4. **Verification is per segment.** A single aggregate digest cannot tell you which region is
   wrong. Per-segment digests produce the failing offset, and one mismatch forces `FAIL`.
5. **Unproven is not PASS.** If the boot configuration cannot be asserted, the verdict is
   `INCOMPLETE`. It is never downgraded to a warning.
6. **Unknown device state refuses.** A failed detection call is an error, never a default.

Details in `docs/SAFETY.md`.

---

## What is not proven yet

`docs/WINF-CONTRACT.md` specifies the Windows layer. It is written, the command line calls it, and it
has run on `windows-2022` against virtual disks and nowhere else. The live run of the command line
reads its source facts from a virtual disk too, because the runner's own disk may not be copied, so
the detection of a real Windows 11 system has not been part of a whole run. A copy has booted in a QEMU virtual machine
(the `boot-test` workflow), with the recovery environment switched off on it, and never on a PC. A defect in that layer writes to the wrong offset on a real disk.

---

## What would make this releasable

Three gates are non-waivable and require physical hardware:

- **G11** — eight hardware rows across three motherboard vendors, NVMe, SATA, HDD and removable.
- **G12** — destructive failure drills: unplug mid-copy, power cut, cancel, full evidence disk,
  failing source, wrong typed serial.
- **G13** — power off, physically disconnect the source disk, boot from the destination, reach the
  desktop, launch the applications, reach recovery, photograph it.

Until G13 is signed, there is no release. The hardware bill of materials is in
`docs/ENVIRONMENT.md` section 4.2.

---

## Licence

MIT. See `LICENSE`. Every dependency is MIT, Apache-2.0, BSD, ISC, Zlib or Unlicense. No copyleft.

## One sentence

GRAFT's specification is finished, its portable code builds and runs in CI, its Windows layer is
written and has only touched VHDs, and zero of fifteen gates are closed. It has not earned a
release, and this repository does not pretend otherwise.
