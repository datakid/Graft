# GRAFT — Software Requirements Specification

Document ID: GRAFT-SPEC
Version: 1.0.0-draft
Status: Specification frozen for implementation. Not a statement of delivered capability.
License: MIT
Target: Windows 11 x64, UEFI, GPT, NTFS

This document defines what GRAFT must do. It does not claim that GRAFT currently does it.
Delivered state is tracked only in `docs/STATUS.md`. Release authority is `docs/DEFINITION-OF-DONE.md`.

---

## 1. Purpose

GRAFT migrates an existing, installed Windows 11 system from one physical disk to another
physical disk so that the destination disk boots independently, with the original operating
system, applications, user accounts, settings and files intact, without reinstalling Windows.

"The destination boots independently" means: the machine is powered off, the source disk is
physically removed or disconnected, and the machine boots Windows from the destination disk.

That sentence is the entire product. Every requirement below exists to make it true and to make
its failure impossible to hide.

---

## 2. Scope boundary

### 2.1 In scope for 1.0

| ID | Capability |
|---|---|
| S-01 | Migrate a single-disk Windows 11 x64 UEFI/GPT installation to a second physical disk |
| S-02 | Preserve the EFI System Partition, Microsoft Reserved Partition, Windows partition and Windows Recovery partition |
| S-03 | Preserve NTFS data, ACLs, alternate data streams, junctions, symlinks, hardlinks, sparse regions, compression and EFS records |
| S-04 | Render the exact planned destination layout before any write, and require explicit typed confirmation |
| S-05 | Copy using a Volume Shadow Copy snapshot so the running system is captured consistently |
| S-06 | Verify every written byte-range cryptographically before declaring success |
| S-07 | Repair destination boot configuration so the destination boots on its own |
| S-08 | Survive interruption: power loss, cancellation, device removal, panic — and refuse to proceed on an inconsistent state |
| S-09 | Produce an auditable evidence bundle: journal, manifest, hashes, environment facts, verdict |
| S-10 | Operate with zero network access, zero telemetry, zero accounts |

### 2.2 Explicitly out of scope for 1.0

Declared refusals, not bugs. Each returns a policy refusal code and stops before writing.

| ID | Excluded | Reason |
|---|---|---|
| X-01 | Destination smaller than source disk | Requires NTFS shrink and layout recomputation; deferred to 2.0 |
| X-02 | Growing the Windows partition on a larger destination | Requires filesystem resize; deferred to 2.0 |
| X-03 | BitLocker-encrypted source volumes | Requires protector export or offline decryption keys |
| X-04 | Dynamic disks, Storage Spaces, RAID, LDM metadata | Layout model is not a GPT basic-disk model |
| X-05 | BIOS/MBR boot, non-UEFI firmware | Boot configuration model differs entirely |
| X-06 | Multi-disk Windows installations (spanned boot, additional system partitions on other disks) | Ambiguous source set |
| X-07 | Dual-boot configurations with non-Windows boot managers | Boot configuration conflict |
| X-08 | Booting Windows permanently from USB / removable media | Windows does not support this configuration |
| X-09 | Migration between different physical machines | Driver and activation semantics are outside the guarantee |
| X-10 | ExFAT, FAT32 or non-NTFS Windows partitions | Metadata fidelity not guaranteed |
| X-11 | Windows 10, Windows Server, ARM64, 32-bit | Untested platforms; not refused by build, refused by preflight |
| X-12 | Server, virtual, or cloud-hosted Windows | Virtual disk semantics differ |
| X-13 | Filesystem-level repair of a damaged source | Not a repair tool |
| X-14 | Data recovery from a failing source disk | Dangerous; explicitly forbidden |
| X-15 | Sector-size conversion (512e to 4Kn destination) | Deferred; refused in 1.0 |

### 2.3 Non-goals

- GRAFT is not a backup tool. A backup is a precondition, not an output.
- GRAFT is not a partition manager.
- GRAFT is not a disk health certifier.
- GRAFT will not "fix" an unbootable source installation.
- GRAFT will not silently improve, optimize, debloat or modify the migrated Windows installation.

---

## 3. Definitions

| Term | Definition |
|---|---|
| Source disk | The physical disk containing the running Windows installation. Never written to. |
| Destination disk | The physical disk that will receive the copy. Entirely erased. |
| Evidence directory | User-selected folder on a third device holding journal, manifest, hashes and report. |
| Preflight | Read-only analysis phase. Performs no writes to any block device. |
| Plan | The immutable, confirmed description of every write GRAFT will perform. |
| Segment | A contiguous byte range copied from one physical offset to another. |
| Manifest | Append-only record of completed segments with BLAKE3 digests of source ranges. |
| Gate | A mandatory acceptance checkpoint in `docs/DEFINITION-OF-DONE.md`. |
| Verdict | PASS only when verification and boot-configuration checks both succeed. |
| Typed confirmation | The operator types the destination disk serial number, not a word like "yes". |

---

## 4. Functional requirements

### 4.1 Discovery — FR-D

| ID | Requirement | Acceptance |
|---|---|---|
| FR-D-01 | Enumerate physical disks with index, model, serial, bus type, capacity, logical sector size, partition style, removable flag, read-only flag. | T-DISK-01..04 |
| FR-D-02 | Map every mounted volume to its owning physical disk and starting offset. | T-DISK-05 |
| FR-D-03 | Identify the Windows system disk from the running installation, not from drive letters. | T-DISK-06 |
| FR-D-04 | Enumerate source GPT partitions and classify each as ESP, MSR, Windows, WinRE, or other. | T-GPT-01 |
| FR-D-05 | Detect BitLocker, dynamic disks, Storage Spaces, and sector-size mismatch. | T-PRE-05..08 |
| FR-D-06 | Detect firmware mode, Secure Boot state and elevation. | T-PRE-09..11 |
| FR-D-07 | Refuse to run when any detection call fails; never substitute a default. | T-DISK-07 |

### 4.2 Planning — FR-P

| ID | Requirement | Acceptance |
|---|---|---|
| FR-P-01 | Build a plan that preserves every source partition's exact type GUID, attributes, name and byte length. | T-PLAN-01 |
| FR-P-02 | Require destination capacity at least the source's used sector extent. | T-PLAN-02 |
| FR-P-03 | Detect overlapping, unordered, or out-of-bounds source partitions and abort. | T-PLAN-03 |
| FR-P-04 | Reserve primary GPT (LBA 0..33) and backup GPT (last 33 sectors). | T-PLAN-04 |
| FR-P-05 | Emit the plan as human-readable text and machine-readable JSON, identical in content. | T-PLAN-05 |
| FR-P-06 | Assign new disk GUID and new unique partition GUIDs; never duplicate source identity. | T-PLAN-06 |
| FR-P-07 | Reject any plan whose partitions exceed the destination's last usable LBA. | T-PLAN-07 |
| FR-P-08 | Compute total bytes to write, expected duration class and free-space delta before confirmation. | T-PLAN-08 |

### 4.3 Policy — FR-C

| ID | Requirement | Acceptance |
|---|---|---|
| FR-C-01 | Evaluate the full refusal register (section 6) before any write. | T-POL-01..24 |
| FR-C-02 | Emit every applicable refusal, not the first one. | T-POL-25 |
| FR-C-03 | Treat source disk = destination disk as an unconditional refusal. | T-POL-02 |
| FR-C-04 | Refuse when destination contains a mounted volume, a page file, a hibernation file, or a system/boot flag. | T-POL-03..05 |
| FR-C-05 | Refuse when the destination serial captured at discovery differs from the serial at write time. | T-POL-26 |
| FR-C-06 | Permit warnings to be acknowledged; never permit a refusal to be overridden by a flag. | T-POL-27 |
| FR-C-07 | Document every refusal code in shipped documentation; an undocumented code is a defect. | T-POL-28 |

### 4.4 Snapshot — FR-S

| ID | Requirement | Acceptance |
|---|---|---|
| FR-S-01 | Create a VSS snapshot set covering every source partition being copied. | T-SNAP-01 |
| FR-S-02 | Refuse to continue if snapshot creation fails; never fall back to live-volume reads. | T-SNAP-02 |
| FR-S-03 | Abort if snapshot creation exceeds the configured timeout. | T-SNAP-03 |
| FR-S-04 | Release every snapshot on all exit paths, including panic and cancellation. | T-SNAP-04 |
| FR-S-05 | Detect failure of any VSS writer and refuse, naming the writer. | T-SNAP-05 |

### 4.5 Destructive write — FR-W

| ID | Requirement | Acceptance |
|---|---|---|
| FR-W-01 | Require typed confirmation of the destination serial before the first destructive call. | T-WRITE-01 |
| FR-W-02 | Require a second, distinct confirmation before invalidating destination partition signatures. | T-WRITE-02 |
| FR-W-03 | Disable Windows volume automount for the destination before writing. | T-WRITE-03 |
| FR-W-04 | Lock and dismount every destination volume; abort if any lock fails. | T-WRITE-04 |
| FR-W-05 | Write a protective MBR, primary GPT header and entry array, partition payloads, then backup GPT. | T-WRITE-05 |
| FR-W-06 | Write only within confirmed plan ranges; any out-of-plan write is a fatal defect. | T-WRITE-06 |
| FR-W-07 | Flush device caches after each phase boundary and before verification. | T-WRITE-07 |
| FR-W-08 | Never write to the source disk under any circumstance. | T-WRITE-08 |

### 4.6 Copy and verification — FR-V

| ID | Requirement | Acceptance |
|---|---|---|
| FR-V-01 | Hash every source segment during the copy pass with BLAKE3. | T-COPY-01 |
| FR-V-02 | Re-read the destination after flush and re-hash every segment. | T-VERIFY-01 |
| FR-V-03 | Compare per-segment digests, not a single aggregate digest. | T-VERIFY-02 |
| FR-V-04 | Report the first mismatching segment with offset, length, and both digests. | T-VERIFY-03 |
| FR-V-05 | Verify the destination GPT header CRC32 and entry-array CRC32. | T-VERIFY-04 |
| FR-V-06 | Verify destination partition table equality with the plan, field by field. | T-VERIFY-05 |
| FR-V-07 | Declare FAIL when any segment mismatches; never downgrade a mismatch to a warning. | T-VERIFY-06 |

### 4.7 Boot configuration — FR-B

| ID | Requirement | Acceptance |
|---|---|---|
| FR-B-01 | Install the Windows boot files, the BCD store and the UEFI fallback loader for the destination Windows installation on the destination ESP, using the destination ESP and destination Windows volume. No firmware variable of the running PC is written. | T-BOOT-01 |
| FR-B-02 | Verify `\EFI\Microsoft\Boot\bootmgfw.efi` exists on the destination ESP. | T-BOOT-02 |
| FR-B-03 | Verify the destination BCD store contains exactly one Windows boot entry pointing at the destination volume. | T-BOOT-03 |
| FR-B-04 | Leave the source boot configuration untouched. | T-BOOT-04 |
| FR-B-05 | Declare BOOT-CONFIG-UNVERIFIED when any boot check cannot be asserted; such a run is not a PASS. | T-BOOT-05 |

### 4.8 Interruption and resume — FR-R

| ID | Requirement | Acceptance |
|---|---|---|
| FR-R-01 | Append and fsync a journal entry before and after every phase boundary. | T-RES-01 |
| FR-R-02 | Record each completed segment in the manifest and fsync before advancing. | T-RES-02 |
| FR-R-03 | On restart, refuse to resume if the destination serial, size or model changed. | T-RES-03 |
| FR-R-04 | On restart, never trust a record for a segment whose destination range has no verification digest. | T-RES-04 |
| FR-R-05 | On restart after a partition-table phase, re-read and compare the destination GPT before continuing. | T-RES-05 |
| FR-R-06 | On any inconsistency, refuse to continue and require an explicit full re-run. | T-RES-06 |

### 4.9 Evidence and reporting — FR-E

| ID | Requirement | Acceptance |
|---|---|---|
| FR-E-01 | Create a unique run directory containing journal, manifest, plan, verdict, environment facts and log. | T-EVID-01 |
| FR-E-02 | Verdict values are exactly PASS, FAIL, ABORTED, REFUSED, or INCOMPLETE. | T-EVID-02 |
| FR-E-03 | Never write PASS without FR-V-07 and FR-B-05 satisfied. | T-EVID-03 |
| FR-E-04 | Include source and destination serials, model, capacity and sector size in the report. | T-EVID-04 |
| FR-E-05 | Report contains no user file names, no file contents, and no credentials. | T-EVID-05 |
| FR-E-06 | Evidence directory must not resolve to the source or destination disk; refuse if it does. | T-EVID-06 |

### 4.10 Interface — FR-U

| ID | Requirement | Acceptance |
|---|---|---|
| FR-U-01 | CLI provides `probe`, `plan`, `run`, `resume`, `verify`, `report`, `selfcheck`. | T-CLI-01 |
| FR-U-02 | `run` refuses without `--confirm-serial <serial>` matching a discovered destination. | T-CLI-02 |
| FR-U-03 | Exit codes: 0 PASS, 1 FAIL, 2 REFUSED, 3 ABORTED, 4 usage error. Stable and documented. | T-CLI-03 |
| FR-U-04 | GUI presents, in order: source, destination, plan, refusals, confirmation, progress, verdict. | T-GUI-01 |
| FR-U-05 | GUI confirmation requires typing the destination serial; a checkbox is insufficient. | T-GUI-02 |
| FR-U-06 | GUI never displays a success state before verification completes. | T-GUI-03 |
| FR-U-07 | GUI runs engine work off the UI thread; the window never blocks during copy. | T-GUI-04 |

---

## 5. Non-functional requirements

| ID | Requirement | Acceptance |
|---|---|---|
| NFR-01 | No byte is written to the source disk. Enforced by handle access rights and test T-WRITE-08. | T-WRITE-08 |
| NFR-02 | No network syscalls in the shipped binary. | T-SEC-01 |
| NFR-03 | No telemetry, no crash upload, no analytics. | T-SEC-02 |
| NFR-04 | Runs elevated once; does not persist a service or scheduled task. | T-SEC-03 |
| NFR-05 | Peak memory below 512 MiB regardless of disk size; streaming copy only. | T-PERF-01 |
| NFR-06 | Sustains at least 80 percent of the destination disk's sequential write throughput on hardware from T-HW-01..06. | T-PERF-02 |
| NFR-07 | Cancellation is honoured within 2 seconds during a copy pass. | T-PERF-03 |
| NFR-08 | Binary is code-signed in release; checksums published per artifact. | T-REL-01 |
| NFR-09 | Source contains zero code comments, as required by the project owner. | T-STYLE-01 |
| NFR-10 | Every public function that can write to a device is `unsafe`-audited and listed in `docs/SAFETY.md`. | T-STYLE-02 |
| NFR-11 | All dependencies are MIT, Apache-2.0, BSD, ISC, Zlib or Unlicense, or a per-crate exception recorded in `deny.toml` for another permissive license. No GPL, AGPL, SSPL, or source-available licenses. | T-REL-02 |
| NFR-12 | Builds reproducibly from a clean checkout on the documented environment. | T-REL-03 |

---

## 6. Refusal register

Every code below must be reachable by a test. Codes are permanent; never renumbered.

| Code | Severity | Trigger |
|---|---|---|
| R01 | refusal | Destination disk is identical to source disk |
| R02 | refusal | Destination contains a mounted volume |
| R03 | refusal | Destination hosts a page file or hibernation file |
| R04 | refusal | Destination carries a system or boot flag |
| R05 | refusal | Destination capacity below required extent |
| R06 | refusal | Source lacks an EFI System Partition |
| R07 | refusal | Source is MBR/BIOS boot |
| R08 | refusal | Source volume is BitLocker-encrypted |
| R09 | refusal | Source or destination is a dynamic disk or Storage Spaces member |
| R10 | refusal | Source or destination sector size unsupported |
| R11 | refusal | Process is not elevated |
| R12 | refusal | Windows version unsupported |
| R13 | refusal | Firmware is not UEFI |
| R14 | refusal | Windows partitions span multiple physical disks |
| R15 | refusal | Source partition table is inconsistent |
| R16 | refusal | Destination is read-only |
| R17 | refusal | Evidence directory resolves to source or destination disk |
| R18 | refusal | Destination serial changed since discovery, or the destination reports none |
| R19 | refusal | Another GRAFT instance holds the run lock |
| R20 | refusal | Source filesystem is not NTFS |
| W01 | warning | Destination is removable or external |
| W02 | warning | Secure Boot is disabled |
| W03 | warning | Destination has no prior partition table |
| W04 | warning | Source used space exceeds 80 percent of the Windows partition |
| W05 | warning | Source disk reports a non-zero SMART health flag |
| W06 | warning | Destination is larger than the source; the remainder stays unallocated |
| W07 | warning | Source is running from a virtual machine |
| W08 | warning | Destination and source bus types differ |
| W09 | warning | Source installation is newer than the validated build range |

---

## 7. Data model

| Entity | Fields |
|---|---|
| DiskFacts | index, model, serial, bus, capacity_bytes, sector_size, partition_style, removable, read_only, dynamic, storage_spaces, system_flag, boot_flag, volumes |
| VolumeFacts | guid_path, mount_point, label, fs, encrypted, page_file, hibernation_file, disk_index, offset_bytes, len_bytes |
| SourceFacts | disk, windows_build, firmware, secure_boot, elevated, partitions, multi_disk |
| SourcePartition | index, kind, type_guid, unique_guid, first_lba, last_lba, attributes, name, fs |
| Request | source_index, destination_index, destination_serial, evidence_dir, mode |
| LayoutPlan | target_partitions, disk_guid, required_extent_bytes, trailing_free_bytes |
| TargetPartition | source_index, kind, type_guid, new_unique_guid, first_lba, last_lba, action |
| Decision | findings, allowed |
| Finding | code, severity, title, detail |
| Segment | partition, src_offset, dst_offset, len |
| SegmentRecord | partition, offset, len, digest |
| JournalEntry | seq, phase, event, detail |
| Verdict | kind, segments_verified, segments_failed, first_mismatch, boot_checks, timings |

---

## 8. Module map

| Crate | Responsibility | Compiles cross-platform |
|---|---|---|
| graft-core | GPT/MBR parsing and encoding, layout planning, policy, journal, manifest, progress, formatting. Pure, no I/O device access. | Yes |
| graft-engine | Phase orchestration, block copy and verify, mock devices, evidence writing, resume logic. | Yes |
| graft-winf | Win32 bindings: disk enumeration, raw device I/O, volume lock/dismount, privileges, snapshot provider. | No, Windows only |
| graft-cli | Command surface, exit codes, report printing. | Yes |
| graft-gui | egui desktop interface. A workspace member left out of the default build. | No |

Dependency direction is strictly one-way: cli and gui depend on engine and core; engine depends on core; core depends on nothing but BLAKE3.

---

## 9. Specification change control

Any change to section 4, 5 or 6 requires a version bump of this document and a corresponding
test case. A gate may not be closed by adding new requirements; only by satisfying the frozen
ones.
