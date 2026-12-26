---
paths:
  - "**/tests/**"
  - "**/tests.rs"
---
<!-- the own rules of this project; where one differs from a rule of the playbook, the own one counts · loads on test files -->
# Rust tests

- **EHTEST-04** Assert on a `Result` with `unwrap()` or `unwrap_err()`, not `assert!(r.is_ok())`, so a failure shows the error; after `unwrap_err()` the test checks the variant (RSTEST-07). *(check: clippy::assertions_on_result_states)*
- **EHTEST-06** Pass a fixed date or time to the code under test instead of reading the clock; only the tests against the real Harvest, `tests/harvest_api.rs`, may read it. Stricter than TIME-03. *(review: can this test fail around midnight or a year change?)*
