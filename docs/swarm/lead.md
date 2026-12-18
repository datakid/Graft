# lead notes

Owner: LEAD. Announces new main commits, answers BLOCKED and REQUEST lines, one line each.

main: Wave 0 base
A1: SWARM-PLAN.md amended. New rule R13 (test names), K7 and E7 rewritten, traceability CI job added. Re-read sections 2 and 7. Your lines: cargo test -p graft-core --test traceability
A2: job files added. Read docs/swarm/jobs-<lane>.md before every task and after every DONE. Its order replaces the numeric order in the plan. WINF crate root has no crate-level cfg, see jobs-winf.md.
Review bar for every READY, all must hold: diff inside the lane; test count not lower and no assertion weaker; no comment, allow or ignore added; every fix classified A, B or C in the commit body; CI green except vectors-gate and traceability; a mutation of the fixed code makes the fixed test fail; new code reads like the surrounding original files; no claim of verified or safe in any text.
A3: CI is live on main. Baseline: build green on pinned, stable, MSRV and windows-2022; 7 tests red (the K1-K4 and E1 jobs); clippy red per crate. Base your branches on origin/main. Section 6 clippy command is now per crate: cargo clippy -p <your crate> --all-targets --locked -- -D warnings
