# winf notes

Owner: winf lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.
BLOCKED: Windows-only code (ffi.rs, handle.rs, error_codes_windows_tests.rs, handle unit tests) never compiled or run here, windows target install denied by network policy — need windows-2022 CI result on winf/w1-foundation
DONE: W1
READY: winf/w1-foundation 0bd187a
DONE: W2
READY: winf/w2-privilege a923802
BLOCKED: W3 disk.rs — IOCTL buffer parsers and decision functions cannot be tested on Linux while every non-align, non-error module is cfg(windows) — need decision on REQUEST below
REQUEST: lead: allow a portable module parse.rs (declared in lib.rs without cfg, no FFI, no unsafe) for STORAGE_DEVICE_DESCRIPTOR, DISK_GEOMETRY_EX, PARTITION_INFORMATION_EX parsing, bus type mapping, serial trimming and the serial-mismatch decision; Linux tests named u_parse_*; disk.rs and device.rs stay cfg(windows) and call it
DONE: W8
READY: winf/w8-safety 39c8f14 STACKED winf/w2-privilege
REQUEST: lead: job winf-live for tests/volume_live_tests.rs: create and format a VHD with diskpart, assign a drive letter, export GRAFT_LIVE_VHD_LETTER=<letter>, run cargo test -p graft-winf --locked --features live-vhd; the tests fail when the variable is missing
DONE: W5
READY: winf/w5-volume 21aba53 STACKED winf/w8-safety
REQUEST: lead: winf-live also exports GRAFT_LIVE_VHD_DISK=<disk index of the attached VHD> and GRAFT_LIVE_VHD_BYTES=<its size in bytes> for tests/disk_live_tests.rs; the tests fail when they are missing
BLOCKED: W3b page_file and hibernation_file — WINF-CONTRACT names GetSystemFileCacheSize, which is not a page file API, and EnumPageFilesW needs the Win32_System_ProcessStatus feature, which is not in the section 8 list — need decision: add that feature, or detect pagefile.sys and swapfile.sys at the volume root
BLOCKED: W3b encrypted — WINF-CONTRACT names FSCTL_GET_ENCRYPTION or BitLocker WMI, neither reports BitLocker without COM — need decision: read the volume boot sector and test for the -FVE-FS- signature at byte 3, or approve the windows crate
BLOCKED: W3b storage_spaces member detection — only the BusTypeSpaces virtual disk is detected, no Storage Spaces partition type GUID could be confirmed from Microsoft documentation — need the GUID or a method
REQUEST: lead: confirm three W3 choices: an absent serial becomes the empty string, which guarded.rs already refuses; only ERROR_INVALID_FUNCTION and ERROR_NOT_SUPPORTED from IOCTL_STORAGE_PREDICT_FAILURE mean not flagged; BusTypeAta and BusTypeAtapi map to Sata
DONE: W3
READY: winf/w3-disk 7a7dc6a STACKED winf/w5-volume
BLOCKED: W4b w_io_01 on a 4096 byte sector device — diskpart creates 512 byte sector VHDs only and the live tests cover 512 — need decision: winf-live creates a 4096 sector VHD and exports GRAFT_LIVE_VHD4K_DISK, or the case is dropped
BLOCKED: W4b w_io_05 device removal mid write — needs a disposable VHD that the test detaches with diskpart, without breaking the shared test VHD — need decision: winf-live exports GRAFT_LIVE_VHD_DISPOSABLE_FILE=<vhd path> and GRAFT_LIVE_VHD_DISPOSABLE_DISK=<disk index>
REQUEST: lead: open_destination refuses an empty serial; if a diskpart VHD reports no serial, every live destination test fails with EmptySerial — confirm the VHD serial from the first winf-live run, or tell me how a test disk should be identified
DONE: W4
READY: winf/w4-device 1526646 STACKED winf/w3-disk

S1: WINF-CONTRACT clause, job, test id. Tests marked live run in winf-live behind live-vhd. Status is what exists on the branches, not a claim that anything works.

| Clause | Job | Test id | Status |
|---|---|---|---|
| 2 info, serial is the drive serial | W3, W4 | u_enum_01 live | written |
| 2 read_at exact length, never short silently | W4 | u_io_01 live | written |
| 2 write_at partial write is ShortWrite | W4 | none | gap, see REQUEST below |
| 2 flush calls FlushFileBuffers | W4 | u_io_04 live | written |
| 2 sector_size and capacity from IOCTLs | W3 | u_enum_01 live, u_parse_* | written |
| 2.1 Win32 call list, SetFilePointerEx | W4 | none | not used: positioned OVERLAPPED instead |
| 2.1 dismount, automount | W5 | u_lock_01, u_lock_03 live | written |
| 3 GENERIC_READ only | W4 | u_src_01 live | written |
| 3 never open the source exclusively | W4 | none | share flags fixed in open_device, no test |
| 3 read through the snapshot path | W6 | w_snap_* | waits for E6 merged |
| 3 release on every path including panic | W1, W5 | handle.rs tests, u_lock_03 live | written |
| 4 snapshot rules, six rows | W6 | w_snap_01..05 | waits for E6 merged and the windows crate |
| 5 index, model, serial, bus, capacity, sector, style, removable, read only, dynamic | W3 | u_parse_*, u_enum_01 live, u_enum_05 | written |
| 5 w_enum_02 4Kn, w_enum_03 read only, w_enum_04 USB removable | W3 | none | no test disk, see REQUEST below |
| 5 volumes, system and boot flags | W3b | none | blocked, see BLOCKED lines |
| 5 page file, hibernation, encryption | W3b | none | blocked |
| 6 boot rules, five rows | W7 | w_boot_01..06 | blocked |
| 7 Administrators and SeManageVolumePrivilege | W2 | u_priv_*, w_priv_01 | written |
| 7 SeBackup and SeRestore if used | none | none | not used |
| 7 do not drop privileges mid run | W2 | none | guard lives for the run, no test |
| 7 create no service, driver or task | none | none | gap, see REQUEST below |
| 8 W-01 | W3 | u_enum_01 live | written, compares to what diskpart created, not to Get-Disk |
| 8 W-02 | W4 | u_io_01 live | 512 only, see BLOCKED W4b |
| 8 W-03, W-04 | W4 | u_io_02, u_io_03 live | written |
| 8 W-05 | W4 | none | gap |
| 8 W-06 | W4 | u_io_01 live reads back through a second handle after flush | written |
| 8 W-07 | W4 | none | BLOCKED W4b |
| 8 W-08 | W4 | u_src_01 live | written |
| 8 W-09 | W6 | w_snap_* | waits |
| 8 W-10 | W5 | u_lock_01, u_lock_03 live | written |
| 8 W-11, W-12 | none | none | gap |

REQUEST: lead: gaps with no test: W-05 short write has no device that short writes, so I propose extracting the transfer accounting into a pure function in parse.rs with u_winf tests, say yes or no; W-11 leaked handles and W-12 no service, task or autorun need a winf-live step, I can write the assertions if you add handle enumeration to the job; w_enum_02, w_enum_03 and w_enum_04 need a 4Kn disk, a read only disk and a USB disk, a read only VHD can be made with diskpart attributes disk set readonly
BLOCKED: W7 boot.rs — SWARM-PLAN W7 says bcdboot and bcdedit read-back of the device element, CONTINUATION-GUIDE phase 5 says place the copied ESP files and rewrite the BCD device element, and I cannot see what bcdedit /store prints for an offline store, GUID or drive letter or HarddiskVolume path — need decision: which of the two flows, and a captured sample like vectors-capture makes: a diskpart GPT VHD with an ESP, bcdboot C:\Windows /s <ESP letter> /f UEFI, then bcdedit /store <ESP letter>:\EFI\Microsoft\Boot\BCD /enum all /v, saved as fixtures/bcd/enum_all_v.txt
BLOCKED: W7 absolute tool path — GetSystemDirectoryW needs the Win32_System_SystemInformation feature, which is not in the section 8 list, and the SystemRoot variable can be set by the parent process — need decision: approve that feature

S2: every Win32 call, its failure value and the WinError api and context. A failed call is always an Err.

| Call | Module | Failure value | WinError api | Context |
|---|---|---|---|---|
| GetLastError | ffi.rs | read immediately after a failed call | none | none |
| CloseHandle | handle.rs | 0 | CloseHandle | handle close |
| handle returned by CreateFileW, OpenProcessToken | handle.rs from_raw | null or INVALID_HANDLE_VALUE | the producing call | call returned no handle |
| OpenProcessToken | privilege.rs | 0 | OpenProcessToken | current process token |
| GetTokenInformation TokenElevation | privilege.rs | 0 | GetTokenInformation | TokenElevation |
| LookupPrivilegeValueW | privilege.rs | 0 | LookupPrivilegeValueW | SeManageVolumePrivilege |
| AdjustTokenPrivileges enable | privilege.rs | 0, or success with GetLastError ERROR_NOT_ALL_ASSIGNED 1300 | AdjustTokenPrivileges, 1300 is PrivilegeNotHeld | SeManageVolumePrivilege |
| AdjustTokenPrivileges restore | privilege.rs | 0 | AdjustTokenPrivileges | restore previous privilege state |
| CreateFileW volume, mount manager, PhysicalDrive | volume.rs open_device | INVALID_HANDLE_VALUE | CreateFileW | call returned no handle |
| path checks before CreateFileW | volume.rs | ERROR_INVALID_NAME 123, ERROR_INVALID_PARAMETER 87 | CreateFileW | not a volume device path, path contains a NUL |
| FindFirstVolumeW | volume.rs | INVALID_HANDLE_VALUE | FindFirstVolumeW | first volume |
| FindNextVolumeW | volume.rs | 0 and GetLastError is not ERROR_NO_MORE_FILES 18 | FindNextVolumeW | next volume |
| FindVolumeClose | volume.rs Drop | ignored | none | none |
| DeviceIoControl FSCTL_LOCK_VOLUME, FSCTL_DISMOUNT_VOLUME, FSCTL_UNLOCK_VOLUME | volume.rs | 0 | DeviceIoControl | the control code name |
| DeviceIoControl IOCTL_MOUNTMGR_QUERY_AUTO_MOUNT, IOCTL_MOUNTMGR_SET_AUTO_MOUNT | volume.rs | 0, or a state other than 0 and 1 | DeviceIoControl | the control code name |
| DeviceIoControl IOCTL_STORAGE_QUERY_PROPERTY, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_GET_LENGTH_INFO, IOCTL_DISK_GET_PARTITION_INFO_EX, IOCTL_DISK_GET_DRIVE_LAYOUT_EX | disk.rs | 0, or a buffer parse.rs refuses, which is ERROR_INVALID_DATA 13 | DeviceIoControl | the control code name, then the parse message |
| DeviceIoControl IOCTL_DISK_IS_WRITABLE | disk.rs | ERROR_WRITE_PROTECT 19 means read only, anything else is an error | DeviceIoControl | IOCTL_DISK_IS_WRITABLE |
| DeviceIoControl IOCTL_STORAGE_PREDICT_FAILURE | disk.rs | ERROR_INVALID_FUNCTION 1 and ERROR_NOT_SUPPORTED 50 mean not flagged, anything else is an error | DeviceIoControl | IOCTL_STORAGE_PREDICT_FAILURE |
| ReadFile | device.rs | 0, or fewer bytes than asked is DeviceError::ShortRead | ReadFile | physical disk read |
| WriteFile | device.rs | 0, or fewer bytes than asked is DeviceError::ShortWrite | WriteFile | physical disk write |
| FlushFileBuffers | device.rs | 0 | FlushFileBuffers | physical disk flush |
| VSS calls | snapshot.rs planned | HRESULT failure, timeout | to be decided with the windows crate request | to be decided |
| bcdboot and bcdedit by absolute path | boot.rs planned | spawn failure, non zero exit, timeout | to be decided with W7 | to be decided |
DONE: S1
DONE: S2
READY: winf/standby-docs 4ce927c STACKED winf/w4-device
