# GRAFT — Known Limits

Document ID: GRAFT-LIMITS
Version: 1.0.0-draft

This file ships inside every release artifact. It exists so that no operator can claim they were
not told.

---

## 1. What GRAFT claims

On a supported configuration, GRAFT copies an installed Windows 11 system to a second physical
disk so that the destination boots with the source physically removed.

That is the whole claim. It is a narrow, testable, useful claim.

## 2. What GRAFT does not claim

| Not claimed | Why |
|---|---|
| "Clone any Windows to any drive" | Sector size, capacity, encryption and firmware all constrain it |
| "Works on every machine" | Only the hardware matrix in G11 is qualified |
| "Faster than reinstalling" | Often false on a slow destination disk |
| "Removes the need for a backup" | It does the opposite |
| "Makes Windows portable between computers" | Driver and activation semantics forbid it |
| "Recovers data from a failing disk" | GRAFT refuses to read a failing disk |
| "Safe to run without a backup" | No migration tool is safe without a backup |

## 3. Capacity

- The destination must be at least as large as the source's last used byte.
- 1.0 never shrinks. A smaller destination is refused with R05.
- 1.0 never grows the Windows partition. A larger destination leaves the remainder unallocated
  and reports W06. The operator can extend the volume afterwards from Windows Disk Management.
- The last 33 sectors of the destination are reserved for the backup GPT and are never allocated
  to a partition.

## 4. Sector size

- Source and destination must present the same logical sector size.
- 512 to 4096 migration is refused with R10, even though a translation layer is conceivable. It
  is not implemented, therefore it is refused.
- 4Kn destinations are refused.

## 5. Encryption

- BitLocker-protected sources are refused with R08.
- Device encryption is BitLocker; it is refused.
- EFS-encrypted files inside an otherwise unencrypted volume are copied as bytes and remain
  readable, because EFS keys live in the user profile and the profile is copied.

## 6. Firmware and boot

- UEFI with GPT only. BIOS/MBR is refused with R13/R07.
- Secure Boot may be on or off. Secure Boot off produces warning W02.
- The destination receives the Windows boot files, a BCD store naming the destination volume, and the UEFI fallback loader `\EFI\Boot\bootx64.efi`. The store copied with the source EFI system partition is discarded and rebuilt, so boot settings changed on the source with `bcdedit`, such as test signing or a custom entry, are not carried over. No firmware variable of the running PC is written, so the PC's boot order does not change. To start the destination, pick its disk in the firmware boot menu. The source boot configuration is not modified.
- Creating the destination boot files makes Windows rewrite its own boot store file on the source disk: the sequence number goes up by one, no setting changes. GRAFT compares the settings, not the bytes of that file (SWARM-PLAN D-26). No GRAFT code writes to the source disk.
- Dual-boot systems with a third-party boot manager are unsupported.
- Windows installed on a disk GPT with a non-standard boot layout may fail verification; that is
  reported as INCOMPLETE, not PASS.
- `graft verify` does not re-read the EFI system partition or the Windows partition, which change
  when the copy is set up to boot. It ends "partly checked" with exit code 3, never "all checks hold",
  for a normal run.
- Windows can write to a hidden partition on the new disk while the boot files are installed. The
  run compares it with the source before that. `graft verify` names such a partition as different and
  not checked, and does not count it as a failure.

## 7. Hardware

- Migration within the same machine is supported.
- Migration between different machines is not supported and not tested. Windows will likely fail
  to boot, or will boot and then deactivate.
- Windows will not run permanently from external USB storage. GRAFT does not attempt to make it.
- Storage controllers must be supported by the Windows installation being copied. If the
  destination sits behind a controller whose driver is absent from the image, the destination will
  not boot. GRAFT cannot detect this reliably.

## 8. Activation

A migration to a new disk normally preserves activation because the hardware identity is
unchanged. If the migration is combined with a motherboard change, activation is a licensing
matter that GRAFT does not influence and does not address.

## 9. Performance expectations

- GRAFT is bound by the slower of the two disks.
- A 512 GB NVMe to a 1 TB NVMe migration is typically limited by reading the source.
- A 256 GB SSD to a 1 TB spinning disk migration can take several hours. That is physics, not a
  bug.
- Verification requires reading back everything written. Budget for a run to take roughly twice
  the copy time if the destination is the bottleneck.

## 10. Interruption

- Copy, flush, verify and report phases are resumable.
- A volume on the source disk with no drive letter and no folder mount point is read directly, not from the snapshot. Graft locks it for the length of the copy, so it is flushed and cannot change. The EFI partition, and any such volume that a program has open, is read as it stands: a change to it during the copy goes unnoticed.
- Partition-table, snapshot, lock and boot-configuration phases are not resumable by design. An
  interruption in those phases requires a full re-run, with one exception: when the copy had already
  verified, `graft repair-boot` runs the boot step again. Its `PASS` rests on that recorded verify. The
  copy is not read again, so anything written to it since, by booting or mounting it, goes unnoticed.
- Automatic mounting of new volumes is switched off while the destination is written, after the source snapshot is taken. If Graft is killed, the next Graft run given the same evidence folder or journal turns it back on, or run `mountvol /E` from an administrator prompt. Until then the source keeps it off and a later copy inherits that.
- The recovery environment is registered for the copy only when the source has it enabled.
- Partitions that were copied keep their drive letters on the copy. A drive that stays in the PC and is not copied keeps its own.
- Run evidence needs a third local drive. A network share is not accepted.
- After a reboot or a reconnect, Windows may give a half-copied destination volume a drive letter, and `resume` then refuses. Remove that letter (Disk Management, or `mountvol E:\ /D`) and run the same `resume` again. `repair-boot` refuses for the same reason.
- A read or write that fails with an input or output error is tried three times, half a second apart, and each retry is listed in `retries.tsv` in the run folder. The run says how many there were, on screen and in its log, and the verdict is unchanged; a disk that needs retries may be failing. `graft verify` and the checks before a resume try once.
- A run that was killed, or cut off by a power failure, leaves `run.lock` in the evidence folder. The next `run`, `resume` or `repair-boot` takes it over after its confirmations and says so. A lock file that cannot be read still refuses; delete it once no Graft is running.
- A resume is refused if the source serial or model differs from the one the run read, if the destination identity changed, the journal is inconsistent, or a
  recorded segment lacks a verification digest.

The boot step gives the destination ESP and Windows volume temporary drive letters and removes them on every exit path. A process that is killed removes nothing, the letters stay until they are removed by hand or the destination disk is unplugged.

## 11. Things GRAFT will never do

- Write to the source disk.
- Change the migrated Windows installation beyond what it needs to start and to keep its drive letters: its boot store, its `ReAgent.xml` and its `MountedDevices` drive letter table.
- Contact a network.
- Collect telemetry.
- Install a service, driver or scheduled task.
- Report success without per-segment verification and a boot-configuration check.
- Convert a failed verification into a warning.

## 12. Untested combinations

The following are untested. Untested is not the same as unsupported, but it is not the same as
supported either, and it must not be presented as supported.

- Windows installations with a non-default recovery partition arrangement.
- Machines with more than four physical disks.
- Destinations in hardware RAID volumes presented as a single disk.
- Systems with Intel Rapid Storage or equivalent controller-level remapping.
- Machines with unusual firmware that stores boot variables in vendor-specific ways.
- Installations with Windows Subsystem for Android, Hyper-V guests, or nested virtualisation
  enabled in ways that change on-disk layout.

## 13. Duration of support

1.0 supports the Windows builds listed in the validated range. Windows updates change boot
configuration internals. A build outside that range produces W09 and is not certified.

## 14. Final statement

GRAFT is a migration tool. It is not a backup, not a recovery tool, not a partition manager and
not a warranty. Take a full image of the source disk before running it, keep that image on a
third device, and verify the image before you start.
