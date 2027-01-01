# GRAFT — Safety Model

Document ID: GRAFT-SAFETY
Version: 1.0.0-draft

This document enumerates every place in the codebase that can destroy data, and the mechanism
that prevents it from doing so unnecessarily. Anything that writes to a block device without
appearing here is a defect.

---

## 1. The four destructive operations

| ID | Operation | Blast radius | Guard |
|---|---|---|---|
| D1 | Invalidate destination partition signatures | Destination GPT and MBR | Typed serial confirmation plus second token |
| D2 | Write destination partition table | Destination first and last 34 sectors | Plan-bounds writer |
| D3 | Write destination partition payload | Destination ranges in the plan | Plan-bounds writer plus source-extent refusal |
| D4 | Write destination boot configuration | Destination ESP files | Mounted read-write only after D3 verified |

Everything else in the product is read-only.

## 2. Defence by construction

The writer is not a set of flags checked at call sites. It is a type that owns an allowlist of
byte ranges derived from the confirmed plan, and every write is validated against that allowlist
before it reaches a device.

Consequences:

- A bug in a phase cannot write outside the plan, because the writer refuses.
- A bug cannot write to the source disk, because the source disk's extents are never in the
  allowlist and are additionally refused explicitly.
- A plan for the wrong disk cannot write anywhere, because the destination serial is checked at
  writer construction and again before the first destructive call.

## 3. Confirmation model

Two independent confirmations, both human, neither derivable from defaults:

1. **Plan confirmation.** The operator selects the destination and reads a rendered layout. The
   run does not start without it.
2. **Typed serial confirmation.** The operator types the destination's serial number. A mismatch
   performs zero device operations. There is no `--force`.

A third implicit confirmation exists in the interface: the destination disk is drawn as a distinct
physical object with its serial and capacity, so that "the 4 TB one" cannot be confused with
"the 512 GB one".

## 4. Source protection

The source is opened read-only at the handle level. `graft-winf` contains no function that opens
a physical disk with write access except `open_destination_for_write`, and that function takes a
serial that must differ from the source serial.

Test T-WRITE-08 digests the source partition table and the first 1 GiB of each partition before
and after a complete run and requires equality.

## 5. Ordering

Writes are ordered so that an interruption at any point leaves a state that is either usable or
detectably unusable:

1. Protective MBR
2. Primary GPT header and entry array
3. Partition payloads
4. Flush
5. Backup GPT header and entry array
6. Flush
7. Verify
8. Boot configuration

The backup GPT is written last because a disk with a valid primary and no valid backup is
recoverable by Windows, while a disk with a valid backup pointing at payload that was never
written is not.

## 6. Failure handling

| Failure | Behaviour |
|---|---|
| Verification mismatch | FAIL. Destination marked incomplete. Nothing else written. |
| Boot check unverifiable | INCOMPLETE. Never PASS. |
| Device disappears | ABORTED. Journal records the last completed segment. |
| Cancellation | ABORTED after the current block. Destination marked incomplete. |
| Panic | Snapshots released by guard, journal fsynced, process exits non-zero. |
| Power loss | Journal is last consistent state. Resume refuses if ambiguous. |

No failure path writes a success state.

## 7. Privilege

GRAFT requires Administrator because raw disk access, volume locking, dismounting and boot
configuration all require it. It does not:

- install a service,
- install a driver,
- install a scheduled task,
- modify the registry for autorun,
- request more privilege than it uses.

Elevation is not a licence to be careless: every destructive action still passes the writer.

## 8. Unsafe inventory

Required by NFR-10. Every `unsafe` block in the shipped code appears here with its justification.

| Location | Purpose | Risk | Blocks |
|---|---|---|---|
| `graft-winf/src/ffi.rs` | Win32 imports | Signature drift against the SDK | 1 |
| `graft-winf/src/align.rs` | Aligned allocation and slice views | Layout mismatch on free, view longer than the allocation | 4 |
| `graft-winf/src/handle.rs` | Raw handle close, 10 of the 12 blocks are in its tests | Double close, use after close | 12 |
| `graft-winf/src/privilege.rs` | Token query and adjustment | Privilege not restored, wrong token access mask | 6 |
| `graft-winf/src/process.rs` | Process open, exit code query and process times query | Handle leak, stale exit code read as alive | 6 |
| `graft-winf/src/snapshot.rs` | COM start and stop, `vssapi.dll` load and export lookup, calls through hand declared COM vtables, BSTR reads, raw pointer to slice | Slot order wrong in a vtable, interface used after Release, string read past its terminator, snapshot left behind | 35 |
| `graft-winf/src/enumerate.rs` | System and Windows directory lookup, volume name, label, file system and mount point queries, system partition device name from the registry | Wrong volume attributed to a disk, a truncated name or buffer trusted, a failed call treated as empty | 7 |
| `graft-winf/src/volume.rs` | Volume enumeration, lock, dismount, mount manager automount control, root file probes, first sector read | Locking or dismounting the wrong volume, automount left disabled, find handle leak, a failed probe or read treated as absent || 7 |
| `graft-winf/src/disk.rs` | Physical disk IOCTL queries into byte buffers | Wrong buffer length passed to the driver, a driver result trusted before parsing | 1 |
| `graft-winf/src/device.rs` | Positioned reads, writes and flush on the physical handle, 1 of the 4 blocks is in a live test | Transfer length passed to the driver larger than the aligned scratch buffer, write through a source handle | 4 |
| `graft-winf/src/source_bcd.rs` | Read only open, query and enumeration of the registry key of the running boot store, and its close | Buffer length passed to the registry larger than the buffer, a key or value skipped and the store wrongly reported unchanged, handle leak | 5 |
| `graft-winf/src/mount.rs` | Drive letter lookup, assignment and removal for the destination volumes | A letter left on the destination, a letter removed that was not assigned here, a wrong volume mounted | 3 |
| `graft-winf/src/mounted_devices.rs` | Load, open, enumeration, write and unload of the `SYSTEM` hive on the copy | The hive of the running Windows changed instead of the copy's, the hive left loaded, a value that names no copied partition rewritten | 7 |
| `graft-winf/src/source_facts.rs` | Firmware type, free space of the source volumes and registry values of the running system | A failed query treated as a default, a wrong fact passed to the policy | 3 |
| `graft-winf/src/interrupt.rs` | Console control handler registration and its callback, and a hidden window that hears Windows shut down | An interrupt or a shutdown that ends the process with automount still off | 9 |
| `graft-winf/src/dialog.rs` | One message box with strings that end in zero | A string read past its end | 1 |
| `graft-winf/src/power.rs` | `SetThreadExecutionState` on a thread of its own, with documented flags | A refused request read as held, the machine sleeps during a copy | 1 |
| `graft-winf/src/random.rs` | System preferred random number generator | A failed call leaving predictable bytes used as a seed | 1 |
| `graft-winf/tests/handle_leak_live_tests.rs` | Handle count of the test process | A failed query read as a count, a leak reported as none | 1 |
| `graft-winf/tests/session_end_live_tests.rs` | Shutdown messages sent to the test's own hidden window | A message sent to a window that is not the test's own | 3 |
| `graft-winf/tests/destination_boot_live_tests.rs` | Takes one volume of the test's own VHD offline and back online | A volume that is not the test's own taken offline | 1 |

Blocks counts `unsafe {` plus `unsafe fn`, the way `audit_09` counts them. A file gets a row in the commit that first adds `unsafe` to it, and the count changes in the commit that changes the code.

This table is generated by the `unsafe-audit` test, which fails when a new `unsafe` block appears
without a matching row.

## 9. Evidence of destruction

When GRAFT destroys a destination, it records it. The journal contains an explicit
`DestinationDestroyed` entry with the timestamp and the serial. A destination that was destroyed
by GRAFT is always identifiable as such, so that a later operator cannot mistake GRAFT's output
for a disk failure.

## 10. What GRAFT refuses to do even when asked

- Wipe a disk without typed confirmation.
- Continue after a verification mismatch.
- Retry a failed verification automatically in the hope it passes.
- Write to a disk whose identity changed.
- Operate on a disk that hosts the running system, as a destination.
- Operate on a disk that is failing, as a source.
- Suppress a warning without recording the acknowledgement.
