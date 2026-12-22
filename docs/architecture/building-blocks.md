> **Status (2026-12-17):** current — building blocks of easy_harvest 1.12.0 under `src/` and `crates/` (arc42 chapter 5): codemap per crate (ADR-0006), architecture invariants with their checks.

# Building blocks

```text
easy_harvest (root package: main.rs, lib.rs)
  app        iced daemon: state, Message, update, view, subscription
  ui         view functions per page and shared widgets
  logging    log folder and file subscriber
     |-> easy_harvest_harvest   Harvest API client           -> core
     |-> easy_harvest_store     JSON load/save, token storage -> core
     |-> easy_harvest_platform  tray, autostart              -> core (not on macOS)
     |-> easy_harvest_update    release check, installer
     |-> easy_harvest_core      time, secret, models, holidays, stats, unsubmitted,
                                budget_split, state (pure code and persisted data types)
```

## Codemap

A workspace ([ADR-0006](../decisions/0006-crate-structure.md)): the root package and, under
`crates/`, `easy_harvest_core`, `easy_harvest_harvest`, `easy_harvest_store`,
`easy_harvest_platform` and `easy_harvest_update`. Code names a crate module by its crate path
(`easy_harvest_core::time`, `easy_harvest_store::settings`); the root re-exports none of them.
Every module with submodules is `foo.rs` plus `foo/`.

### Root package `easy_harvest` (`src/`)

| Module | Role | Key types and functions |
|---|---|---|
| `main.rs` | installs the icon, refreshes the Windows autostart path, calls `app::run()` | `main` |
| `lib.rs` | declares `app`, `logging` and `ui` | |
| `app` | the iced application. `app.rs`: state, `Message`, `run()` (`iced::daemon`), `report`; `clock.rs`: `Clock` (system, fixed, or fixed in a zone) and `system_now`; `running_timer.rs`: `RunningSince` and the lookup of a Harvest timer running since an earlier day (shown by `ui::running_notice` on today's day view); `work_day_edit.rs`: the work-day edit mode (`WorkDayEditState`, `EditField`, `apply_edit`), which compares whole minutes and keeps the UTC offset of a day recorded in another time zone; `entry_save.rs`: the create and update requests of the entry form and their results; `booked_hours.rs`: the live hours of a running timer and the pages to reload after a booking; `vacation_booking.rs`: booking a vacation range, all days or none; `budget_form.rs`: the project rows of the budget form; `midnight.rs`: the midnight split, run at startup, on each clock read that moves the date forward (pending while an edit is open on a date it would write) and before a work-day transition. `settings_save.rs`: `save_settings`, the one settings save, and `save_bootstrap`, the data-folder pointer's save, which both write nothing for the session when `settings.json` could not be read at startup (`SettingsWrites`). `work_day_save.rs`: `save_changed_days`, the save of the shown month after a work-day edit or transition: it reads the month file fresh, replaces only the changed days (a day no longer held is removed) and adopts the saved store; a missing or corrupt file gets the in-memory month, an unreadable one nothing, and nothing is saved while the in-memory month itself could not be read when it was loaded. `update.rs` dispatches to one file per area: `entries`, `work_day`, `settings`, `stats`, `vacation`, `billable`, `project_tracking`, `team`, `unsubmitted_warning`, `tasks` (startup and background tasks), `update_check` (the release check: passes the app's version, repository URL and channel to the update crate, re-checks when the setting toggles, drops a result from a channel the setting has left or during an install), `subscription` (timers, window and tray events; maps `TrayEvent` to `Message`), `view`; `tests` | `EasyHarvest`, `Message`, `Page`, `Clock`, `system_now` (the one clock read), `MidnightState`, `UpdateState`, `run` |
| `ui` | view functions from `app` state, one file per page (`day_view`, `stats_view`, `settings_view`, `vacation_view`, `billable_view`, `project_tracking_view`, `team_view`, `update_channel_view`: the settings section for the update channel, `running_notice`: the notice for a Harvest timer running since an earlier day, `day_check`: the entries of the day below a form whose request was not confirmed), shared helpers in `ui.rs`, fonts and palette in `theme` (re-exported from `ui`) | `format_hhmm`, `parse_hours`, `month_abbr` |
| `logging` | log folder, file subscriber, the switch that turns logging off | `log_dir`, `Switchable`, `Gated` |

### `easy_harvest_core` (depends on serde and jiff only)

| Module | Role | Key types and functions |
|---|---|---|
| `time` | the facade over jiff ([ADR-0005](../decisions/0005-time-handling.md)); `time/scan.rs` holds the text scanner of its parsers, `time/zone.rs` the zones and offsets; no clock read (`app::system_now` converts with `Timestamp::from_system_time`) | `Date`, `Time`, `Timestamp`, `LocalDateTime`, `Weekday`, `Duration`, `Zone`, `UtcOffset` |
| `secret` | the API token newtype that redacts itself ([ADR-0004](../decisions/0004-error-handling.md)) | `ApiToken` |
| `models` | serde types of the Harvest v2 API | `TimeEntry`, `User`, `ProjectAssignment` |
| `holidays` | Swiss public holidays (Easter computus), the year carryover and the vacation entitlement | `PublicHoliday`, `swiss_public_holidays`, `YearCarryover`, `effective_holiday_days` |
| `stats` | pure statistics over entries: periods, holidays, year to date, month and day summaries | `PeriodStats`, `HolidayStats`, `YearBalance`, `YearBalanceInput` |
| `unsubmitted` | pure detection of past weeks with unsubmitted time | `UnsubmittedWeek`, `banner_text` |
| `budget_split` | budget hours per project and per person | `ManagedBudget`, `PersonSplit`, `Segment`, `compute_person_split` |
| `state` | persisted data: `settings`, `work_day`, `favorites`, `templates`, `cache` (24-hour TTL), `project_budgets`, `project_tracking_layout`, `overtime_adjustments`, `team`, `midnight_split` (ends an open work day at 24:00 and continues it on each later date up to today; zone and instant are arguments); data and pure methods only (the legacy budget format converts in `LegacyProjectBudgets::into_store`), no file I/O | `Settings` (`new`, `normalized`), `WorkDay` (times with optional UTC offsets; `DayEnd` for a 24:00 end, `Stamp` for a time with its offset), `split_open_day` and `SplitOutcome`, `latest_open_before`, `WorkPhase`, `Favorites`, `Templates`, `ProjectCache`, `ProjectBudgetStore`, `TeamSettings`, `UpdateChannel` (the `update_channel` setting: `Stable` by default, `Test` for beta releases; it is written to `settings.json` only when `Test`) |

### `easy_harvest_harvest` (depends on core)

| Module | Role | Key types and functions |
|---|---|---|
| `client` | async wrapper over reqwest for the Harvest v2 API | `HarvestClient`, `HarvestError` |

### `easy_harvest_store` (depends on core)

| Module | Role | Key types and functions |
|---|---|---|
| `settings`, `favorites`, `templates`, `team`, `overtime_adjustments`, `cache`, `project_budgets`, `project_tracking_layout` | file I/O of each store: `load` and `save` (`settings` also `defaults` and `load_checked`, which says whether the file was found, missing, corrupt or unreadable; `cache` `load_projects`, `save_projects`, `load_user_directory`, `save_user_directory`; `project_budgets::load` also reads the legacy format) | |
| `persistence` | work days per month; guards against saving over a month it could not read | `WorkDayStore` |
| `io`, `error` | atomic write, tolerant load; the store's error | `CorruptFile`, `StoreError` |
| `bootstrap`, `migrate` | data-folder location; copies the data files when the data folder changes | `BootstrapConfig` |
| `token` | API token in the OS keyring | `CredentialStore`, `TokenStoreError`; `token::fake::MemoryStore` behind feature `test-utils` |

### `easy_harvest_platform` (depends on core, except on macOS)

| Module | Role | Key types and functions |
|---|---|---|
| `tray` | system tray icon and menu; compiled everywhere except macOS | `Tray`, `TrayEvent`, `TrayAction`, `TrayError` |
| `autostart` | per-platform autostart entry and the freedesktop icon install | `AutostartError`, `enable`, `disable`, `is_enabled` |

### `easy_harvest_update` (no internal dependency)

| Module | Role | Key types and functions |
|---|---|---|
| `installer` | picks the platform asset of a release, verifies its SHA-256, downloads it, swaps the executable (`swap`: by renaming, the previous version is put back if the new one does not start) and relaunches | `UpdateAssets`, `UpdateError`, `InstallError` |
| `release` | checks GitHub for a newer release on a channel: `Stable` reads `/releases/latest` and never offers a pre-release; `Test` reads the release list and offers the highest `vX.Y.Z` or `vX.Y.Z-beta.N` tag. `Version` orders a beta below its own stable release. The crate reads no `env!`; the app passes its version and repository URL | `Version` (`parse_semver`), `Channel`, `release_url`, `newer_release` |

## Invariants

Each is an absence rule with its check.

| Invariant | Check |
|---|---|
| No module reads the system clock except `app::system_now` | `clippy::disallowed_methods` (`jiff::Timestamp::now`, `jiff::ZonedDateTime::now`, `std::time::SystemTime::now`) |
| No module names `jiff` except `time` | cargo for every crate but core (only core lists jiff); review inside core |
| No thread sleeps, no `block_on` on the runtime | `clippy::disallowed_methods` |
| No reqwest client without timeouts, no TLS verification off | `clippy::disallowed_methods` |
| No persisted-format change | `crates/easy_harvest_store/tests/persisted_format.rs` |
| No API token in `Debug` or `Display` output | `secret` unit tests |
| No non-test file over 800 lines beyond its budget | `tests/file_size.rs` |
| No dependency from a library crate to the root package; core depends on no internal crate; none between harvest, store, platform and update | cargo: a crate names only the crates its `Cargo.toml` lists, and no cycle; core's list by `scripts/check-core-deps.sh`; a new edge in another member's `Cargo.toml` by review (RSDESIGN-02). Inside the root package `app` and `ui` may name each other |
| No runtime, I/O, GUI or OS crate in core's dependencies; no tempfile in its dev-dependencies | `scripts/check-core-deps.sh` (`cargo tree -p easy_harvest_core`, host and Windows target; gate and CI) |
| No file, network, process, environment, thread or clock call in core, except the system time-zone lookup in `Timestamp::to_local` and `Zone::system`, which read `TZ` and the zone database through jiff; core tests call neither (they use `to_local_at_offset`, `Zone::named` and `Zone::utc`) | `clippy::disallowed_methods` with `crates/easy_harvest_core/clippy.toml`, which `scripts/check-disallowed.sh` checks (it repeats the root file; every path resolves); the jiff exception by review |
| No `foo/mod.rs` (except `tests/common/mod.rs`, shared test helpers) | `clippy::mod_module_files` |
| Every member inherits the workspace lints | `cargo::missing_lints_inheritance` under `CARGO_BUILD_WARNINGS=deny` (every clippy step: gate, CI jobs `linux`, `windows` and `macos`) |

## Data directory

Its location comes from `easy_harvest_store::bootstrap` (on Windows the OneDrive folder
`EasyHarvest` when OneDrive exists, otherwise the OS data directory). It
contains `settings.json`, `work_days/YYYY-MM.json` and the other JSON stores
listed above, written through `easy_harvest_store::io::atomic_write`.

## Tests

Unit tests sit beside the code (`src/app/tests.rs` is the largest); `src/app/harvest_stub.rs`
is their local stand-in for Harvest, which records the requests a handler sends.
`crates/easy_harvest_store/tests/persisted_format.rs` holds the persisted files byte for byte;
`crates/easy_harvest_harvest/tests/stub_server.rs` runs the client against a local stub server;
`crates/easy_harvest_update/tests/no_env.rs` checks that the update crate reads no `env!`;
`crates/easy_harvest_update/tests/channel_selection.rs` runs `newer_release` against a local server for both channels;
`tests/prune_prereleases.rs` and `tests/apply_release_version.rs` run `scripts/prune-prereleases.sh` (which betas a stable release deletes) and `scripts/apply-release-version.sh` (the release tag becomes the built version);
`tests/harvest_api.rs` runs against the live API (ignored by default);
`tests/harvest_user_agent.rs` checks that the Harvest client sends the app version;
`tests/workflows.rs`, `tests/expect_budget.rs` and
`tests/file_size.rs` check the source tree, the workflows and the budgets.
