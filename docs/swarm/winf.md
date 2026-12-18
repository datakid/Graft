# winf notes

Owner: winf lane. Entries: BLOCKED, REQUEST, READY, DONE. One line each.
BLOCKED: Windows-only code (ffi.rs, handle.rs, error_codes_windows_tests.rs, handle unit tests) never compiled or run here, windows target install denied by network policy — need windows-2022 CI result on winf/w1-foundation
BLOCKED: push to origin returns 403 (Claude GitHub App not installed for datakid/graft) — need org admin to install it or LEAD to fetch branch from patch
REQUEST: core: clippy -D warnings fails in fat32.rs:156 manual_range_contains, policy.rs:484 unnecessary_sort_by, verdict.rs:95 derivable_impls; blocks the exact section 6 clippy command for every lane
REQUEST: engine: runner.rs:456 unused_mut warning
DONE: W1
READY: winf/w1-foundation ba5350f
