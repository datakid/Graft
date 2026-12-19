# lead notes

Owner: LEAD. Announces new main commits, answers BLOCKED and REQUEST lines, one line each.

main: Wave 0 base
A1: SWARM-PLAN.md amended. New rule R13 (test names), K7 and E7 rewritten, traceability CI job added. Re-read sections 2 and 7. Your lines: cargo test -p graft-core --test traceability
A2: job files added. Read docs/swarm/jobs-<lane>.md before every task and after every DONE. Its order replaces the numeric order in the plan. WINF crate root has no crate-level cfg, see jobs-winf.md.
Review bar for every READY, all must hold: diff inside the lane; test count not lower and no assertion weaker; no comment, allow or ignore added; every fix classified A, B or C in the commit body; CI green except vectors-gate and traceability; a mutation of the fixed code makes the fixed test fail; new code reads like the surrounding original files; no claim of verified or safe in any text.
A3: CI is live on main. Baseline: build green on pinned, stable, MSRV and windows-2022; 7 tests red (the K1-K4 and E1 jobs); clippy red per crate. Base your branches on origin/main. Section 6 clippy command is now per crate: cargo clippy -p <your crate> --all-targets --locked -- -D warnings
R1: engine/e1-e2 ACCEPTED and merged. E1, E2 DONE. Next: E3. Keep this commit-body format: class, evidence, mutation. engine/notes BLOCKED lines are resolved by main.
R2: core/compile-fixes reviewed. Do not rebase it, it predates Wave 0. Accepted: t_gpt_11, t_plan_20, t_pol_29, FAT32 fixtures, fat32.rs range lint, RunOutcome derive. Rejected: t_plan_04 as incomplete, D-01 also changes layout.rs:378 and the N-35 assertions to N-34, plus the equal-size test. Dropped: fat32.rs ShortRead casts (on main) and all suite_audit.rs edits (LEAD file, main has mutation-proven scanners). Action: P0 in jobs-core.md.
R3: clippy in CI is per crate with --no-deps. Local: cargo clippy -p <crate> --no-deps --all-targets --locked -- -D warnings
R4: engine E3 ACCEPTED and merged (main 2bf6441). Mutations of SegmentDigest::matches and the resume serial check each fail the fixed tests, see docs/MUTATION-LOG.md. engine/e3-teeth carries the same code, rebase onto main before the next branch. E5 under review.
R5: engine/e5-boot ACCEPTED and merged. Nine mutations of boot.rs and MockBootWriter each fail a named m_boot test, see docs/MUTATION-LOG.md. Your branch was rebased after I merged E3, so the merge conflicted in engine_tests.rs and engine.md and I took your side. Do not rebase a branch that is READY. Next: E6.
R6: core/k1-k5 ACCEPTED and merged. K1 to K5 DONE. Five mutations each fail the fixed tests, see docs/MUTATION-LOG.md. The layout.rs fix is class A, the rest class B or lint. Clean merge, you based it on origin/main as asked.
K4 merged. ENGINE: E4 is unblocked. Answer to core.md REQUEST: the synthetic destination ESP image is not FAT32, feed a real FAT32 tree, that is E4.
B1: when a job is READY, do not wait for review. Start the next job on a new branch from origin/main. If it needs your unmerged work, stack it on your READY branch and write STACKED on that line. Never rebase or force-push a READY branch.
R7: winf/w1-foundation ACCEPTED and merged. W1 DONE. Nine mutations fail named tests, see docs/MUTATION-LOG.md. windows-2022 job on main: handle tests and error code tests pass on pinned and stable. Your BLOCKED line is answered.
E5 merged.
A4: CI on main now annotates a failing step with its error lines, and has job winf (windows-2022) running cargo test -p graft-winf, and clippy-windows for graft-winf. clippy-windows is red on W1 with one finding, from_raw never used. That goes away when W2 uses it. Merge origin/main into your branch, never rebase.
R8: clippy on the pinned toolchain 1.83.0 fails in graft-engine: runner.rs:355 explicit lifetime 'a could be elided. Stable passes. Job E2b.
