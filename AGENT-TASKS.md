# Graft: bugs and improvements for the agents

Reviewed at commit `3ef313f196e21835360f8ed5fc65b4676a608c5b` by reading the source. Nothing was compiled or run, and not every file was read. Reproduce each bug with a failing test before changing code.

## Rules for every task

1. One task per branch and pull request, inside the lane that owns the files.
2. Write the failing test first. Put its name in the pull request.
3. Do not weaken a refusal, a confirmation or a verdict to make a test pass.
4. If behaviour changes, update `docs/STATUS.md` and the website in the same pull request.
5. Do not close a gate from a mock or a virtual disk.

Suggested order: B1, B2, B3, B4, then the other bugs, then improvements.

## Bugs

### B1. A failed phase is journaled as a completed phase (high)
- **Where:** `graft-engine/src/runner.rs`, the error branches that call `stage.close("... failed")`.
- **Problem:** `close` writes an `Exit` event, and `Journal::state` reads `Exit` as completed.
  - A read error during Verify is classified as "Verify done, BootConfig next", so resume is refused. A crash in the same phase can be resumed.
  - A failed partition table write is classified as `Resumable(Copy)`, although the architecture says it needs a full re-run. The later table comparison catches a table that does not match, so this is a second line of defence doing the first one's job.
- **Approach:** add `Stage::fail(detail)` that writes `Event::Failure` and leaves the phase open, as `cancel` already does. Use it in the PartitionTable, Copy and Verify error branches.
- **Done when:** injected errors give `Unsafe` for PartitionTable, `Resumable(Copy)` for Copy and `Resumable(Verify)` for Verify.

### B2. `graft verify` exits 0 without re-reading the Windows partition (high)
- **Where:** `content_check` in `graft-engine/src/recheck.rs`; `verify_destination` in `graft-cli/src/lib.rs`.
- **Problem:** the ESP and Windows partitions are skipped because the boot step changes them. On a normal disk only the recovery partition is re-hashed, yet the summary is "all checks hold" with exit code 0. The detail line does mention the skip.
- **Approach:** first, return "partly checked" with exit 3 whenever a copied partition was skipped. Then record a second set of digests after the boot step, so `verify` can check everything until the copy is first booted. After first boot the contents change legitimately, so say that in the output.
- **Done when:** flipping one byte in the Windows partition of a mock destination can never produce exit 0.

### B3. A killed run can leave automatic mounting off for good (high)
- **Where:** `AutoMountGuard` in `graft-winf/src/volume.rs`; `with_devices` in `graft-cli/src/windows.rs`; `graft-winf/src/interrupt.rs`.
- **Problem:** the setting is restored only when the guard is dropped. A power cut or killed process skips that. The next run then sees "off" and treats it as the user's own choice. The console close handler also sleeps 30 seconds, but Windows normally ends the process after about 5.
- **Approach:** before turning it off, write the previous value to a synced file in the evidence folder. On the next start, offer to restore it. Remove the file after a successful restore. Shorten the close path and restore automount first.
- **Done when:** a live test kills the process mid-copy, starts Graft again and gets the original setting back.

### B4. `selfcheck` exits 0 when a check fails (high, small fix)
- **Where:** both `execute` functions in `graft-cli` (`lib.rs` and `windows.rs`).
- **Approach:** return the failure count with the text, and exit 1 when it is not zero. Make CI check the exit code as well as the text.

### B5. A boot step failure forces a full copy again (medium)
- **Where:** `classify_journal` in `runner.rs`.
- **Problem:** when the copy verifies but the boot step fails, the run ends without `Done`. Resume then says a full re-run is required.
- **Approach:** add a `graft repair-boot` command that checks the serial, both confirmations and the destination table, then runs only the boot step and read-back. It must also confirm that the recorded copy verified cleanly.

### B6. Cancelling early marks an untouched disk as destroyed (medium)
- **Where:** `execute` in `runner.rs`. The `DestinationDestroyed` event is written before the cancel check.
- **Approach:** check for cancel before and after the snapshot, and again just before writing the event. Keep the event ahead of the first write.
- **Done when:** cancelling during the snapshot gives `Restartable` and zero writes.

### B7. Write errors lose their type (medium)
- **Where:** `GuardedWriter::write` and `flush` in `graft-engine/src/guarded.rs`.
- **Problem:** `read` uses `map_device_error`, but `write` and `flush` turn everything into `Io`. An unplugged disk is reported differently depending on the operation.
- **Approach:** use `map_device_error` in all three. Extend `u_guard_every_device_error_arm_is_mapped` to writes and flushes.

### B8. `graft --help` is an unknown command (low)
- **Where:** `parse` in `graft-cli/src/lib.rs`. The first argument is always taken as the command.
- **Approach:** accept `--help`, `-h` and `help` first with exit 0. Add `--version` with the commit. The help text should also say exit 3 means `ABORTED or INCOMPLETE`.

### B9. The desktop app opens a console window and hides its errors there (medium)
- **Where:** `graft-gui/src/main.rs`, which has no `windows_subsystem` attribute, and the `eprintln!` calls in `with_devices`.
- **Approach:** first send start-up errors to a dialog, and send snapshot and automount warnings to the result screen and evidence log. Only then add `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`. Without a console, handle Windows shutdown through the window instead.

### B10. Status colours are hard to read in dark mode (low)
- **Where:** the three colour constants in `graft-gui/src/view.rs`.
- **Problem:** calculated against egui's default dark panel, red is about 2.9:1, green about 3.5:1 and amber about 4.4:1. The usual minimum is 4.5:1.
- **Approach:** choose colours per theme and test the ratios. Show INCOMPLETE in amber, so it does not look the same as FAIL.

### B11. The documents and website contradict the code (medium)
| Place | Says | Actually |
|---|---|---|
| Website, State | The CLI does not call the snapshot or boot writer | It calls both |
| Website, R08 | Suspend or decrypt BitLocker | `REFUSALS.md` says suspending is not enough |
| Website, Limits, and `ARCHITECTURE.md` 9 | The migrated installation is never modified | The boot step rewrites `ReAgent.xml` on the copy |
| `ARCHITECTURE.md` 3 | The writer checks source disk extents | It compares serial numbers |
| `ARCHITECTURE.md` 4 | Resume trusts recorded segments | It reads every segment again |
| `STATUS.md` | Recovery is both enabled and `Disabled` on the copy | Keep the current result only |
| README | Third-party boot managers are refused at preflight | No refusal code covers this |
| Website and `ARCHITECTURE.md` | Ten phases | The lists show eleven, 0 to 10 |

- **Approach:** correct the text, then generate the website's register and state tables from the documents. For boot managers, either add a preflight refusal or correct the README.

## Improvements

### I1. First physical-disk run (highest value)
Run `probe` and `plan` on a real Windows 11 PC and compare with Disk Management. Then do one full copy to a disk you can lose, power off, remove the source and boot. No amount of further mock testing replaces this.

### I2. Copy only used space
Every sector of each partition is copied, including free space. Evaluate `FSCTL_GET_VOLUME_BITMAP` on the snapshot. This changes the "every byte" promise and leaves old data in unused areas, so the owner must approve a spec change first.

### I3. Faster copying
Reading, hashing and writing happen one after another, with new buffers and a synced manifest append for each 4 MiB segment. Measure first. Then try a bounded reader, hasher and writer pipeline with reused buffers, and sync the manifest in batches. Keep the 512 MiB memory test passing.

### I4. Finish the desktop app
- Add Refresh: disks are listed once at start-up, so a disk plugged in later is not shown.
- Add Browse for the evidence folder.
- Add Resume: it exists only in the command line.
- List disks in the background so the window opens straight away.
- After PASS, tell the user to power off, unplug the source and choose the new disk in the firmware boot menu.

### I5. Accept partitions numbered out of disk order
`validate_source` refuses them, but GPT allows it. Collect real partition tables first, then sort by position and keep the original numbers for reporting.

### I6. Bounded retries
Retry temporary read and write errors a few times and log each one. Never skip a bad sector or continue to PASS.

### I7. Check on hardware or non-English Windows
These are risks, not confirmed bugs.
- Disk handles are opened with no caching flags. Confirm that verification reads the disk and not a cache, then make the flags explicit.
- Boot settings are read from `bcdedit` text. Capture output from German, French and Japanese Windows and add it as fixtures.

### I8. Release quality
Sign the binaries, embed version details, pin CI actions to commit hashes, and remap the Cargo home path so builds match across user accounts.

### I9. Add the logo
- Copy `logo/` into the repository. Use `graft-lockup.svg` in the README and website header.
- Use `graft-mark-small.svg` as the favicon and at 32 pixels or less.
- Build an `.ico` at 16, 24, 32, 48 and 256 pixels. Embed it in both programs and set the window icon.
- Darken `--ink-faint` (`#78756c`): on the paper background it is about 4.0:1, too faint for small text.
