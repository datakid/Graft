# GRAFT — Windows Device Layer Contract

Document ID: GRAFT-WINF-CONTRACT
Version: 1.0.0

This is the interface a Windows implementation must satisfy. It is a specification, not code.
Nothing here has been implemented in this repository, and nothing here may be presented as
implemented.

---

## 1. Why the contract exists

`graft-engine` performs every device operation through the `BlockDevice` trait. That trait is
small on purpose. A Windows implementation is one struct behind it, plus a set of queries.

Writing that struct without a compiler and a physical disk produces unverifiable code at the most
dangerous possible boundary. Instead, the behaviour is pinned down here so that the
implementation has something to be tested against.

---

## 2. BlockDevice obligations

```rust
pub struct DeviceInfo {
    pub name: String,
    pub serial: String,
    pub capacity_bytes: u64,
    pub sector_size: u32,
    pub writable: bool,
}
```

| Method | Obligation |
|---|---|
| `info` | Returns facts captured at open time. Serial must be the drive's serial, not the volume's. |
| `read_at` | Reads exactly `buffer.len()` bytes at an arbitrary sector-aligned offset. Must never read outside the buffer or short-read silently. |
| `write_at` | Writes exactly `data.len()` bytes. A partial write returns `ShortWrite`; it is never rounded down and reported as success. |
| `flush` | Issues `FlushFileBuffers` on the physical handle and returns only after it completes. |
| `sector_size` | Logical sector size from `IOCTL_DISK_GET_DRIVE_GEOMETRY_EX`, not the filesystem's cluster size. |
| `capacity` | Total addressable bytes from `IOCTL_DISK_GET_LENGTH_INFO`. |

### 2.1 Required Win32 calls

| Purpose | Call |
|---|---|
| Open physical disk | `CreateFileW(\\.\PhysicalDriveN, GENERIC_READ \| GENERIC_WRITE, FILE_SHARE_READ \| FILE_SHARE_WRITE, ...)` |
| Geometry | `DeviceIoControl(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX)` |
| Length | `DeviceIoControl(IOCTL_DISK_GET_LENGTH_INFO)` |
| Storage descriptor | `DeviceIoControl(IOCTL_STORAGE_QUERY_PROPERTY, StorageDeviceProperty)` |
| Seek | `SetFilePointerEx` on the physical handle |
| Read | `ReadFile` with an `OVERLAPPED` and a sector-aligned buffer |
| Write | `WriteFile` with an `OVERLAPPED` and a sector-aligned buffer |
| Flush | `FlushFileBuffers` |
| Dismount | `DeviceIoControl(FSCTL_LOCK_VOLUME)`, `DeviceIoControl(FSCTL_DISMOUNT_VOLUME)` |
| Automount | `SetVolumeMountPointW` policy via `IOCTL_VOLUME_*` or the shell equivalent |

Buffers must be allocated with 4096-byte alignment. `CreateFileW` on a physical drive requires
Administrator. `FILE_SHARE_READ | FILE_SHARE_WRITE` is required or enumeration elsewhere fails.

---

## 3. Source handle rules

| Rule | Reason |
|---|---|
| Open with `GENERIC_READ` only | There must be no writable handle to the source, ever |
| Never open the source volume exclusively | The running system must keep working |
| Read through the VSS snapshot device path, not through `C:` | Live volume reads are inconsistent |
| Release the handle on every path including panic | A leaked handle blocks later locks |

A Windows implementation that opens the source with write access is a defect regardless of
whether it writes.

---

## 4. Snapshot rules

| Rule | Reason |
|---|---|
| Create a VSS snapshot set covering every copied volume | Consistency |
| Refuse if creation fails | A live read can capture a half-written filesystem |
| Refuse on failure of any writer, after three snapshot sets when the writer says the error is retryable | Indicates an inconsistent source |
| Use a timeout and refuse on expiry | VSS can hang on a failing disk |
| Release in a `Drop` guard and again explicitly | Snapshots pin shadow storage |
| Never expose the snapshot to the user as a drive letter | Avoid confusion with the real volume |

Minimum viable implementation: `IVssBackupComponents`, `InitializeForBackup`,
`SetContext(VSS_CTX_BACKUP)`, `GatherWriterMetadata`, `AddToSnapshotSet`,
`PrepareForBackup`, `DoSnapshotSet`, then resolve the snapshot device object with
`GetSnapshotProperties` (`m_pwszSnapshotDeviceObject`). The calls and the vtable layout are in
`docs/WINF-VSS-ABI.md`.

---

## 5. Enumeration rules

`probe` must produce, for every physical disk:

| Field | Source |
|---|---|
| index | `\\.\PhysicalDriveN` |
| model | `StorageDeviceProperty` vendor + product |
| serial | `StorageDeviceProperty` serial, trimmed, case preserved |
| bus | `STORAGE_BUS_TYPE` |
| capacity | `IOCTL_DISK_GET_LENGTH_INFO` |
| sector size | `IOCTL_DISK_GET_DRIVE_GEOMETRY_EX` |
| partition style | `IOCTL_DISK_GET_PARTITION_INFO_EX` |
| removable | `STORAGE_REMOVABLE_MEDIA` |
| read only | `STORAGE_DEVICE_READ_ONLY` |
| dynamic | LDM metadata partition present |
| system / boot flags | `GetSystemDirectory`, `GetWindowsDirectory` volume mapping |
| volumes | `FindFirstVolumeW` / `FindNextVolumeW` plus `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS` |
| page file | `pagefile.sys` or `swapfile.sys` at the volume root, SWARM-PLAN D-11 |
| hibernation | presence of `hiberfil.sys` at the volume root, SWARM-PLAN D-11 |
| encryption | `-FVE-FS-` at byte 3 of the first volume sector, SWARM-PLAN D-12 |

Any failed call is an error, never a default. Substituting a zero sector size or an empty serial
is how a tool writes to the wrong disk.

---

## 6. Boot configuration rules

Not implemented here. Required behaviour:

| Rule | Reason |
|---|---|
| Destination ESP receives `\EFI\Microsoft\Boot\bootmgfw.efi` and `BCD` | Otherwise it cannot start |
| The destination BCD names the destination volume and disk GUID | Otherwise it boots the source or nothing |
| `\EFI\Boot\bootx64.efi` on the destination ESP equals `\EFI\Microsoft\Boot\bootmgfw.efi` | Firmware finds the destination through the UEFI fallback path, no firmware variable is written (D-23) |
| The source boot configuration has the same keys, values, types and data before and after (SWARM-PLAN D-26) | The source must remain bootable. Windows itself rewrites the store file, so its bytes are not compared |
| Failure yields `BOOT-CONFIG-UNVERIFIED`, never `PASS` | Honesty about an unproven claim |

Minimum viable implementation: create a temporary mount point on the destination ESP, write the
boot files with `BcdBoot` or by direct file placement plus `bcdedit /store`, then register a
fallback loader check. `bcdboot` creates `\EFI\Boot\bootx64.efi` itself, the writer verifies it and copies it only when it is missing. The capture is in `fixtures/bcd/`. Never `bcdedit /copy`, never `SetFirmwareEnvironmentVariableExW`.

---

## 7. Privilege rules

| Rule | Reason |
|---|---|
| Require Administrators membership and `SeManageVolumePrivilege` | Raw I/O and locks need them |
| Enable `SeBackupPrivilege` and `SeRestorePrivilege` if used | Traverse ACLs without changing them |
| Do not drop privileges mid-run | Half a run with half the rights is worse than none |
| Create no service, driver, or scheduled task | Nothing persists after a run |

---

## 8. Acceptance for this contract

A Windows implementation is acceptable when every row below has a recorded result.

| ID | Test |
|---|---|
| W-01 | Enumeration matches `Get-Disk` output on three machines |
| W-02 | 512 and 4096 sector devices both read and write correctly |
| W-03 | Unaligned request rejected before reaching the device |
| W-04 | Write beyond capacity rejected, device unchanged |
| W-05 | Short write surfaces as an error |
| W-06 | Flush confirmed by re-read |
| W-07 | Device removal mid-write produces an error, not a panic |
| W-08 | Source handle carries no write access, verified by inspection |
| W-09 | Snapshot created, used, and released with nothing left behind |
| W-10 | Volume lock and dismount succeed; automount restored afterwards |
| W-11 | No leaked handles after a run, verified with `handle.exe` |
| W-12 | No service, task, or autorun entry created |

---

## 9. Explicit warning

A file-copy operation attached to this trait is not a migration. `robocopy` of `C:\` to another
disk produces a disk that does not boot, because it does not carry the ESP, the MSR, the recovery
partition, the security descriptors, the alternate data streams, or the boot configuration.

If the Windows layer is implemented by shelling out to a vendor cloning tool, this project becomes
a wrapper around that tool, and its licensing and its guarantees, not GRAFT's, apply.

Known gap: an EFI system partition on a different disk than the Windows directory does not set a system or boot flag, SWARM-PLAN D-18.
