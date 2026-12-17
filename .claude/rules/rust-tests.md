---
paths:
  - "**/tests/**"
  - "**/tests.rs"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on test files -->
# Rust tests

- **RSTEST-01** Each test fails when the behaviour it covers is reverted; no test asserts a constant or repeats the implementation's arithmetic. *(review: would this test still pass with the change reverted?)*
- **RSTEST-02** A test that touches the disk works in a `tempfile::tempdir()`, never in the real config or data directories. *(review: can this test write outside its temp dir?)*
- **RSTEST-03** Every `#[ignore]` states why: `#[ignore = "needs a live Harvest token"]`. *(check: clippy::ignore_without_reason)*
- **RSTEST-04** Assert on a `Result` with `unwrap()` or `unwrap_err()`, not `assert!(r.is_ok())`, so a failure shows the error. *(check: clippy::assertions_on_result_states)*
- **RSTEST-05** Tests that use only the public API (HTTP client, routing) live under `tests/`; `#[cfg(test)] mod tests` is for private items. *(review: does this test need private access?)*
- **RSTEST-06** Pass a fixed date or time to the code under test instead of reading the clock. *(review: can this test fail around midnight or a year change?)*
