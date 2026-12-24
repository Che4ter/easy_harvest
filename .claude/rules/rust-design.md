---
paths:
  - "docs/**/specs/*.md"
  - "docs/**/plans/*.md"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on specs and plans -->
# Rust application design

`(policy)` marks a rule that rests on a project decision, not on an official doc.

## Layers

- **RSDESIGN-01** Domain calculations are functions on plain data that take their inputs as arguments; they never take the whole app state and do no file, network, keyring or clock access. *(review: does the calculation reach outside its arguments?)*
- **RSDESIGN-02** Dependencies point one way: core depends on nothing of the app, infrastructure (API client, store, platform) on core, the app and UI on all. *(check: cargo — a crate names only the crates its `Cargo.toml` lists and cargo rejects a cycle; `scripts/check-core-deps.sh` holds core's direct dependencies to serde and jiff. Not checked by a tool: a new internal dependency in another member's `Cargo.toml` (review: does it follow the layer table of ADR-0006?). Inside the root package `app` names `ui` only in its view: check: tests/structure, `ui-in-logic`)*
- **RSDESIGN-03** The core crate's `[dependencies]` list no runtime, I/O, GUI or OS crate. *(check: `scripts/check-core-deps.sh` — `cargo tree -p easy_harvest_core -e normal` on host and Windows, gate and CI)*
- **RSDESIGN-04** The core crate has its own `clippy.toml` whose `disallowed-methods` names, by function path (clippy ignores a module path), each function in `std::fs` and each constructor in `std::net`, plus `std::process::Command::new`, `std::env::var`, `std::thread::spawn` and the clock reads. Clippy cannot see calls inside a dependency: the reads core keeps, the system time zone behind `Timestamp::to_local` and `Zone::system` (jiff reads `TZ` and the zone database), are named in the codemap invariants, and core tests do not call them. *(check: clippy::disallowed_methods with `crates/easy_harvest_core/clippy.toml`; `scripts/check-disallowed.sh` proves it repeats the root file and every path resolves)*
- **RSDESIGN-05** Core-crate tests use in-memory data only; file-system tests belong to the store crate. *(check: `scripts/check-core-deps.sh` — no tempfile in core's dev dependency tree)*
- **RSDESIGN-06** Parsing and serialisation of persisted data take `&str` or `impl Read` and return values; only the store layer opens, writes and renames files. *(review: does format logic touch the file system?)*
- **RSDESIGN-07** `#[cfg(target_os = …)]` code stays inside platform modules that expose one small API. *(check: tests/structure, `system-branches`, for the root package; review: does a cfg branch appear outside a platform module of a crate?)*
- **RSDESIGN-08** Each external service has one concrete client type with an injectable base URL, tested against a local stub server. *(review: can the client be tested without live credentials?)*

## Crates and modules

- **RSDESIGN-09** `main.rs` only wires up platform setup and the app's run function. *(review: does main.rs hold logic?)*
- **RSDESIGN-10** `lib.rs` exports `pub` only what `main.rs` and `tests/` use; everything else is `pub(crate)`. *(check: tests/structure, `open-modules`, without which unreachable_pub sees nothing; unreachable_pub)*
- **RSDESIGN-11** A stateful type with an invariant keeps its fields private behind methods; plain data types may keep `pub` fields. *(review: can a caller break the invariant by writing a field?)*
- **RSDESIGN-12** Public function signatures take and return plain types, not `Rc`, `Arc` or `Box`, unless shared ownership is the point. *(review: does the wrapper leak an ownership choice?)*
- **RSDESIGN-13** A crate that reads `env!("CARGO_PKG_VERSION")` inherits `version.workspace = true` or gets the value from the app crate. *(test: `user_agent_carries_app_version` in `tests/harvest_user_agent.rs`)*
- **RSDESIGN-14** Crates live flat in `crates/<crate_name>/`, internal ones `publish = false`. *(review: does the layout nest crates?)*
- **RSDESIGN-15** `(policy)` The code of a source file stays under 800 lines, and so do its tests; it is split by topic, never into a `utils` module. *(check: tests/structure, `long-files`; review: is there a `utils`?)*
- **RSDESIGN-16** `(policy)` One module layout per crate: `foo.rs` plus `foo/`, not `foo/mod.rs`. The shared helpers of the integration tests stay in `tests/common/mod.rs`, cargo's layout for a file below `tests/` that is not a test target of its own; the lint does not flag it. *(check: clippy::mod_module_files)*
- **RSDESIGN-17** `docs/architecture/` holds a codemap of crates, modules and key types by name, and the architecture invariants as absence rules, each with its check. *(review: does the change break or add an invariant without updating the codemap?)*
