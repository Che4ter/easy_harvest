---
status: accepted
date: 2026-12-17
decision-makers: owner
category: architecture
accepted-risk: false
---

# Crate structure: five library crates and the app package

## Context and Problem Statement

easy_harvest is one Cargo package: a library with 13 top-level modules and a
binary that starts it. The direction of dependencies between modules is held
by review only. Today a store module reads the OS autostart state
(`state::settings` names `autostart`), the tray names the app's `Message`, and
the views take palette and font constants from `app`. Domain code cannot do
I/O only as long as nobody adds it.

The rebuild ([design](../superpowers/specs/2026-12-16-rust-quality-design.md),
section 4, Sources) names Cargo workspace crates as the enforcement: a crate that does
not list tokio, reqwest or iced cannot use them, and the compiler holds that
line. EHDESIGN-02, EHDESIGN-03, EHDESIGN-04, EHDESIGN-05, EHDESIGN-13, RSDESIGN-10, EHDESIGN-15, EHDESIGN-16 (`.claude/rules/project-rust-design.md`) depend
on this record. The design of the move is in the
[crate-split spec](../superpowers/specs/2026-12-17-crate-split-design.md).

## Decision Drivers

* Dependencies point one way (EHDESIGN-02), checked by a tool, not by review.
* Domain code and persisted-data types build without a runtime, I/O, GUI or OS crate (EHDESIGN-03).
* Domain tests run without a file system, network or display; the one
  environment read left in core (the system time zone, see **Clock**) is named.
* The release build, the bundle metadata and the binary name stay as they are.
* The persisted files stay byte-identical (`crates/easy_harvest_store/tests/persisted_format.rs`).
* Every step is one revertible change with the gate green.

## Considered Options

* (A) Stay one crate, hold the layers with module rules and a test over `crate::` paths.
* (B) Five library crates under `crates/` plus the app package at the root. (chosen)
* (C) Finer crates: one per store, one per platform feature, a separate models crate.

| | (A) one crate | (B) five crates + app | (C) finer crates |
|---|---|---|---|
| Who enforces the layers | a source-scanning test | cargo | cargo |
| Domain without I/O crates | a review question | `cargo tree` check | `cargo tree` check |
| Build and release changes | none | a workspace root; members `publish = false`; root package unchanged | as (B), many more manifests |
| Cost per later change | none | a `pub` decision at each crate edge | a `pub` decision at many more edges, cross-crate churn for small features |
| Incremental build | one unit | domain and stores rebuild apart from the GUI | slightly finer |

(A) keeps the cost low, but a scanning test sees only paths it can parse and
says nothing about dependencies a module pulls in. (C) adds edges that carry
no rule: the stores share one I/O layer and one error type, and the tray and
autostart share one OS boundary.

## Decision Outcome

Chosen: (B). Proposed and accepted by the owner 2026-12-17, before plan 2
Task 33.

| Crate | Holds | Normal dependencies |
|---|---|---|
| `easy_harvest_core` | `time` (the facade without the clock read), `secret` (`ApiToken`), `models` (today `harvest::models`), `holidays` (public holidays, `YearCarryover`, entitlement), `stats`, `unsubmitted`, `budget_split`, `state` (the data half of every store: types, pure methods, legacy-format conversion, cache TTL check; `WorkDay` and `WorkPhase`, not `WorkDayStore`) | serde, jiff |
| `easy_harvest_harvest` | `HarvestClient`, `HarvestError` | core, reqwest, serde, thiserror, tokio (`time`) |
| `easy_harvest_store` | every `load`/`save` as free functions, `WorkDayStore` (see **Load and save**), `io` (atomic write, tolerant load, `CorruptFile`), `StoreError`, `bootstrap`, token storage (`CredentialStore`, `OsKeyring`, `TokenStoreError`), the data-folder copy | core, serde, serde_json, thiserror, tracing, keyring, dirs |
| `easy_harvest_platform` | `autostart`, `tray` (a `Tray` handle that yields `TrayEvent`s; no iced, no `Stream`) | core, thiserror, tracing, tokio (`sync`, `macros`, `time`), dirs; per target: tray-icon, gtk, winreg, windows-sys |
| `easy_harvest_update` | `update_installer` and the release check (today in `app::tasks`), `parse_semver` | reqwest, serde_json, sha2, self-replace, thiserror, tracing |
| root package `easy_harvest` | `app`, `ui`, `logging`, `main.rs`, `build.rs`, `assets/`, bundle metadata, the one clock read, the tray subscription | all of the above, iced, tokio, rfd, open, thiserror, tracing, tracing-subscriber, tracing-appender, dirs |

The update installer gets its own crate rather than a module of the platform
crate:

* The two share no code and no dependency. The installer needs an HTTP client,
  hashing and executable replacement; the platform crate needs the tray, GTK
  and the Windows registry. Apart, each crate's tests build without the
  other's dependencies.
* Self-update is a security focus of the rebuild. Alone, its dependency set
  (`cargo tree -p easy_harvest_update`) and its public API are reviewed
  without the tray code around them.
* The release check moves in with it, so all GitHub-release logic is in one
  crate and the app package no longer calls reqwest itself.
* It needs no internal crate and no GTK headers, so its tests run on any host.

The cost is one more manifest.

Further decisions:

* **Layers.** core depends on no internal crate. harvest, store and platform
  depend on core and not on each other; update depends on none. Only the root
  package depends on all. Until the split, `tests/layering.rs` checked the same
  edges over `crate::` paths (table in the spec); since Task 42 cargo does: a
  crate names only the crates its `[dependencies]` list. A new internal edge in
  a member's `Cargo.toml` is a review item (EHDESIGN-02); `scripts/check-core-deps.sh`
  holds core's direct dependencies to serde and jiff.
* **Root package stays a package.** `[workspace]` goes into today's
  `Cargo.toml`; no virtual manifest. `cargo build --release --locked`,
  `target/release/easy_harvest`, `build.rs`, `[package.metadata.bundle]`,
  `assets/` and `release.yml` keep their paths.
* **One version.** Every member has `version.workspace = true`,
  `edition.workspace = true`, `rust-version.workspace = true`,
  `repository.workspace = true`, `license.workspace = true`, `publish = false`
  and `[lints] workspace = true`; the root package inherits the same keys.
  `[workspace.package]` sets `license = "GPL-3.0-or-later"` (owner decision,
  2026-12-17), matching `LICENSE`.
  A crate that reads `env!("CARGO_PKG_VERSION")` therefore reads the app's
  version (EHDESIGN-13). The update crate reads no `env!`: the app passes the
  version and the repository URL, because they decide whether to update.
* **Clock.** `time::system_now` moves to the app as ADR-0005 says. The core
  facade gets a pure `Timestamp::from_system_time(std::time::SystemTime)`, so
  the app reads `SystemTime::now()` once and names no jiff. A `SystemTime`
  outside jiff's range (beyond the years -9999 and 9999) saturates to the
  nearest end of the range: core does not panic, and the `#[expect]` counts do
  not change. This is the rebuild's one behaviour change; the spec's
  "Intended behaviour changes" list holds it and every later one. The system time-zone lookup (`Zone::system`) stays
  in the facade: it reads no clock, and jiff is the only module that knows zones. It
  is core's one environment read: jiff reads `TZ` and the zone database
  (ADR-0005), which core's `clippy.toml` cannot see inside a dependency. Its
  only non-test caller is the app's `Clock`; core tests use
  `Zone::named` or `Zone::utc`, and the one test of the system zone is in the
  root.
* **Load and save.** core owns the data types; the store crate cannot add
  inherent methods to them, so `Settings::load` becomes
  `easy_harvest_store::settings::load`, and so on for each store. The JSON does
  not change. `WorkDayStore` is not plain data: its private `load_failed` flag
  makes `save` refuse to overwrite a month whose file could not be read
  (RS-06). A constructor in core would have to be `pub` and could build
  a saveable store from nothing, so `WorkDayStore` stays in the store crate,
  where `load` remains its only constructor; core keeps `WorkDay`,
  `WorkPhase` and the day logic.
* **Errors.** Each crate keeps the error types ADR-0004 gives its module. No
  `From` impl crosses a crate; the app's `report` turns any of them into the
  user text, as today.
* **Test helpers.** An item that is `#[cfg(test)]` today and is used by the
  app's tests becomes reachable without a blanket `pub`:
  `HarvestClient::with_base_url` becomes `pub` (EHDESIGN-08 wants it), and a
  stub test builds its client with `HarvestClient::for_stub`, behind the harvest
  crate's feature `test-utils`, the one client that accepts `http://`;
  the update crate's feature `test-utils` lets its downloads reach a plain-HTTP
  stub on `127.0.0.1` and nowhere else;
  `Time::minus_minutes` becomes `pub`; the in-memory credential store
  sits behind a store-crate feature `test-utils` that only the root's
  `[dev-dependencies]` turn on. `Settings`' `Default` (empty `data_dir`) is
  ungated until Task 38, then sits behind core's feature `test-utils`,
  which the root's `[dev-dependencies]` enable until Task 40, the store's
  `[dev-dependencies]` enable, and the store's feature enables from Task 40. In production
  `Settings` is built by
  `Settings::new(data_dir)` or `store::settings::defaults()`, which fills
  today's default data folder, so no production `Settings` leaves `data_dir`
  empty.
* **Items used across a new edge.** Non-test `pub(crate)` items the root calls
  become `pub` in core, by name: `state::work_day::hours_to_minutes` and
  `budget_split::{managed_hour_budgets, personal_hour_budgets,
  compute_person_split}`. Everything else keeps its visibility; a further item
  is a `pub` decision in the task that needs it.
* **Layout.** Crates live flat in `crates/<crate_name>/` (RSDESIGN-10). A new
  module with submodules is created as `foo.rs` plus `foo/` (`src/store` in
  Task 35, core's `state` in Task 38); Task 42 renames the root's remaining
  `mod.rs` files and turns `clippy::mod_module_files` on (EHDESIGN-16).

### Consequences

* Good, because cargo, not a test or a review, rejects code that names a crate its manifest does not list; a new edge is a manifest change a review sees.
* Good, because the core crate's dependency list and its `clippy.toml` are a
  check: no runtime, no I/O, no clock read.
* Good, because the domain and store tests build without iced and GTK.
* Bad, because every crate edge needs a `pub` decision, and a feature that
  touches data and its store spans two crates.
* Bad, because `include_bytes!` in the platform crate reaches up to the root
  `assets/` folder (`../../../assets/…`).
* Neutral, because the root keeps the `tray` module out on macOS as today; the
  platform crate compiles `tray` and its dependencies for the same targets.

### Risks and their guards

| Risk | Guard |
|---|---|
| `env!("CARGO_PKG_VERSION")`/`env!("CARGO_PKG_REPOSITORY")` resolve per crate (User-Agent, update check, installer agent) | `version.workspace = true` and `repository.workspace = true`; the update crate takes both from the app; a root test that the User-Agent and the installer agent carry the app version |
| Persisted format changes in a move | `tests/persisted_format.rs` moves with the store crate (now `crates/easy_harvest_store/tests/persisted_format.rs`); fixture bytes and every assertion unchanged at every step; only `use` lines and call sites change (`X::load(` becomes `store::x::load(`, then the crate path), and `git diff -M` of the fixtures shows renames only |
| Release build, bundle or icon paths break | the root package does not move; members are libraries; `tests/workflows.rs` and a local `cargo build --release --locked` |
| A member crate's tests stop running in CI or the release workflow | `--workspace` on every `cargo test` and `cargo clippy` in the gate, `ci.yml`, `release.yml` and `scripts/quality-baseline.sh`; `tests/workflows.rs` requires it on each; the clippy-feedback hook lints the package of the edited file |
| A `#[cfg(test)]` item of a moved module is used by the app's tests | the three items above; no blanket `pub` |
| `From` between crate errors hits the orphan rule | none exist; the app's `report` stays the one conversion |
| Windows-only code in a member is not linted | the gate's Windows clippy run and the `linux`, `windows` and `macos` clippy jobs and the `windows` test step of `ci.yml` get `--workspace` |
| A `clippy.toml` key no longer applies | a member without its own `clippy.toml` uses the root one; core's own file replaces the root one for core, so it copies every root key; `scripts/check-disallowed.sh` checks that core's bans are a superset of the root's and that core's extra paths resolve |

### Confirmation

Plan 2 Tasks 33 to 42, as amended by the spec: `tests/layering.rs` passes
from Task 33 until cargo takes over in Task 42; from Task 38 the gate runs
`cargo tree -p easy_harvest_core -e normal` (no runtime, I/O, GUI or OS crate)
and `-e dev` (no tempfile) on the host and the Windows target; the
persisted-format test passes at every step with its fixture bytes and
assertions unchanged (only imports and call sites change); the owner tests the app
on Linux and Windows before the final pull request.

Revisit if a feature routinely needs changes in three or more crates, or if
the build time of the workspace grows past the single package's.

## Note (2026-12-17, plan 2 Task 38)

The test-only features of core, the store, harvest and update are named `test-utils`, not
`test-support` as first written: `clippy::redundant_feature_names` (lint group
`cargo`, on for the workspace) rejects the `-support` suffix. The occurrences
above and in the spec are updated. The test helper that became `pub`,
`Time::minus_minutes`, is gone since 2026-12-24, like `Timestamp::to_local`, which this record
named for the lookup of the system zone.
`HarvestClient::with_base_url`, which this record makes `pub`, is `pub(crate)`
behind `test-utils`; a stub test of another crate builds its client with
`HarvestClient::for_stub`.

## Amendment 1 (2026-12-23): a crate for what both HTTP clients share

`easy_harvest_harvest` and `easy_harvest_update` each held a copy of the client's limits, of the
text for a request without an answer and of the cut of the query. The review before the rollout
asked for more in both: the cause of a failed connection, and one more try with a new client.
Two copies of that would drift apart. So there is a sixth library crate:

| Crate | Holds | Normal dependencies |
|---|---|---|
| `easy_harvest_http` | what the requests to Harvest and to GitHub have in common; it knows neither service | reqwest, rustls (to recognise its error for an untrusted certificate) |

**Layers** changes in one point: harvest and update may depend on `easy_harvest_http`, which depends
on no internal crate. harvest, store, platform and update still do not depend on each other. The
dependency set of the updater does not grow: `easy_harvest_http` names only crates that reqwest
brings in anyway.

## Amendment 2 (2026-12-24): a tray interface on every system

The root crate is closed now, so the compiler finds what nobody uses. On macOS that would be the
messages of the tray, because conditions in many places of the app left the tray out there. Now
`tray` has the same interface on every system: on macOS `EXISTS` is false and `Tray::start` fails.
The app asks `EXISTS` when it starts and holds no tray then. So the platform crate depends on core and tokio on macOS too; tray-icon
and GTK stay out there. This replaces the neutral consequence about macOS above.

## More Information

Related: [ADR-0004](0004-error-handling.md) (error types per layer, `secret`),
[ADR-0005](0005-time-handling.md) (time facade, the one clock read).
Spec: [crate split](../superpowers/specs/2026-12-17-crate-split-design.md).
Codemap: [building blocks](../architecture/building-blocks.md).
