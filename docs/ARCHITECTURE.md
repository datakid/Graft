# GRAFT — Architecture

Document ID: GRAFT-ARCH
Version: 1.0.0-draft

---

## 1. Shape

```
                    +------------------+
                    |  graft-cli       |
                    |  graft-gui       |
                    +---------+--------+
                              |
                    +---------v--------+
                    |  graft-engine    |
                    |  phases, copy,   |
                    |  verify, evidence|
                    +----+--------+----+
                         |        |
              +----------v--+  +--v-------------+
              |  graft-core |  |  graft-winf    |
              |  pure logic |  |  Win32 device  |
              +-------------+  +----------------+
```

`graft-core` has no device access and no OS-specific code. It parses and encodes partition tables,
plans layouts, evaluates policy, and records journals. Everything here is testable on any machine.

`graft-engine` owns the phase machine. It talks to devices only through a `BlockDevice` trait, so
the entire migration can be exercised against in-memory devices with injected faults.

`graft-winf` is the only crate allowed to open a physical disk handle. It implements
`BlockDevice`, plus enumeration, volume locks, and snapshot acquisition.

`graft-cli` and `graft-gui` are front ends with no device access of their own.

## 2. The phase machine

Every run advances through eleven phases, 0 to 10. Each phase boundary is journaled with an fsync before and
after, which is what makes interruption safe.

| # | Phase | Writes | Idempotent |
|---|---|---|---|
| 0 | Preflight | none | yes |
| 1 | Plan | none | yes |
| 2 | Confirm | none | yes |
| 3 | Snapshot | VSS | no |
| 4 | LockDestination | none | yes |
| 5 | PartitionTable | device | no, guarded by re-read |
| 6 | Copy | device | yes, via manifest |
| 7 | Flush | device | yes |
| 8 | Verify | none | yes |
| 9 | BootConfig | boot files, `ReAgent.xml` and drive letters on the destination | no, guarded by re-check. `repair-boot` runs it again on a verified copy |
| 10 | Report | evidence dir | yes |

Resume is permitted only from phases 6, 7, 8 and 10. Every other interrupted phase must be
re-run from phase 0, because a partially written partition table is not a recoverable state.

## 3. Why the source is never written

`graft-winf` opens the source with `GENERIC_READ` only. There is no code path that constructs a
write handle for the source disk. The guarded writer in `graft-engine` additionally refuses to
write when the destination's serial is the source's, and refuses any offset outside the ranges the
plan gives the destination.

This is defence by construction, not by policy check.

## 4. Why verification is per-segment

A single aggregate digest over 400 GB proves nothing useful when it fails: it cannot tell you
which region is wrong, and it cannot tell you whether the wrong region matters. Per-segment
digests, recorded during the copy pass and re-computed after flush, produce the failing offset.

Resume does not trust the record: it reads every planned segment again from the source and from
the destination, writes only the segments that differ, and then verifies them all.

## 5. Why sector-exact copy instead of file copy

A file-level copy cannot reproduce:
- the EFI System Partition, which has no filesystem Windows will give you a drive letter for,
- the Microsoft Reserved Partition, which is empty by design but must exist,
- the Windows Recovery partition,
- NTFS metadata including ACLs, alternate data streams, security descriptors, reparse points,
  hardlinks and sparse extents,
- the exact byte layout that `bootmgr` and `winload` expect.

Copying sectors preserves all of it, because it preserves everything. The cost is that the
destination must be at least as large as the source's used extent, which is why shrinking is
deferred to 2.0 rather than attempted.

## 6. New identity on the destination

A byte-identical copy of a disk image carries the source's disk GUID and partition GUIDs. Two
disks with the same identity attached to one machine produce ambiguous volume paths, and Windows
can mount the wrong one.

GRAFT writes a new disk GUID and new unique partition GUIDs on the destination, then builds the
destination boot configuration against those new identifiers. The type GUIDs are preserved
exactly, because those carry meaning: ESP is ESP.

## 7. Locking

`graft-engine` holds `runs/<id>/lock` with the process id and boot id. A second instance refuses
with R19. A lock whose process no longer exists on the same boot is reclaimed. A lock from a
different boot is never reclaimed automatically, because a stale lock after a power cut is
exactly the state in which a resume decision must be made by a human.

## 8. Error model

Three kinds of failure, never conflated:

| Kind | Meaning | Effect |
|---|---|---|
| Refusal | Precondition violated, nothing written | exit 2, `REFUSED` |
| Abort | Started, cannot continue safely | exit 3, `ABORTED` |
| Failure | Completed, verification disagreed | exit 1, `FAIL` |

`INCOMPLETE` (boot configuration unverifiable) exits 3. There is no exit code that means
"probably fine".

## 9. What the architecture deliberately does not do

- No service, driver, filter driver, or kernel component.
- No background process.
- No filesystem parsing of NTFS. GRAFT never interprets NTFS; it copies bytes. This is why it
  cannot shrink a partition, and why it cannot damage one.
- No change to the migrated Windows installation beyond what it needs to start and to keep its
  drive letters: the boot store, `ReAgent.xml` and `MountedDevices`.
- No network access of any kind.

## 10. Deferred architecture, documented so it is not invented later

| Feature | Approach | Blocking issue |
|---|---|---|
| Shrink to smaller disk | Offline NTFS resize, or a first-class NTFS writer | Large, separate, dangerous |
| Grow to use a larger disk | NTFS extend after copy | Needs a verified volume resize path |
| BitLocker | Protector export, re-seal on destination | Key handling and custody |
| Offline mode | A minimal WinPE image shipped alongside | Build and licensing of WinPE |
| 4Kn support | Sector translation layer | Alignment and performance |
