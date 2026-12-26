---
paths:
  - "**/*.rs"
---
<!-- the own rules of this project; where one differs from a rule of the playbook, the own one counts · loads on every Rust file -->
# Rust code

- **EH-02** Lint levels live only in the `[lints]` table of `Cargo.toml`; no `#![warn]`, `#![deny]` or `#![deny(warnings)]` in source. So the lint attributes at the top of a file that RSDEP-07, RSSEC-06, RSSEC-09 and RSTEST-03 ask for are not written here; `#![cfg(test)]` is none of them. *(review: does the change set a lint level in a source file?)*
- **EH-03** Non-test code does not call `.unwrap()` or `.expect()`; a true invariant uses `expect("why it holds")` under `#[expect(clippy::expect_used, reason = "…")]`. *(check: clippy::unwrap_used, clippy::expect_used)*
- **EH-05** Convert numbers with `From` when widening and `TryFrom` when narrowing; `as` only for an intended truncation or rounding, named in an `#[expect]` reason or a helper. Stricter than RS-13. *(check: clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_precision_loss, clippy::cast_sign_loss)*
- **EH-06** A parameter the function does not consume is borrowed (`&str`, `&[T]`, `&Path`), and no `.clone()` is added only to satisfy the borrow checker. *(check: clippy::needless_pass_by_value)*
- **EH-07** Import named items, not globs, outside test modules. *(check: clippy::wildcard_imports)*
- **EH-08** Use a concrete type until a second implementation exists; for a test double prefer an enum variant, then a narrow trait, and `dyn Trait` last. *(review: is there a second implementation that justifies the trait or generic?)*
- **EH-09** Paths are `PathBuf` or `&Path`, never `String`. *(review: does a field or parameter hold a path as a string?)*
- **EH-10** A newtype with an invariant has a fallible constructor (`TryFrom` or `new -> Result`) and no infallible `From`. *(review: can the newtype be built without its check?)*
- **EH-11** Use an enum instead of a `bool` parameter when the meaning is not obvious at the call site. *(check: tests/structure, `bool-functions`: more than one `bool`; `clippy::fn_params_excessive_bools` fires only above 3. Review: does a call site pass a bare `true` or `false`?)*
- **EH-12** No `Manager`, `Service` or `Factory` in type names. *(review: does the type name say what it holds or does?)*
- **EH-13** A timeout, retry count, limit or threshold is a named `const` whose comment says why the value was chosen, or that nobody has measured it (STRUCT-06). *(review: is there an unexplained number in production code?)*
- **EH-14** Logic that needs the current date or time takes it as a parameter; only `update`, `Task` futures and subscriptions read the clock, through `app::system_now` (ADR-0005). That goes for expiry, file ages and schedules too, so TIME-01 does not apply. *(check: clippy::disallowed_methods on the clock reads)*
- **EH-15** Split a long function by step instead of adding `#[expect(clippy::too_many_lines)]`. This replaces RS-67: the limit is Clippy's 100 lines, and no function stays above it. *(check: clippy::too_many_lines)*
- **EH-16** Dates, times and durations are the date/time crate's types or `std::time` types, never `String`. *(check: tests/structure, `dates-as-text`, by the name of the field or parameter; review: does one with another name hold a date or time as a string?)*
- **EH-17** The reason of an `#[expect]` says why this site is right, and there is no `#[allow]`, also not where RS-03 permits one; only the probe crate `scripts/clippy-probe` has some. *(check: clippy::allow_attributes, clippy::allow_attributes_without_reason; review: does the reason speak of this site?)*
