# GRAFT — Definition of Done

Document ID: GRAFT-DOD
Version: 1.0.0-draft

A gate is closed only when every checkbox under it is checked, the named evidence artifacts
exist in `evidence/`, and a second reviewer has signed the gate. Gates marked **NON-WAIVABLE**
cannot be closed by reasoning, by proxy evidence, by a virtual machine, or by an agent.
They require physical hardware.

No release exists until G14 is signed. A partially closed project is not a beta; it is an
unreleased project.

---

## Status legend

| Mark | Meaning |
|---|---|
| `[ ]` | Not done |
| `[~]` | Implemented, not verified |
| `[x]` | Done with evidence on file |
| — | Not applicable to this gate |

---

## G0 — Repository, licensing, provenance

Evidence: `evidence/G0/`

- [ ] Repository builds from a clean clone with the documented command and no warnings
- [ ] `LICENSE` contains MIT text, unmodified except for the copyright line
- [ ] Every dependency's license is MIT, Apache-2.0, BSD, ISC, Zlib, or Unlicense
- [ ] `cargo deny check licenses` passes with `deny.toml` committed
- [ ] `cargo metadata` dependency tree recorded in `evidence/G0/dependency-tree.json`
- [ ] `THIRD-PARTY.md` lists every direct dependency, its version, and its license
- [ ] Source tree contains zero code comments; verified by the style test, not by inspection
- [ ] `README.md` states what works, what does not, and where the verdict authority lives
- [ ] No binary blobs, no fonts, no icons lacking a recorded license

## G1 — Core library correctness

Evidence: `evidence/G1/`

- [ ] GPT header parse and encode round-trip on 512, 4096 byte sectors
- [ ] GPT CRC32 validated against reference values produced by an independent implementation
- [ ] Corrupt CRC, bad signature, bad header size, revision mismatch, truncated buffer all rejected
- [ ] Partition entry array parse and encode round-trip, including UTF-16 partition names
- [ ] GUID string formatting matches Windows `diskpart` output for the same bytes
- [ ] MBR parse, protective MBR generation, extended-partition detection tested
- [ ] Alignment helpers tested at boundaries and with non-power-of-two inputs
- [ ] Layout planner tested against 24 recorded real-world partition tables
- [ ] `cargo test -p graft-core` passes, `cargo clippy -p graft-core -- -D warnings` passes

## G2 — Policy completeness

Evidence: `evidence/G2/`

- [ ] Each of R01–R20 has at least one test that produces exactly that code
- [ ] Each of W01–W09 has at least one test that produces exactly that warning
- [ ] Multiple simultaneous refusals are all reported, not truncated to the first
- [ ] No parameter, flag, environment variable or config file can suppress a refusal
- [ ] Refusal codes in code, documentation and website match exactly (automated parity check)
- [ ] Undocumented refusal code fails the build

## G3 — Windows disk enumeration

Evidence: `evidence/G3/`

- [ ] Physical disk index, model, serial, bus type, capacity, sector size read correctly on 3 machines
- [ ] Volume-to-disk mapping correct for systems with 1, 2, 3 and 5 disks
- [ ] Cluster-size 4Kn destination reported as 4096 and refused by R10
- [ ] Read-only disk reported correctly
- [ ] Removable disk reported correctly
- [ ] Enumeration failure produces an error, never a guessed value
- [ ] Enumeration leaves no open handles after completion

## G4 — Raw device I/O

Evidence: `evidence/G4/`

- [ ] Read and write at 512-aligned and 4096-aligned ranges on both sector sizes
- [ ] Unaligned request rejected before reaching the device
- [ ] Write beyond device extent rejected with a specific error, device unchanged
- [ ] Short write detected and retried or failed, never ignored
- [ ] Flush confirmed by re-reading before verification
- [ ] Device removed mid-write produces ABORTED, not panic
- [ ] Exclusive access enforced; concurrent raw handle open fails cleanly

## G5 — Snapshot

Evidence: `evidence/G5/`

- [ ] Snapshot created for a volume hosting the running Windows installation
- [ ] Bytes read through the snapshot are consistent under concurrent writes (test with a writer process)
- [ ] Snapshot timeout path produces a refusal, not a live read
- [ ] VSS writer failure detected and reported
- [ ] Snapshot released on success, on failure, on cancellation and on panic
- [ ] No snapshot remains in the system after any run, verified by `vssadmin list shadows`

## G6 — Partition table construction

Evidence: `evidence/G6/`

- [ ] Protective MBR written and parseable
- [ ] Primary GPT header and 128-entry array written with correct CRC32
- [ ] Backup GPT written at the final usable LBA with `backup_lba` pointing at LBA 1
- [ ] Requirement that the backup header's `current_lba` points at itself
- [ ] Destination table byte-compared to plan field by field
- [ ] Deliberately corrupt the primary header: Windows disk manager must still recover from backup
- [ ] Deliberately corrupt the backup header: recovery path documented and tested
- [ ] Stale GPT remnants beyond the new table are erased

## G7 — Data copy and verification

Evidence: `evidence/G7/`

- [ ] Every source segment hashed during copy
- [ ] Every destination segment re-read and hashed after flush
- [ ] Digest mismatch forces FAIL with offset, length and both digests recorded
- [ ] Injected single-bit corruption is always caught
- [ ] 40 GB, 120 GB and 300 GB datasets complete without mismatch
- [ ] NTFS metadata fidelity: ACLs, ADS, junctions, symlinks, hardlinks, sparse, compressed, EFS
- [ ] A file tree manifest captured before and after migration compares equal (`robocopy /L` plus ACL dump)
- [ ] Verification re-reads from the device, not from cache

## G8 — Boot configuration

Evidence: `evidence/G8/`

- [ ] Destination ESP receives `\EFI\Microsoft\Boot\bootmgfw.efi`
- [ ] Destination BCD contains one Windows entry referencing the destination volume
- [ ] Destination BCD device elements reference the destination disk GUID and partition GUID
- [ ] Source BCD unchanged, byte-compared before and after
- [ ] Boot configuration failure yields BOOT-CONFIG-UNVERIFIED, never PASS
- [ ] Recovery environment on the destination reachable from the advanced boot menu

## G9 — Crash safety and resume

Evidence: `evidence/G9/`

- [ ] Journal entry fsynced before and after every phase boundary
- [ ] Process kill at every phase boundary leaves a resumable or explicitly unsafe state
- [ ] Power loss simulated by hard reset during copy: restart refuses unsafe resume
- [ ] Resume after tampered manifest refused
- [ ] Interrupted write detected: segment not recorded as complete
- [ ] Run lock prevents a second instance; stale lock detected by process identity, not by timestamp alone
- [ ] Every abort path leaves the destination in a state that is either fully present or explicitly marked destroyed

## G10 — Interface

Evidence: `evidence/G10/`

- [ ] CLI `probe`, `plan`, `run`, `resume`, `verify`, `report`, `selfcheck` implemented
- [ ] Exit codes 0/1/2/3/4 stable and documented
- [ ] `run` without a matching `--confirm-serial` does nothing
- [ ] GUI shows source, destination, plan, refusals, typed confirmation, progress, verdict, in that order
- [ ] GUI cancellation honoured within 2 seconds
- [ ] GUI displays no success state before verification completes
- [ ] GUI remains responsive during a 300 GB copy
- [ ] Interface text is unambiguous about destruction and never uses the word "safe" for an unverified run

## G11 — Physical hardware matrix

Evidence: `evidence/G11/` **NON-WAIVABLE**

Each row must be executed on real hardware. A VM cannot satisfy any row.

| Row | Source | Destination | Firmware |
|---|---|---|---|
| T-HW-01 | 512 GB NVMe | 1 TB NVMe | UEFI, Secure Boot on |
| T-HW-02 | 512 GB NVMe | 1 TB SATA SSD | UEFI, Secure Boot on |
| T-HW-03 | 1 TB SATA SSD | 2 TB NVMe | UEFI, Secure Boot off |
| T-HW-04 | 256 GB SATA SSD | 1 TB SATA HDD | UEFI, Secure Boot on |
| T-HW-05 | 512 GB NVMe | equal-size 512 GB NVMe | UEFI, Secure Boot on |
| T-HW-06 | 256 GB NVMe | 4 TB NVMe | UEFI, Secure Boot on |
| T-HW-07 | 1 TB SATA SSD | destination in USB enclosure | UEFI |
| T-HW-08 | source with 4Kn destination | any | UEFI, must refuse |

- [ ] Every row executed
- [ ] Row 01–06 end in PASS with the source disk physically removed at boot
- [ ] Row 07 ends in a warning acknowledgement and a documented result
- [ ] Row 08 ends in refusal R10 with no write performed
- [ ] At least two different motherboard vendors among rows 01, 02, 03
- [ ] At least one machine with TPM 2.0 and one without
- [ ] Each row's evidence includes serials, models, timings, verdict and boot photograph

## G12 — Destructive failure drills

Evidence: `evidence/G12/` **NON-WAIVABLE**

- [ ] Destination unplugged mid-copy: ABORTED, no false PASS, source intact
- [ ] Power cut mid-copy: on restart, unsafe resume refused
- [ ] Destination unplugged during partition-table write: state detected as destroyed, not resumed
- [ ] Cancellation during copy: ABORTED with destination clearly marked incomplete
- [ ] Disk full on evidence drive: run refuses to start, no write performed
- [ ] Failing source disk with reallocated sectors: refuses or aborts without producing FAIL-PASS confusion
- [ ] Deliberately wrong typed serial: nothing happens
- [ ] Deliberately wrong destination index at run time: serial check refuses
- [ ] Source disk left byte-identical after every drill, proven by pre/post digest of source partition table

## G13 — Independent boot verification

Evidence: `evidence/G13/` **NON-WAIVABLE**

This is the only gate that proves the product exists.

- [ ] Machine powered off
- [ ] Source disk physically disconnected
- [ ] Machine boots from destination disk
- [ ] Windows reaches desktop
- [ ] All installed applications launch
- [ ] User profile intact, files open, permissions honoured
- [ ] Windows Update functions
- [ ] Recovery environment reachable
- [ ] No driver reinstall required
- [ ] Shutdown and restart cycle performed three times
- [ ] Photograph or screen recording of the disconnected-source boot on file

## G14 — Release

Evidence: `evidence/G14/`

- [ ] G0–G13 all signed
- [ ] Version tagged, changelog written
- [ ] Binary code-signed with a timestamped certificate
- [ ] SHA-256 checksums published for every artifact
- [ ] `docs/LIMITS.md` shipped inside the artifact
- [ ] `docs/STATUS.md` reflects the released state exactly
- [ ] Reproducible build verified from a clean machine
- [ ] Refusal register published in the release notes
- [ ] No claim of "any drive" or "any computer" anywhere in shipped text
- [ ] Website states that gates are externally verifiable and links the evidence policy

---

## Signature block

| Gate | Reviewed by | Date | Evidence path | Verdict |
|---|---|---|---|---|
| G0 | | | | |
| G1 | | | | |
| G2 | | | | |
| G3 | | | | |
| G4 | | | | |
| G5 | | | | |
| G6 | | | | |
| G7 | | | | |
| G8 | | | | |
| G9 | | | | |
| G10 | | | | |
| G11 | | | | |
| G12 | | | | |
| G13 | | | | |
| G14 | | | | |
