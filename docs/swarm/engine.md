BLOCKED: origin/main has no swarm plan, no .github/ownership.tsv, no docs/swarm/lead.md — need LEAD to push them to origin/main
BLOCKED: received plan ends at section 4, ENGINE task list absent — need LEAD to supply the ENGINE tasks in order
BLOCKED: origin/main 7a8a5c6 fails build on stable at crates/graft-core/src/fat32.rs lines 27 and 43 (E0308 u64 vs usize, CORE lane) and has no Cargo.lock — need new main with the baseline fixes and lockfile
BLOCKED: pinned toolchain 1.83.0 cannot be downloaded in the ENGINE sandbox, building with stable only — need CI to verify the pin and MSRV
