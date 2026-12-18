# engine notes

Owner: engine lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.

DONE: E1 (class B, flip at 64 MiB + 512 was past the last copied byte; now 62 MiB + 512 inside WinRe)
DONE: E2 (clippy clean on graft-engine and graft-cli on stable; t_write_11 loop now checks every slot)
BLOCKED: workspace clippy -D warnings and workspace tests fail only in graft-core (fat32.rs, policy.rs, verdict.rs lints; t_fat_02, t_fat_09, t_fat_11, t_gpt_11, t_plan_04, t_plan_20) — need K1-K5 merged for the four commands to exit 0 here, pinned 1.83.0 not installable in this sandbox
DONE: E3 all class B, each fails under mutation: t_verify_01 (flip was overwritten by the copy, now BitFlipAt, exact Fail), t_res_03 (passed on JournalCorrupt, now DestinationChanged), exact errors in t_copy_03, t_copy_04, t_copy_05, t_copy_08, t_verify_04, t_verify_05, t_verify_07, t_write_04, t_write_05, t_write_06, t_write_07, t_res_04, t_res_06, t_device_01, t_device_02, t_device_03, t_device_04, t_cli_01
READY: engine/e1-e2 5b27453
