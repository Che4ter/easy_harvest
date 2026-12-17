> **Status (2026-12-17):** current — building blocks of easy_harvest 1.12.0 under `src/` and `crates/` (arc42 chapter 5): codemap, target crates of ADR-0006, architecture invariants with their checks.

# Building blocks

```text
main.rs  ->  app (iced daemon: state, Message, update, view, subscription)
               |-> ui          view functions per page and shared widgets
               |-> state       persisted data (types and pure methods, no file I/O)
               |-> store       JSON load/save, atomic write, data folder, token storage
               |-> harvest     Harvest API client and models
               |-> stats, unsubmitted, time, secret    pure code
               |-> update_installer, tray, autostart, logging
```

## Codemap

A workspace: the root package and, under `crates/`, `easy_harvest_core`,
`easy_harvest_harvest`, `easy_harvest_store`, `easy_harvest_platform` and
`easy_harvest_update`. The modules marked "(moved)" live in `crates/<crate>/src/` and keep
their old paths through `pub use` shims in the root (`harvest::models` is core's
`models`, `app::budget_split` core's `budget_split`, `update_installer` update's
`installer`). The last column is the crate each module moves to under
[ADR-0006](../decisions/0006-crate-structure.md) (the move is described in the
[crate-split spec](../superpowers/specs/2026-12-17-crate-split-design.md)).

| Module | Role | Key types and functions | Target crate |
|---|---|---|---|
| `main.rs` | installs the icon, refreshes the Windows autostart path, calls `app::run()` | `main` | root |
| `lib.rs` | declares the modules and the shims; `tray` is compiled everywhere except macOS (in the platform crate too) | | root |
| `app` | the iced application. `mod.rs`: state, `Message`, `run()` (`iced::daemon`), `Clock`, `report`. `update.rs` dispatches to one file per area: `entries`, `work_day`, `settings`, `stats`, `vacation`, `billable`, `project_tracking`, `budget_split`, `team`, `unsubmitted_warning`, `tasks` (startup and background tasks; passes the app's version and repository URL to the update crate), `subscription` (timers, window and tray events), `view`; `tests` | `EasyHarvest`, `Message`, `Page`, `Clock`, `system_now` (the one clock read), `UpdateState`, `run` | root; `budget_split` (`ManagedBudget`, `PersonSplit`, `Segment`) core (moved); the update check update (moved, `release`) |
| `ui` | view functions from `app` state, one file per page (`day_view`, `stats_view`, `settings_view`, `vacation_view`, `billable_view`, `project_tracking_view`, `team_view`), shared helpers in `mod.rs`, fonts and palette in `theme` (re-exported from `ui`) | `format_hhmm`, `parse_hours`, `month_abbr` | root |
| `state` | persisted data: `settings`, `work_day`, `favorites`, `templates`, `cache` (24-hour TTL), `project_budgets`, `project_tracking_layout`, `overtime_adjustments`, `team`; data and pure methods only (the legacy budget format converts in `LegacyProjectBudgets::into_store`), no file I/O | `Settings` (`new`, `normalized`), `WorkDay`, `WorkPhase`, `Favorites`, `Templates`, `ProjectCache`, `ProjectBudgetStore`, `TeamSettings` | core (moved) |
| `store` | file I/O: `settings` (`load`, `save`, `defaults`), `favorites`, `templates`, `team`, `overtime_adjustments` (each `load`, `save`), `cache` (`load_projects`, `save_projects`, `load_user_directory`, `save_user_directory`), `project_budgets` (`load` also reads the legacy format), `project_tracking_layout`, `migrate` (copies the data files when the data folder changes), `persistence` (work days per month), `io` (atomic write, tolerant load), `error`, `bootstrap` (data-folder location), `token` (API token in the OS keyring) | `WorkDayStore`, `StoreError`, `CorruptFile`, `BootstrapConfig`, `CredentialStore`, `TokenStoreError`; `token::fake::MemoryStore` behind feature `test-utils` | store (moved); `WorkDayStore` moved whole (it guards against saving over a month it could not read) |
| `harvest` | `client.rs`: async wrapper over reqwest for the Harvest v2 API; `models.rs`: serde types | `HarvestClient`, `HarvestError`, `TimeEntry`, `User`, `ProjectAssignment` | client harvest (moved); models core (moved) |
| `stats` | pure statistics over entries: periods, holidays, year to date, month and day summaries | `PeriodStats`, `HolidayStats`, `YearBalance`, `YearBalanceInput` | core (moved) |
| `holidays` | Swiss public holidays (Easter computus), the year carryover and the vacation entitlement | `PublicHoliday`, `swiss_public_holidays`, `YearCarryover`, `effective_holiday_days` | core (moved) |
| `unsubmitted` | pure detection of past weeks with unsubmitted time | `UnsubmittedWeek`, `banner_text` | core (moved) |
| `time` | the facade over jiff ([ADR-0005](../decisions/0005-time-handling.md)); `time/scan.rs` holds the text scanner of its parsers; no clock read (`app::system_now` converts with `Timestamp::from_system_time`) | `Date`, `Time`, `Timestamp`, `LocalDateTime`, `Weekday`, `Duration` | core (moved) |
| `secret` | the API token newtype that redacts itself ([ADR-0004](../decisions/0004-error-handling.md)) | `ApiToken` | core (moved) |
| `logging` | log folder, file subscriber, the switch that turns logging off | `log_dir`, `Switchable`, `Gated` | root |
| `update_installer` | picks the platform asset of a release, verifies its SHA-256, downloads it, swaps the executable (`self_replace`) and relaunches; beside it in the update crate, `release` checks GitHub for a newer stable release (`parse_semver`). The crate reads no `env!`: the app passes its version and repository URL | `UpdateAssets`, `UpdateError`, `InstallError`, `release::latest_release_url`, `release::newer_release` | update (moved, as `installer`) |
| `tray` | system tray icon and menu | `Tray`, `TrayEvent`, `TrayAction`, `TrayError` | platform (moved); the iced subscription that maps `TrayEvent` to `Message` lives in `app::subscription` |
| `autostart` | per-platform autostart entry and the freedesktop icon install | `AutostartError`, `enable`, `disable`, `is_enabled` | platform (moved) |

## Invariants

Each is an absence rule with its check. "Planned" names the plan 2 task that
adds the check; until then the rule is a review question.

| Invariant | Check |
|---|---|
| No module reads the system clock except `app::system_now` | `clippy::disallowed_methods` (`jiff::Timestamp::now`, `jiff::ZonedDateTime::now`, `std::time::SystemTime::now`) |
| No module names `jiff` except `time` | review; after the split cargo for every crate but core (only core lists jiff) |
| No thread sleeps, no `block_on` on the runtime | `clippy::disallowed_methods` |
| No reqwest client without timeouts, no TLS verification off | `clippy::disallowed_methods` |
| No persisted-format change | `crates/easy_harvest_store/tests/persisted_format.rs` |
| No API token in `Debug` or `Display` output | `secret` unit tests |
| No non-test file over 800 lines beyond its budget | `tests/file_size.rs` |
| No dependency from a pure or infrastructure module to `app` or `ui`; core names no other group; none between harvest, store, platform and update | planned: `tests/layering.rs` (Task 33), then cargo (Task 42) |
| No runtime, I/O, GUI or OS crate in core's dependencies; no tempfile in its dev-dependencies | `scripts/check-core-deps.sh` (`cargo tree -p easy_harvest_core`, host and Windows target; gate and CI) |
| No file, network, process, environment, thread or clock call in core, except the system time-zone lookup in `Timestamp::to_local`, which reads `TZ` and the zone database through jiff; core tests do not call `to_local` (they use `to_local_at_offset`) | `clippy::disallowed_methods` with `crates/easy_harvest_core/clippy.toml`, which `scripts/check-disallowed.sh` checks (it repeats the root file; every path resolves); the jiff exception by review |
| No `foo/mod.rs` | planned: `clippy::mod_module_files` (Task 42) |

## Data directory

Its location comes from `store::bootstrap` (on Windows the OneDrive folder
`EasyHarvest` when OneDrive exists, otherwise the OS data directory). It
contains `settings.json`, `work_days/YYYY-MM.json` and the other JSON stores
listed above, written through `store::io::atomic_write`.

## Tests

Unit tests sit beside the code (`app/tests.rs` is the largest).
`crates/easy_harvest_store/tests/persisted_format.rs` holds the persisted files byte for byte;
`tests/harvest_api.rs` runs against the live API (ignored by default);
`tests/routing.rs`, `tests/workflows.rs`, `tests/expect_budget.rs` and
`tests/file_size.rs` check the source tree, the workflows and the budgets.
