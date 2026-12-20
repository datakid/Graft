# GRAFT — Test Plan

Document ID: GRAFT-TESTPLAN
Version: 1.0.0-draft

Every test identifier referenced by `docs/SPEC.md` appears here exactly once, with a procedure
and an expected result. A test with no procedure is not a test. A test that cannot fail is not
a test.

Test identifiers are permanent. Never renumber. Never delete; mark superseded.

## Test classes

| Prefix | Class | Runnable without hardware | Runnable without Windows |
|---|---|---|---|
| T-GPT | Pure unit and round-trip | Yes | Yes |
| T-PLAN | Pure unit | Yes | Yes |
| T-POL | Pure unit | Yes | Yes |
| T-RES | Unit plus engine integration with mock devices | Yes | Yes |
| T-COPY | Engine integration with mock devices | Yes | Yes |
| T-VERIFY | Engine integration with mock devices | Yes | Yes |
| T-EVID | Engine integration with mock devices | Yes | Yes |
| T-CLI | Process-level, mock backend | Yes | Yes |
| T-STYLE | Repository lint | Yes | Yes |
| T-REL | Packaging | No | No |
| T-DISK | Live Windows enumeration | No | No |
| T-PRE | Live preflight | No | No |
| T-SNAP | Live VSS | No | No |
| T-WRITE | Live raw device writes | No | No |
| T-BOOT | Live boot configuration | No | No |
| T-HW | Physical migration | No | No |
| T-PERF | Measurement | No | No |
| T-SEC | Binary inspection | No | No |

---

## T-GPT — Partition table encoding

### T-GPT-01 GPT header round-trip, 512

Procedure: build a header with known values, sector size 512, encode, parse it back, compare all fields.
Expected: byte-identical re-encode, all fields equal, CRC32 matches the independent checker value in `tests/data/gpt512_header.hex`.

### T-GPT-02 GPT header round-trip, 4096

Procedure: same as T-GPT-01 with sector size 4096 and `header_size` 92.
Expected: identical behaviour; encoded buffer is 4096 bytes with zero padding beyond 92.

### T-GPT-03 CRC rejects corruption

Procedure: encode a header, flip one bit in each of the 92 header bytes in turn, parse.
Expected: 92 parse attempts, 92 `Err(HeaderCrc)`. Zero accepts.

### T-GPT-04 Signature rejection

Procedure: replace bytes 0..8 with `"NOT GPT "`.
Expected: `Err(BadSignature)`.

### T-GPT-05 Revision rejection

Procedure: set revision to 0x00020000.
Expected: `Err(UnsupportedRevision)`.

### T-GPT-06 Header size bounds

Procedure: header_size values 91, 92, 93, 512, 513, 0.
Expected: 91 and 0 rejected, 92 and 93 and 512 accepted, 513 rejected for sector size 512.

### T-GPT-07 Truncated buffer

Procedure: pass 0, 1, 8, 91 byte buffers.
Expected: `Err(TooShort)` for all, no panic.

### T-GPT-08 Entry array round-trip

Procedure: build 128 entries with type GUIDs, attribute bits, asymmetric UTF-16 names (ASCII, CJK, emoji-free BMP, empty), encode, parse.
Expected: exact equality including name strings and trailing zero padding.

### T-GPT-09 Entry name truncation

Procedure: attempt a name at 35 UTF-16 units and at 36.
Expected: 36 units rejected with `Err(NameTooLong)`; 35 accepted and round-trips.

### T-GPT-10 Entry array CRC

Procedure: parse an entry array, corrupt one byte, re-parse via the header-validated reader.
Expected: `Err(EntriesCrc)`.

### T-GPT-11 GUID wire order

Procedure: take the canonical GUID `C12A7328-F81F-11D2-BA4B-00A0C93EC93B` and compare wire bytes with the documented mixed-endian layout.
Expected: bytes `28 73 2A C1 1F F8 D2 11 BA 4B 00 A0 C9 3E C9 3B`.

### T-GPT-12 GUID text parity

Procedure: format 50 known GUIDs and compare against captured `diskpart` output for the same partitions on a Windows machine.
Expected: exact string match with Windows' braces-and-uppercase form.

### T-GPT-13 GPT usability bounds

Procedure: parse headers where `first_usable_lba` > `last_usable_lba`, and where `last_usable_lba` exceeds the device extent.
Expected: `Err(InvalidBounds)` for both.

### T-GPT-14 Backup header relationship

Procedure: construct a valid primary and backup pair; verify `backup.current_lba == device_sectors - 1` and `backup.backup_lba == 1`.
Expected: both assertions hold; mismatch produces `Err(BackupMismatch)`.

### T-GPT-15 Protective MBR generation

Procedure: generate a protective MBR for a 4 TB device.
Expected: byte 0x1BE type 0xEE, size field 0xFFFFFFFF, signature 0x55AA, boot indicator 0x00.

---

## T-PLAN — Layout planning

Each T-PLAN-* fixture lives in `crates/graft-core/tests/data/layouts/` as a captured partition table.

| ID | Fixture | Expectation |
|---|---|---|
| T-PLAN-01 | `win11-512gb-esp-msr-c-re` | 4 partitions, original type GUIDs, attributes and names preserved verbatim |
| T-PLAN-02 | destination 1 GB smaller than used extent | `Err(InsufficientCapacity)` |
| T-PLAN-03 | `overlap-two-partitions` | `Err(PartitionsOverlap)` |
| T-PLAN-04 | `win11-512gb-esp-msr-c-re` | primary GPT reserved at LBA 0..33, backup at last 33 sectors, no target partition touches either |
| T-PLAN-05 | `win11-512gb-esp-msr-c-re` | rendered text and JSON describe the same partitions, same offsets, same order |
| T-PLAN-06 | any fixture | every target `unique_guid` differs from every source `unique_guid` and from each other |
| T-PLAN-07 | partition ending at last usable LBA, destination 1 sector smaller | `Err(OutOfBounds)` |
| T-PLAN-08 | `win11-512gb-esp-msr-c-re` into 1 TB | `required_extent_bytes` equals source last used byte, `trailing_free_bytes` equals the difference |

### T-PLAN-09 Deterministic GUID derivation

Procedure: derive 10 000 GUIDs from a fixed seed; run derive twice.
Expected: identical sequences, zero collisions, version nibble 8 and variant bits correct on every value.

### T-PLAN-10 Sector size mismatch

Procedure: source 512, destination 4096.
Expected: `Err(SectorSizeMismatch)` and policy code R10.

### T-PLAN-11 Unsorted source partitions

Procedure: shuffle the partition order.
Expected: planner sorts and produces the same plan as the sorted input, or refuses with R15 if indices are inconsistent.

---

## T-POL — Policy register

One test per code. Each asserts that the code is present and that no *other* code is falsely produced.

| Test | Input delta from a known-passing baseline | Expected |
|---|---|---|
| T-POL-01 | baseline | `allowed == true`, zero refusals |
| T-POL-02 | destination index equals source index | R01 |
| T-POL-03 | destination has a mounted volume | R02 |
| T-POL-04 | destination volume reports a page file | R03 |
| T-POL-05 | destination volume reports a hibernation file | R03 |
| T-POL-06 | destination carries system flag | R04 |
| T-POL-07 | destination capacity below requirement | R05 |
| T-POL-08 | source partitions contain no ESP | R06 |
| T-POL-09 | source partition style MBR | R07 |
| T-POL-10 | source volume encrypted | R08 |
| T-POL-11 | source disk dynamic | R09 |
| T-POL-12 | source disk Storage Spaces member | R09 |
| T-POL-13 | source sector 4096, destination 512 | R10 |
| T-POL-14 | not elevated | R11 |
| T-POL-15 | windows build 19045 | R12 |
| T-POL-16 | firmware Bios | R13 |
| T-POL-17 | `multi_disk == true` | R14 |
| T-POL-18 | partitions inconsistent | R15 |
| T-POL-19 | destination read-only | R16 |
| T-POL-20 | evidence on destination | R17 |
| T-POL-21 | expected serial differs from discovered serial | R18 |
| T-POL-22 | another instance running | R19 |
| T-POL-23 | source partition fs ExFat | R20 |
| T-POL-24 | every field simultaneously invalid | all applicable refusals present |
| T-POL-25 | three independent faults | exactly three findings, no truncation |
| T-POL-26 | destination serial changed after plan | R18, and `allowed == false` |
| T-POL-27 | every refusal triggered, then every override flag set | `allowed == false` remains |
| T-POL-28 | enumerate every `Code` variant | each `as_str()` present in `REFUSALS.md` |
| T-POL-29 | removable destination | W01 only |
| T-POL-30 | secure boot off | W02 only |
| T-POL-31 | destination larger than source | W06 only |
| T-POL-32 | eight warnings simultaneous | eight findings, `allowed == true` |

---

## T-RES — Crash safety and resume

### T-RES-01 Journal ordered and fsynced

Procedure: run a mock migration with an instrumented writer that records every fsync.
Expected: for every phase, an `Enter` record is fsynced before the phase's first write and an `Exit` record after its last write.

### T-RES-02 Manifest durability

Procedure: instrument the manifest to fail `write` after N records.
Expected: at most one segment is missing from the file after restart, and no recorded segment lacks a verification digest at the point it was recorded.

### T-RES-03 Identity change on resume

Procedure: journal a run, then change the destination serial, then attempt resume.
Expected: `Err(DestinationChanged)`; zero writes performed.

### T-RES-04 Untrusted segment records

Procedure: hand-edit the manifest to add a record with a digest but no completed write.
Expected: resume re-copies that segment; it never treats it as done.

### T-RES-05 Partition phase re-read

Procedure: journal a run interrupted immediately after `PartitionTableWritten`, then corrupt the destination GPT, then resume.
Expected: `Err(DestinationTableMismatch)`; zero further writes.

### T-RES-06 Inconsistent journal

Procedure: journal with `Exit` before `Enter`, duplicate sequence numbers, unknown phase name.
Expected: `Err(JournalCorrupt)` for each.

### T-RES-07 Kill at every phase boundary

Procedure: for each of the 10 phases, run the mock migration and abort the process at that boundary using a failpoint.
Expected: 10 runs, each leaves a state classified as either resumable or explicitly unsafe, never ambiguous.

### T-RES-08 Run lock

Procedure: acquire the lock twice in the same process and from two processes.
Expected: second acquisition refused; stale lock from a dead process detectable and reclaimable; lock file contains process id and boot id.

### T-RES-09 Resume with a shrunken destination

Procedure: journal against a 1 TB destination, resume against a 500 GB device.
Expected: `Err(DestinationChanged)`.

### T-RES-10 Resume after full completion

Procedure: resume a run whose journal ends in `Done`.
Expected: no writes; verdict returns the recorded outcome.

---

## T-COPY — Copy pass

### T-COPY-01 Hash during copy

Procedure: copy a 64 MiB mock source, capture the digests the engine claimed.
Expected: every claimed digest equals BLAKE3 of the corresponding source bytes computed independently.

### T-COPY-02 Chunk boundaries

Procedure: partition 1 MiB + 1 sector, chunk size 1 MiB.
Expected: segments cover exactly the partition extent, no gap, no overlap, final segment shorter and aligned.

### T-COPY-03 Chunk alignment

Procedure: request chunk sizes 1, 511, 512, 513, 1 MiB - 1, 1 MiB.
Expected: non-sector-multiples rejected with `Err(Unaligned)`.

### T-COPY-04 Short write

Procedure: mock device accepts only 4096 of a 1 MiB write.
Expected: retried at the accepted boundary and completed, or `Err(ShortWrite)`; never silently truncated.

### T-COPY-05 Write failure

Procedure: mock device fails all writes after byte 10 MiB.
Expected: `Verdict::Aborted` with `last_completed_segment`; source digests intact.

### T-COPY-06 Cancellation latency

Procedure: cancel via the shared token mid-copy.
Expected: copy loop returns within 2 seconds of the token being set.

### T-COPY-07 Large transfer stability

Procedure: 40 GB and 120 GB mock source.
Expected: peak resident memory under 512 MiB, constant memory over the run.

### T-COPY-08 Zero-length partition

Procedure: partition with `first_lba > last_lba`.
Expected: `Err(EmptyPartition)`, no segments, no write.

---

## T-VERIFY — Verification pass

### T-VERIFY-01 Re-read after flush

Procedure: instrument the device to record read/write ordering.
Expected: every verification read occurs after a flush that follows the last write to that range.

### T-VERIFY-02 Per-segment comparison

Procedure: 1000 segments, corrupt segment 500.
Expected: exactly one mismatch reported, at segment 500, with both digests and offset.

### T-VERIFY-03 Single-bit corruption

Procedure: flip one bit in a random destination byte, 100 trials with different seeds.
Expected: 100 `Verdict::Fail`, zero false passes.

### T-VERIFY-04 GPT CRC verification on destination

Procedure: corrupt the destination entry-array CRC.
Expected: `Err(EntriesCrc)` and `Verdict::Fail`.

### T-VERIFY-05 Table equality

Procedure: change one attribute bit in the destination table after write.
Expected: `Err(TableMismatch)` naming the field and the partition index.

### T-VERIFY-06 No downgrade

Procedure: one mismatch plus a successful boot check.
Expected: `Verdict::Fail`. Not PASS, not a warning.

### T-VERIFY-07 Read-back error

Procedure: destination read fails at one range.
Expected: `Verdict::Fail` with the range recorded; never assumed good.

---

## T-SNAP / T-WRITE / T-BOOT — live Windows

Each of these requires an elevated shell on a machine with at least two physical disks, one of
which may be destroyed.

### T-SNAP-01 Snapshot creation
Procedure: start a run against a live Windows volume.
Expected: snapshot set created; reads are served from the snapshot device path, not from `C:`.

### T-SNAP-02 Snapshot failure is fatal
Procedure: force VSS failure by stopping the VSS service.
Expected: refusal, zero writes, message names VSS.

### T-SNAP-03 Snapshot timeout
Procedure: set timeout to 1 second.
Expected: refusal naming the timeout; no live read.

### T-SNAP-04 Snapshot release on every path
Procedure: run success, cancel mid-copy, and induce a panic; after each, run `vssadmin list shadows`.
Expected: no GRAFT-created shadow remains in any of the three cases.

### T-SNAP-05 Writer failure
Procedure: break the NTFS writer with a writer-specific fault injection.
Expected: refusal naming the writer.

### T-WRITE-01 Typed confirmation gate
Procedure: run without `--confirm-serial`, then with a wrong serial, then with the correct serial.
Expected: first two do nothing; only the third reaches the destructive path.

### T-WRITE-02 Second confirmation
Procedure: reach the signature-invalidation step without the second confirmation token.
Expected: refused before any write.

### T-WRITE-03 Automount disabled
Procedure: begin a run; inspect `mountvol` output during the run.
Expected: automount disabled for the duration and restored afterwards, including on abort.

### T-WRITE-04 Dismount
Procedure: hold a handle to a destination volume from another process, then run.
Expected: refused at the lock step, zero writes.

### T-WRITE-05 Write order
Procedure: instrument device writes.
Expected: protective MBR, primary header, entries, payload, backup header, in that order.

### T-WRITE-06 Out-of-plan write rejected
Procedure: request a write outside the plan ranges through the guarded writer.
Expected: `Err(OutOfPlan)` before reaching the device; device unchanged.

### T-WRITE-07 Flush
Procedure: record flush calls.
Expected: one flush before verification and one at completion, both successful.

### T-WRITE-08 Source untouched
Procedure: digest the source partition table and the first 1 GiB of each source partition before and after a full run.
Expected: identical digests. Also asserts the source handle carries no write access.

### T-BOOT-01 Boot files and fallback loader
Procedure: complete a migration, then compare `\EFI\Boot\bootx64.efi` with `\EFI\Microsoft\Boot\bootmgfw.efi` on the destination ESP, and run `bcdedit /enum firmware` before and after the migration.
Expected: both files present with equal digests, and the firmware listing identical before and after.

### T-BOOT-02 Boot loader present
Procedure: mount the destination ESP read-only; check for `\EFI\Microsoft\Boot\bootmgfw.efi`.
Expected: present, non-zero length.

### T-BOOT-03 BCD content
Procedure: `bcdedit /store <dest-esp>\EFI\Microsoft\Boot\BCD /enum all /v`.
Expected: exactly one Windows entry; its device element references the destination disk GUID and destination partition GUID.

### T-BOOT-04 Source BCD untouched
Procedure: digest source BCD before and after.
Expected: identical.

### T-BOOT-05 Unverifiable means not PASS
Procedure: revoke read access to the destination BCD before verification.
Expected: `Verdict::Incomplete` with `BOOT-CONFIG-UNVERIFIED`.

---

## T-DISK / T-PRE — enumeration and preflight

| ID | Procedure | Expected |
|---|---|---|
| T-DISK-01 | Compare enumeration against `Get-Disk` on three machines | identical index, model, serial, bus, size |
| T-DISK-02 | Compare sector size against `Get-Disk` | identical |
| T-DISK-03 | Attach a read-only disk | reported read-only |
| T-DISK-04 | Attach a USB disk | reported removable |
| T-DISK-05 | Systems with 1, 2, 3, 5 disks | every mounted volume maps to the correct disk and offset |
| T-DISK-06 | Run from `D:` on a machine where Windows is on `C:` | source identified as the disk holding the Windows directory, not drive `D:` |
| T-DISK-07 | Make a device query fail with a synthetic error | error propagated, no default substituted |
| T-PRE-05 | BitLocker-enabled volume | R08 |
| T-PRE-06 | Dynamic disk | R09 |
| T-PRE-07 | Storage Spaces pool member | R09 |
| T-PRE-08 | 4Kn destination | R10 |
| T-PRE-09 | Boot a BIOS machine | R13 |
| T-PRE-10 | Secure Boot disabled | W02 |
| T-PRE-11 | Run unelevated | R11 |

---

## T-EVID — Evidence bundle

| ID | Procedure | Expected |
|---|---|---|
| T-EVID-01 | Complete a mock run | run directory contains journal, manifest, plan.txt, plan.json, verdict.txt, environment.txt, log.txt |
| T-EVID-02 | Produce each of the five verdicts | file contains exactly one of `PASS`, `FAIL`, `ABORTED`, `REFUSED`, `INCOMPLETE` |
| T-EVID-03 | Mock a boot-check failure | verdict `INCOMPLETE`, never `PASS` |
| T-EVID-04 | Inspect environment.txt | source and destination serial, model, capacity, sector size present |
| T-EVID-05 | Run against a filesystem containing a file named with an achievement-unlocked path | report contains no user file names |
| T-EVID-06 | Point the evidence directory at the destination disk | R17, zero writes |
| T-EVID-07 | Evidence directory read-only | run refuses before destructive phase |
| T-EVID-08 | Concurrent runs | two run directories, no shared file, no interleaved journal |

---

## T-CLI / T-GUI

| ID | Procedure | Expected |
|---|---|---|
| T-CLI-01 | Run each of `probe`, `plan`, `run`, `resume`, `verify`, `report`, `selfcheck` | each executes, each documented in help |
| T-CLI-02 | `run` with no serial and with wrong serial | exit 4 and exit 2, no write |
| T-CLI-03 | Trigger each verdict | exit codes 0/1/2/3 and usage 4 |
| T-GUI-01 | Full run on mock backend | screens appear in documented order |
| T-GUI-02 | Confirmation screen | typing required; a click alone does not advance |
| T-GUI-03 | Mock a failing verification | no success screen at any point |
| T-GUI-04 | 300 GB mock copy | UI thread responsive, frame time under 100 ms, measured |

---

## T-STYLE / T-SEC / T-REL / T-PERF

| ID | Procedure | Expected |
|---|---|---|
| T-STYLE-01 | Scan all `.rs` for `//` and `/*` outside string literals | zero matches |
| T-STYLE-02 | Grep every device-writing call site | each appears in `docs/SAFETY.md` unsafe inventory |
| T-SEC-01 | Inspect the release binary's imported functions | no `ws2_32`, no `wininet`, no `WinHttp` |
| T-SEC-02 | Network monitor during a full mock run | zero outbound connections |
| T-SEC-03 | Inspect installed services, scheduled tasks, autoruns | no GRAFT entry |
| T-REL-01 | Inspect the signature of a release artifact | valid, timestamped |
| T-REL-02 | `cargo deny check licenses` | pass, no copyleft |
| T-REL-03 | Build twice from clean in two directories | identical SHA-256 |
| T-PERF-01 | 120 GB mock run, measure peak RSS | under 512 MiB |
| T-PERF-02 | T-HW-01 and T-HW-02, measure sustained write | at least 80 percent of `diskspd` baseline |
| T-PERF-03 | Cancel mid-copy | under 2 seconds |

---

## T-HW / T-SEC hardware rows

Defined in `docs/DEFINITION-OF-DONE.md` G11. Each row records: machine model, firmware version,
source and destination model and serial, source used bytes, wall-clock duration, expected MB/s,
verdict, whether the source was physically removed, and a photograph of the boot.

---

## Test data policy

- Fixtures are captured real partition tables with identifiers scrubbed.
- No fixture contains a real serial number.
- Corrupt fixtures are described in a sibling `.txt` stating exactly what was corrupted.
- A fixture added for a bug must cite the issue in the file name, not in comments.
