> **Status (2026-12-17):** current — design of the crate split (ADR-0006, proposed); binding for plan 2 Tasks 33 to 42 where it differs from them

# Crate split — Design

**Date:** 2026-12-17 · **Decision:** [ADR-0006](../../decisions/0006-crate-structure.md) ·
**Plan:** [plan 2](../plans/2026-12-16-rust-quality-plan-2-rebuild.md), Tasks 33 to 42

## Goal

Split the single package into five library crates under `crates/` and the app
package at the root, so cargo enforces the layers of RSDESIGN-02. Behaviour,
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
  easy_harvest_store/         src/{lib,io,error,bootstrap,token,migrate,<one file per store>}.rs
                              tests/persisted_format.rs  tests/fixtures/{persisted,persisted_legacy}/
  easy_harvest_platform/      src/{lib,autostart,tray}.rs
  easy_harvest_update/        src/{lib,installer,release}.rs
scripts/clippy-probe/         stays its own workspace
```

## Manifests

Root `Cargo.toml` (Task 37): `[workspace]` with `members = ["crates/*"]` once
the first crate exists (`[]` until then), `resolver` from the edition;
`[workspace.package]` with `version`, `edition`, `rust-version`, `repository`
(today's values); `[workspace.dependencies]` with every external dependency's
version and features and each internal crate as `{ path = "crates/<name>" }`;
`[workspace.lints]` holding today's `[lints]` unchanged. The root `[package]`
inherits `version`, `edition`, `rust-version` and `repository`, keeps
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

## Move list

Source paths at base `fb9778b`; "after 35/36" means after the data/I-O split.

| From | To | Notes |
|---|---|---|
| `src/time.rs` | core `time` | without `system_now`; adds `Timestamp::from_system_time(SystemTime) -> Timestamp` (pure, same range handling as `jiff::Timestamp::now`); `LocalDateTime::minus_minutes` becomes `pub` |
| `time::system_now` | root `app` (beside `Clock`) | `Timestamp::from_system_time(SystemTime::now())`, the one `#[expect(clippy::disallowed_methods)]` |
| `src/secret.rs` | core `secret` | unchanged (ADR-0004) |
| `src/harvest/models.rs` | core `models` | |
| new `src/holidays.rs` (Task 33) | core `holidays` | `PublicHoliday`, `swiss_public_holidays`, `easter_sunday`, `YearCarryover`, `effective_holiday_days` from `state::settings` |
| `src/stats.rs`, `src/unsubmitted.rs` | core | |
| `src/app/budget_split.rs` | core `budget_split` | the whole module is pure (it names only `harvest::models`) |
| `src/state/*` data half (after 35/36) | core `state::*` | types, pure methods, the cache TTL check, the legacy budget conversion; `WorkDayStore` keeps private fields and gives the store a constructor and the `load_failed` flag |
| `src/harvest/client.rs` | harvest `client` | `with_base_url` becomes `pub` |
| `src/store/*` (after 35/36) | store | free `load`/`save` per store, `io`, `error` (`StoreError`), `bootstrap`, `token`, `migrate` |
| `app::settings::migrate_data_files` | store `migrate` (in Task 36, as `src/store/migrate.rs`) | the data-folder copy is file I/O |
| `state::token::fake` | store, behind feature `test-support` | root `[dev-dependencies]` enables it |
| `tests/persisted_format.rs`, `tests/fixtures/persisted*` | store `tests/` | fixture bytes unchanged |
| `tests/fixtures/swiss_holidays_1900_2200.txt` | core `tests/fixtures/` | read by `include_str!` in a `holidays` unit test |
| `src/autostart.rs`, `src/tray.rs` | platform | `include_bytes!("../../../assets/…")`; `tray` without iced (Task 34) |
| `src/update_installer.rs` | update `installer` | |
| `app::tasks::check_for_update_task` body, `parse_semver` | update `release` | the app keeps the `Task` wrapper and passes `env!("CARGO_PKG_VERSION")` and `env!("CARGO_PKG_REPOSITORY")` |
| `src/app/`, `src/ui/`, `src/logging.rs`, `src/main.rs`, `build.rs`, `assets/` | stay in the root package | `logging` is the binary's subscriber setup |
| `tests/harvest_api.rs`, `routing.rs`, `workflows.rs`, `expect_budget.rs`, `file_size.rs` | stay in the root | |

Before the split (Tasks 35 and 36), the I/O half of each store moves to a new
top-level module `src/store/` with the same file names as the store crate, and
`state::io`, `state::error`, `state::bootstrap` and `state::token` move there
too, so `src/state/` holds data only. Each store's `load`/`save` becomes
`store::<name>::load(…)`/`save(&value, …)` with today's arguments and return
types. `Settings::default()` stops calling `bootstrap::default_data_dir` (its
`data_dir` is empty until a load sets it, which every load does today);
`Settings`' default data folder is read in `store::settings` instead.

## Layer table (`tests/layering.rs`, Task 33)

Each `.rs` file under `src/` belongs to the group of its module path (most
specific row wins). Every `crate::<path>` in code — `use` lines, grouped
`use crate::{…}` and inline paths; comment lines skipped — must name a group
the file's group may use. `super::` paths are not checked: no file today
reaches across a group with `super::`.

| Group | Modules | May name |
|---|---|---|
| core | `time`, `secret`, `holidays`, `harvest::models`, `stats`, `unsubmitted`, `app::budget_split`, `state` and `state::*` | core |
| harvest | `harvest::client` | core |
| store | `store`, `store::*`; until Task 35 also `state::io`, `state::error`, `state::bootstrap`, `state::token` | core, store |
| platform | `autostart`, `tray` | core |
| update | `update_installer` | none |
| root | `app`, `app::*`, `ui`, `ui::*`, `logging`, `lib.rs`, `main.rs` | all |

Transitional allowances, each listed in the test and removed by the named task:
`tray` → root (`app::Message`) until Task 34; core `state::*` → store
`state::{io, error, bootstrap}` until Task 36 (for each module when its I/O
half leaves). The test has one case per group that a planted bad path fails.
At Task 33 it fails on `state::settings` → `autostart` (an inline path) and
passes after the move. `ui` → `app` is root to root and allowed; the theme
move of Task 33 stays, but the test does not enforce it.

## Migration steps

| Task | Step | Check | Rollback |
|---|---|---|---|
| 33 | `holidays`, settings load without autostart, `ui::theme`, `tests/layering.rs` | layering test green; autostart flag in settings unchanged (test) | revert the task's commits |
| 34 | `tray::TrayEvent` (one variant per today's tray `Message`: ready, unavailable, menu refreshed and the seven actions); the iced `Recipe` and the mapping move to `app::subscription`; `tray` names no iced and no `app` | mapping test per variant; Windows clippy; allowance removed | revert |
| 35, 36 | data/I-O split into `src/state/` and `src/store/`, data-folder copy into `store::migrate` | persisted-format test unchanged and green; allowances removed | revert per commit |
| 37 | workspace root, `members = []` | release build makes `target/release/easy_harvest`; `--workspace` in gate, `ci.yml`, `release.yml` test step, the clippy-feedback hook and its test; `expect_budget`/`file_size` walk `crates/` | revert |
| 38 | core crate, shims `pub use easy_harvest_core::… as …;` in `src/lib.rs` | `cargo tree -p easy_harvest_core -e normal` and `-e dev` on the host and `--target x86_64-pc-windows-gnu` (gate and CI); core `clippy.toml`, checked by `scripts/check-disallowed.sh` | revert; nothing depends on core yet |
| 39 | harvest crate | root test: User-Agent is `EasyHarvest/` + the app version; stub-server test (path, auth headers, parsing) with a `std::net::TcpListener` thread as in today's `stub_harvest` | revert (independent of 40, 41) |
| 40 | store crate with `persisted_format` and fixtures, feature `test-support` | persisted-format and token-storage tests unchanged; `git diff -M` shows fixture renames only | revert |
| 41 | platform and update crates | root test: installer agent and release-check agent carry the app version; gate on both targets; owner checks autostart, tray, update download on Windows | revert |
| 42 | shims removed, `mod.rs` → `foo.rs` + `foo/`, `mod_module_files` on, `tests/layering.rs` removed | gate; codemap final; ADR-0006 accepted at merge | revert |

Tasks 38 to 41 each rename their rows in `file-size-budget.txt` (keyed by
path) in the same commit; the `#[expect]` counts do not change.

## Differences from plan 2 Tasks 33–42

This spec is binding where the plan says otherwise; the plan lines below are void.

1. Task 33 Step 1: the test checks every `crate::` path in code, not only `use` lines; the edge it fails on today, `state::settings` → `autostart`, is an inline path.
2. Task 33 Step 1: the test does not fail on `ui` → `app`: app and ui are one group (root). The theme move stays, unenforced.
3. Task 33: the test carries transitional allowances (`tray` → `app` until Task 34; `state::*` → `state::{io, error, bootstrap}` until Task 36); without them it cannot pass after Task 33.
4. Task 33: the new module is `holidays` and also takes `effective_holiday_days`; the `include_str!` path of the holiday fixture follows.
5. Task 34: `TrayAction` exists already; `TrayEvent` replaces it. The iced `Recipe`, `tray_subscription`'s iced part and the mapping move to `app::subscription`, so `tray` names no iced (the platform crate has no iced dependency).
6. Tasks 35, 36: load/save move to a new module `src/store/` as free functions `store::<name>::load`/`save`, with `state::{io, error, bootstrap, token}`; `Settings::default()` no longer reads the default data folder.
7. Task 36: `app::settings::migrate_data_files` (data-folder copy) moves to `src/store/migrate.rs`.
8. Task 37: `--workspace` also in `release.yml`'s test step and in `.claude/hooks/clippy-feedback.sh` (and its test); without it, members are not tested at release and not linted after an edit.
9. Task 37: no `license` key in `[workspace.package]` unless the owner names the SPDX id; the root has none today.
10. Task 38: core also takes `holidays` and the whole `app::budget_split`; `harvest::models` becomes `models`; `parse_semver` does not go to core (see 14).
11. Task 38: `time::system_now` moves to `app`; core gets `Timestamp::from_system_time`; `LocalDateTime::minus_minutes` becomes `pub`; the holiday fixture moves to `crates/easy_harvest_core/tests/fixtures/`.
12. Task 38 Step 2: the `cargo tree` checks run for the host and the Windows target; core's normal dependencies are serde and jiff (no thiserror while no error type moves in).
13. Task 39: `with_base_url` keeps today's builder signature `with_base_url(self, base_url: &str) -> Self`, made `pub`; `new` keeps `token: &ApiToken` (ADR-0004); the stub uses `std::net::TcpListener`, not `tokio::net`.
14. Task 41: a separate crate `easy_harvest_update` is created (installer, release check, `parse_semver`); the platform crate holds `autostart` and `tray` only. The update crate reads no `env!`; the app passes version and repository URL.
15. Task 40: `StoreError` exists already (ADR-0004); the task moves it and changes no signature. The in-memory credential store goes behind feature `test-support`.
16. Tasks 38–41: `logging` stays in the root package (not in any plan list); each task renames its `file-size-budget.txt` rows.
17. Task 42: after the split `src/harvest/` and `src/state/` are gone from the root; the `mod.rs` renames are `src/app`, `src/ui` and core's `state`.
