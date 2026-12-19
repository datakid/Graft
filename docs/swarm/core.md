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
