---
paths:
  - "**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli b4ba5061c014702b89ad1c8d9ac4e372fcfb62e1 stacks/rust/rules/code.md
-->

<!-- stacks/rust/rules/code.md · loads on every Rust file · API, errors and security on files below src/: rust-api.md, rust-errors.md, rust-security.md -->

# Rust code

- **RS-01** Outside tests, no `unwrap()` or `expect()` on an error or `None` that input, I/O or another process can cause; an invariant is `expect("why it holds")` under `#[expect(clippy::expect_used, reason = "…")]`. *(check: clippy unwrap_used, expect_used)*
- **RS-02** Suppress a lint with `#[expect(<lint>, reason = "…")]` on the narrowest item; if it fires only in some builds, with `#[cfg_attr(<cfg>, expect(<lint>, reason = "…"))]`. *(check: clippy allow_attributes, allow_attributes_without_reason)*
- **RS-03** Write `#[allow(<lint>, reason = "…")]` only in generated or macro code, or below `#[expect(clippy::allow_attributes, reason = "…")]` where no `cfg` names the builds; an inner `#![allow]` only as in RSTEST-03. *(check: clippy allow_attributes)*
- **RS-04** Put unit tests in a `#[cfg(test)] mod tests` at the end of the file, long ones in its `tests.rs`; `unwrap()` is fine there. Read `rust-testing.md` first: this path does not load it.
- **RS-05** Code outside tests has no `cfg!(test)` branch and no `#[cfg(not(test))]` item (aside: a `no_std` panic handler, the release half of a `test-util` switch: RSTEST-11): tests run what ships; a test seam is a parameter or a field. *(planned check: clippy cfg_not_test)*
- **RS-67** Move a concern of its own out of a function over 150 lines (set in `clippy.toml`, default 100); if there is none, keep the function whole under `#[expect]` with that reason, never split it for the number. *(check: clippy too_many_lines)*
- **RS-68** `(policy)` Give each concern its own module or crate (STRUCT-01, STRUCT-02); none in `src/` is named `utils`, `common` or `helpers`.
