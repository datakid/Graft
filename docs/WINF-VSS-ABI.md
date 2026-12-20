# WINF VSS ABI

Owner: LEAD. Read by WINF for job W6. A test in `graft-winf` parses the two slot tables below and compares them with the Rust vtable structs, so a change here is a change to the code.

Source: `vsbackup.h` and `vss.h` of the Windows SDK, read from the mingw-w64 copy of those headers. The `windows` crate does not carry `IVssBackupComponents`, because `vsbackup.h` is not in win32metadata, see D-22 in SWARM-PLAN.

## Entry points

| Name | Library | Signature |
|---|---|---|
| `CreateVssBackupComponentsInternal` | `vssapi.dll` | `HRESULT __stdcall (IVssBackupComponents **ppBackup)` |
| `VssFreeSnapshotPropertiesInternal` | `vssapi.dll` | `void (VSS_SNAPSHOT_PROP *pProp)` |

Load `%SystemRoot%\System32\vssapi.dll` with `LoadLibraryExW` and `LOAD_LIBRARY_SEARCH_SYSTEM32`, resolve both names with `GetProcAddress`. A missing library or export is a `WinError` that names the call.

## IVssBackupComponents vtable

Slots are pointer sized, in this order. Every slot is declared in the Rust struct, unused ones as `*const c_void`.

SLOTS IVssBackupComponents
| Slot | Method |
|---|---|
| 0 | QueryInterface |
| 1 | AddRef |
| 2 | Release |
| 3 | GetWriterComponentsCount |
| 4 | GetWriterComponents |
| 5 | InitializeForBackup |
| 6 | SetBackupState |
| 7 | InitializeForRestore |
| 8 | SetRestoreState |
| 9 | GatherWriterMetadata |
| 10 | GetWriterMetadataCount |
| 11 | GetWriterMetadata |
| 12 | FreeWriterMetadata |
| 13 | AddComponent |
| 14 | PrepareForBackup |
| 15 | AbortBackup |
| 16 | GatherWriterStatus |
| 17 | GetWriterStatusCount |
| 18 | FreeWriterStatus |
| 19 | GetWriterStatus |
| 20 | SetBackupSucceeded |
| 21 | SetBackupOptions |
| 22 | SetSelectedForRestore |
| 23 | SetRestoreOptions |
| 24 | SetAdditionalRestores |
| 25 | SetPreviousBackupStamp |
| 26 | SaveAsXML |
| 27 | BackupComplete |
| 28 | AddAlternativeLocationMapping |
| 29 | AddRestoreSubcomponent |
| 30 | SetFileRestoreStatus |
| 31 | AddNewTarget |
| 32 | SetRangesFilePath |
| 33 | PreRestore |
| 34 | PostRestore |
| 35 | SetContext |
| 36 | StartSnapshotSet |
| 37 | AddToSnapshotSet |
| 38 | DoSnapshotSet |
| 39 | DeleteSnapshots |
| 40 | ImportSnapshots |
| 41 | BreakSnapshotSet |
| 42 | GetSnapshotProperties |
| 43 | Query |
| 44 | IsVolumeSupported |
| 45 | DisableWriterClasses |
| 46 | EnableWriterClasses |
| 47 | DisableWriterInstances |
| 48 | ExposeSnapshot |
| 49 | RevertToSnapshot |
| 50 | QueryRevertStatus |
END

Methods W6 calls, with the C signature after `This`:

| Method | Parameters |
|---|---|
| InitializeForBackup | `BSTR bstrXML` (pass null) |
| SetBackupState | `boolean bSelectComponents, boolean bBackupBootableSystemState, VSS_BACKUP_TYPE backupType, boolean bPartialFileSupport` |
| SetContext | `LONG lContext` |
| GatherWriterMetadata | `IVssAsync **pAsync` |
| StartSnapshotSet | `VSS_ID *pSnapshotSetId` |
| AddToSnapshotSet | `VSS_PWSZ pwszVolumeName, VSS_ID ProviderId, VSS_ID *pidSnapshot` |
| PrepareForBackup | `IVssAsync **ppAsync` |
| DoSnapshotSet | `IVssAsync **ppAsync` |
| GatherWriterStatus | `IVssAsync **pAsync` |
| GetWriterStatusCount | `UINT *pcWriters` |
| GetWriterStatus | `UINT iWriter, VSS_ID *pidInstance, VSS_ID *pidWriter, BSTR *pbstrWriter, VSS_WRITER_STATE *pnStatus, HRESULT *phResultFailure` |
| FreeWriterStatus | none |
| GetSnapshotProperties | `VSS_ID SnapshotId, VSS_SNAPSHOT_PROP *pProp` |
| BackupComplete | `IVssAsync **ppAsync` |
| AbortBackup | none |
| DeleteSnapshots | `VSS_ID SourceObjectId, VSS_OBJECT_TYPE eSourceObjectType, BOOL bForceDelete, LONG *plDeletedSnapshots, VSS_ID *pNondeletedSnapshotID` |

`VSS_ID` is a `GUID` passed by value. `boolean` is one byte, `BOOL` is four. `HRESULT` is `i32`. `GUID_NULL` as the provider id selects the default provider.

## IVssAsync vtable

SLOTS IVssAsync
| Slot | Method |
|---|---|
| 0 | QueryInterface |
| 1 | AddRef |
| 2 | Release |
| 3 | Cancel |
| 4 | Wait |
| 5 | QueryStatus |
END

`Wait(DWORD dwMilliseconds)`, `QueryStatus(HRESULT *pHrResult, INT *pReserved)`, `Cancel()`.

## VSS_SNAPSHOT_PROP

Field order, `#[repr(C)]`, `VSS_PWSZ` is `*mut u16`, `VSS_TIMESTAMP` is `i64`, `VSS_SNAPSHOT_STATE` is `i32`:

| Field | Type |
|---|---|
| m_SnapshotId | GUID |
| m_SnapshotSetId | GUID |
| m_lSnapshotsCount | LONG |
| m_pwszSnapshotDeviceObject | VSS_PWSZ |
| m_pwszOriginalVolumeName | VSS_PWSZ |
| m_pwszOriginatingMachine | VSS_PWSZ |
| m_pwszServiceMachine | VSS_PWSZ |
| m_pwszExposedName | VSS_PWSZ |
| m_pwszExposedPath | VSS_PWSZ |
| m_ProviderId | GUID |
| m_lSnapshotAttributes | LONG |
| m_tsCreationTimestamp | VSS_TIMESTAMP |
| m_eStatus | VSS_SNAPSHOT_STATE |

The strings are allocated by VSS. Release them with `VssFreeSnapshotPropertiesInternal`, never with `CoTaskMemFree` by hand.

## Constants

| Name | Value |
|---|---|
| `VSS_CTX_BACKUP` | 0 |
| `VSS_BT_COPY` | 5 |
| `VSS_OBJECT_SNAPSHOT_SET` | 2 |
| `VSS_OBJECT_SNAPSHOT` | 3 |
| `VSS_WS_STABLE` | 1 |
| `VSS_WS_FAILED_AT_IDENTIFY` | 6 |
| `VSS_WS_FAILED_AT_BACKUPSHUTDOWN` | 15 |
| `VSS_S_ASYNC_PENDING` | `0x00042309` |
| `VSS_S_ASYNC_FINISHED` | `0x0004230A` |
| `VSS_S_ASYNC_CANCELLED` | `0x0004230B` |

A writer state from 6 to 15 is a failed writer. 16 is a count, not a state, and is treated as an error.

## Calling order for one snapshot

1. `CoInitializeEx` (multithreaded), then `CoInitializeSecurity` once per process. `RPC_E_TOO_LATE` from `CoInitializeSecurity` is accepted, the caller set security first.
2. `CreateVssBackupComponentsInternal`, `InitializeForBackup(null)`, `SetContext(VSS_CTX_BACKUP)`, `SetBackupState(false, true, VSS_BT_COPY, false)`. The copy backup type is mandatory: GRAFT never truncates an application log and never writes backup history.
3. `GatherWriterMetadata`, wait. `StartSnapshotSet`, `AddToSnapshotSet(volume path with trailing backslash, GUID_NULL)`, `PrepareForBackup`, wait, `DoSnapshotSet`, wait.
4. `GatherWriterStatus`, wait, `GetWriterStatusCount`, `GetWriterStatus` for each writer, `FreeWriterStatus`. A failed writer refuses, see D-22.
5. `GetSnapshotProperties`, take `m_pwszSnapshotDeviceObject` (it looks like `\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7`), copy it into a `String`, `VssFreeSnapshotPropertiesInternal`.
6. After the copy: `BackupComplete`, wait, `DeleteSnapshots(set id, VSS_OBJECT_SNAPSHOT_SET, TRUE, ...)`, `Release`, `CoUninitialize`. The `Drop` guard does the same without the waits and ignores errors it cannot report.
