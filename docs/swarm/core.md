# core notes

Owner: core lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.
DONE: K1
DONE: K2
DONE: K3
DONE: K4
DONE: K5
REQUEST: engine: K4 changed no reader code. The synthetic run's "bad GPT signature" is GraftError::BadSignature from fat32.rs:121 (boot sector 0x55AA check, shared Display text), so the destination ESP image the runner reads is not a FAT32 volume. Feed a real FAT32 tree (E4).
DONE: P0
READY: core/k1-k5 e913a4c
DONE: K6 (stacked on core/k1-k5) strengthened t_res_14, t_res_15, t_res_17, t_verdict_02, t_gpt_14, t_fat_08, t_plan_07, t_plan_15, t_pol_03 to t_pol_23, t_pol_33 to t_pol_37, t_pol_39, t_pol_40
READY: core/k6-teeth 33d0376
