# engine notes

Owner: engine lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.

DONE: E1 (class B, flip at 64 MiB + 512 was past the last copied byte; now 62 MiB + 512 inside WinRe)
DONE: E2 (clippy clean on graft-engine and graft-cli on stable; t_write_11 loop now checks every slot)
DONE: E3 all class B, each fails under mutation: t_verify_01 (flip was overwritten by the copy, now BitFlipAt, exact Fail), t_res_03 (passed on JournalCorrupt, now DestinationChanged), exact errors in t_copy_03, t_copy_04, t_copy_05, t_copy_08, t_verify_04, t_verify_05, t_verify_07, t_write_04, t_write_05, t_write_06, t_write_07, t_res_04, t_res_06, t_device_01, t_device_02, t_device_03, t_device_04, t_cli_01
READY: engine/e3-teeth 9953d35
DONE: E5 stacked on engine/e3-teeth, merge that first; boot.rs BootWriter, BootReadBack, BootError, boot_checks_from_read_back, MockBootWriter; m_boot_01..05; eight mutations of the mapping and mock each fail a named test
READY: engine/e5-boot e6a9c66
DONE: E6 snapshot.rs SnapshotProvider, SnapshotError, SnapshotBackedSource, MockSnapshotProvider; m_snap_02..05 and 5 u_snap tests; 16 of 17 mutations fail a named test, the 17th is equivalent on the mock
READY: engine/e6-snapshot 42a66ba
DONE: E2b runner.rs DeviceWindow impl elides the lifetime (class A, lint); fmt, clippy graft-engine and graft-cli, tests, ownership all exit 0 on stable
READY: engine/e2b-clippy-pinned 5edf494
