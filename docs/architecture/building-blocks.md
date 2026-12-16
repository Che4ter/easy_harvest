> **Status (2026-12-16):** current — building blocks of easy_harvest 1.12.0 under `src/` (arc42 chapter 5).

# Building blocks

```text
main.rs  ->  app (iced daemon: state, Message, update, view, subscription)
               |-> ui          view functions per page and shared widgets
               |-> state       JSON persistence, settings, caches
               |-> harvest     Harvest API client and models
               |-> stats       pure statistics over entries
               |-> unsubmitted pure detection of unsubmitted weeks
               |-> update_installer, tray, autostart
```

| Module | Role |
|---|---|
| `main.rs` | installs the icon, refreshes the Windows autostart path, calls `app::run()` |
| `lib.rs` | declares the modules; `tray` is compiled everywhere except macOS |
| `app` | the iced application. `mod.rs` holds the `EasyHarvest` state, the `Message` enum, theme constants and `run()` (`iced::daemon`). `update.rs` dispatches messages to per-area handlers; one file per area: `entries` (booking, timer), `work_day`, `settings`, `stats`, `vacation`, `billable`, `project_tracking`, `budget_split`, `team` (team view, impersonation), `unsubmitted_warning`, `tasks` (startup and background async tasks, update check), `subscription` (timers, window and tray events), `view` (top-level layout), `tests` |
| `ui` | view functions that build iced widgets from `app` state, one file per page (`day_view`, `stats_view`, `settings_view`, `vacation_view`, `billable_view`, `project_tracking_view`, `team_view`) plus shared helpers in `mod.rs` (layout constants, date and hour formatting) |
| `state` | what is persisted: `bootstrap` (data-directory location), `settings` (settings, public holidays, API token access), `work_day` and `persistence` (work-day records per month), `favorites`, `templates`, `cache` (project assignments with a 24-hour TTL), `project_budgets`, `project_tracking_layout`, `overtime_adjustments`, `team`, and `io` (atomic JSON write, tolerant JSON load) |
| `harvest` | `client.rs` is `HarvestClient`, a thin async wrapper over reqwest for the Harvest v2 API with a `HarvestError` enum; `models.rs` holds the serde types (`TimeEntry`, `User`, `ProjectAssignment`, ...) |
| `stats` | pure functions over `TimeEntry` lists: period, holiday and year-to-date statistics, month and day summaries, week, month and year bounds |
| `unsubmitted` | pure detection of past weeks that still contain unsubmitted time |
| `update_installer` | picks the platform asset from a release, verifies its SHA-256, downloads it, swaps the running executable (`self_replace`) and relaunches |
| `tray` | system tray icon and menu, exposed to iced as a subscription that emits `TrayAction`s |
| `autostart` | per-platform autostart entry and the freedesktop icon install |

## Data directory

Its location comes from `state::bootstrap` (on Windows the OneDrive folder
`EasyHarvest` when OneDrive exists, otherwise the OS data directory). It
contains `settings.json`, `work_days/YYYY-MM.json` and the other JSON stores
listed above, written through `state::io::atomic_write`.

## Tests

Unit tests sit beside the code (`app/tests.rs` is the largest); `tests/harvest_api.rs`
and `tests/routing.rs` are integration tests.
