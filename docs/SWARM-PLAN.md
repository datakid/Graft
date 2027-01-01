# GRAFT — Swarm Plan

Document ID: GRAFT-SWARM
Owner: LEAD. Nobody else edits this file.
Authority: this plan overrides personal judgment. `docs/CONTINUATION-GUIDE.md` stays binding. If they conflict, `docs/CONTINUATION-GUIDE.md` §0 and §2 win.

---

## 1. Roles

| Lane | Who | Scope |
|---|---|---|
| LEAD | manager | plan, CI, merges, audit suite, fixtures, docs, status honesty |
| CORE | agent 1 | `graft-core` |
| ENGINE | agent 2 | `graft-engine`, `graft-cli` |
| WINF | agent 3 | `graft-winf` (new crate, Windows only) |

The human relays links only. Agents never ask the human anything. Questions go to LEAD through the notes file.

## 2. Rules

| # | Rule |
|---|---|
| R1 | Read this file, `docs/CONTINUATION-GUIDE.md`, `docs/STATUS.md` first. Then read `docs/swarm/jobs-<lane>.md`. Work only on your lane, in the order of that file, and read it again after every `DONE`. It overrides the numeric order in section 7. |
| R2 | No decision outside this plan. When blocked or unsure: write one `BLOCKED` line in your notes file, skip to the next task, never guess. |
| R3 | Edit only files you own (`.github/ownership.tsv`). Need a change elsewhere: write one `REQUEST` line in your notes file addressed to the owner. |
| R4 | Never weaken a test. Never `#[ignore]`, never `#[allow]`, never comment out, never add a Rust code comment. A wrong test is fixed in its own commit with the clause that justifies it. |
| R5 | Classify every failing test A (code wrong), B (test wrong) or C (spec ambiguous) in the commit body before fixing it. C means stop and write `BLOCKED`. |
| R6 | Reports are ultra concise (section 9). No fluff, no praise, no effort narration, no plan restatement, no headers, no emoji. |
| R7 | No dependency changes, no `Cargo.lock` changes, no edits to root `Cargo.toml`. Request them. |
| R8 | No credentials, keys or tokens in any file, commit, note or report. |
| R9 | `docs/SPEC.md`, `docs/TEST-PLAN.md`, `docs/REFUSALS.md`, `docs/DEFINITION-OF-DONE.md` are frozen. |
| R10 | No claim that anything works, is tested, verified or safe. `docs/STATUS.md` and `README.md` belong to LEAD. |
| R11 | Live tests (need a VHD, a tool or a real disk) live behind a `live-*` cargo feature. A test that returns early when its environment is missing is forbidden. |
| R12 | Three failed attempts at one failure class: write `BLOCKED`, move on. |
| R13 | Test names trace to TEST-PLAN. `t_<group>_<nn>_<slug>` runs exactly the procedure of that id and asserts its expected result, one file per id. `m_<group>_<nn>_<slug>` rehearses a live id on a mock and never counts as covering it. `u_<group>_<slug>` is any other test. Renaming never deletes, merges or weakens a test. |

## 3. Branches and merging

| Item | Rule |
|---|---|
| Branch names | `core/<topic>`, `engine/<topic>`, `winf/<topic>` |
| Base | `origin/main`. Rebase when LEAD notes a new main in `docs/swarm/lead.md`. |
| Push | only to your own branches. Never to `main`. |
| Merge request | append `READY <branch> <sha>` to your notes file |
| LEAD merges when | CI green on the branch, diff passes ownership, notes show READY |
| Commits | conventional commits, one logical change each: `type: one-liner` |
| Before every push | the four commands in section 6, all exit 0 |

Notes files: `docs/swarm/core.md`, `engine.md`, `winf.md` (owned by the lane), `lead.md` (LEAD). Entry formats: `BLOCKED: <what> — need <decision>`, `REQUEST: <owner>: <change>`, `READY: <branch> <sha>`, `DONE: <task id>`.

## 4. Baseline at Wave 0

Measured locally on Rust stable with `--locked`. The pinned 1.83.0 and the declared MSRV are verified by CI only.

| Check | Result |
|---|---|
| build | passes after 4 compile fixes (fat32.rs x2, graft-cli lib.rs x2) |
| fmt | clean after one `cargo fmt --all` baseline |
| tests | 199 pass, 8 fail |
| clippy `-D warnings` | 17 findings, 1 is a compile error in a test |
| audit suite | 14 of 14 pass after scanner fixes (4 scanner bugs, bucket B, each re-proved by mutation) |
| traceability gate (`trace_gate_complete`) | red: 95 misnamed tests, 5 missing ids (T-EVID-4..8), 7 ids implemented in two files (T-RES-1..7) |
| selfcheck | `0 failure(s)` |
| synthetic `run` | exit 3, `INCOMPLETE`, as required |

Failing tests and decisions:

| Test | Class | Owner | Decision |
|---|---|---|---|
| `t_gpt_11_guid_wire_order` | B | CORE | Code is right. The `to_canonical` assertion has bytes 7 and 8 swapped. Canonical bytes of `C12A7328-F81F-11D2-...` end `F8 1F 11 D2`. TEST-PLAN T-GPT-11 only constrains wire order. |
| `t_plan_04_gpt_reservations` | C, decided D-01 | CORE | See D-01. |
| `t_plan_20_windows_used_ratio` | triage | CORE | Likely B: the fixture already has non-zero `used_bytes`. |
| `t_fat_02`, `t_fat_09`, `t_fat_11` | triage | CORE | FAT32 reader: loader lookup, path lookup, cluster chain. Likely A. |
| `t_verify_03_mismatch_has_offset_and_digests` | triage | ENGINE | Verdict is `Incomplete`, expected `Fail`. Check whether the injected flip lands inside a verified segment. |
| `vector_gate_complete` | expected red | LEAD | 8 vectors need real captures. Stays red. CI reports it, never hides it. |

Clippy findings: `graft-core` fat32.rs range contains, policy.rs sort_by_key, verdict.rs derivable Default. `graft-engine` runner.rs unused mut, guarded.rs unnecessary closure, mock.rs same-type cast, engine_tests.rs 9 unused mut, one `match` to `if let`, and one loop that never loops (error).

### Decisions

| ID | Decision |
|---|---|
| D-01 | GPT end geometry for 512-byte sectors: backup structures occupy the last 33 sectors, `last_usable_lba = N - 34`, first usable stays 34. Today's code reserves 34 at the end, which refuses a source ending at its own last usable LBA on an equal-size destination (T-HW-05). Fix `layout.rs` and `t_plan_04` together. Keep T-PLAN-07 passing. Add one test: equal-size destination accepts a source whose last partition ends at `N - 34`. |
| D-02 | `Cargo.lock` is committed. `blake3` is locked at 1.8.0 because 1.8.9 pulls `cpufeatures` 0.3, which needs Rust 1.85, newer than the pinned 1.83.0. |
| D-03 | CI proves two toolchains: the pinned one in `rust-toolchain.toml` and `stable`, plus the declared MSRV. If your sandbox cannot install the pinned one, use `RUSTUP_TOOLCHAIN=stable` locally. A CI failure on the pinned one is yours to fix. |
| D-04 | Formatting is default rustfmt, no `rustfmt.toml`. Run `cargo fmt -p <your crate>` only. |
| D-05 | Windows dependencies allowed: `windows-sys` 0.59 only, features limited to the list in section 8. A `windows` crate for VSS is requested at Wave 3. |
| D-06 | The protective MBR Graft writes matches what Windows writes for a GPT disk: type `EE`, start LBA 1, `SizeInLBA` is `0xFFFFFFFF` at every disk size, start CHS `00 02 00`, end CHS `FF FF FF`, boot code and disk signature zero. Evidence: `fixtures/vectors/protective_mbr.hex` from diskpart, size field `FFFFFFFF` on a 262144 sector disk. Today `Mbr::build_protective` writes `N` below 2^32 sectors, which matches neither Windows nor the UEFI value `N - 1`. |
| D-07 | GPT geometry follows the sector size. Entry sectors `E = 16384 / sector_size` (32 for 512, 4 for 4096). First usable LBA `2 + E`, last usable LBA `N - (2 + E)`, backup entry array at `N - 1 - E`, backup region the last `1 + E` sectors. For 512 this is D-01 unchanged. Evidence: `gpt_header_512` from Windows (34 and `N - 34`) and `gpt_header_4096` from sgdisk (6 and `N - 6`). Today the planner and `runner.rs:124` use 34 and 33 at every sector size. |
| D-08 | A GPT partition name holds up to 36 UTF-16 units and is not required to end in a NUL. 36 units are accepted and round-trip, 37 are `Err(NameTooLong)`. T-GPT-09 is amended from 35 and 36 to 36 and 37. Reason: T-PLAN-01 copies names verbatim, and refusing a legal 36 unit name on a source disk would block a migration for no safety gain. |
| D-09 | A GPT entry name that is not valid UTF-16 (an unpaired surrogate) is rejected at decode with a new `GraftError` variant, so `GptTable::parse` fails and the run refuses. A lossy decode would write a different name than the source holds. FAT long names stay lossy because they are only compared against known paths, never copied. |
| D-10 | T-GPT-03 is amended. All 92 single bit flips are rejected, none accepted. Bytes 16 to 91 give `HeaderCrc`. Bytes 0 to 7 give `BadSignature` and bytes 8 to 11 give `UnsupportedRevision`, because a wrong signature or revision is the more useful answer. Bytes 12 to 15 give `InvalidHeaderSize` or `HeaderCrc`, the test computes which from the flipped size and asserts that exact error. |
| D-11 | Page file and hibernation: the volume root is checked for `pagefile.sys`, `swapfile.sys` and `hiberfil.sys` with `GetFileAttributesW`. Present means flagged. `ERROR_FILE_NOT_FOUND` and `ERROR_PATH_NOT_FOUND` mean absent. Any other error is an error, never absent. `GetSystemFileCacheSize` is not used, the Win32_System_ProcessStatus feature is not enabled. |
| D-12 | Encryption: read the first sector of the volume device, flagged when bytes 3 to 10 are `-FVE-FS-`. A failed read is an error. The `windows` crate stays unapproved, no COM, no WMI. |
| D-13 | Storage Spaces member: `BusTypeSpaces`, or a GPT partition type GUID `E75CAF8F-F680-4CEE-AFA3-B001E56EFC2D` (listed as the Storage Spaces partition type). The GUID lives as a constant in `parse.rs` with a `u_parse_` test. |
| D-14 | `w_io_01` on a 4096 byte sector device is dropped from the live job, diskpart cannot create one. The 4096 geometry is covered by the sgdisk vector tests and the mock. The plan row stays and is marked as dropped in the traceability table. |
| D-15 | The first winf-live run shows a diskpart VHD reports an empty serial, bus type `FileBackedVirtual`, 512 byte sectors. Production `open_destination` keeps refusing an empty serial, a live test asserts `OpenError::EmptySerial` for the VHD. Under feature `live-vhd` only, `open_destination_vhd(index, expected_bytes)` identifies the disk by index, bus type `FileBackedVirtual` and exact capacity, and refuses anything else. The live job exports `GRAFT_LIVE_VHD_DISK` and `GRAFT_LIVE_VHD_BYTES` for it. No other path accepts an empty serial. |
| D-16 | `windows-sys` feature `Win32_System_SystemInformation` is allowed for `GetSystemDirectoryW` and `GetWindowsDirectoryW`. The system and boot flags come from those calls, never from environment variables. Section 8 lists it. |
| D-17 | `enumerate_disk_facts` per volume errors. A volume whose extents call fails with `ERROR_NOT_READY`, `ERROR_INVALID_FUNCTION` or `ERROR_NO_MEDIA_IN_DRIVE` has no disk and is skipped. A volume on a disk whose `GetVolumeInformationW` fails with `ERROR_UNRECOGNIZED_VOLUME` or `ERROR_ACCESS_DENIED` is kept with an empty `fs` and `label`, it still occupies the disk. Every other error is returned and fails the whole call. Each rule has a `u_assemble_` or `u_enum_` test. |
| D-18 | `system_flag` is the disk of the volume of `GetSystemDirectoryW`, `boot_flag` the disk of the volume of `GetWindowsDirectoryW`, a volume with several extents is one `VolumeFacts` per extent, the mount point is the first name `GetVolumePathNamesForVolumeNameW` returns. R04 treats both flags alike. Known gap, written in WINF-CONTRACT: an ESP on a different disk than the Windows directory is not flagged. |
| D-19 | D-11 amended: `GetFileAttributesW` on an in-use `pagefile.sys` returns `ERROR_SHARING_VIOLATION` (32), seen on windows-2022. That means present, for `pagefile.sys`, `swapfile.sys` and `hiberfil.sys`. `ERROR_ACCESS_DENIED` stays an error. |
| D-20 | Superseded by D-22. The `windows` crate is not added. |
| D-21 | `boot_id` is exact. W9 rounded the boot time to a minute, and a boot time within 16 ms of a half minute yields two ids across two calls, so a live lock could be read as stale. `boot_id()` is the creation time of the System process (pid 4) as lowercase hex of the 64 bit FILETIME: `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` then `GetProcessTimes`. No arithmetic on the tick count. A failed open is a `WinError`, the caller maps it to "unknown" and never reclaims a lock on it. Job W10. |
| D-22 | VSS without the `windows` crate. `IVssBackupComponents` is declared in `vsbackup.h`, which the `windows` crate does not cover, so D-20 is void. W6 declares the interfaces by hand in a module that compiles on every OS (`vss_abi.rs`): `#[repr(C)]` vtables with every slot of the tables in `docs/WINF-VSS-ABI.md`, `VssSnapshotProp`, the constants. A test parses those tables and compares them with `offset_of!`, so the doc and the code cannot drift. `vssapi.dll` is loaded from System32 with `LoadLibraryExW` and `LOAD_LIBRARY_SEARCH_SYSTEM32`, `CreateVssBackupComponentsInternal` and `VssFreeSnapshotPropertiesInternal` come from `GetProcAddress`. `windows-sys` features `Win32_System_Com` and `Win32_System_LibraryLoader` are added to section 8. Backup type is `VSS_BT_COPY`, context `VSS_CTX_BACKUP`. A writer in a state from `VSS_WS_FAILED_AT_IDENTIFY` to `VSS_WS_FAILED_AT_BACKUPSHUTDOWN` refuses the copy and the message names the writer and its HRESULT. The device path comes from `GetSnapshotProperties`, not from writer metadata (WINF-CONTRACT section 4 is corrected). Timeouts: 120 s per asynchronous step, `Cancel` then refuse on expiry. |
| D-23 | No firmware writes. Captured on windows-2022 (UEFI, `fixtures/bcd/`): `bcdboot C:\Windows /s T: /f UEFI` exits 0, writes `\EFI\Microsoft\Boot\bootmgfw.efi`, `BCD` and also `\EFI\Boot\bootx64.efi` with the same SHA-256 as `bootmgfw.efi`, and leaves `bcdedit /enum firmware` byte-identical before and after. So the destination starts through the UEFI fallback path and the product never changes the boot order of the PC it runs on. `BootWriter::register_firmware_entry` becomes `ensure_fallback_loader` (job E16): verify `bootx64.efi` equals `bootmgfw.efi` by digest, copy it from `bootmgfw.efi` when missing, verify again. T-BOOT-01, FR-B-01, LIMITS and the contract are rewritten to match. `bcdedit` prints device elements as `partition=<drive letter>:` while the volume is mounted, so `read_back` maps the letter to the disk GUID and partition GUID through the volume extents WINF already enumerates. A host firmware entry is not built. | 
| D-24 | ENGINE S3 notes, decided. (a) Verification reads back every table region the run wrote: protective MBR (LBA 0), primary header, primary entries, backup entries, backup header. Raw bytes are compared with the bytes that were written before anything is parsed. Any difference is `Fail`, an unparsable region too, never an error return. A destination read error during this read-back is `Incomplete`. (b) Every run that wrote at least one byte to the destination ends with `verdict.txt`, on every exit including an error after the table was destroyed: `Aborted` for a failed write, `Incomplete` for a failed read, `Fail` for a proven mismatch, each with the error text on the second line, never `Pass`. A run that fails before its first destination write leaves no verdict, as today. (c) The S3 matrix cells that pin today's gap (bit flip at 450, at the last sector, read errors and bit flips at 512) are updated to the new outcomes in the same commit. Job E17. |
| D-25 | The source BCD is read from the raw EFI system partition, never through the file system of the running Windows. CI run 50978873342 on windows-2022: opening `\\?\GLOBALROOT\Device\HarddiskVolume3\EFI\Microsoft\Boot\BCD` fails with `ERROR_SHARING_VIOLATION` (32), the running store is held open. A drive letter from `mountvol` names the same file and is expected to fail the same way (inferred, not run). So the source disk is opened read-only, its one ESP is found in the GPT and the file is read with the `graft-core` FAT32 reader. `bcdedit` is not used for this. A change to the store by Windows itself during a run is reported as changed, which fails safe. CORE adds the file reader (K20), WINF the rest (W12). |
| D-26 | Replaces D-25. The source store is proven untouched by content, not by file bytes. Measured on windows-2022: `bcdboot` and `bcdedit /enum all` on the running system make Windows rewrite its store file (sequence number plus one, every key and value identical, runs 50987319822 and 50986033904), so a byte digest ends a correct run as Failed. FR-B-04 asks that the source boot configuration is left untouched, content identity meets it. The configuration is read from the registry key `HKLM\BCD00000000`, which is the loaded system store: all keys, value names, types and data in one canonical serialisation, compared before and after. LEAD probe run 51101406363: the key is readable and identical at idle, after `bcdedit /enum all` and after `bcdboot` to a VHD ESP. No raw volume read, no hive parser, no change held in cache is missed. Any key or value that cannot be read is an error, never skipped. |
| D-27 | A journal detail never contains a line break. `JournalEntry::new` and `encode` replace each `\r` and `\n` with one space. Without this a multi line error message writes a journal that `parse` rejects, and the run cannot be resumed. |
| D-28 | One snapshot set covers every copied volume (FR-S-01, FR-S-02, answers the WINF contract 4 request). A copied partition whose volume has a drive letter or folder mount point is read through that set. ESP, MSR and volumes without a mount point are read raw. A mounted volume on the source disk, other than the ESP, that is not NTFS is refused with R20. Jobs K22, E24, W14. |
| D-29 | Resume is a new run in a new run directory that goes through every phase in order, the journal never re-enters a phase. The plan is the frozen `plan.json` of the old run, and a source whose partition bounds differ from it is refused. PartitionTable compares the destination table with the plan and writes nothing (FR-R-05). Copy reads each segment from a fresh snapshot and writes it unless the destination range already has the same digest (FR-R-04). Then Flush, Verify, BootConfig, Report as in a run. The old manifest must parse, an unterminated final line is dropped, a record that matches no segment of the plan refuses (FR-R-06). Destination serial, size and model must match (FR-R-03). The exit code is the verdict's. Jobs K22, E23. |
| D-30 | `run` takes `Option<&mut dyn BootWriter>`. With a writer, BootConfig calls `install_boot_files`, `ensure_fallback_loader` and `read_back`, and the boot checks come from the writer only. A failed step stops the sequence: `Install` and `StoreMissing` are `Failed`, `StoreUnreadable` is `Unverified`. Without a writer the current `check_boot_configuration` stays, so a mock run is never PASS. The Windows writer mounts the destination ESP and Windows volume under temporary drive letters itself and removes them on every path. Jobs E25, W16. |
| D-31 | Every run gets its own run id, UTC time and process id, and never reuses a directory (FR-E-01). The run lock is `<evidence directory>/run.lock`, the same file for `run` and `resume`. Job E26. |
| D-32 | The second confirmation of FR-W-02 is `--confirm-destroy "ERASE <destination serial>"`, required by `run` and `resume`. Anything else is refused before the first write. Job E27. |
| D-33 | Without `--seed` the seed is 32 bytes from the operating system: `graft_winf::os_random` (`BCryptGenRandom` with the system preferred generator) on Windows, `/dev/urandom` elsewhere. A failed read refuses the run (FR-P-06). Jobs W18, E28. |
| D-34 | `run` requires `--evidence`. Without it the run is refused, a journal that is not on disk is no journal (FR-R-01). Job E28. |
| D-35 | Every `run` prints all findings. A run with warnings needs `--accept-warnings <destination serial>`, otherwise it is refused before any write. The accepted codes and the typed serial go into the evidence directory. No flag touches a refusal (FR-C-06). Job E28. |
| D-36 | `graft verify --evidence <run directory>` opens the destination read only and writes nothing. It checks the destination table against `plan.json`, the boot loader on the ESP, that the manifest marks every planned segment verified, and re-hashes the partitions the boot step never mounts. ESP and Windows are changed by the boot step, so it names them as not re-hashed. Exit 0 all checks hold, 1 a check fails, 3 a check cannot be made. `report` stays the command that prints the recorded verdict. Job E28. |
| D-37 | Duration class of a plan, by total bytes to copy: `short` below 100 GiB, `long` below 500 GiB, `very long` from there (FR-P-08). Job K24. |
| D-38 | D-17 amended, answers the WINF W16 request: a volume that has a disk and whose `GetVolumeInformationW` fails with `ERROR_NOT_READY` (21), seen on a volume that arrived while automount was off (run 51252926443), is kept with an empty `fs` and `label`. An empty `fs` is never NTFS, so a mounted source volume in that state is refused by R20. Job W18. |
| D-39 | `SourcePartition::index` is the rank of the partition by first LBA, starting at 1, set by whoever builds `SourceFacts`. It is not the Windows partition number and not the GPT entry slot, and `windows_partition_index` uses the same numbering. A disk whose entries or Windows numbers are out of LBA order is supported. R15 for unordered partitions means the facts are inconsistent. Answers the CORE K24 request. Job W18. |
| D-40 | `SourcePartition::classify` gives `Basic` for the basic data type. Only the partition that holds the running Windows is `Windows` (`reclassify_as_windows`), and `evaluate` gives R15 when any other partition claims it. Found on the owner's Windows 11 disk, which has two basic data partitions. Jobs K25 and W18. |
| D-41 | When verification found a mismatch, BootConfig does not call the `BootWriter`. A copy known to be wrong is never made bootable. The boot checks are recorded as `Unverified` with that reason and the verdict stays `FAIL`. Answers the ENGINE E25 note. Job E29. |
| D-42 | Before it writes the protective MBR and the primary GPT, PartitionTable writes zeroes over the range the backup entries and header will occupy and flushes. An interrupted run then cannot leave the disk's old backup GPT beside a new primary. This is the invalidation that FR-W-02's second confirmation covers. FR-W-05 order is unchanged. Answers the ENGINE E27 note. Job E29. |
| D-43 | A volume that is not ready for the first sector read counts as encrypted, so it is never reported unencrypted unread, and a source volume in that state gives R08. Extends D-38, answers the WINF W18 request. |
| D-44 | NFR-07: `run` and `resume` test the `CancelToken` before each segment of Copy and of Verify, and before BootConfig. A cancelled run ends `ABORTED` with journal, manifest and evidence written, and can be resumed. The engine publishes the phase and the bytes written and verified through a shared value another thread can read. Job E30. |
| D-45 | `graft-gui` is `crates/graft-gui`, its own workspace with its own `Cargo.lock`, excluded from the root one, WINF lane. It depends on `graft-core`, `graft-engine` and the `graft_cli` library and has no device access of its own. The FR-U-04 screens come from a state type tested without a window. `eframe` with default features off and without the bundled fonts, whose licences are outside NFR-11: it loads a Windows system font at run time. The confirmation screen collects the text D-32 and D-35 require. Jobs W19 and W20. |
| D-46 | A destination without a serial number is refused (R18): there is nothing to type. A source without one is allowed. No release build invents a serial. For the live step only, the `graft-cli` feature `live-vhd` gives a disk the serial `LIVEVHD<index>`, in its facts and in its device, when the serial is empty, the bus is `FileBackedVirtual` and index and capacity equal `GRAFT_LIVE_VHD_DISK` and `GRAFT_LIVE_VHD_BYTES`. The feature is never a default and only the live CI step enables it. Answers the WINF W17 request, extends D-15. |
| D-47 | Per-crate licence exceptions for the GUI tree: `Unicode-3.0` for `unicode-ident`, `BSL-1.0` for `clipboard-win` and `error-code`, both permissive. RUSTSEC-2026-0257 is ignored: the flaw is in Unix code of `webbrowser`, which `eframe` pulls in, the GUI ships for Windows and opens no link, and the fixed version needs Rust 1.85. Remove the ignore when the toolchain moves. Answers the WINF W19 requests. |
| D-48 | Cancelling never hides a failure: a cancel that arrives after verification has found a mismatch ends `FAIL`, not `ABORTED`. Narrows D-44. |
| D-49 | Replaces the workspace part of D-45: `graft-gui` is a member of the root workspace, left out of `default-members`, and shares the root `Cargo.lock` and `deny.toml`. A separate workspace hashed the absolute path of `graft-core`, `graft-engine` and `graft-cli` into every symbol, so T-REL-03 failed. Build and test it with `-p graft-gui`. |
| D-50 | A console interrupt, close, logoff or shutdown cancels the run through its `CancelToken` (D-44) so that the snapshot, the volume locks and the previous automount setting are released on the way out. `windows-sys` feature `Win32_System_Console` is allowed for it. |
| D-51 | For the live step only, `graft-winf` feature `live-vhd` reads source facts from a virtual disk file: the disk at `GRAFT_LIVE_SOURCE_DISK` with its Windows volume at `GRAFT_LIVE_SOURCE_ROOT` is treated as the running system, build 22631, UEFI, virtual machine. It refuses any bus other than virtual. The CI image is Windows build 20348 and runs from a disk the test may not touch. No release build contains it. |
| D-52 | A failure of any VSS writer refuses the run. Windows has no writer named NTFS, so FR-S-05 cannot be read narrowly. `VSS_E_WRITERERROR_RETRYABLE` alone gets a new snapshot set, three attempts, 10 s apart. |
| D-53 | The destination ESP is a copy of the source ESP, so it arrives with the source boot store. `bcdboot` adds to an existing store, and the copy of a real Windows 11 then holds three Windows loaders and fails FR-B-03 (boot-test run 51902565243). The boot writer deletes `BCD` and its `.LOG` files on the destination ESP before `bcdboot`, which builds a fresh store from the template. Settings the user changed in the source store are not carried over (LIMITS). |
| D-54 | E31 findings. (a) `resume` settles typed serial, destroy phrase, R17, policy and warnings before it takes the run lock, a snapshot, a volume lock or a write handle, as `run` does. (b) A disk opened by path has its own serial compared with the enumerated one before the name is overwritten, a mismatch refuses, the `live-vhd` stand-in excepted. (c) A failure to restore automount is printed with the command that restores it. (d) A content check that re-hashed nothing is `NotMade` and `verify` exits 3. (e) `resume` also requires the source serial and model recorded by the old run. (f) No change for the source BCD with `--source`: a release build refuses any source that is not the running Windows. |
| D-55 | W21 findings. (a) Automount is switched off only after the source snapshot exists, otherwise the copy is born with it off and its recovery partition is never mounted. The boot test fails a copy with automount off. (b) The boot writer registers the recovery environment only when the source's `ReAgent.xml` says enabled, and a failure to register it fails the boot step, it is not skipped quietly. |
| D-56 | D-12 amended: the sector that is checked for `-FVE-FS-` is read from the physical disk at the volume's first extent, never through the volume device, where an unlocked BitLocker volume reads as plain NTFS. |
| D-57 | E35: a mismatch found by Verify gives FAIL whatever stops the run later; the run directory is accepted only under a mount point of a local disk that is neither source nor destination; the journal opens before the snapshot; a failed detection call is REFUSED. Job E36. |
| D-58 | Automounting already off when a run starts is the user's setting and the copy inherits it: Graft warns and names `mountvol /E`, and changes nothing. Job E37. |
| D-59 | Graft asks Windows not to sleep while `run`, `resume` or `verify` is working. The display may still turn off. Jobs W27 and E39. |
| D-60 | A destination in a storage pool or dynamic set is refused (R09), and so is a destination whose serial another disk also reports (R18): neither can be erased safely on a typed serial. |
| D-61 | A disk that answers `not ready` or `no media` when it is identified, such as an empty card-reader slot, is left out of the disk list instead of stopping the run. It can never be picked, so it can never be written. |
| D-62 | The copy keeps the source's drive letters. New partition GUIDs (FR-P-06) stay, and the boot step rewrites the values of `MountedDevices` in the copy's `SYSTEM` hive that name a copied partition. Without this the VM test's data volume came up as D: where the source had R: (boot-test run 52840437273). LIMITS section 11 names the three things the boot step changes in the copy. |
| D-63 | A copied source volume that D-28 reads raw (not ESP or MSR) is locked and dismounted with a read-only handle for the length of the run, so it cannot change while it is read; if the lock is refused the volume is read as before and the run says so. A hidden partition has no volume, so there is nothing to lock. |
| D-64 | `AGENT-TASKS.md` (owner, 2026-12-31): B2 is met by exit 3 when a copied partition was not re-read. A second set of digests after the boot step is not taken. I2 (copy used space only) changes a promise in SPEC and waits for the owner. B11, the README and website part of I9, I5 and I8 are LEAD's. |
| D-65 | A VSS writer timeout or out-of-resources failure is retried like the retryable code: Microsoft gives the same repeat advice for all three. The pause stays short, inside the snapshot deadline. |
| D-66 | `graft verify` does not fail on a hidden partition that differs. Windows opens one on the new disk while the boot files are installed and writes filesystem bookkeeping to it (NTFS mount events on the 2022 and 2025 runners). The run compares it with the source before that. `verify` names it, counts it as not checked and ends partly checked, exit 3. |
| D-67 | AGENT-TASKS I5 is already met by D-39: `graft-winf` numbers partitions by disk position, so a table whose entries or Windows numbers are out of order is accepted. No change to `validate_source`, which refuses facts that contradict themselves. |
| D-68 | I6: a read or write that fails with `DeviceError::Io` is tried again at the same offset and length, three attempts in all, 500 ms apart, each retry recorded. Flush is never retried: Windows may already have dropped what it failed to write, and a second flush would succeed falsely. A removed disk is not retried. After the last attempt the run fails as it does today. |
| D-69 | I3: measure first. A change is kept only if it shortens a recorded measurement. The manifest may be synced in batches, since resume reads every segment again. The 512 MiB memory test stays. |
| D-70 | I7: both disk handles are opened with `FILE_FLAG_NO_BUFFERING` through a buffer aligned to 4096 bytes, so that read-back comes from the disk and the flag is written down. |
| D-71 | I8, signing: only the programs that passed the boot test on `main` are signed, in a separate job. The certificate lives in the `release` environment, limited to `main`, as the secrets `SIGNING_PFX` and `SIGNING_PASSWORD`; without them nothing is signed. No key is ever written in the repository or sent to an agent. Agents do not edit the signing job or scripts. |
| D-72 | A stale run lock is taken over by `run`, `resume` and `repair-boot` once their confirmations pass, with a warning. The holder is shown dead by its process id and boot id, and the typed confirmations are the deliberate act R19 asks for. Without this, a power cut makes `resume` refuse until a file is deleted by hand. A live or unreadable lock still refuses. |
| D-73 | A run that needed retries says so on screen and in its log. The verdict is unchanged, because every byte was still verified, but a disk that needs retries may be failing and the person should know. |
| D-74 | No reader and writer pipeline yet. It needs the Windows devices to move between threads, and the only numbers so far come from files on a fast cloud machine. Decided after a real run shows `copy_millis`. |

## 5. Ownership

`.github/ownership.tsv` is the source of truth. `scripts/check-ownership.sh <lane>` checks your diff against it, and CI runs it on every `core/`, `engine/`, `winf/` branch.

| Lane | Owns |
|---|---|
| CORE | `crates/graft-core/src/**`, `crates/graft-core/Cargo.toml` (features only), `crates/graft-core/tests/{durability,fat32,gpt,layout,policy}_tests.rs`, `docs/swarm/core.md` |
| ENGINE | `crates/graft-engine/**`, `crates/graft-cli/**`, `docs/swarm/engine.md` |
| WINF | `crates/graft-winf/**`, `docs/swarm/winf.md`, `docs/SAFETY.md` section 8 rows only |
| LEAD | everything else, including `suite_audit.rs`, `reference_vectors.rs`, `fixtures/**`, workflows, manifests, lockfile, docs, site |

Frozen cross-lane API during Waves 1 and 2: `BlockDevice`, `DeviceInfo`, `DeviceError`, `CancelToken`, `GuardedWriter::new`, `run`, `RunConfig` in `graft-engine`, and the public items re-exported by `graft-core/src/lib.rs`. Changes go through LEAD.

## 6. Commands

```
cargo fmt --all --check
cargo clippy -p <your crate> --no-deps --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
bash scripts/check-ownership.sh <core|engine|winf>
```

WINF also runs `cargo check --workspace --locked --target x86_64-pc-windows-msvc` when the target is installed. Otherwise CI covers it on `windows-2022`.

## 7. Lanes

### CORE

| ID | Task | Done when |
|---|---|---|
| K1 | Fix `t_gpt_11` per section 4 | test green, code untouched |
| K2 | Apply D-01 in `layout.rs`, fix `t_plan_04`, add the equal-size test | `layout_tests` green |
| K3 | Triage and fix `t_plan_20` | green, class recorded |
| K4 | Triage and fix `t_fat_02`, `t_fat_09`, `t_fat_11`. Tell ENGINE through `REQUEST` when the loader lookup is correct: the synthetic run currently reports `ESP unreadable: bad GPT signature`. | `fat32_tests` green |
| K5 | Clippy-clean `graft-core` without `allow` | clippy exit 0 on both toolchains |
| K6 | Teeth review of your five test files: find tests that cannot fail (`is_ok()`/`is_err()` only, `Err(_) => {}`, constant assertions). Strengthen each. | list in notes, each fixed |
| K7 | Traceability for CORE ids: T-GPT, T-PLAN, T-POL, T-RES-02, T-RES-04, T-RES-06. Clear every `RENAME` line for a CORE file and every CORE `MISSING` or `SPLIT` line in `cargo test -p graft-core --test traceability`. The one `t_` test per id must run that id's procedure and assert its expected result. Rename a test that does, write one where none does, rename the rest `u_` or `m_` per R13. Put the `id, function` table in your notes. | zero CORE lines in the gate output |
| K8 | Parser hardening: every parser rejects every malformed class (truncated, oversize, overflow, bad CRC) with a specific error. Checked arithmetic on every offset. | negative test per class |
| K9 | Independent FAT32 coverage: add feature `live-fat`. A test builds an ESP with `mkfs.fat` and `mcopy`, then reads `\EFI\Microsoft\Boot\bootmgfw.efi` through the reader. LEAD adds the CI job on request. | `REQUEST` sent to LEAD |

### ENGINE

| ID | Task | Done when |
|---|---|---|
| E1 | Triage and fix `t_verify_03` | green, class recorded |
| E2 | Clippy-clean `graft-engine` and `graft-cli` including the never-loops test. That loop is a test defect: it asserts only the first element. Fix it so every element is checked. | clippy exit 0 on both toolchains |
| E3 | Teeth review of `engine_tests.rs` and `cli_tests.rs`. Tighten `t_verify_01` to the exact verdict. | list in notes, each fixed |
| E4 | After CORE K4 lands: `check_boot_configuration` must return `BootLoaderPresent` for an ESP image holding a real FAT32 tree with the loader, and `Unverified` for the BCD. | tests for both |
| E5 | Define in `graft-engine`: `trait BootWriter` (`install_boot_files`, `register_firmware_entry`, `read_back` returning a `BootReadBack` with windows entry count, device disk GUID, device partition GUID, loader present, source BCD digest unchanged), a mock, and strict mapping to `BootCheck`: only an exact destination match gives `BcdReferencesDestination`, an unreadable store gives `Unverified`, a missing store gives `Failed`. | tests mirroring T-BOOT-01..05 |
| E6 | Define `trait SnapshotProvider` (`create` with timeout, `release`), a mock, and `SnapshotBackedSource` that serves the Windows partition extent from a snapshot device and every other extent from the raw read-only disk. Never fall back to a live read. Release on success, failure, cancel and panic. | tests mirroring T-SNAP-02..05 |
| E7 | Traceability for ENGINE ids: T-COPY, T-VERIFY, T-EVID (4 to 8 are missing), T-CLI, T-RES-01, 03, 05, 07, 08, 09, 10. Same method as K7 for `engine_tests.rs` and `cli_tests.rs`. T-RES-07 needs a failpoint at each of the 10 phase boundaries and T-RES-08 needs a run lock, both in `graft-engine`. Tests currently named `t_write_`, `t_boot_`, `t_device_`, `t_env_` become `m_` or `u_` per R13. Put the `id, function` table in your notes. | zero ENGINE lines in the gate output |
| E8 | Wave 3. Wire `graft-winf` into `graft-cli` behind `cfg(windows)`: `probe`, `plan` read-only first, then `run`, `resume`, `verify`, `report`. No flag may bypass a refusal. The destructive path keeps the typed serial. | `engine` tests plus CLI tests with mocks |

### WINF

Crate layout is fixed: `ffi.rs`, `error.rs`, `handle.rs`, `align.rs`, `privilege.rs`, `disk.rs`, `io.rs`, `volume.rs`, `device.rs`, later `snapshot.rs`, `boot.rs`. Crate root keeps `#![deny(unsafe_op_in_unsafe_fn)]` and has no crate-level `cfg`. `align.rs` and `error.rs` hold no FFI and build on every platform with their tests. Every FFI module is declared `#[cfg(windows)]`.

| ID | Wave | Task | Done when |
|---|---|---|---|
| W1 | 1 | `error.rs` (`WinError` with api name, code, context; conversion to `DeviceError`), `handle.rs` (RAII, one close, no raw escape), `align.rs` (4096-aligned buffer, whole-sector lengths) | unit tests for `align` and `error` pass on Linux and `windows-2022` |
| W2 | 1 | `privilege.rs`: elevation check, enable `SeManageVolumePrivilege`, restore on drop | `w_priv_01` |
| W3 | 1 | `disk.rs`: enumerate `\\.\PhysicalDriveN` into `graft_core::DiskFacts` per WINF-CONTRACT section 5. Any failed call is `Err`, never a default. | `w_enum_01`, `w_enum_05` |
| W4 | 2 | `io.rs`, `device.rs`: `WinDisk` implementing `BlockDevice`. `open_source(index)` is `GENERIC_READ` only. `open_destination(index, expected_serial)` fails on serial mismatch. Aligned overlapped I/O, short read or write is an error, `flush` calls `FlushFileBuffers`. | `w_io_01..05`, `w_src_01` on a VHD |
| W5 | 2 | `volume.rs`: enumerate, lock, dismount, automount guard restored on drop and on panic | `w_lock_01..03` on a VHD |
| W6 | 3 | `snapshot.rs`: VSS through the `windows` crate (REQUEST first), timeout, release in `Drop` and explicitly, never a live read | `w_snap_01..05` |
| W7 | 3 | `boot.rs`: `WinBootWriter` implementing ENGINE's `BootWriter` with `bcdboot` and `bcdedit` called by absolute system path, read-back by parsing `bcdedit /store <path> /enum all /v` | `w_boot_01..06` |
| W8 | 1-3 | `docs/SAFETY.md` section 8: one row per file containing `unsafe`, with the block count. Keep it equal to the code. | LEAD's audit passes |

Live tests need a VHD created by CI with `diskpart`. They sit behind feature `live-vhd`. LEAD owns the workflow job `winf-live` and adds it when W4 is READY.

## 8. Windows design (fixed)

| Topic | Decision |
|---|---|
| Bindings | `windows-sys` 0.59 only. Allowed features: `Win32_Foundation`, `Win32_Storage_FileSystem`, `Win32_System_IO`, `Win32_System_Ioctl`, `Win32_System_Threading`, `Win32_Security`, `Win32_System_Memory`, `Win32_System_Diagnostics_Debug`, `Win32_System_SystemInformation`, `Win32_System_Console`, `Win32_System_Com`, `Win32_System_LibraryLoader`, `Win32_System_Registry`, `Win32_Security_Cryptography`, `Win32_System_Power`. Any `Win32_Networking*` feature fails `audit_13`. |
| Errors | every failing call returns `WinError` carrying API name and `GetLastError`. No defaults, no `unwrap`, no `expect` outside tests. |
| Source safety | no function in the crate can open a physical disk with write access except `open_destination`, which takes the expected serial. |
| Alignment | buffers allocated with `std::alloc::Layout` at 4096 alignment, lengths multiples of the sector size, checked before the syscall. |
| Processes | external tools only `bcdboot`, `bcdedit`, `diskpart` (tests), by absolute path under `%SystemRoot%\System32`. No network. No service, task or autorun entry. |
| Snapshot composition | the VSS snapshot covers the NTFS volume only. ESP and recovery partitions are read raw and read-only. ENGINE's `SnapshotBackedSource` composes them. |

## 9. Reports

A report to the human is a flat chronological list of conventional-commit lines, nothing else.

```
fix: t_gpt_11 expected canonical bytes [B]
feat: WinDisk read-only source handle
blocked: t_fat_09 cluster chain rule unclear — need decision
```

| Allowed | Forbidden |
|---|---|
| one line per commit | headers, prose, summaries of effort, praise, apologies, emoji |
| `blocked:` line with the decision needed | restating the plan, listing what was read, explaining routine steps |
| up to 3 extra lines for a big milestone | grouping by phase or milestone |

## 10. Waves

| Wave | Content | Exit |
|---|---|---|
| 0 | LEAD: compile fixes, format baseline, lockfile, audit scanner fixes, CI, this plan, `winf` scaffold | on `main` |
| 1 | CORE K1-K6, ENGINE E1-E3, WINF W1-W3, W8 | all portable tests green, clippy clean on both toolchains, CI green except `vectors-gate` |
| 2 | CORE K7-K9, ENGINE E4-E7, WINF W4-W5. LEAD: mutation log M1-M5, deny.toml migration, vector capture workflow, `winf-live` job, coverage matrix | CI green, `docs/MUTATION-LOG.md` has five caught mutations |
| 3 | WINF W6-W7, ENGINE E8. LEAD: honesty pass over README, STATUS and site, G0 evidence files | `windows-2022` builds and runs everything non-destructive |
| 4 | GUI (`graft-gui`, separate workspace). LEAD schedules it after Wave 3. | not scheduled |

No gate closes in any wave. G3-G13 need physical hardware and a human signature. Everything the WINF lane writes is `[~]` implemented, not verified.

## 11. CI

| Job | Proves |
|---|---|
| `fmt` | formatting on the pinned toolchain |
| `clippy` | `-D warnings` per crate, so each lane has its own signal, pinned and stable |
| `test` | build and tests on `ubuntu-24.04` and `windows-2022`, pinned and stable |
| `audit` | `suite_audit`: no comments, no ignores, parity, no override flags, no network crates, unsafe inventory |
| `vectors-gate` | `reference_vectors`, blocking since the `real_layout` capture, every row captured and locked |
| `honesty` | `selfcheck` prints `0 failure(s)`; synthetic `run` exits 3, prints `INCOMPLETE`, never `PASS` |
| `traceability` | `trace_gate_complete`: every portable TEST-PLAN id has exactly one `t_` test in one file, no `t_` name outside the plan. Non-blocking until K7 and E7 are DONE, then LEAD makes it blocking |
| `msrv` | builds on the declared `rust-version` |
| `licenses` | cargo-deny: licenses, bans, sources, advisories |
| `ownership` | on `core/`, `engine/`, `winf/` branches: diff stays inside the lane |

CI never closes a gate.
