---
paths:
  - "**/tests/**/*.rs"
  - "**/benches/**/*.rs"
  - "**/src/**/tests.rs"
  - "**/src/**/tests/**"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli f455fa1990c4514ee9998f4ed75608c634829a8c stacks/rust/rules/testing.md
-->

<!-- stacks/rust/rules/testing.md · loads on test and bench files · unit tests at the end of a source file: rust-code.md · time in tests: core-time-tests.md -->

# Testing

## What a test checks

- **RSTEST-01** A test fails when the effect it names is removed: each handler or command has at least one test that checks the changed state or output, and no test repeats the code's own constants or arithmetic. *(review: does it fail with the change reverted?)*
- **RSTEST-07** Assert an error by its variant (`assert_matches!` (`use std::assert_matches;`, from Rust 1.96), else `assert!(matches!(…))`; `assert_eq!` on a `PartialEq` type), not by `is_err()` alone; an error without variants (`anyhow`) by `downcast_ref`, or by the text if that is the contract.
- **RSTEST-14** Compare with `assert_eq!` or `assert_ne!`; a test that loops over cases names the case in the message: `assert_eq!(got, want, "parse({input:?})")`. *(check: clippy manual_assert_eq, first half)*
- **RSTEST-15** `#[should_panic]` always has `expected = "…"` and is used only where the panic is the documented contract; else the test returns or asserts the `Result`. *(check: clippy should_panic_without_expect)*
- **RSTEST-16** State that several writers, devices or files are merged into has a property test: random sequences of operations from a repeatable seed, and after each step the merged state equals one computed from scratch.
- **RSTEST-08** A hand-written parser or decoder of outside data has a property test or a fuzz target that feeds it arbitrary bytes and expects a value or an error, never a panic; for a type that serde reads, a test with a corrupt input is enough.

## Isolation

- **RSTEST-02** No test calls `std::env::set_var` or `remove_var` (`unsafe` since edition 2024), changes the working directory or shares a file name with another test: they are threads of one process. An exception is alone in a file, with a reasoned `#[expect(unsafe_code)]`. *(check: rustc unsafe_code, from edition 2024)*
- **RSTEST-05** A test uses no network beyond the local machine, no real sleep, no random input it cannot repeat, and no wall clock where it freezes domain time (TIME-03); the code under test takes them as parameters or behind a seam the test replaces.
- **RSTEST-09** A test that writes files uses a fresh `tempfile::tempdir()` (or `CARGO_TARGET_TMPDIR` in `tests/`), never a real config or data folder; fixtures are read relative to `CARGO_MANIFEST_DIR`.
- **RSTEST-10** A helper that captures `tracing` output keeps a second `tracing::Dispatch` alive for the whole test run (in a `static`): with only one registered, a parallel test without a subscriber can switch a log line off for the process.

## Files and shared code

- **RSTEST-03** Each crate root below `tests/` or `benches/` (`x.rs` or `x/main.rs`) starts with `#![cfg(test)]` and `#![cfg_attr(test, allow(clippy::let_underscore_must_use, clippy::unused_result_ok, reason = "…"))]`. The crate root (`lib.rs`, `main.rs`) carries the second line too, for its unit tests. *(check: clippy, the profile's lints)*
- **RSTEST-04** Every `#[ignore]` gives its reason in the attribute: `#[ignore = "needs network"]`; a doc test writes it in brackets, `ignore (reason)`. *(check: clippy ignore_without_reason)*
- **RSTEST-06** A test of the public API is a file under `tests/`: a crate of its own that sees `pub` items only and no `#[cfg(test)]` item of the library; private items are tested in the `#[cfg(test)]` module beside them.
- **RSTEST-12** Code shared by integration tests lives in `tests/common/mod.rs`, never in `tests/common.rs`, which Cargo builds and runs as a test crate of its own.
- **RSTEST-11** Test doubles, fake data and switches that skip a check, when another crate's tests need them, sit behind one Cargo feature named `test-util`: never plain `pub`, never `#[cfg(test)]`, which other crates cannot see.
- **RSTEST-13** Snapshot and regression files are committed and read: accept an insta snapshot only after reading its diff, never commit a `.snap.new`, and commit `proptest-regressions/` and, beside a file in `tests/`, `<name>.proptest-regressions`.
