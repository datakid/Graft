# Third-party licences

GRAFT is MIT licensed. Its dependency set is restricted to MIT, Apache-2.0, BSD, ISC, Zlib and
Unlicense. No GPL, AGPL, SSPL or source-available licence may enter the tree.

`cargo deny check licenses` enforces this. `deny.toml` holds the allowlist.

## Direct dependencies

| Crate | Version | Licence | Purpose |
|---|---|---|---|
| blake3 | 1.5.4 | CC0-1.0 OR Apache-2.0 | Per-segment verification digests |

`blake3` is offered under CC0-1.0 and Apache-2.0. CC0 is a public-domain dedication, which is
compatible with MIT distribution. It is recorded here explicitly because a CC0 entry in an
allowlist deserves justification rather than silence.

## Planned dependencies for the Windows layer, not yet present

These are named so that the licence audit is decided before code is written, not after.

| Crate | Licence | Purpose |
|---|---|---|
| windows-sys | MIT OR Apache-2.0 | Win32 bindings, generated, no copyleft |
| windows | MIT OR Apache-2.0 | Higher-level Win32 and COM bindings for VSS |

Neither is in the workspace today, because `graft-winf` is not implemented. See
`docs/WINF-CONTRACT.md`.

## Test-only dependencies

None. The test suites use `std` only, so the test build has no additional licence surface.

## Adding a dependency

Any new crate must satisfy all four conditions before it appears in `Cargo.toml`:

1. Its licence is on the allowlist in `deny.toml`.
2. Its licence text is recorded in this file.
3. It builds without a build script that downloads anything at compile time.
4. It adds no network capability to the shipped binary.

Condition 4 is a product requirement, not a preference. `docs/SPEC.md` NFR-02 forbids network
syscalls in the shipped binary, and `T-SEC-01` inspects the release binary's imported functions
to prove there is no `ws2_32`, `wininet` or `WinHttp` import.
