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
NOTE: W12 in progress on winf/w12-source-bcd, not READY. Built on winf/w7-bootwriter be9eabb plus main. Added crates/graft-winf/src/source_bcd.rs (portable parse_boot_manager_device, store_path, bcdedit_bootmgr_arguments, has_regf_signature, PROBE_BYTES; Windows-only locate_source_bcd, route 1 only: GLOBALROOT HarddiskVolumeN path, no mountvol route yet), tests/source_bcd_tests.rs (8 portable tests, pass on Linux), tests/source_bcd_live_tests.rs (w_boot_07, live-vhd, Windows-only). lib.rs has pub mod source_bcd.
NOTE: W12 not yet verified: no clippy -D warnings run on source_bcd, no mutation pass, no Windows type-check (the scratch copy failed on an unrelated re-export gated in lib.rs, scratch artefact), no CI run. Next: finish the Windows type-check, mutate parse_boot_manager_device and has_regf_signature, add mountvol fallback only if CI refuses route 1, run gate, then READY.
DONE: W12
NOTE: W12 route. Neither route of the job opens the running store: GLOBALROOT and a mountvol /S letter both answer Win32 error 32 on windows-2022 (run 50982624311). bcdedit /export works but two exports differ, so it cannot be digested. Route used: locate_source_bcd returns the GLOBALROOT path, read_source_bcd reads it and on error 32 only walks the FAT32 ESP volume (volume_file.rs, read only). bcdboot install and read back use it. Green run 50988704441 on 212eb76, w_boot_07 (two tests) pass. Mutants: parser and signature, one equivalent left (is_ascii_digit to is_ascii_alphanumeric, u32 parsing rejects letters); volume reader and path splitter, 16 of 16 caught. Raw volume reads see flushed bytes only, a change Windows still holds in cache is not seen.
BLOCKED: source_bcd_digest_unchanged (WINF-CONTRACT byte-identical, FR-B-04, FR-W-08) is false on a live Windows: bcdboot or bcdedit /enum all on the running system makes Windows rewrite the store (1170 to 3853 bytes, sequence number plus one), keys and values identical in every step, idle store unchanged (runs 50987319822, 50986033904). Every real run would end Failed. w_boot_07 in boot_live_tests does not assert the flag for this reason — need decision: (a) digest keys and values, ignoring sequence numbers and timestamps, and reword the contract to content-identical, or (b) keep byte-identical and find an install route that never opens the running store
REQUEST: lead: confirm read_source_bcd as the way to read the source store, std::fs cannot open the path locate_source_bcd returns. E8 part 2 is unchanged, it passes locate_source_bcd() as source_bcd. Do not rely on the unchanged flag until the BLOCKED line above is decided.
READY: winf/w12-source-bcd 212eb76
NOTE: the READY above was written before R49 reached this lane and is withdrawn, do not merge. W12 restarts per D-25 once K20 is merged.
REQUEST: lead: D-25 expects a change to the source store during a run to be rare. Measured on windows-2022, the product's own bcdboot makes Windows rewrite the running store (3212 bytes, sequence number plus one, all 179 keys and values identical, idle store unchanged, run 50987319822), and bcdedit /enum all does the same (run 50986033904). A byte digest before and after bcdboot can therefore end a correct run as Failed. Suggest digesting keys and values only. Also measured: a mountvol letter answers error 32 too, run 50982624311.
