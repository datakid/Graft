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
DONE: W2 rework
REQUEST: engine: clippy pinned 1.83.0 fails graft-engine runner.rs:355 explicit lifetime a could be elided, seen in the windows-2022 CI runs of my branches (lead R8 names job E2b)
READY: winf/w2-rework 920ea06 STACKED winf/w4-device
DONE: W3b
BLOCKED: W3b system_flag, boot_flag and the volumes list of DiskFacts — GetSystemDirectoryW and GetWindowsDirectoryW need windows-sys feature Win32_System_SystemInformation, R18 says no new feature — need decision: enable that feature, or read the SystemRoot environment variable
REQUEST: lead: add u_flags_01..07 (volume_flags_live_tests.rs) to the traceability table as the live tests for the page file, hibernation file, encryption and Storage Spaces fields, the plan has no w_enum id for them
READY: winf/w3b-facts 664596a STACKED winf/w2-rework
DONE: W4c
READY: winf/w4c-vhd f48da2b STACKED winf/w3b-facts
READY: winf/w4c-vhd 095d799 STACKED winf/w3b-facts
DONE: W3c
READY: winf/w3c-scratch 5bd674e
DONE: W3b system_flag, boot_flag and volumes
BLOCKED: W3d enumerate_disk_facts returns Err for the whole host when GetVolumeInformationW or the extents IOCTL fails on one volume (an empty optical drive, a RAW volume, a locked BitLocker volume) — need decision: skip those volume kinds or keep Err
REQUEST: lead: confirm W3d choices, system_flag is the disk of the volume of GetSystemDirectoryW, boot_flag the disk of the volume of GetWindowsDirectoryW, a volume with several extents becomes one VolumeFacts per extent, the mount point is the first name GetVolumePathNamesForVolumeNameW returns
READY: winf/w3d-facts 8b0fb5d STACKED winf/w3c-scratch
BLOCKED: W3d D-11 on a real OS volume — winf-live run 50618266571, GetFileAttributesW on the active pagefile.sys returns error 32 (sharing violation), so read_volume_flags and enumerate_disk_facts fail on every host with a page file, u_facts_01..06 fail on it — need decision: treat error 32 as present (the file exists and the system holds it open), or probe with FindFirstFileW, which lists in-use files
REQUEST: lead: winf-live run 50617708755 on winf/w3c-scratch is green, u_lock_01 passes with the scratch volume, device, flags and lock tests all pass
DONE: W4b
READY: winf/w4b-removal 68a61e0

DONE: W3f
NOTE: W3f race. w_priv_01 calls enable_manage_volume and drops its guard at once, which restores SeManageVolumePrivilege. u_priv_guard_restores_the_previous_state_on_drop reads previous.is_some() on its first enable and compares it with the second enable. If w_priv_01 enables or restores between those two calls in the shared process token, the two reads differ and left is true, right is false, as in lead.md R31. Fix: one static Mutex in the test module held by w_priv_01, the guard test and u_priv_unheld, a poisoned lock is reused. Race not reproduced on Linux, argued from the code only.
READY: winf/w3f-priv-race 9ad1392
DONE: W9
REQUEST: lead: boot_id is the boot time rounded to the nearest minute, hex. A boot whose computed time sits within about 16 ms of a half minute can yield two different ids across two calls, GetTickCount64 steps in 10 to 16 ms. Confirm the minute rounding is acceptable for ENGINE's stale lock check, or name a coarser unit.
REQUEST: lead: process_is_alive reads OpenProcess error 87 as process gone, error 5 as alive, every other error is an Err. Confirm.
READY: winf/w9-process 8364e0a

BLOCKED: W7 read-back — the plan reads the destination BCD by parsing `bcdedit /store <path> /enum all /v`, and no captured output of it is in the repo. For a store written onto another disk the device element may print a drive letter or `unknown` and never the disk and partition GUIDs that BootReadBack needs — need a real sample as fixtures/bcd/enum_all_v.txt (a winf-live step that runs bcdboot onto the scratch volume, then bcdedit /store ... /enum all /v, and uploads the text), or a decision to read the BCD hive directly
BLOCKED: W7 register_firmware_entry — bcdboot /f UEFI already writes a firmware boot entry on the host, WINF-CONTRACT section 6 names bcdedit /copy or SetFirmwareEnvironmentVariableExW as the alternatives — need decision which call creates the entry, and whether the windows-2022 runner may change its firmware boot variables
REQUEST: lead: confirm WinBootWriter inputs, LayoutPlan carries none of them. Constructor takes the destination ESP root, the destination Windows volume root and the source BCD path, the CLI supplies them from the mounted destination.
REQUEST: lead: W6 adds windows 0.58.0 to crates/graft-winf/Cargo.toml per D-20, so Cargo.lock needs the new entries and R7 forbids me editing it. Regenerate Cargo.lock on main once winf/w6-snapshot carries the dependency, or tell me to commit the lock change with that branch.
NOTE: W3e CI run 50648860054 on winf/w3e-errors, winf and winf-live and clippy-windows green incl. u_facts_01..06, test (windows-2022) red only for vector_gate_complete, E14 and the W3f privilege test.
READY: winf/w7-boot 89fa510 notes only

DONE: W3e
REQUEST: lead: confirm one choice under D-17. A volume kept without label and fs (GetVolumeInformationW error 1005 or 5) gets page_file and hibernation_file false without probing, encrypted still comes from the first sector read. A failed sector read on such a volume stays an error, a locked BitLocker volume may hit that and is unverified.
REQUEST: lead: confirm D-17 order. enumerate_disk_facts reads the extents first, so a volume skipped for error 1, 21 or 1112 is never probed for files or read.
READY: winf/w3e-errors 71090c7
BLOCKED: W6 snapshot.rs — D-20 assumes the windows crate carries IVssBackupComponents. It does not. In windows 0.58.0, 0.59.0, 0.60.0, 0.61.3, 0.62.2 and 0.101.0 the Win32_Storage_Vss module has IVssAdmin, IVssAsync, IVssComponent, IVssEnumObject and others, and its only exported function is CreateVssExpressWriterInternal. IVssBackupComponents and CreateVssBackupComponents come from vsbackup.h, which win32metadata does not cover, so no snapshot set can be created through the crate — need decision: (a) a hand written IVssBackupComponents vtable in snapshot.rs plus an extern declaration of CreateVssBackupComponentsInternal from vssapi.dll, no windows crate at all, vtable slot order taken from the SDK vsbackup.h and checked by a test, or (b) WMI Win32_ShadowCopy.Create through COM, which needs windows features Win32_System_Wmi and Win32_System_Variant added to D-20, or (c) the W6 job is dropped. My recommendation is (a), the dependency request in D-20 then falls away.
READY: winf/w6-blocked d14aa71 notes only
NOTE: CI evidence. winf/w9-process run 50649086835, w_proc_01 (four tests) and w_proc_02 (two tests) pass on windows-2022 pinned and stable. winf/w3f-priv-race run 50648925488, privilege::tests all pass, the red jobs there are vector_gate_complete, E14 and u_facts_01..06 because that branch lacks W3e. winf/w3e-errors run 50648860054, winf-live green, u_facts_01..06 pass on the runner volume that holds the active page file.

S2 Win32 calls, failure value and WinError context (api, code, context) as of main 76b179d

| Call | File | Failure value | WinError code and context |
|---|---|---|---|
| CreateFileW | volume.rs open_device | INVALID_HANDLE_VALUE | GetLastError, device path |
| ReadFile, WriteFile, FlushFileBuffers | device.rs | 0 | GetLastError, "physical disk read", "physical disk write", "physical disk flush" |
| ReadFile | volume.rs first sector | 0 or fewer bytes than asked | GetLastError, "first volume sector"; short read is ERROR_HANDLE_EOF "short read of the first volume sector" |
| DeviceIoControl | disk.rs, volume.rs | 0 | GetLastError, the IOCTL name; unparsable reply is ERROR_INVALID_DATA with the parser message |
| GetVolumeInformationW | enumerate.rs | 0 | GetLastError, volume GUID path; codes 5 and 1005 keep the volume (D-17) |
| GetVolumeNameForVolumeMountPointW | enumerate.rs | 0 | GetLastError, drive root |
| GetVolumePathNamesForVolumeNameW | enumerate.rs | 0 | ERROR_MORE_DATA when the second try is still too small, otherwise GetLastError, volume GUID path |
| GetSystemDirectoryW, GetWindowsDirectoryW | enumerate.rs | returns 0 | GetLastError, "system directory", "windows directory" |
| FindFirstVolumeW | volume.rs | INVALID_HANDLE_VALUE | GetLastError, "first volume" |
| FindNextVolumeW | volume.rs | 0, ERROR_NO_MORE_FILES ends the walk | GetLastError, "next volume" |
| GetFileAttributesW | volume.rs via probe.rs | INVALID_FILE_ATTRIBUTES | codes 2 and 3 absent, 32 present (D-19), every other code an error with the file path |
| OpenProcessToken, GetTokenInformation, LookupPrivilegeValueW | privilege.rs | 0 | GetLastError, "current process token", "TokenElevation", privilege name |
| AdjustTokenPrivileges | privilege.rs | 0, or ERROR_NOT_ALL_ASSIGNED after success | GetLastError, privilege name or "restore previous privilege state"; 1300 is PrivilegeNotHeld |
| OpenProcess | process.rs via liveness.rs | null | 5 alive, 87 gone, any other code an error, "process <pid>" |
| GetExitCodeProcess | process.rs | 0 | GetLastError, "process <pid>"; exit code 259 is alive |
| GetTickCount64, GetSystemTimeAsFileTime | process.rs | cannot fail | none; uptime longer than the clock is ERROR_INVALID_DATA |
| CloseHandle | handle.rs | 0 | GetLastError, "handle close" |
READY: winf/standby-s3 7e879c2 notes only, S2
DONE: W10
READY: winf/w10-boot-id 0f479f7
DONE: W6
NOTE: W6 unverified on Windows until winf-live runs. IOCTL_DISK_GET_DRIVE_GEOMETRY_EX on a shadow copy device is assumed to work and sets the snapshot sector size, if it fails w_snap_01 shows it. create(timeout) uses timeout as the limit of each asynchronous step, the 120 s of D-22 applies only to BackupComplete in release. An asynchronous status other than pending, finished or cancelled is treated as a failure. Any writer in state 6 to 15 refuses, not only the NTFS writer.
REQUEST: lead: the winf-live job sets GRAFT_LIVE_VHD_SCRATCH_LETTER and runs as administrator, w_snap_01..05 need the Volume Shadow Copy service startable on windows-2022, tell me if the runner has it disabled.
READY: winf/w6-snapshot 0c0445d
NOTE: W6 first run 50733471666, snapshot creation works on windows-2022 up to GetSnapshotProperties and w_snap_05 (both tests) pass. The other six w_snap tests failed at IOCTL_DISK_GET_DRIVE_GEOMETRY_EX on the shadow copy device, error 1. Class A, the geometry call is unsupported there. Fix: sector size from the live volume handle, length from the shadow device with the live volume length as fallback.
NOTE: W6 CI evidence, run 50734223759 on winf/w6-snapshot 568f71a, all jobs green except vectors-gate, w_snap_01 to w_snap_05 (eight tests) pass on windows-2022 in winf-live. W10 run 50732748841 green, w_proc_02 and w_proc_03 pass.
READY: winf/w6-snapshot 568f71a fix after first CI run, supersedes the earlier sha
DONE: W7
NOTE: W7 adds bcd (portable parser for bcdedit /enum all /v, bcdboot and bcdedit argument builders, fallback_action, locate_letter), parse::parse_gpt_disk_id and parse::gpt_partition_id_at, disk::read_gpt_ids and boot::WinBootWriter implementing the engine BootWriter per D-23. boot.rs has no unsafe so SAFETY section 8 has no row for it. Local evidence: bcd_tests 32 pass on Linux, 30 mutants of bcd.rs and the new parse.rs functions, 8 survived the first round, 7 closed by new tests and 1 (a to_ascii_uppercase call made redundant by eq_ignore_ascii_case) removed from the code, all 8 killed on re-run. The Windows code type-checks under clippy -D warnings in a scratch copy, nothing of it has run until winf-live runs w_boot_01..06.
NOTE: W7 unverified on Windows, assumptions in order of risk. bcdboot with the host system drive as destination Windows root writes a BCD to the ESP of a fresh diskpart GPT VHD (128 MB, 100 MB FAT32 EFI partition, free letter T to Z). bcdedit prints the device of the Windows loader as partition=<letter>: for the host system drive. The first Windows loader (the one with an osdevice key) is the one whose device letter is mapped, osdevice is not cross-checked. Any open error other than NotFound on the ESP BCD is StoreUnreadable, w_boot_05 provokes it with an exclusive handle (share mode 0) held by the test. source_before is captured inside install_boot_files, so read_back on a writer that never installed compares against an empty digest. A localised bcdedit is handled by keying on osdevice, not on titles.
REQUEST: lead: WinBootWriter::new needs three inputs from the CLI, the destination ESP root, the destination Windows volume root and the path of the source BCD to protect. Confirm ENGINE passes exactly these three.
READY: winf/w7-bootwriter 2f31bdf
NOTE: W7 first run 50894983610 on winf/w7-bootwriter 811e6cc, all jobs green except vectors-gate and winf-live. In winf-live bcd_tests pass (32), w_boot_01 (missing fallback copied, differing one refused) and w_boot_06 (non drive roots refused) pass, the other eight w_boot tests fail in the test helper before any WinBootWriter code runs, diskpart assign letter=T answers "The specified drive letter is not free to be assigned" for every VHD after the first. Class B, the helper is wrong. The cause is not proven, the likely one is that the mount manager keeps the letter reserved after the first VHD is detached. The helper now releases the letter with remove letter before detach and assigns the first letter that diskpart accepts, trying T to Z. If the next run still fails the log names every letter tried.
READY: winf/w7-bootwriter 381f8f5 fix after first CI run, supersedes the earlier sha
NOTE: W7 CI evidence, run 50895724514 on winf/w7-bootwriter 9834932, all jobs green except vectors-gate, w_boot_01 to w_boot_06 (ten tests) pass on windows-2022 in winf-live, bcd_tests 32 pass. The assumptions listed in the earlier W7 NOTE held for this runner, the cause of the letter failure is still unproven, the retry loop made it irrelevant.
NOTE: R44 answered. Item 1 (do not partition in diskpart) is not applied: the failing log of run 50894983610 shows diskpart convert gpt, create partition efi and format fs=fat32 all succeeded ("successfully formatted the volume"), only assign letter=T failed with "The specified drive letter is not free to be assigned", and run 50895724514 passes all ten w_boot tests with the diskpart partitioning kept. Item 2 is applied: a failed tool call now puts stdout and stderr on one line joined by " | ". Item 3 holds: Esp has a Drop that releases the letter and detaches on every path.
READY: winf/w7-bootwriter 1c14eb8 after R44, run 50895724514 was green on the previous sha, supersedes the earlier sha
DONE: W13
NOTE: W13 live-mutations run 50989878769 on winf/mut-w13: LS3 (w_snap_08), LB1 (w_boot_08), LB2 (w_boot_09), LB5 (w_boot_10) CAUGHT, LB3, LB4, LB6 to LB8, LS4, LS5 CAUGHT, LS1, LS2, LB9 EQUIVALENT. winf-live green in run 50989878779.
REQUEST: lead: before W12, D-25 assumes the running store changes rarely during a run. Measured on windows-2022, the product's own bcdboot makes Windows rewrite it (3212 bytes, sequence number plus one, 179 keys and values identical, idle store unchanged, run 50987319822), so a byte digest around bcdboot can end a correct run as Failed. Suggest digesting keys and values only. Details on winf/w12-source-bcd, docs/swarm/winf.md.
READY: winf/mut-w13 4b4efbc
DONE: W11
NOTE: W11 live run 51101491911 green on 7981776: w_snap_06 passes, w_snap_07 passes, the shadow device answers the length query with the volume's length, so the fallback in open_snapshot is not the path in use. device_length added to device.rs, no new unsafe.

| File | Mutants | Caught at first | Survivors, now caught by |
|---|---|---|---|
| vss_abi.rs | 15: guid order, part count, hex check, part length, closing brace, writer state range x2, async query and timeout, volume root x4, hresult padding, volume device path | 13 | no hex check, missing closing brace: u_vss_guid_parse_rejects_malformed_text |
| align.rs | 12: zero sector, power of two, min, max, zero length x2, remainder, sector count, round up, overflow, buffer alignment, is_empty | 12 | none |
| liveness.rs | 11: the three open error codes, exit code, STILL_ACTIVE, filetime shift and halves, hex case and padding, system pid, error context | 11 | none |
| parse.rs | 30: descriptor strings and size, flags, geometry, partition style, layout count, entry number, disk id, LDM, predict failure, extents, wide and multi strings, drive root, storage spaces, BitLocker, bus types, SMART codes | 26 | removable and predict failure byte 2: u_parse_any_nonzero_removable_or_predict_failure_byte_counts_as_set; 1024 partitions: u_parse_layout_accepts_exactly_the_largest_partition_count; entry number offset: u_parse_layout_entry_number_is_read_at_byte_24 |

STACKED: winf/w11-snapshot-tests on winf/mut-w13
READY: winf/w11-snapshot-tests 7981776

S1: WINF-CONTRACT clause, W job, test id. Supersedes the table on winf/standby-docs. `w_` and live `u_` tests run in winf-live.

| Clause | Job | Test id |
|---|---|---|
| 2 info, drive serial | W3, W4 | u_enum_01, u_io_the_vhd_reports_no_serial_and_production_open_refuses_every_serial |
| 2 read_at exact length | W4 | u_io_01, u_io_02 |
| 2 write_at partial is ShortWrite | W4 | gap |
| 2 flush | W4 | u_io_04 |
| 2 sector size and capacity | W3 | u_enum_01, u_parse_geometry_*, u_parse_length_info_* |
| 2.1 Win32 calls, 4096 alignment | W1, W4 | u_align_*, u_io_01 |
| 3 source GENERIC_READ only | W4 | u_src_source_reports_read_only_and_refuses_writes_without_touching_the_device |
| 3 never exclusive | W4 | gap, share flags only |
| 3 read through the snapshot | W6 | w_snap_01, w_snap_02, w_snap_06 |
| 3 release on every path | W1 | u_handle_* |
| 4 set covers every copied volume | W6 | gap, one volume per provider |
| 4 refuse on failed creation | W6 | w_snap_05 |
| 4 refuse on writer failure | W6 | u_vss_writer_state_*, no live failing writer |
| 4 timeout | W6 | u_vss_async_outcome_* |
| 4 release in Drop and explicitly | W6, W13 | w_snap_03, w_snap_08 |
| 4 no drive letter | W6 | gap, by construction |
| 5 index, model, serial, bus, capacity, sector, style, removable, dynamic | W3 | u_parse_*, u_enum_01, u_enum_05 |
| 5 read only disk, 4Kn disk, USB disk | W3 | gap, no test disk |
| 5 system and boot flags, volumes | W3b | u_assemble_*, u_facts_01 to u_facts_06 |
| 5 page file, hibernation | W3b | u_probe_*, u_flags_01 to u_flags_04 |
| 5 encryption | W3b | u_parse_bitlocker_*, u_flags_01 |
| 6 bootmgfw.efi and BCD on destination ESP | W7 | w_boot_01, w_boot_06, w_boot_08, w_boot_09 |
| 6 BCD names destination disk and volume | W7 | w_boot_02, w_boot_03, w_boot_10 |
| 6 bootx64.efi equals bootmgfw.efi | W7 | w_boot_01 |
| 6 source BCD byte identical | W7, W12 | w_boot_04 file source only, running store open |
| 6 unverified is never PASS | W7 | w_boot_05 |
| 7 Administrators, SeManageVolumePrivilege | W2 | u_priv_*, w_priv_01 |
| 7 SeBackup, SeRestore | none | not used |
| 7 no mid-run drop, no service or task | none | gap |
| 8 W-01 | W3 | u_enum_01, against diskpart not Get-Disk, one machine |
| 8 W-02 | W4 | u_io_01 512 only, 4096 dropped by D-14 |
| 8 W-03, W-04 | W4 | u_io_02, u_io_03 |
| 8 W-05 | W4 | gap |
| 8 W-06 | W4 | u_io_01 |
| 8 W-07 | W4b | w_io_05 |
| 8 W-08 | W4 | u_src_source_* |
| 8 W-09 | W6 | w_snap_01 to w_snap_04 |
| 8 W-10 | W5 | u_lock_01 to u_lock_03 |
| 8 W-11, W-12 | none | gap |

REQUEST: lead: contract 4 asks for a set covering every copied volume, `SnapshotProvider::create` returns one device and WinSnapshotProvider snapshots one volume. Accept in the contract or give ENGINE and WINF a job.
REQUEST: lead: no test for 2 ShortWrite and W-05 (needs the transfer accounting as a pure function), W-11 leaked handles, W-12 nothing persists. Give a job or mark accepted.
DONE: S1
STACKED: winf/s1-contract-table on winf/w11-snapshot-tests
READY: winf/s1-contract-table f10dcfe notes only, S1
DONE: W12
NOTE: W12 (D-26) run 51172846330 green on 2a56520 except vectors-gate, winf-live passes w_boot_07 and w_boot_11. New source_bcd.rs, SourceStore replaces the path in WinBootWriter::new, boot test harness moved to tests/boot_support for both live files. 17 mutants of canonical_bytes, all caught. The registry reader has no mutation run, and no live test can show a changed system store because nothing may write to it. live-mutations.json lines unchanged.
REQUEST: lead: W12 enables windows-sys Win32_System_Registry, not in the SWARM-PLAN section 8 list, add it to the list or reject. ENGINE E8 part 2 passes SourceStore::System.
READY: winf/w12-system-store 2a56520
NOTE: W12 V3 closed by u_vss_async_outcome_a_failed_status_past_the_deadline_is_failed_not_timed_out, the mutant fails it. origin/main merged, run 51174608868 green on e68e5ed except vectors-gate. The Win32_System_Registry REQUEST above still stands.
READY: winf/w12-system-store e68e5ed supersedes the earlier sha
DONE: W16
NOTE: W16 run 51256293438 green on d839298 except vectors-gate, winf-live passes w_boot_12 to w_boot_15. Measured: with automount off the ESP takes a drive letter. The writer refuses a disk whose GUID or partitions differ from the plan before it mounts anything. It reuses a letter a volume already has and leaves it, a killed process leaves its letters. Read-back maps the loader letter by volume extents, not enumerate_disk_facts. disk_mount_points is new and public. 15 mutants of destination.rs, all caught, mount.rs and the writer paths have no mutation run.
REQUEST: lead: enumerate_disk_facts fails with error 21 (GetVolumeInformationW) on a volume that arrived while automount was off, seen on windows-2022 in run 51252926443. probe, plan and resume would refuse such a disk (E23, E8, W17). Decide whether a not ready volume is kept without label and file system.
READY: winf/w16-boot-destination d839298
NOTE: R67 reached me after I had pushed my own W14, winf/w14-snapshot-set. Do not merge it, yours stands.
NOTE: W14 bug on lead/w14-multi-volume: `Drop` deletes a held set without BackupComplete. With two volumes, detaching one of the disks afterwards hangs the whole windows-2022 runner. Run 51466776883, w_snap_11 on fresh machines, three create, drop, detach rounds per step: 3 of 4 machines hung without the fix, 4 of 4 passed all three steps with it. A hung job ignores its step timeout, leaves no log and takes minutes to cancel. A killed process and a physical disk were not tested.
REQUEST: lead: merge winf/w14-drop-fix with your W14. scripts/live-mutations.json LS2 names `let _ = self.delete();` in `Drop for Active`, the line is now `let _ = self.finish();`.
READY: winf/w14-drop-fix 72f7623 run 51465185256 green except vectors-gate and ownership (the stacked engine files)
NOTE: user/real-layout adds fixtures/layouts/user-win11-layout.txt, the owner's Windows 11 system disk (build 26300, 1000204886016 bytes), for the `real_layout` row (CORE). The repo is public, so disk and partition GUIDs and the MBR signature are random and the CRCs recomputed. graft-core plans it onto an equal or larger disk; build 26300 is above MAX_WINDOWS_BUILD 26100, so W09.
NOTE: winf/probe-w14 and winf/probe-w12 are temporary and can be deleted, my delete push fails.
DONE: W18
NOTE: W18 `read_source_facts` in source_facts.rs, `os_random` in random.rs, D-38, D-39, D-40. run 51522630825 green on c586fd2, winf-live passes w_facts_01 to w_facts_04 on the runner's system disk and w_rand_01 to w_rand_03. An MBR source gives no partitions and windows_partition_index 0, R06 and R07 refuse it. 13 mutants of source_facts.rs, all caught before the D-40 change, the Windows queries have no mutation run.
NOTE: D-38 alone did not work: after `GetVolumeInformationW` the first sector read of the same volume also fails with 21 (run 51518169107). `read_encryption_only` now counts such a volume as encrypted, so it is never reported unencrypted unread; on a source disk that gives R08. Run 51519682121 saw a volume in that state enumerate after the fix. The state depends on timing, so w_boot_12 only asserts that enumeration succeeds there.
REQUEST: lead: add to D-38 that a volume not ready for the sector read counts as encrypted, or say otherwise.
READY: winf/w18-source-facts c586fd2
DONE: W15
NOTE: W-05: `transfer::transfer_in_chunks` holds the read and write loop of `WinDisk`, u_transfer_01 to 06, 7 mutants all caught. W-11: w_leak_02 to 04 run disks, volume locks and snapshots 50 times after 5 warm up rounds and allow 25 handles of noise, w_leak_01 shows that 50 unclosed handles are counted. w_leak_04 adds about 155 s to winf-live. One `SAFETY.md` row for the test file.
READY: winf/w15-accounting-handles 7bc73f7 run 51609414736 all green
DONE: W17
NOTE: W17 w_run_01 and w_run_02 in run_live_tests.rs: `run` from a source VHD to a destination VHD ends PASS, empty destination and used destination, and a 16 MiB file read from the copy matches. Run 51671473422 all green on e498daf. Order used: `AutoMountGuard`, snapshot source, `lock_and_dismount` on every destination volume, `open_destination_vhd`, `run` with `WinBootWriter::for_destination(SourceStore::System)`. Windows let the engine write the copy after the new table, the locks held through the boot writer blocked nothing.
NOTE: bug found and fixed (run 51665971209): a VSS device serves the NTFS clusters only, its last 4096 bytes of the partition are not readable, so the last Copy segment was a short read. `WinDisk` now reads from `TotalClusters * BytesPerCluster` to the volume end from the physical disk (the backup boot sector, outside the file system), w_snap_12.
NOTE: not shown by W17: the copy was never booted, the source was not the running Windows disk, one snapshotted volume, destination the same size.
REQUEST: lead: E8 will hit this: a VHD reports an empty serial, `GuardedWriter::arm` refuses an empty typed serial, so `graft run` between two VHDs cannot be confirmed. The test wraps the destination and supplies a serial. Decide what a disk without a serial means for E8 and its live step.
READY: winf/w17-live-run e498daf run 51671473422 all green

NOTE: W19 part 1 of 2 on winf/w19-gui: screen state, simulated session over `graft_engine::run`, worker thread, m_gui_01 to m_gui_03. No eframe, so `gui` and `licenses and bans` are green.
NOTE: W19 part 2 on winf/w19-shell 39651ac: the eframe 0.31.1 window. `gui` green, `licenses and bans` red (run 51739936855). Do not merge before the request below is answered. Window looked at on Linux under Xvfb only; on Windows CI draws it headless.
REQUEST: lead: the eframe tree needs, in the gui deny list: Unicode-3.0 (`unicode-ident`, comes with every proc macro, so any egui has it) and BSL-1.0 for `clipboard-win` and `error-code` (Windows clipboard, eframe always enables it). NFR-11 names neither. The CI step copies the root `deny.toml` over the gui one, so an exception has to live there or the step has to change.
REQUEST: lead: RUSTSEC-2026-0257, `webbrowser` 1.1.0 through eframe. Unix code only, the GUI opens no link. The fix 1.2.2 needs Rust 1.85. Choose: ignore it for the gui, a newer toolchain for the gui, or a local `[patch]` that replaces `webbrowser` with an empty crate. My pick: the patch, no rule changes and no code that opens links.
NOTE: a native window with `windows-sys` would need none of the three, but drops D-45 and adds hand written `unsafe`.
NOTE: gui `Cargo.lock` is pinned by hand for 1.83 (`idna_adapter` 1.0.0, `owned_ttf_parser` 0.25.1 which is yanked, `ab_glyph`, `ahash`, `redox_syscall`). Do not run a bare `cargo update`.
NOTE: until `E30 merged` there is no progress number and Cancel only stops before the table write; the screen says so. The D-35 accepted warnings are typed and held but not written to evidence (E28).
NOTE: `graft_cli::demo_source` numbers partitions from 0, D-39 says from 1. The GUI shows them as given.
READY: winf/w19-gui 755b2b5 run 51739910430 all green

NOTE: S1, WINF-CONTRACT clause / job / test.

| Clause | Job | Test |
|---|---|---|
| §2 W-01 model, serial, size match Get-Disk on three machines | W3 | `w_facts_01` on the runner only, three real machines open (owner) |
| §2 W-02 512 and 4096 sectors | W4 | `u_io_01` (512), 4096 pure only since D-14 |
| §2 W-03 unaligned rejected, W-04 out of range | W4 | `u_io_02`, `u_io_03`, `u_align_*` |
| §2 W-05 short transfers | W15 | `u_transfer_02`, `u_transfer_03` |
| §2 W-06 flush | W4 | `u_io_01`, `u_io_04` |
| §2 W-07 removal | W4b | `w_io_05` |
| §2 W-08 source read only | W4 | `u_src_01`, `u_src_source_reports_read_only_and_refuses_writes_without_touching_the_device` |
| §2 W-09 snapshot leaves nothing | W6, W13 | `w_snap_01` to `w_snap_05`, `w_snap_11` |
| §2 W-10 automount | W5 | `u_lock_01`, `u_lock_03` |
| §2 W-11 handles | W15 | `w_leak_01` to `w_leak_04` |
| §2 W-12 no service or autorun | - | by construction |
| §3 source handles, system disk through VSS | W4, W17 | `u_src_01`, `w_run_01`, share flags by inspection |
| §4 snapshot set, writer failure, timeout, release | W6, W14 | `w_snap_09`, `w_snap_10`, `u_vss_writer_state_*`, `u_vss_async_outcome_*` (writer failure and timeout pure only), no drive letter by construction |
| §5 every field, failed call is an error | W3, W18 | `u_parse_*`, `u_assemble_*`, `u_enum_05`, `w_facts_01` to `w_facts_04`, `w_disk_01` (read only), dynamic, removable, SMART, Storage Spaces pure only: Windows will not make a VHD dynamic (run 51744918614) |
| §6 boot files and BCD | W7, W12, W16 | `w_boot_*`, `u_srcbcd_*` |
| §7 elevated, SeManageVolumePrivilege | W2 | `u_priv_*`, refusal R11 |

REQUEST: lead: §7 `enable_manage_volume` has no caller outside tests, so no run holds SeManageVolumePrivilege (W17 passed without it). E8 should hold the guard for the whole run, or §7 should drop it.

NOTE: S2, Windows calls and how failure is read. Audit of `graft-winf` found no result left unchecked outside `Drop` and cancel paths. Context text per call is in the code, not repeated.

| Failure value | Calls |
|---|---|
| 0 or FALSE, then `GetLastError` | DeviceIoControl, ReadFile, WriteFile, FlushFileBuffers, CloseHandle, FindNextVolumeW, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, GetVolumePathNamesForVolumeNameW, QueryDosDeviceW, GetSystemDirectoryW, GetWindowsDirectoryW, GetLogicalDrives, SetVolumeMountPointW, GetDiskFreeSpaceExW, GetFirmwareType, OpenProcessToken, GetTokenInformation, LookupPrivilegeValueW, AdjustTokenPrivileges (plus `ERROR_NOT_ALL_ASSIGNED`), GetExitCodeProcess, GetProcessTimes |
| NULL or INVALID_HANDLE_VALUE | CreateFileW, FindFirstVolumeW, OpenProcess, LoadLibraryExW, GetProcAddress |
| INVALID_FILE_ATTRIBUTES | GetFileAttributesW |
| status other than ERROR_SUCCESS | RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegEnumValueW, RegEnumKeyExW |
| negative NTSTATUS | BCryptGenRandom |
| failed HRESULT | CoInitializeEx, CoInitializeSecurity, VSS methods |
NOTE: W19 follow-up. `release` is red on main 129c41c (run 51750528916): T-REL-03, the two builds of `graft-gui.exe` differ, `graft.exe` does not. Cause: graft-gui is its own workspace, so cargo puts the absolute folder of graft-core, engine and cli into their `-C metadata`. Reproduced on Linux too.
NOTE: `crates/graft-gui/tools/stable_ids.rs` is a rustc wrapper that fixes that value for `graft_*` crates. With it both exes are identical and `release` is green: probe/gui-rebuild f407979 run 51780044055, which includes winf/w19-dx12.
REQUEST: lead: `scripts/build-release.ps1`, only around the graft-gui build: compile the wrapper with `rustc --edition 2021 -O` into `target\stable_ids.exe`, set `$env:RUSTC_WRAPPER` to it, remove it after. The 5 lines are the diff on probe/gui-rebuild. The other way is graft-gui as a root workspace member, which puts eframe in the root lock and under msrv.
NOTE: W19 the glow window exits on windows-2022 (`egui_glow requires opengl 2.0+`). winf/w19-dx12 draws with wgpu on DirectX 12 and opens there (probe run 51774907219). Adds `gpu-allocator`, `presser`, `range-alloc`, `pollster`, no new licence exception.
REQUEST: lead: merge winf/w19-dx12.
READY: winf/w19-dx12 15a4e1c run 51776256179 only `release` red, as on main
READY: winf/s1-coverage 7ee05dc run 51775417258 only `release` red, as on main
READY: winf/w19-rebuild 76fce1e run 51780896766 only `release` red until the request above; contains s1-coverage
NOTE: S3, stacked on winf/w19-rebuild to keep this file free of conflicts. Already covered: sector arithmetic (`u_align_*`), `WinError` text (`u_error_*`), serial decision (`u_winf_serial_*`). Eleven mutants on the size arithmetic, three survived (transfer count past `usize`, head length past 32 bits), `tests/overflow_tests.rs` catches them.
READY: winf/s3-pure-tests b752b55 run 51783574704 only `release` red until the build-release request above; contains winf/w19-rebuild
NOTE: the `build-release.ps1` request above is withdrawn. `lead/gui-member` 424c140 (run 51775024471, all green) already fixes T-REL-03 by making graft-gui a workspace member. The wrapper is deleted, merge that branch instead.
NOTE: winf/w19-dx12-member is winf/w19-dx12 and winf/s3-pure-tests on top of lead/gui-member 424c140, so both merge without a conflict in `graft-gui/Cargo.toml` or the deleted gui lock. The root lock gains the same four crates at the same versions. Its `ownership` job stays red until lead/gui-member is on main.
READY: winf/w19-dx12-member d806c8a run 51786220529 only `ownership` red (the lead commit under it), `release` green. Merge lead/gui-member first.
NOTE: W20 started only on the part that does not need E8: `graft-gui/tests/perf_tests.rs`, `m_gui_04` (T-GUI-04). A 300 GB mock copy through the engine, worst frame 2.6 ms (headless layout and tessellation, no GPU present), 5 minutes in release. A planted 150 ms frame fails it. The real session on Windows still waits for `E8 merged`.
REQUEST: lead: the test is compiled out of debug builds, add to the `gui` job: `cargo test -p graft-gui --release --locked --test perf_tests`.
READY: winf/w20-frame-time 9a87158 run 51813037985, all green
NOTE: `winf-live` on main 7155b64 (run 51811350602) failed in `w_leak_04`: `WriterFailed`, WMI Writer, state 9, HRESULT 0x800423F3, which is VSS_E_WRITERERROR_RETRYABLE. The same commit passed on its branch (run 51787920490).
NOTE: winf/vss-writer-retry makes a new snapshot set for that one code, 10 s apart, three attempts inside the caller timeout, then refuses as before. The decision is `retries_writer`, tested on Linux; the loop itself has no test, a failing writer cannot be produced on demand.
REQUEST: lead: merge it, or say the first retryable failure should refuse. Separately, WINF-CONTRACT §4 and FR-S-05 refuse for the NTFS writer only, the code refuses for any failed writer. Which is meant?
READY: winf/vss-writer-retry f7ad2fa run 51851824782, all green; contains winf/w20-frame-time
DONE: W20
NOTE: W20: on Windows the window is a `Session` over `graft_cli`; the source disk is never offered, nothing is preselected, a real run needs a records folder. `SimulatedSession` now goes through `preflight` and `transfer`; its pretend source has no drive letter, or R17 refuses it on Windows.
NOTE: whole window run on windows-2022 (branch probe/gui-real, run 51859189818): `Shell` + `MachineSession`, VHD to VHD, PASS 238/238, payload equal. Only the probe reads a virtual disk as the source; nothing of it is on this branch. No run has seen a real PC.
REQUEST: lead: nothing sets `copy_millis` or `verify_millis`, every verdict report says 0 ms.
READY: winf/w20-real-session 75eeaa4 run 51903543255, all green
NOTE: W21 measured before code, probe/winre, boot-test run 51965604659. Source: `reagentc /info` Enabled, partition 4; boot store has a `ramdisk=` loader, a device options entry and `recoverysequence` on the default loader; `ReAgent.xml` `WinreLocation` names the disk GUID and byte offset. Copy: `ReAgent.xml` equals the source's and names the source disk, the fresh `bcdboot` store has no recovery entry, status Disabled.
NOTE: tried offline `reagentc /setreimage /path <copy> /target <copy>`: exit 0, source `ReAgent.xml` and store unchanged, the copy's XML got `ImageLocation`, `WinREStaged` 1, `InstallState` 0; still Disabled, and `reagentc /enable` on the booted copy said 1614 image not found. Not used. Plan: the boot writer adds the two entries to the destination store with `bcdedit /store` and points the copied `ReAgent.xml` at the destination disk, only when the source's says enabled.
NOTE: W21 cause found: ReAgentc takes a loader as Windows RE only if it has element 46000010 = true (`bcdedit /set {id} custom:46000010 yes`); the client's plain `bcdedit /enum` does not show it. Measured on windows-2025 and windows-11-arm: rebuilt entries read Disabled without it, Enabled with it, on the system store and on a /store file. The copy's log said "WinRE Guid could not be determined (0x2)".
NOTE: W21 second cause, the copy said `BCD recovery entry points to invalid location` with `Winre.wim` present: `with_devices` switches automount off before the snapshot, so the copy's Windows inherits automount off, `mountvol` shows the new recovery volume `NOT MOUNTABLE UNTIL A VOLUME MOUNT POINT IS CREATED`, and it reads Disabled until the volume is mounted once. It is the user's setting on the copy, not only recovery: new drives would get no letter.
REQUEST: lead: `graft-cli/src/windows.rs` `with_devices`, move `AutoMountGuard::disable` and its `RestoreOnDrop` from above `mounted_copies` to just above `lock_volumes`, so the snapshot holds the user's own setting and nothing is written before automount is off (FR-W-03). Exact diff is in probe/w21-verify 90b92b5. Merge it with winf/w21-winre; without it boot-test stays red on WINRE.
NOTE: W21 proof, probe/w21-verify 90b92b5 (main 6e397db + winf/w21-winre + that diff), boot-test run 52035913153 green, ci run 52035913133 green: source Enabled, copy Enabled, `NoAutoMount` unset on the copy, `reagentc /boottore` reached the recovery screen.
NOTE: a killed or power-lost run leaves automount off on the source (the guard's Drop does not run), and a later run would copy that setting.
NOTE: `winf-live` on 9015a74 failed once in `live_cli_tests`: `verify` stopped on `GetVolumeInformationW` Win32 error 87 for a volume GUID path, passed on rerun. Intermittent, not traced.
READY: winf/w21-winre 26c0ff3 run 52055901851, only `ownership` red (R95); merge with the REQUEST diff above
NOTE: W22: `build.rs` passes `/MANIFEST:EMBED` and `/MANIFESTUAC` to the MSVC linker for bins; `tests/manifest_tests.rs` reads the built exe in the `gui` job, so `ci.yml` is untouched. Without the arguments it fails (probe/w22-without, run 52056163318). `[[bin]] test = false` so no test harness carries the manifest. The simulation now asks for rights too; `cargo run` from a plain shell fails with error 740.
DONE: W22
READY: winf/w22-elevate 0d26bf2 run 52056159344, all green
NOTE: two W21 lines are only on winf/w21-winre dbe4547: a killed run leaves automount off on the source; `verify` once failed in `winf-live` with Win32 error 87.
NOTE: WINF queue is empty after W22; `volume.rs` and `device.rs` untouched (R99).
NOTE: W23 cause: `verify` lists every volume, and the fresh recovery volume on the destination arrived while automount was off, so it has no mount point and is offline (`IOCTL_VOLUME_IS_OFFLINE` succeeds). `GetVolumeInformationW` on it answers 21, which is kept (247 of 247 passes, run 52108526480), but now and then the first query answers 87 and every later one 21: seen once in about 280 looped runs, run 52103095263 job 161108404658, then 21 at every retry over 9 s. Why Windows gives 87 once is not known.
NOTE: W23 fix: `volume_information` asks once more after 50 ms on 87 only, then the old rule applies; a second 87 still fails. The tests with the measured 87, 21 sequence failed before it. The loop is too rare to prove the fix by itself.
NOTE: a second flake from the same loop, not W23, not traced: `run` ended `BOOT-CONFIG-FAILED`, `bcdboot` exit 31 `BCD strings MUI load failure Y:\Windows\System32\bootstr.dll (2)` (run 52103095263 job 161108404630, one in about 280).

DONE: W23
READY: winf/w23-error87 362b61b run 52114242333 all green, boot-test run 52114247179 green

NOTE: W24: `Finished` carries `RunReport.stopped`; the verdict screen shows `Stopped early: ...` under the headline. `w24_a_failed_run_that_stopped_early_shows_the_verdict_and_why` fails with the line removed from `view.rs`.
DONE: W24
READY: winf/w24-stopped 713ee5f run 52182660268 all green

NOTE: W25 cause: the Windows drive letter just given to the copy was not ready. Run 52176372082 job 161343247801: `bcdboot` exit 31, then `Y:\` answers 21 to every read; 500 ms later the same `bcdboot` call returns 0. Whether it was already not ready before `bcdboot` started is not measured.
NOTE: W25 fix, two guards: `mount` waits (60 s at most) while a new root answers 21; if `bcdboot` fails and a root then answers 21, wait and run it once more. `u_dest_*not_ready*` and `u_dest_a_tool_*` cover the logic; `w_boot_16` takes its own volume offline, where `metadata` still answered and `read_dir` gave 21.
NOTE: W25 proof limit: 667 looped runs with the first guard only (run 52185919741, both attempts) had no failure and never saw 21 at the mount, so the flake did not recur and neither guard has been seen working on it. One wait saw 1005 on `Z:\` (ESP) and the run passed; 1005 is not retried.
NOTE: one `winf-live` runner froze on 50cd07f (run 52230389666 job 161516628448, step timeout not enforced, no log). The rerun passed, and 12 full `graft-winf` live passes did not hang (probe/w25-hang run 52237555069). Cause unknown.
DONE: W25
READY: winf/w25-bcdboot 50cd07f run 52230389666 all green, boot-test run 52230387447 green; contains winf/w24-stopped

NOTE: W25 guard seen working: probe/w25-guards run 52289762833, 932 looped passes of 50cd07f, the mount wait saw 21 on `Y:\` once (job 161710132352) and the pass went green; no `bcdboot` failure, so the second guard was not exercised. One runner (job 161710132561) saw 1005 on `Z:\` in 47 of 93 passes, all green.

NOTE: W26: `Survey.notice` carries `automount_notice` to the Checks screen; a failed query refuses the survey, as in E37. `w26_the_checks_screen_warns_that_automounting_is_off` fails with the line removed from `view.rs`. The `machine.rs` call is compiled for Windows but no test runs it.
DONE: W26
READY: winf/w26-automount 70e2e60 run 52306719868 all green

NOTE: W27: `graft_winf::KeepAwake::request()` holds `ES_CONTINUOUS | ES_SYSTEM_REQUIRED` on its own thread until drop; a refused request is an `Err`. New `windows-sys` feature `Win32_System_Power`, `Cargo.lock` unchanged. `w_power_01` reads `powercfg /requests`: listed only while a guard lives.
DONE: W27
READY: winf/w27-keepawake 9c70842 run 52390260309 all green
NOTE: W28: each candidate lists its volumes in disk order (letter, label, file system, size) or `no volumes`. Both `w28_*` tests fail with the lines removed from `view.rs`.
REQUEST: lead: `DiskFacts` has no partition list, so a disk whose partitions Windows makes no volume for (some Linux layouts, or a volume skipped by D-17) can read `no volumes` while it holds data. Not measured. Say the word if the line should also show the partition style or count.
DONE: W28
READY: winf/w28-disk-contents 0626731 run 52391279144 all green; contains winf/w27-keepawake
NOTE: W29: `Elapsed` from the start of the run; an estimate for copy or verify only after 10 s and 1 % of that step's bytes, none once its bytes are done. Tests drive `App::tick`. The progress bar, unchanged here, already reads 100 % during boot setup and report, before the verdict.
DONE: W29
READY: winf/w29-time-left ccb00fb run 52392194585 all green, boot-test run 52392822193 green; contains W27 and W28

NOTE: W30: the bar is capped at 99 % while bytes are copied and checked, and is not drawn during boot setup, report or done; the line beside the spinner reads `Step n of 5: ...`. No existing test changed: `fraction()` still counts bytes. `w30_nothing_on_the_progress_screen_looks_finished_before_the_verdict` fails with either change undone.
DONE: W30
READY: winf/w30-bar 1d2dc2d run 52455024941 all green

NOTE: W32: `blank, no partition table` when the style is unknown and there are no volumes; a GPT or MBR disk keeps `NO_VOLUMES`. A test covers each and fails with the change undone.
REQUEST: lead: `blank` can overclaim. Unknown means Windows found neither MBR nor GPT, which should also cover a damaged table or a file system or encryption written over the whole disk (not measured). Suggest `no partition table Windows can read; it may still hold data`.
DONE: W32
READY: winf/w32 c90328c run 52622353152 all green

NOTE: W34: one deadline covers snapshot creation and writer retries. Running out is `CreateFailed` naming the step, not `SnapshotError::Timeout`, which has no field for it. Boot-test run 52907420533 green.
DONE: W34
NOTE: W38: merged, see lead.md R110.
DONE: W38
NOTE: W40: both programs link `crates/graft-gui/icon/graft.res` (no new crate), made from `logo/` by `icon/make.py`. Up to 32 px is `graft-mark-small` on the app tile, so it shows on a dark taskbar. A Windows run extracted the icon from both exes (probe/w39-shot).
REQUEST: lead: W40 names both programs, so it adds `crates/graft-cli/build.rs`, outside my lane: the `ownership` job is red on that one file. It is nine lines that link the same `.res`. Keep it, or say and I drop it.
DONE: W40
READY: winf/w40-icon f9ccf27 run 52911925693 green except ownership, boot-test run 52911924451 green
NOTE: W39: Refresh, folder list for both folder fields, Resume, background listing, next step after PASS. Contains winf/w38-colours. `scripts/gui-test` is not on `main`; the screenshots came from a probe workflow (probe/w39-shot, folder probe-shots). Resume through the window has not been run on real disks: its tests use a fake session.
NOTE: W39: a resume that fails after its checks pass prints the reason to the console only, because `resume_on_this_machine` returns just a code; the window shows the code. W37 should return the message.
DONE: W39
READY: winf/w39-app d7f6b02 run 52915258522 all green
NOTE: first real PC (owner, 2026-12-31, build of run 52685097613): `probe` and `plan` ran. 1000 GB SATA source, build 26300, UEFI, secure boot on, ready to be copied. Only USB sticks as other disks, so R02 and R05 refused as they should. No `run` yet. R05 gives bytes only and does not say that the last partition, ending at the disk's end, sets the size.

NOTE: W35, W36: done and in `main` (R113). W36 restores at the next start instead of asking first: it only puts back what GRAFT changed, and skips a folder whose run is still going.
DONE: W35
DONE: W36
NOTE: W36 has made `main` red until W41 is in: its kill test runs just before `w_cli_01`, which then fails with MSMQ Writer state 7, HRESULT 0x800423F2 (runs 53033366493, 53103625575, 53103833628). With W41 merged in, the same tests passed (run 53104143205, one run). Inferred, not measured: the killed run leaves the writer busy.
REQUEST: lead: after a killed run, `resume` with the same evidence folder refuses `run lock left by dead process N; reclaim it explicitly`, and no command reclaims it (`RunLock::reclaim_stale` has no caller). The person has to delete `<evidence>/run.lock` by hand and nothing says so.
DONE: W41
READY: winf/w41-writer-retry f95f5e4 run 53103067916 all green, merge this first
NOTE: W39, W40: `origin/main` merged in again (`build.rs` now does both the commit hash and the icon). Their only red job is the `w_cli_01` failure above (plus `ownership` for W40).
NOTE: W37: start-up errors and panics show a dialog; snapshot, in-use volume and automatic mounting warnings are on the result screen and in the run log; Windows shutdown is heard by a hidden window; `bcdboot` and friends open no console. A Windows run showed subsystem 2, the window with no console, and the dialog for a forced start-up error (probe/w37-shot). The shutdown window is tested by sending it the messages, not by shutting a PC down. Stacked on W39, W40 and W41.
REQUEST: lead: W37 edits `graft-cli/src/lib.rs` (a list of what was said, so `Stop::report` reaches the window), outside my lane.

NOTE: W43: `make.py` writes `graft.res` (for `graft.exe`) and `graft-gui.res`, each with the icon and its version resource; `graft-cli/build.rs` is unchanged. After a version bump, run `make.py` again; `w43_each_program_names_itself_and_its_crate_version` fails until then. Both version tests fail with the old resource file.
DONE: W43
READY: winf/w43-version c9f9eaf run 53143460631 all green
NOTE: `clippy --features live-vhd` on windows-msvc fails `format_collect` in `graft-winf/tests/mounted_live_tests.rs:21`; CI does not lint that feature.
NOTE: W42 is not ready: CI is green, but its boot test fails in some runs (3 of 6; 0 of 2 without it). Finding out why.

NOTE: W42: the boot failures were the test, not D-70. The test VM sometimes restarts instead of powering off; the start-up task then runs `migrate.ps1` again, which adds a second 1 GB partition to the destination. Log `probe/w42-a` (`host.log`): two `AGENT started` in the migrate phase, then `USEDDISK partitions=4`, and the copy has an 8th partition.
NOTE: W42: forcing one restart on `main` without D-70 gives the same failure (`probe/restart-noguard`, run 53205506158). With `main` merged, D-70 passed CI and the boot test.
NOTE: W42: the German `parse_enum_all` sample is written by hand, not captured.
REQUEST: lead: `scripts/boot-test/agent.ps1` should run `migrate.ps1` once per install: skip it and shut down if `C:\graft-test\migrating` exists, and create that file before the call (`probe/restart-guard2`: with the restart forced, run 53218337285 passes). The install phase can also hang twice in a row (run 53205512524).
DONE: W42
READY: winf/w42-no-buffering f6fa214 run 53205956956 all green, boot-test run 53205955409 green
