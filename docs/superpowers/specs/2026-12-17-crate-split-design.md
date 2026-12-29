> **Status (2026-12-29):** history — shipped in 885e827; design of the crate split (ADR-0006, accepted); binding for plan 2 Tasks 33 to 42 where it differs from them

# Crate split — Design

**Date:** 2026-12-17 · **Decision:** [ADR-0006](../../decisions/0006-crate-structure.md) ·
**Plan:** [plan 2](../plans/2026-12-16-rust-quality-plan-2-rebuild.md), Tasks 33 to 42

## Goal

Split the single package into five library crates under `crates/` and the app
package at the root, so cargo enforces the layers of EHDESIGN-02. Behaviour,
the persisted files, the release build and the binary stay as they are.

## Target tree

```text
Cargo.toml                    [workspace] + [package] easy_harvest (unchanged name, bin, bundle)
build.rs  assets/             root package, unchanged paths
src/        lib.rs main.rs app/ ui/ logging.rs
tests/      harvest_api.rs routing.rs workflows.rs expect_budget.rs file_size.rs
crates/
  easy_harvest_core/          clippy.toml  src/{lib,time,secret,models,holidays,stats,unsubmitted,budget_split}.rs
                              src/state.rs + src/state/   tests/fixtures/swiss_holidays_1900_2200.txt
  easy_harvest_harvest/       src/{lib,client}.rs
  easy_harvest_store/         src/{lib,io,error,bootstrap,token,migrate,<one file per store>}.rs  (`persistence.rs` holds `WorkDayStore`)
                              tests/persisted_format.rs  tests/fixtures/{persisted,persisted_legacy}/
  easy_harvest_platform/      src/{lib,autostart,tray}.rs
  easy_harvest_update/        src/{lib,installer,release}.rs
scripts/clippy-probe/         stays its own workspace
```

## Manifests

Root `Cargo.toml` (Task 37): `[workspace]` with `members = ["crates/*"]` once
the first crate exists (`[]` until then), `resolver` from the edition;
`[workspace.package]` with `version`, `edition`, `rust-version`, `repository`
(today's values) and `license = "GPL-3.0-or-later"` (owner decision,
2026-12-17, matching `LICENSE`); `[workspace.dependencies]` with every external dependency's
version and features and each internal crate as `{ path = "crates/<name>" }`;
`[workspace.lints]` holding today's `[lints]` unchanged. The root `[package]`
inherits `version`, `edition`, `rust-version`, `repository` and `license`, keeps
`publish = false`, `[lib]`, `[[bin]]`, `[package.metadata.bundle]`,
`[build-dependencies]` and `[profile.release]`, and gets `[lints] workspace = true`.

Each member:

```toml
[package]
name = "easy_harvest_<name>"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
repository.workspace = true
license.workspace = true
publish = false

[lints]
workspace = true

[dependencies]
easy_harvest_core = { workspace = true }   # not in core and update
serde = { workspace = true }               # each dependency by workspace = true
```

`publish = false` also keeps `clippy::cargo_common_metadata` quiet for members,
as for the root today, and keeps them out of cargo-deny's license check
(`[licenses.private] ignore = true`). Target-specific dependencies (tray-icon,
gtk, winreg, windows-sys) move with their `[target.'cfg(…)'.dependencies]`
tables into the platform crate.

Dev-dependencies per member, so that `cargo test -p <member>` passes on its
own and not only through workspace feature unification:

| Member | `[dev-dependencies]` | Why |
|---|---|---|
| core | serde_json | serde round-trip tests in `time`, `models` and the settings data half |
| harvest | tokio (`rt`, `macros`) | the async stub-server test of Task 39 |
| store | tempfile, `easy_harvest_core` with feature `test-utils` (the moved persisted-format and settings round-trip tests use `Settings`' `Default`), tokio only if a test needs it | file-system tests of every store |
| platform | tokio (`rt`, `macros`) | the `#[tokio::test]` tests of `tray` |
| update | none beyond its normal dependencies | |
| root | tempfile; Tasks 38-39: `easy_harvest_core` with feature `test-utils`; from Task 40: `easy_harvest_store` with feature `test-utils` (which enables core's `test-utils`), and the core entry is dropped because the root → store → core chain covers it | app tests |

## Move list

Source paths at base `fb9778b`; "after 35/36" means after the data/I-O split.

| From | To | Notes |
|---|---|---|
| `src/time.rs` | core `time` | without `system_now`; adds `Timestamp::from_system_time(SystemTime) -> Timestamp` (pure; a `SystemTime` outside jiff's range saturates to `jiff::Timestamp::MIN`/`MAX` instead of panicking, with a unit test at both ends; intended behaviour change 1); `Time::minus_minutes` becomes `pub`; the unit test that calls `to_local` (system zone) moves to the root beside `Clock`, core tests use `to_local_at_offset` |
| `time::system_now` | root `app` (beside `Clock`) | `Timestamp::from_system_time(SystemTime::now())`, the one `#[expect(clippy::disallowed_methods)]` |
| `src/secret.rs` | core `secret` | unchanged (ADR-0004) |
| `src/harvest/models.rs` | core `models` | |
| new `src/holidays.rs` (Task 33) | core `holidays` | `PublicHoliday`, `swiss_public_holidays`, `easter_sunday`, `YearCarryover`, `effective_holiday_days` from `state::settings` |
| `src/stats.rs`, `src/unsubmitted.rs` | core | |
| `src/app/budget_split.rs` | core `budget_split` | the whole module is pure (it names only `harvest::models`); `managed_hour_budgets`, `personal_hour_budgets` and `compute_person_split` become `pub` (the app calls them) |
| `src/state/*` data half (after 35/36) | core `state::*` | types, pure methods, the cache TTL check, the legacy budget conversion; `WorkDay`, `WorkPhase` and `work_day::hours_to_minutes` (becomes `pub`); the post-load normalisation of `Settings::load` (clamping of weekly hours and work percentage, the year-0 carryover seed) becomes a pure method `Settings::normalized(self) -> Self` that `store::settings::load` calls; only unit tests on in-memory data stay |
| `src/harvest/client.rs` | harvest `client` | `with_base_url` becomes `pub` |
| `src/store/*` (after 35/36) | store | free `load`/`save` per store, `io`, `error` (`StoreError`), `bootstrap`, `token`, `migrate`; `persistence` holds the whole `WorkDayStore` (private `days` and `load_failed`, `load` as its only constructor, `save`, `get_or_default`, `set`); the unit tests that use `tempfile` or `std::fs` (today in `settings`, `project_budgets`, `favorites`, `persistence` and the other stores) move with the I/O half |
| `app::settings::migrate_data_files` | store `migrate` (in Task 36, as `src/store/migrate.rs`) | the data-folder copy is file I/O |
| `state::token::fake` | store, behind feature `test-utils` | root `[dev-dependencies]` enables it |
| `impl Default for Settings` | core, behind `#[cfg(any(test, feature = "test-utils"))]` | test-only; ungated until Task 38, gated from Task 38 on (Task 38 root `[dev-dependencies]` and the store crate's own `[dev-dependencies]` enable `test-utils`); production uses `Settings::new` and `store::settings::defaults()` (see below) |
| `tests/persisted_format.rs`, `tests/fixtures/persisted*` | store `tests/` | fixture bytes unchanged |
| `tests/fixtures/swiss_holidays_1900_2200.txt` | core `tests/fixtures/` | read by `include_str!` in a `holidays` unit test |
| `src/autostart.rs`, `src/tray.rs` | platform | `include_bytes!("../../../assets/…")`; `tray` without iced (Task 34, API below) |
| `src/update_installer.rs` | update `installer` | |
| `app::tasks::check_for_update_task` body, `parse_semver` | update `release` | the app keeps the `Task` wrapper and passes `env!("CARGO_PKG_VERSION")` and `env!("CARGO_PKG_REPOSITORY")` |
| `src/app/`, `src/ui/`, `src/logging.rs`, `src/main.rs`, `build.rs`, `assets/` | stay in the root package | `logging` is the binary's subscriber setup |
| `tests/harvest_api.rs`, `routing.rs`, `workflows.rs`, `expect_budget.rs`, `file_size.rs` | stay in the root | |

Before the split (Tasks 35 and 36), the I/O half of each store moves to a new
top-level module `src/store/` with the same file names as the store crate, and
`state::io`, `state::error`, `state::bootstrap` and `state::token` move there
too, so `src/state/` holds data only. Each store's `load`/`save` becomes
`store::<name>::load(…)`/`save(&value, …)` with today's arguments and return
types, except `WorkDayStore`, which moves whole and keeps its methods.
`Settings` keeps today's default data folder. Core cannot call `dirs`, so the
store owns the default: `store::settings::defaults()` returns the default
`Settings` with `data_dir` set to `bootstrap::default_data_dir()`, exactly
what `Settings::default()` returns today, and every production use of
`Settings::default()` calls it instead. Today that is one site, the
no-file fallback of `Settings::load` (`Settings { data_dir, ..defaults() }` in
`store::settings::load`, as today). Core's `Settings` gets
`Settings::new(data_dir: PathBuf)` (every other field at its default) as its
one production constructor, so a `Settings` always names its data folder. The
`impl Default for Settings` stays for tests only, under
`#[cfg(any(test, feature = "test-utils"))]` with an empty `data_dir`, but
only from Task 38, when core becomes a crate; until then it stays ungated,
because `#[cfg(test)]` in the root does not cover `tests/persisted_format.rs`.
From Task 38 to Task 40 the root's `[dev-dependencies]` enable core's
`test-utils`; from Task 40 the store's feature `test-utils` enables core's
and the root → store → core chain covers the root's tests. The store crate's
own `[dev-dependencies]` enable core's `test-utils`, so its moved tests
compile alone. Tests keep `..Default::default()` unchanged. This is simpler than removing `Default`,
which would rewrite every test literal; a production build of any crate has no
`Default` for `Settings`. `save` and its errors do not change.

### Tray API after Task 34

`tray` exports a handle, not a stream, and names neither iced nor `app`:

| Item | Meaning |
|---|---|
| `pub struct Tray` | private fields: today's action receiver and `TrayCommands` |
| `pub async fn Tray::start(phase: WorkPhase) -> Result<Tray, TrayError>` | today's `spawn_tray_thread` |
| `pub async fn Tray::next_event(&mut self, phase_changed: &tokio::sync::Notify) -> TrayEvent` | today's `next_wakeup`; cancel-safe; once the tray thread has ended only `PhaseChanged` comes |
| `pub fn Tray::set_phase(&self, phase: WorkPhase)` | today's `TrayCommand::UpdatePhase` plus the wake |
| `pub enum TrayEvent { Action(TrayAction), PhaseChanged }` | replaces the private `Wakeup` |
| `TrayAction`, `TrayError` | unchanged |

`app::subscription` holds the iced `Recipe`, its state machine (today's
`TrayState`), the `Arc<Mutex<WorkPhase>>` and `Arc<Notify>` it shares with the
app, and the mapping: `start`'s result gives `Message::TrayReady` or
`Message::TrayUnavailable`; `TrayEvent::Action` maps to the action's
`Message`; on `TrayEvent::PhaseChanged` the subscription reads the phase,
calls `set_phase` and emits `Message::TrayMenuRefreshed`. The platform crate
exposes no `Stream` and needs no `futures` crate; the `Arc`s stay out of its
signatures (EHDESIGN-12).

## Layer table (`tests/layering.rs`, Task 33)

Each `.rs` file under `src/` belongs to the group of its module path (most
specific row wins). Every `crate::<path>` in code — `use` lines, grouped
`use crate::{…}` and inline paths; comment lines skipped — must name a group
the file's group may use. `super::` and `self::` paths are resolved against
the enclosing module, counting inline `mod` blocks, and checked the same way:
`use super::*;` inside `mod tests` of `src/update_installer.rs` names
`update_installer`, not the crate root, and `super::super::` climbs one module
per `super` (every store file reaches `state::io` and `StoreError` through
`super::`). Bare relative paths (`pub use error::StoreError;` in
`src/state/mod.rs`) name a child module and are not checked. A re-export counts as the
group of the item it names: `state::StoreError` is store (`state::error`). A
file or path that matches no row fails the test.

| Group | Modules | May name |
|---|---|---|
| core | `time`, `secret`, `holidays`, `harvest` (`mod.rs`, until Task 39), `harvest::models`, `stats`, `unsubmitted`, `app::budget_split`, `state` and `state::*` | core |
| harvest | `harvest::client`; from Task 39 also `harvest` (`mod.rs`, until the module is gone), because it re-exports the harvest crate's `client` | core |
| store | `store`, `store::*`; until they move to `src/store/` (Tasks 35, 36) also `state::io`, `state::error`, `state::bootstrap`, `state::token`, `state::persistence` | core, store |
| platform | `autostart`, `tray` | core |
| update | `update_installer` | none |
| root | `app`, `app::*`, `ui`, `ui::*`, `logging`, `lib.rs`, `main.rs` | all |

Transitional allowances, each listed in the test and removed by the named task
(`tray` → root (`app::Message`) was removed by Task 34; the test now also
forbids `iced` paths in `tray`): core `state::*` → store
`state::{io, bootstrap}` and `state::StoreError`, by `crate::` or
`super::` path, until Task 36 (for each module when its I/O half leaves). The test has one case per group that a planted bad path fails.
At Task 33 it fails on `state::settings` → `autostart` (an inline path) and
passes after the move. `ui` → `app` is root to root and allowed; the theme
move of Task 33 stays, but the test does not enforce it.

## Migration steps

| Task | Step | Check | Rollback |
|---|---|---|---|
| 33 | `holidays`, settings load without autostart, `ui::theme` (its constants are reached as `crate::ui::NAME`, re-exported from the private `ui::theme` module), `tests/layering.rs` | layering test green; autostart flag in settings unchanged (test) | revert the task's commits |
| 34 | the tray API above; the iced `Recipe`, its state machine and the mapping move to `app::subscription`; `tray` names no iced and no `app` | mapping test per `TrayAction` variant and for ready, unavailable and menu refreshed; `next_event` tests stay in `tray`; Windows clippy; allowance removed | revert |
| 35, 36 | data/I-O split into `src/state/` and `src/store/` (created as `src/store.rs` + `src/store/`), `WorkDayStore` whole into `store::persistence`, `Settings::normalized`, `Settings::new` and `store::settings::defaults()` (`Default` stays ungated until Task 38), data-folder copy into `store::migrate` | persisted-format test green with fixture bytes and assertions unchanged; its diff shows only `use` lines and call sites (`X::load(` → `store::x::load(`); allowances removed | revert per commit |
| 37 | workspace root, `members = []` | release build makes `target/release/easy_harvest`; `--workspace` on every `cargo clippy` and `cargo test` in the gate, in `ci.yml` (the `linux`, `windows` and `macos` clippy steps, the `linux` and `windows` test steps), in `release.yml`'s test step and in `scripts/quality-baseline.sh` (both clippy runs, the function-length run, both `cargo test -- --list` runs); `tests/workflows.rs` requires `--workspace` on each `cargo test` and `cargo clippy` of the workflows, as it requires `--locked`; the clippy-feedback hook lints the package of the edited file (`--manifest-path` from `cargo locate-project` in the file's folder), with its test; `expect_budget`/`file_size` walk `crates/`; checkpoint 2 (Task 43) re-measures with the amended baseline script | revert |
| 38 | core crate (its `state` as `state.rs` + `state/`), shims `pub use easy_harvest_core::… as …;` in `src/lib.rs` for the top-level modules, and in the parent module (`src/harvest/mod.rs` for `harvest::models`, `src/app/mod.rs` for `app::budget_split`) for the two nested ones, because a `pub use` in `lib.rs` cannot create a path below another module and the old path must keep resolving until Task 42 (`tests/layering.rs` `REEXPORTS` lists all eight); the four items of the move list become `pub`; the texts that name `time::system_now` follow it to the app (`clippy.toml` replacement strings, the codemap invariant, ADR-0005's clock bullet) | `cargo tree -p easy_harvest_core -e normal` and `-e dev` on the host and `--target x86_64-pc-windows-gnu` (gate and CI); core `clippy.toml`: every root key copied (a per-crate file replaces the root one) plus the EHDESIGN-04 bans; `scripts/check-disallowed.sh` takes the `clippy.toml` path as an argument (default the root's), checks that every banned path of the root file is also in core's, and runs a second probe that calls core's extra `std::fs`, `std::net`, `std::process`, `std::env` and `std::thread` paths | revert; nothing depends on core yet |
| 39 | harvest crate | root test: User-Agent is `EasyHarvest/` + the app version; stub-server test (path, auth headers, parsing) with a `std::net::TcpListener` thread as in today's `stub_harvest` | revert (independent of 40, 41) |
| 40 | store crate with `persisted_format` and fixtures, feature `test-utils` | persisted-format and token-storage tests pass with fixture bytes and assertions unchanged (only imports change to the crate paths); `git diff -M` shows fixture renames only | revert |
| 41 | platform and update crates | root test: installer agent and release-check agent carry the app version; gate on both targets; owner checks autostart, tray, update download on Windows | revert |
| 42 | shims removed, the root's `src/app/mod.rs` and `src/ui/mod.rs` → `foo.rs` + `foo/`, `mod_module_files` on, `tests/layering.rs` removed | gate; codemap final; ADR-0006 accepted at merge | revert |

Tasks 35 to 41 each rename and re-measure their rows in
`file-size-budget.txt` (keyed by path) in the same commit: the ratchet is
exact, so a file that shrinks lowers its row (for example `src/app/settings.rs`
at 36, `src/time.rs` at 38, `src/app/tasks.rs` at 41), and a file that falls
under 800 lines loses its row. The `#[expect]` counts do not change.

## Considered, not adopted

* A type that makes an unverified update install unrepresentable:
  `install_and_relaunch` does not verify, but its one caller, the app's
  `on_update_downloaded` (`src/app/update.rs`), calls `verify_checksum` first
  and stops on a mismatch; the update crate keeps both functions as they are;
  not adopted now.

## Intended behaviour changes

The rebuild preserves behaviour; this list holds every exception. The commit
that lands an entry names it in its message, and the ADR named in the entry
records it.

1. Task 38: `Timestamp::from_system_time` saturates a `SystemTime` outside
   jiff's range to `jiff::Timestamp::MIN`/`MAX`, where today's
   `system_now` → `jiff::Timestamp::now` panics. Unreachable in practice (the
   system clock would have to read beyond the year 9999). ADR-0005 names it.

## Differences from plan 2 Tasks 33–42

This spec is binding where the plan says otherwise; the plan lines below are void. There are 21 differences.

1. Task 33 Step 1: the test checks every `crate::`, `super::` and `self::` path in code (the last two resolved against the enclosing module, counting inline `mod` blocks; bare relative paths are not checked), not only `use` lines; the edge it fails on today, `state::settings` → `autostart`, is an inline path. A re-export counts as the group of the item it names; a file or path that matches no row fails the test; `harvest` (`mod.rs`) is core until Task 39 and from then on harvest, because it re-exports the harvest crate, until the module is gone.
2. Task 33 Step 1: the test does not fail on `ui` → `app`: app and ui are one group (root). The theme move stays, unenforced.
3. Task 33: the test carries transitional allowances (core `state::*` → `state::{io, bootstrap}` and `state::StoreError`, by `crate::` or `super::` path, until Task 36; the `tray` → `app` allowance was removed by Task 34); without them it cannot pass after Task 33.
4. Task 33: the new module is `holidays` and also takes `effective_holiday_days`; the `include_str!` path of the holiday fixture follows.
5. Task 34: no `TrayEvent` with one variant per tray `Message`. `TrayAction` stays; `tray` exports `Tray` (`start`, `next_event`, `set_phase`) and `TrayEvent { Action(TrayAction), PhaseChanged }`. The iced `Recipe`, its state machine, the ready/unavailable/menu-refreshed messages and the action mapping move to `app::subscription`, so `tray` names no iced (the platform crate has no iced and no `futures` dependency).
6. Tasks 35, 36: load/save move to a new module `src/store/` (created as `src/store.rs` + `src/store/`) as free functions `store::<name>::load`/`save`, with `state::{io, error, bootstrap, token}`; core's `Settings` gets `Settings::new(data_dir)` and a `Default` that stays ungated until Task 38 and is test-only (`cfg(any(test, feature = "test-utils"))`) from Task 38 on, and `store::settings::defaults()` supplies today's default data folder; the post-load normalisation becomes the pure `Settings::normalized`; unit tests that touch files move with the I/O half.
7. Tasks 35, 36 and 40: `WorkDayStore` is not split; it moves whole to the store (`store::persistence`), so `load` stays its only constructor and the `load_failed` guard holds. Core takes `WorkDay`, `WorkPhase` and the day logic only.
8. Task 36: `app::settings::migrate_data_files` (data-folder copy) moves to `src/store/migrate.rs`.
9. Tasks 35, 36 and 40 Step 1: "the persisted-format test passes unchanged" means fixture bytes and every assertion unchanged; its imports and call sites do change (`X::load(` → `store::x::load(`, then the crate paths).
10. Task 37: `--workspace` on every `cargo clippy` and `cargo test` in the gate, in `ci.yml` (`linux`, `windows`, `macos`), in `release.yml`'s test step and in `scripts/quality-baseline.sh`, and `tests/workflows.rs` requires it; without it, members are not tested at release, not linted on macOS and not counted by checkpoint 2, which re-measures with the amended script.
11. Task 37: `.claude/hooks/clippy-feedback.sh` (and its test) lints the package of the edited file (`--manifest-path` from `cargo locate-project`), not `--workspace` and not only the root.
12. Task 37: `[workspace.package]` sets `license = "GPL-3.0-or-later"` (owner decision, 2026-12-17); the root package and every member set `license.workspace = true`.
13. Task 38: core also takes `holidays` and the whole `app::budget_split`; `harvest::models` becomes `models`; `parse_semver` does not go to core (see 18); `work_day::hours_to_minutes` and the three `budget_split` functions the app calls become `pub`.
14. Task 38: `time::system_now` moves to `app`; core gets `Timestamp::from_system_time`, which saturates outside jiff's range (intended behaviour change 1); `Time::minus_minutes` becomes `pub`; the holiday fixture moves to `crates/easy_harvest_core/tests/fixtures/`; the one test of `to_local` moves to the root; the texts that name `time::system_now` (`clippy.toml`, codemap, ADR-0005) follow.
15. Task 38 Step 1: `scripts/check-disallowed.sh` takes the `clippy.toml` path as an argument, checks that core's bans are a superset of the root's, and probes core's extra paths in a second probe.
16. Task 38 Step 2: the `cargo tree` checks run for the host and the Windows target; core's normal dependencies are serde and jiff (no thiserror while no error type moves in).
17. Task 39: `with_base_url` keeps today's builder signature `with_base_url(self, base_url: &str) -> Self`, made `pub`; `new` keeps `token: &ApiToken` (ADR-0004); the stub uses `std::net::TcpListener`, not `tokio::net`.
18. Task 41: a separate crate `easy_harvest_update` is created (installer, release check, `parse_semver`); the platform crate holds `autostart` and `tray` only. The update crate reads no `env!`; the app passes version and repository URL.
19. Task 40: `StoreError` exists already (ADR-0004); the task moves it and changes no signature and adds no variant. The in-memory credential store goes behind feature `test-utils`, which also enables core's `test-utils` (the test-only `Default` for `Settings`); the store crate's `[dev-dependencies]` enable core's `test-utils` too, and the root drops its own core entry. Core's `test-utils` also carries `state::cache::test_data`, the sample cache contents that core's and the store's cache tests share (one copy instead of two).
20. Tasks 35–41: `logging` stays in the root package (not in any plan list); each task renames and re-measures its `file-size-budget.txt` rows.
21. Task 42: after the split `src/harvest/` and `src/state/` are gone from the root and the new crates already use `foo.rs` + `foo/`; the only `mod.rs` renames are `src/app` and `src/ui`.
