# GRAFT — Refusal Register

Document ID: GRAFT-REFUSALS
Version: 1.0.0-draft

Every code here is enforced in code and covered by a test. An undocumented code is a build
failure. A code that cannot be reached by a test is a fabrication.

Refusals are absolute. There is no flag, environment variable, configuration key or command-line
override that converts a refusal into a proceed.

---

## Refusals

| Code | Title | Trigger | What the operator must do | Test |
|---|---|---|---|---|
| R01 | Same disk selected | Source and destination resolve to the same physical disk | Choose a different physical disk | T-POL-02 |
| R02 | Destination is in use | Destination holds a mounted volume | Dismount or remove the volume | T-POL-03 |
| R03 | Destination hosts system paging | Destination holds `pagefile.sys` or `hiberfil.sys` | Move paging to another disk, then retry | T-POL-04, T-POL-05 |
| R04 | Destination is an active system disk | Destination carries a system or boot flag | Detach the disk or choose another | T-POL-06 |
| R05 | Destination too small | Destination capacity below the source's last used byte | Use a disk at least as large as the source | T-POL-07 |
| R06 | No EFI System Partition | Source partition table contains no ESP | Unsupported installation | T-POL-08 |
| R07 | Legacy boot | Source uses MBR and BIOS firmware | Unsupported on 1.0; see LIMITS | T-POL-09 |
| R08 | Encrypted source | Source volume is BitLocker-protected | Turn BitLocker or device encryption off and let decryption finish (suspending is not enough), or wait for 2.0 | T-POL-10 |
| R09 | Non-basic disk | Source or destination is dynamic, a Storage Spaces member, or LDM | Unsupported installation; for a destination, pick another disk, or remove it from its pool or dynamic set first | T-POL-11, T-POL-12 |
| R10 | Sector size mismatch | Source or destination sector size not a supported pairing | Use matching sector sizes | T-POL-13, T-PRE-08 |
| R11 | Not elevated | Process lacks Administrator | Run elevated | T-POL-14 |
| R12 | Windows too old | Build older than the validated minimum | Unsupported on 1.0; see W09 for newer builds | T-POL-15 |
| R13 | Not UEFI | Firmware reports BIOS/CSM | Unsupported on 1.0 | T-POL-16, T-PRE-09 |
| R14 | Windows spans disks | System partitions exist on more than one physical disk | Unsupported configuration | T-POL-17 |
| R15 | Source table inconsistent | Overlapping, unordered or out-of-bounds partitions | Inspect the source disk; do not proceed | T-POL-18 |
| R16 | Destination read-only | Destination reports read-only | Clear the write-protect | T-POL-19 |
| R17 | Evidence on a target disk | Evidence directory is not under a mount point of a local disk, or that disk is the source or the destination; network, mapped and substituted paths are refused | Choose a folder on a third local drive, by its own drive letter | T-POL-20 |
| R18 | Destination identity changed | Destination serial differs from the serial captured at discovery, is empty, or is also reported by another disk | Re-plan from scratch; unplug the disk that shares the serial | T-POL-21, T-POL-26 |
| R19 | Another run active | A live lock is held by another instance | Wait. A lock left by a process that is gone is taken over once the confirmations pass | T-POL-22 |
| R20 | Source not NTFS | A Windows partition, or any other mounted volume on the source disk except the ESP, reports a non-NTFS filesystem | Unsupported installation, or remove the drive letter from that volume | T-POL-23 |

## Warnings

Warnings are acknowledgable. Acknowledgement is recorded in the evidence bundle with the
operator's typed serial, so the decision is attributable.

| Code | Title | Trigger | Test |
|---|---|---|---|
| W01 | Removable destination | Destination is external or USB | T-POL-29 |
| W02 | Secure Boot disabled | Firmware reports Secure Boot off | T-POL-30 |
| W03 | Destination has no partition table | Destination is uninitialised | T-POL-31 |
| W04 | Source nearly full | Used space above 80 percent of the Windows partition | T-POL-33 |
| W05 | Source disk health flag | Source reports a non-zero SMART flag | T-POL-34 |
| W06 | Destination larger than needed | Free space will remain unallocated | T-POL-31 |
| W07 | Virtual machine source | Source is a VM guest | T-POL-35 |
| W08 | Bus type differs | Source and destination bus types differ | T-POL-36 |
| W09 | Untested Windows build | Build newer than the validated range | T-POL-37 |

## Unknown disk state

When any detection call fails, GRAFT refuses. It never substitutes a default value for a device
fact. A default is a guess, and a guess at this layer destroys data.

The refusal in that case is a detection error, not a register code, and it surfaces as
`REFUSED` with the failing call named in the report.

## Exit codes

| Code | Verdict |
|---|---|
| 0 | PASS |
| 1 | FAIL |
| 2 | REFUSED |
| 3 | ABORTED or INCOMPLETE |
| 4 | Usage error |

No exit code means "probably fine".
