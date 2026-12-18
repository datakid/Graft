# engine notes

Owner: engine lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.

DONE: E1 (class B, flip at 64 MiB + 512 was past the last copied byte; now 62 MiB + 512 inside WinRe)
DONE: E2 (clippy clean on graft-engine and graft-cli on stable; t_write_11 loop now checks every slot)
BLOCKED: workspace clippy -D warnings and workspace tests fail only in graft-core (fat32.rs, policy.rs, verdict.rs lints; t_fat_02, t_fat_09, t_fat_11, t_gpt_11, t_plan_04, t_plan_20) — need K1-K5 merged for the four commands to exit 0 here, pinned 1.83.0 not installable in this sandbox
READY: engine/e1-e2 c0c54c4
