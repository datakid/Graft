# GRAFT — Status

Document ID: GRAFT-STATUS
Version: 1.0.0
Generated for the current commit.

This is the only file that describes what exists. Every other document describes what is
required. If this file and any other document disagree, this file is correct.

---

## Summary

| Layer | State | Verified |
|---|---|---|
| Specification, gates, test plan, refusal register | Complete | Yes, by reading |
| `graft-core` source | Written | No — never compiled |
| `graft-core` test suite | Written | No — never executed |
| `graft-engine` source | Written | No — never compiled |
| `graft-engine` test suite | Written | No — never executed |
| `graft-cli` source | Written | No — never compiled |
| Windows device layer (`graft-winf`) | Not written | No |
| VSS snapshot provider | Not written | No |
| BCD and boot-entry writer | Not written | No |
| Physical hardware qualification | Not started | No |
| Independent boot verification | Not started | No |

**Gates closed: 0 of 15.**
**Releases: none.**
**The product does not work yet.**

---

## What "written but not compiled" means

The Rust source in this repository was produced in an environment with no Rust toolchain and no
ability to execute a compiler or a test runner.

That is a specific and serious limitation:

- A syntax error is possible.
- A borrow-checker rejection is possible.
- A type mismatch is possible.
- A test that asserts the wrong thing is possible.
- A test that cannot fail is possible.

None of the portable tests in this repository have ever run. Their existence is not evidence.
The first action on any machine with a toolchain is `cargo test`, and the honest expectation is
that it will fail on the first attempt.

Do not describe this repository as tested, working, verified, or ready. It is a complete
specification with a reference implementation that needs its first compile.

---

## What was deliberately not written

### The Windows device layer

`graft-winf` is absent by choice, not by oversight.

It would contain: raw disk handle acquisition, `DeviceIoControl` layout queries, sector-aligned
overlapped I/O, volume locking and dismounting, privilege adjustment, and VSS COM interop.

Every one of those is an `unsafe` FFI boundary against a moving Win32 ABI. Writing it without a
compiler, a Windows SDK, an elevated shell, and a physical disk would produce code that looks
authoritative and is unverifiable. A defect in that layer writes to the wrong offset on a real
disk.

The contract it must satisfy is specified in `docs/WINF-CONTRACT.md` so that it can be
implemented and tested by someone with the environment described in `docs/ENVIRONMENT.md`.

### The boot configuration writer

Not written. This is the difference between a copy and a migration. It requires reading and
writing a BCD store and creating a firmware boot entry, neither of which can be validated
without a real machine.

The current engine reports `BOOT-CONFIG-UNVERIFIED` and therefore yields `INCOMPLETE`, never
`PASS`. That behaviour is correct and is asserted by test `t_boot_02`.

---

## What is genuinely complete

1. **The specification** (`docs/SPEC.md`). 10 functional requirement groups, 12 non-functional
   requirements, 20 refusal codes, 9 warning codes, an explicit out-of-scope list.
2. **The definition of done** (`docs/DEFINITION-OF-DONE.md`). 15 gates, 3 of them non-waivable
   and hardware-only, with a signature block.
3. **The test plan** (`docs/TEST-PLAN.md`). Roughly 130 named tests, each with a procedure and an
   expected result, each mapped to a requirement.
4. **The refusal register** (`docs/REFUSALS.md`). Every code documented, with operator remedy.
5. **The safety model** (`docs/SAFETY.md`). Four destructive operations, one guarded writer,
   an `unsafe` inventory requirement.
6. **The environment specification** (`docs/ENVIRONMENT.md`). Three tiers, hardware bill of
   materials, destruction discipline, a list of shortcuts that are forbidden.
7. **The architecture** (`docs/ARCHITECTURE.md`). Phase machine, resume rules, error model.

A specification this precise is the expensive part of a disk tool. It is also the part that can
be reviewed without hardware.

---

## First commands on a machine with a toolchain

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p graft-cli -- selfcheck
```

Expect failures. Fix them. Only then does "verified" apply to any part of this repository.

---

## Honest next steps, in order

1. Compile. Fix every error. This is not optional and not a formality.
2. Run `graft selfcheck` and require `0 failure(s)`.
3. Review every test that passed on its first attempt and ask whether it can fail at all.
4. Implement `docs/WINF-CONTRACT.md` against a real disk with a second expendable disk attached.
5. Close G3 to G10 on a Windows development machine.
6. Buying or borrowing the hardware in `docs/ENVIRONMENT.md` section 4.2 is the entry price for
   G11 to G13.
7. Only after a machine boots with the source disk physically removed does this product exist.

---

## Claims that must never appear before G13 is signed

- "works", "tested", "verified", "production ready"
- "clone any drive", "any Windows", "any computer"
- "safe", when describing an unverified run
- a download link for a binary that does not exist
- a test count presented as a pass count
