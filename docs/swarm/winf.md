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
