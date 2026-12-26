---
paths:
  - "**/tests/**"
  - "**/tests.rs"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on test files -->
# Rust tests

- **EHTEST-04** Assert on a `Result` with `unwrap()` or `unwrap_err()`, not `assert!(r.is_ok())`, so a failure shows the error. *(check: clippy::assertions_on_result_states)*
- **EHTEST-06** Pass a fixed date or time to the code under test instead of reading the clock. *(review: can this test fail around midnight or a year change?)*
