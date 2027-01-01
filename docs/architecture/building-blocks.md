> **Status (2026-12-26):** current — building blocks of easy_harvest under `src/` and `crates/` (arc42 chapter 5): codemap per crate (ADR-0006), architecture invariants with their checks.

# Building blocks

```text
easy_harvest (root package: main.rs, lib.rs)
  app        iced daemon: state, Message, update, view, subscription
  ui         view functions per page and shared widgets
  logging    log folder and file subscriber
     |-> easy_harvest_harvest   Harvest API client           -> core, http
     |-> easy_harvest_store     JSON load/save, token storage -> core
     |-> easy_harvest_platform  tray, autostart              -> core
     |-> easy_harvest_update    release check, installer     -> http
     |-> easy_harvest_http      what the requests to Harvest and GitHub share
     |-> easy_harvest_core      time, secret, models, holidays, pensum, booked, carryover, stats,
                                unsubmitted, budget_split, typed, show, state (pure code and
                                persisted data types)
```

## Codemap

A workspace ([ADR-0006](../decisions/0006-crate-structure.md)): the root package and, under
`crates/`, `easy_harvest_core`, `easy_harvest_http`, `easy_harvest_harvest`, `easy_harvest_store`,
`easy_harvest_platform` and `easy_harvest_update`. Code names a crate module by its crate path
(`easy_harvest_core::time`, `easy_harvest_store::settings`); the root re-exports none of them.
Every module with submodules is `foo.rs` plus `foo/`.

### Root package `easy_harvest` (`src/`)

| Module | Role | Key types and functions |
|---|---|---|
| `main.rs` | claims to be the only running copy, calls `app::run()` | `main` |
| `lib.rs` | declares `app`, `instance`, `logging` and `ui`, all private, and exports the names that `main.rs` and `tests/` use | |
| `instance` | one running copy per user and computer: an operating-system lock on `instance.lock` beside the log folder, released with the process; a start waits 8 s for it, longer than an update watches the new version. Without the lock the app starts all the same and logs the reason | `claim`, `Instance` |
| `app` | the iced application; `app.rs` holds the state, `run()` (`iced::daemon`), the files below it are in the next table | `EasyHarvest`, `Message`, `Page`, `UpdateState`, `run` |
| `ui` | view functions from `app` state or, for the Overtime page and the adjustments, from the values they show, one file per page (`day_view` with its parts in `day_view/`, `stats_view`, `settings_view`, `vacation_view`, `billable_view`, `project_tracking_view`, `bookings_view`, `team_view`, `update_channel_view`: the settings section for the update channel, or the note that IT manages updates, `data_folder_view`: the one for the data folder, `connect_view`: the way to the token and its field, for the setup and the settings, `setup_view`: the pages of the setup, `start_view`: its last two, since when to count and the check with the balance, `pensum_view`: the pensum list with its form in the settings and on the member card, the notice about facts that cannot be used and what to look at after a change, `member_card_view`: the card of a team member in the settings, `adjustment_view`: the manual overtime adjustments with their form, on the Overtime page and on that card, `templates_view`: the card of the entry templates in the settings, `carryover_view`: the user's carryover card with its form, `schema_view`: the page about a data folder this version must not write in, `extra_vacation_view`: the extra vacation days on the vacation page and on the member card, `running_notice`: the notice for a Harvest timer running since an earlier day, `delete_question`: the question before an entry is deleted and the button that asks it, "Cancel" in the place of that button, `search_field`: the field that filters a list, with its cross, `project_picker`: the list to choose projects from and the chosen ones, in the budget form and on the Bookings page, `day_check`: the entries of the day below a form whose request was not confirmed), what the pages are made of in `kit`: `kit/words.rs` the lines of text, `kit/controls.rs` the buttons and fields, `kit/bars.rs` the bars, `kit/surfaces.rs` the page, its cards and rows, `amount`: the colour of an amount that can be negative, fonts, palette and sizes in `theme`. How figures and month names are written is `easy_harvest_core::show` | |
| `logging` | log folder, file subscriber, the switch that turns logging off, and why there is no log (`Logging::problem`, shown in the settings) | `log_dir`, `Logging`, `Switchable`, `Gated` |

#### Modules of `app` (`src/app/`)

| Module | Role | Key types and functions |
|---|---|---|
| `clock.rs` | the clock: the system's, in tests a fixed one. Linux without `TZ` and `/etc/localtime` is in UTC; a zone that is set and cannot be read is unknown | `Clock`, `system_now` (the one clock read) |
| `report.rs` | turns an error into the text for the user and the line for the log. The text of a failed request names no address and no user; the log also gets the causes, and the address without its query | `report`, `full_text` |
| `startup.rs` | reads every store before the first frame and collects the banner of their problems | |
| `stores.rs` | the one way a store changes: on a copy, which is saved and only then takes the place of the one in memory; and the reload of all stores | `change_store`, `save_store` |
| `settings_save.rs` | the one settings save: `change_settings` for what the user changes, on a copy as in `change_store`, `save_settings` for what the app has set in memory. It writes nothing for the session when `settings.json` could not be read at startup. Also takes over what another computer wrote there, without a write | `change_settings`, `save_settings`, `take_over_settings`, `SettingsWrites` |
| `data_folder.rs` | the change of the data folder in the settings, and on the first page after a log out. A folder that holds data is taken over, any other gets a verified copy, nothing is overwritten and the pointer is written last. Every store of the new folder, `employment.json` last, is read before anything is saved there. A folder with data but no settings is not used, as in the setup | |
| `setup.rs` | the setup of a new computer: its pages, what is let through while it is open, and its end. `setup/gate.rs` says for every message whether it counts meanwhile, `setup/look.rs` reads what is in the data folder without writing there; `setup/folder.rs` is the page with the folder and takes over what another computer has set up; `setup/work.rs` is the page with the usual values, `setup/start.rs` the one that asks since when to count, `setup/preview.rs` the balance on the last page, `setup/finish.rs` the last look and the save, and `setup/question.rs` the way of existing users to the last two pages: the bar about a missing start day and "Count from". See [Setup](runtime.md#setup) | `SetupStep`, `is_setup_open`, `look_into_folder`, `start_with_folder` |
| `connect.rs` | connects with a token in the setup and the settings: finds the account, asks when there are several or when it cannot be found, tries the token, reads whose projects are in the cache, and saves both. A changed field, or leaving the page, makes an answer on its way void | `ConnectForm`, `ConnectMsg`, `Hosts`, `ask_for_account` |
| `account.rs` | the client for the stored token, with the reason in the notice when it cannot be built; log out and the change to another account or person: forgets what the account could see, in memory and in `cache/`, stops its requests or ignores their answers. What the user entered stays. A change in Harvest that fails afterwards is still told. Also tells the account in use from the one in the common settings, which another computer may have changed | `set_up_client`, `forget_account`, `account_id_in_use` |
| `account/requests.rs` | what is read from Harvest: one request of each kind at a time, the one place that ends it, and whether a page is loading | `AccountRequest`, `for_account`, `for_user`, `on_answer`, `is_loading` |
| `update.rs` | dispatches each message to the file of its area; page changes, the tray and the self-update | `update`, `dispatch_page_load` |
| `leaving.rs` | quitting and installing an update wait for a change of several requests in Harvest: 60 seconds after its last step, at most 5 minutes | `quit`, `before_leaving`, `leave_when_done` |
| `managed_budgets.rs` | loads the hour budgets of the managed projects for the Projects page, which says "none" only after a load that succeeded | `ManagedLoad`, `start_managed_budgets_load` |
| `read_only.rs` | which messages are held back while the pages show a member of the team; asked once, before the dispatch | `is_from_user` |
| `entries.rs`, `work_day.rs`, `settings.rs`, `stats.rs`, `vacation.rs`, `billable.rs`, `project_tracking.rs`, `team.rs`, `unsubmitted_warning.rs` | one area each: its messages and handlers | |
| `adjustments.rs` | the manual overtime adjustments of the user, on the Overtime page, and of the members, on their cards: one form for each person, one message and one handler. The two differ in the year and the file | `AdjustmentMsg`, `OvertimeAdjustmentForm`, `AdjustmentList` (what a view needs of them), `change_adjusted_year` |
| `project_search.rs` | the search on the Projects page: which cards are listed while something is in its field | `listed_cards` |
| `bookings.rs` | the Bookings page: its choice, its loads and what the filters leave | `BookingsPageState`, `Period`, `BookingsMsg` |
| `bookings/people.rs` | whose bookings the page lists: the user's own at first, the choice, and the sentence when it hides everything | `Whose`, `PersonChoice` |
| `bookings/access.rs` | which of the chosen projects Harvest may not show whole, and the note about it | `access_notes` |
| `load.rs` | whether the data of a page is not there, on its way or there; made for each drawing and stored nowhere | `Load` |
| `project_choice.rs` | the projects a user can choose, for the budget form and the Bookings page | `offered_projects` |
| `budget_form.rs` | the form of a manual budget, its check and its project rows | `BudgetForm` |
| `budget_preview.rs` | what an entry does to the budgets: the preview in its form, and the figures after an own change | `budget_preview`, `BudgetPreview` |
| `tasks.rs` | startup and background tasks; every request for time entries names a user | `own_requests` |
| `update_check.rs` | the release check: passes the app's version, repository URL and channel to the update crate at the start, once a day (an hour after a check that failed) and when the channel of the settings changes; what each result does to the offer; nothing is asked while the file `updates-off` lies beside the program | `UpdateState`, `UpdateCheck`, `UpdateSchedule` |
| `subscription.rs` | timers, window and tray events | maps `TrayEvent` to `Message` |
| `view.rs` | the window: the navigation, which takes a second line when the window is too narrow for one, and the banners around the open page, and the theme and font of the window. The one file of `app` that names `ui` | |
| `assignments.rs` | the project assignments, from the cache or from Harvest. A cached list of another user or account, or one that does not say whose it is, is ignored | |
| `entry_save.rs` | the create and update requests of the entry form and their results | |
| `running_timer.rs` | a Harvest timer running since an earlier day (shown by `ui::running_notice` on today's day view) | `RunningSince` |
| `banner.rs` | the red banner: each line has a topic, by which it is told, replaced and removed, never by its words; and which lines the user has closed | `Notices`, `Topic`, `note_outcome`, `note_repeated` |
| `booked_hours.rs` | the live hours of a running timer, the deletions and timers Harvest has not answered yet, the answers that come while a member is shown, and the pages to reload after a booking | `take_own_answer` |
| `vacation_task.rs` | which tasks count as vacation: the list to choose from in the settings, the search in it, and the way there from the vacation page | `vacation_task_matches`, `open_settings_at` |
| `web_address.rs` | the web address of Harvest the user types in the settings: checked before it is saved | `on_settings_save_web_address`, `NoHarvestAddress` |
| `deletion.rs` | a deletion in a file of the data folder goes through only while the entry is as it was when its question was asked: another computer may have given its id, date or year to something else | `delete_as_asked` |
| `vacation_booking.rs` | booking a vacation range, all days or none | `days_to_book` |
| `work_day_edit.rs` | the work-day edit mode; it compares whole minutes and keeps the UTC offset of a day recorded in another time zone | `WorkDayEditState`, `EditField`, `apply_edit` |
| `work_day_save.rs` | the change of one work day. The month file is read fresh, the change is applied to what it holds, and the view changes only after the save. A transition that no longer fits a day another computer changed, and an edit of such a day, save nothing and show that day | |
| `off_thread.rs` | the credential store and the copy of the data folder off the thread of the window; other messages wait for it | `OffThread`, `off_thread`, `WorkDone` |
| `midnight.rs` | the midnight split: at startup, on each clock read that moves the date forward (pending while an edit is open on a date it would write) and before a work-day transition. After a split it looks on each tick whether the sync brought a real end for the split day, keeps it and removes the unchanged continuation | `MidnightState`, `recheck_split` |
| `person.rs` | whose data is shown or calculated, which tasks count as their vacation (a member without own ones has those of the lead), and the facts a year is calculated from | `Person`, `work_hours`, `vacation_tasks`, `year_starts_of`, `year_of` |
| `profile.rs` | the profile fields as text and back, and what of them goes into the facts and into the settings; the pensum of somebody with an entry is changed in its list | |
| `late_booking.rs` | an own booking of a past year has it read again; the banner line about a change that a figure taken over from an older version does not count | `follow_own_booking`, `note_not_counted`, `note_shared_not_counted` |
| `carryover.rs` | the list of what each year starts with, deleting a figure, "Recalculate All" and the first work day of a member | `carryover_rows`, `CarryoverRow` |
| `carryover_form.rs` | the carryover the user types: checks the fields, asks before it replaces a figure and saves it as a typed figure | `BroughtAlong`, `save_typed_carryover`, `parse_overtime`, `parse_vacation_days` |
| `empty_years.rs` | says that hours are missing in years without bookings, on the overtime page and the carryover cards; the years are found by `empty_years` in core | `empty_years_of`, `empty_years_text` |
| `pensum.rs` | the facts in the app: the one way to change and save them, new facts in place of unusable ones, the entry of a new and of a removed member | `save_facts`, `change_facts`, `facts_of`, `PensumMsg` |
| `pensum/facts.rs` | the facts in memory, and why there may be none to use | `PensumState`, `FactsProblem` |
| `pensum/import.rs` | who has no entry gets one from the fields of older versions | `import_missing`, `bring_facts_up_to_date` |
| `pensum/other_computers.rs` | what other computers wrote into the files with facts, taken over while the app runs | `follow_other_computers` |
| `pensum/form.rs` | the pensum as a list and the form that changes it: the text and mark of each row, what is wrong with an input, the text that names each period a save or a deletion changes. One form is open at a time and it closes when the page is left | `pensum_rows`, `pensum_effect`, `PensumFormError` |
| `pensum/extra_vacation.rs` | the form for extra vacation days of the user and the members, what is wrong with an input, saving and deleting an entry | `ExtraVacationMsg`, `ExtraVacationForm` |
| `pensum_follow_up.rs` | after a saved pensum change the vacation that is still booked with the old hours, and the adjustments and typed carryovers to check | `start_follow_up` |
| `pensum_follow_up/listed.rs` | the groups, lines and buttons of that list | `Group` |
| `pensum_follow_up/correction.rs` | the correction of those bookings in Harvest (own bookings only, by group) and the known part of a day of each | `CorrectionStep`, `BookedPart` |
| `past_years.rs` | the bookings of past years in memory, and which request has failed | `PastYears`, `PastYearsMsg` |
| `past_years/loading.rs` | which past years are asked for, when, and what comes of it | `load_missing_years`, `read_past_years_again` |
| `schema.rs` | the page of an app that must not write in its data folder, and what leads there; `schema/gate.rs` says for every message whether it counts there, `schema/typed.rs` asks about a damaged number where a folder is only typed | `FolderProblem`, `SchemaState`, `begin_folder` |
| `older_version.rs` | a version before 1.14 that still saves in the data folder, and the banner line about it | `follow_older_version` |
| `conflict_copies.rs` | the banner line about copies that a sync program has put into the data folder, and which of them the user has closed | `follow_conflict_copies` |
| `team/directory.rs` | the list of the company's users for the search in the settings. It is loaded for an administrator in team lead mode once the settings are open, holds number, name and e-mail address of the active users, and stays in memory; switching the mode off and logging out forget it | `DirectoryUser`, `follow_directory` |
| `team/removed.rs` | whether a member is still in the team file, and what follows when another computer removed them | `is_still_in_team`, `take_over_team` |

### `easy_harvest_core` (depends on serde and jiff only)

| Module | Role | Key types and functions |
|---|---|---|
| `time` | the facade over jiff ([ADR-0005](../decisions/0005-time-handling.md)); `time/scan.rs` holds the text scanner of its parsers, `time/zone.rs` the zones and offsets; no clock read (`app::system_now` converts with `Timestamp::from_system_time`) | `Date`, `Time`, `Timestamp`, `LocalDateTime`, `Weekday`, `Duration`, `Zone`, `UtcOffset` |
| `secret` | the API token newtype that redacts itself ([ADR-0004](../decisions/0004-error-handling.md)) | `ApiToken` |
| `models` | serde types of the Harvest v2 API | `TimeEntry`, `User`, `ProjectAssignment` |
| `holidays` | Swiss public holidays (Easter computus), the year carryover as older versions store it and the vacation entitlement | `PublicHoliday`, `swiss_public_holidays`, `YearCarryover`, `effective_holiday_days` |
| `pensum` | the pensum with its dated changes, the hours it gives per date and the periods in which two of them differ (`changed_periods`), and the vacation still booked with earlier hours (`stale_bookings`) | `Percentage`, `Pensum`, `ChangedPeriod`, `WorkHours`, `StaleBooking`, `CorrectHours` |
| `booked` | what somebody booked, as hours by day and task, without names and notes; an entry that comes twice counts once | `BookedHours` |
| `carryover` | what each year starts with, from the facts and the bookings; `carryover/empty_years.rs` the years without bookings. A `YearStart` cannot be written to a file | `year_starts`, `Facts`, `YearStarts`, `YearStart`, `Origin`, `empty_years` |
| `stats` | pure statistics over booked hours: periods, holidays, year to date and its months; `stats/overview.rs` holds what the app asks for, a year up to a date | `PeriodStats`, `HolidayStats`, `YearBalance`, `YearBalanceInput`, `YearOverview`, `year_overview` |
| `unsubmitted` | pure detection of past weeks with unsubmitted time | `UnsubmittedWeek`, `banner_text` |
| `budget_split` | budget hours per project and per person | `ManagedBudget`, `PersonSplit`, `Segment`, `compute_person_split` |
| `bookings` | the bookings of projects as a list: by day, filtered, with the sums | `Booking`, `Filter`, `Listing` |
| `typed` | what somebody types into a form: numbers, also as Word and Excel write them, hours as `H:MM` or a number, and days with a year of four digits; each form keeps its own limits. Files and Harvest are not read with it | `number`, `hours`, `day`, `day_or_iso` |
| `show` | how figures and months are written, one function per form: hours as `5:30` or as a decimal amount with one or two decimals, with or without a sign (half a unit of the last decimal counts as 0), percentages, month names | `h_mm`, `minutes`, `signed`, `unsigned`, `percent`, `Decimals`, `month_name`, `month_abbr` |
| `search` | the search in a list: every word must occur, whatever its case and accents | `Search`, `SearchText` |
| `state` | persisted data: `settings`, `work_day`, `favorites`, `templates`, `cache` (24-hour TTL; names the account and the user), `project_budgets`, `project_tracking_layout`, `overtime_adjustments`, `team`, `employment` (the facts of the user and each team member, with every change to them as a method; `employment/import.rs` alone names the fields of older versions), `extra_vacation` (the list of these days by year), `midnight_split` (ends an open work day at 24:00 and continues it on each later date up to today; zone and instant are arguments), `later_fields` (what a later version added to a work day or a break, kept through a save); data and pure methods only, no file I/O | `Settings` (`new`, `normalized`), `WorkDay` (times with optional UTC offsets; `DayEnd` for a 24:00 end, `Stamp` for a time with its offset), `split_open_day` and `SplitOutcome`, `latest_open_before`, `WorkPhase`, `Favorites`, `Templates`, `ProjectCache`, `ProjectBudgetStore`, `TeamSettings`, `UpdateChannel` (the `update_channel` setting: `Stable` by default, `Test` for beta releases; it is written to `settings.json` only when `Test`) |

### `easy_harvest_http` (no internal dependency)

| Module | Role | Key types and functions |
|---|---|---|
| `lib.rs` | what the requests to Harvest and to GitHub have in common: the limits of a client (time, HTTPS only), what the user is told when no answer comes (an untrusted certificate has its own text), and whether anything was sent, and the one way to read an answer up to a limit. When no connection comes about, a new client reads the proxy settings again and the request is tried once more; a request that was sent is never repeated | `HttpClient`, `client_builder`, `no_answer_text`, `without_query`, `nothing_was_sent`, `read_up_to` |

### `easy_harvest_harvest` (depends on core and http)

| Module | Role | Key types and functions |
|---|---|---|
| `client` | async wrapper over reqwest for the Harvest v2 API. As in the update crate, the proxy is the one in `HTTPS_PROXY` or, on Windows and macOS, the one in the system settings; a proxy script (PAC, WPAD) is not read | `HarvestClient`, `HarvestError` |
| `accounts` | asks `id.getharvest.com` for the Harvest accounts of a token, with the same limits, second try and refused redirects as `client`; the name and e-mail address in the answer are not read | `AccountsClient`, `TokenAccounts`, `HarvestAccount` |

### `easy_harvest_store` (depends on core)

| Module | Role | Key types and functions |
|---|---|---|
| `stored` | the file names of the stores that are a whole file each (favorites, templates, team settings, overtime adjustments, project budgets, the layout of the Projects page); they are loaded with `Tracked::load`, which returns the store and what was wrong with the file | `Stored` |
| `settings`, `cache`, `employment` | the file I/O that is more than that: `load` returns a `Tracked` store and what was wrong with the file (`settings` also `defaults`, `load_checked`, which says whether the file was found, missing, corrupt or unreadable, `save_changes` and `take_over`; `cache` `load_projects`, `save_projects`; `employment::load` says whether the file was found, missing or unusable, `back_up` keeps a copy for "Set up anew") | |
| `schema` | `schema.json`: which format the files of the folder have. Every write into the folder looks at it right before | `FolderSchema`, `read`, `raise`, `replace_damaged`, `write_file` |
| `persistence` | work days per month; guards against saving over a month it could not read | `WorkDayStore` |
| `tracked`, `merge` | the one save of every JSON store: it reads the file again and applies only what changed here since it was last read or written, a three-way merge on JSON that keeps fields this version does not know. It writes nothing when the file cannot be read, when it was there and is missing for less than a minute (`file_mark`), when a damaged file could not be backed up, or when the data folder is missing. `take_over` only reads: what another computer wrote joins the store in memory. A figure of `employment.json` is one value in the merge | `Tracked`, `Stored`, `Seen`, `NotTakenOver` |
| `io`, `error` | atomic write (own temporary name per save, on Windows up to 0.2 s of retries while the target is locked), files 0600 and folders 0700 on Unix, up to five backups of a damaged file, tolerant load; the store's error | `CorruptFile`, `LoadProblem`, `StoreError` |
| `rights` | Unix: at the start, takes the rights of other users from files and folders an older version made; a chosen data folder that holds other things keeps its own | `restrict_app_dir`, `restrict_data_dir` |
| `conflict_copies` | finds copies of the app's files that a sync program has made, by their names, and says which folder could not be listed; opens and changes none | `find`, `Found` |
| `leftovers` | removes temporary files older than a day at startup, and the list of company users that versions before 1.14 write to `cache/company_users.json`: at startup, after a change of the data folder and when logging out | `remove_stale_temp_files`, `remove_company_users` |
| `bootstrap`, `migrate`, `files` | data-folder location; whether a folder holds data, and the copy of the data files into one that does not, with the conflict copies beside them; the one list of the data files and the rule for the name of a copy | `BootstrapConfig`, `holds_data`, `was_used`, `is_used_otherwise`, `create_writable`, `Copied` |
| `token` | API token in the OS keyring; takes over and deletes the plaintext file `harvest_token` of an older version | `CredentialStore`, `TokenStoreError`; `token::fake::MemoryStore` behind feature `test-util` |

### `easy_harvest_platform` (depends on core)

| Module | Role | Key types and functions |
|---|---|---|
| `tray` | system tray icon and menu, its end, and on Wayland whether the desktop shows tray icons. macOS has none (`EXISTS`, `tray/none.rs`). The watch for the desktop is tested against a D-Bus server in the test (`tray/icon/host_tests.rs`); that it runs on Wayland only is checked by hand | `Tray`, `EXISTS`, `TrayEvent`, `TrayAction`, `TrayError` |
| `autostart` | per-platform autostart entry, refused when the program file is gone, and the freedesktop icon install | `AutostartError`, `enable`, `disable`, `is_enabled` |

### `easy_harvest_update` (depends on http)

| Module | Role | Key types and functions |
|---|---|---|
| `installation` | where the running copy is installed: whether the file `updates-off` switches updates off, and whether the copy can replace itself | `Installation`, `UPDATES_OFF` |
| `installer` | picks the platform asset of a release, verifies its SHA-256, downloads it, swaps the executable (`swap`: by renaming, the previous version is put back if the new one does not start) and relaunches | `UpdateAssets`, `UpdateError`, `InstallError` |
| `release` | checks GitHub for a newer release on a channel: `Stable` reads `/releases/latest` and never offers a pre-release; `Test` reads the release list and offers the highest `vX.Y.Z` or `vX.Y.Z-beta.N` tag. `Version` orders a beta below its own stable release. The crate reads no `env!`; the app passes its version and repository URL | `Version` (`parse_semver`), `Channel`, `release_url`, `newer_release`, `is_stable_version` |

## How hours are shown

Each place keeps one form, and the two forms are on purpose: the figures can be compared directly
with a report outside of the app, which shows both. No change gives a place another form, another
rounding, another number of decimals or another unit.
A calculated amount of hours or days in the decimal form has two decimals. The sentences of the
setup and whole numbers somebody typed show as many as they need.

| Form | Places |
|---|---|
| `5:30` | the Day page (worked, booked, to book, Fill, the entries, the budget preview), Bookings, Projects, the hours per day and week on the Settings page |
| `5.5` | Overtime, Vacation, the team page, carryovers and adjustments, the pensum list and its form, the holidays, the setup, the lines of bookings with old hours, the banner about unsubmitted weeks |
| both | Billable |
| as typed | the default hours of a template in its list |

`src/app/view/tests/hour_places.rs` holds every figure of each page, `hour_forms.rs` beside it what each field for hours takes.

## Invariants

Each is an absence rule with its check.

| Invariant | Check |
|---|---|
| No module reads the system clock except `app::system_now` | `clippy::disallowed_methods` (`jiff::Timestamp::now`, `jiff::ZonedDateTime::now`, `std::time::SystemTime::now`) |
| No module names `jiff` except `time` | cargo for every crate but core (only core lists jiff); review inside core |
| No thread sleeps, no `block_on` on the runtime | `clippy::disallowed_methods` |
| No reqwest client without timeouts, no TLS verification off | `clippy::disallowed_methods` |
| No balance is stored: a `YearStart` cannot be written to a file | doc test that must not compile, in `easy_harvest_core::carryover` |
| Only the import reads the fields of older versions | `tests/structure`, `old-fields` |
| Nothing is written into the data folder without a look at its number | `tests/structure`, `unchecked-writes` |
| No persisted-format change | `crates/easy_harvest_store/tests/persisted_format.rs` |
| No API token in `Debug` or `Display` output | `secret` unit tests |
| The structure does not get worse unseen: 19 counts, from the fields of the root state to files over 800 lines, equal their line in `structure-budget.txt`; a line rises only with its reason behind it | `tests/structure` (count now and target; prints two more counts that are no limits), `scripts/check-budgets.sh` (gate and CI job `linux`, against `main`; whether the reason is good: review) |
| No shadow in the user interface: without a graphics card iced draws it again over the whole card with every partial redraw, so cards turn black | `tests/software_renderer.rs` |
| No dependency from a library crate to the root package; core and http depend on no internal crate; none between harvest, store, platform and update | cargo: a crate names only the crates its `Cargo.toml` lists, and no cycle; core's list by `scripts/check-core-deps.sh`; a new edge in another member's `Cargo.toml` by review (EHDESIGN-02). Inside the root package `ui` names `app`, and `app` names `ui` only in its view: `tests/structure`, `ui-in-logic` |
| No runtime, I/O, GUI or OS crate in core's dependencies; no tempfile in its dev-dependencies | `scripts/check-core-deps.sh` (`cargo tree -p easy_harvest_core`, host and Windows target; gate and CI) |
| No file, network, process, environment, thread or clock call in core, except the system time-zone lookup in `Zone::system`, which reads `TZ` and the zone database through jiff; core tests do not call it (they use `Zone::named` and `Zone::utc`) | `clippy::disallowed_methods` with `crates/easy_harvest_core/clippy.toml`, which `scripts/check-disallowed.sh` checks (it repeats the root file; every path resolves); the jiff exception by review |
| No `foo/mod.rs` (except `tests/common/mod.rs`, shared test helpers) | `clippy::mod_module_files` |
| Every member inherits the workspace lints | `cargo::missing_lints_inheritance` under `CARGO_BUILD_WARNINGS=deny` (every clippy step: gate, CI jobs `linux`, `windows` and `macos`) |

## Data directory

Its location comes from `easy_harvest_store::bootstrap` (on Windows the OneDrive folder
`EasyHarvest` when OneDrive exists, otherwise the OS data directory). It
contains `schema.json`, `settings.json`, `employment.json`, `work_days/YYYY-MM.json` and the other JSON stores
listed above, written through `easy_harvest_store::io::atomic_write`.
A save never creates the data folder: an empty one in place of a drive that is
not connected would hide the real data. Only the default folder is created at
startup, any other by choosing it.

## Tests

Unit tests sit beside the code (`src/app/tests.rs` is the largest); `src/app/harvest_stub.rs`
is their local stand-in for Harvest, which records the requests a handler sends.
The tests `gallery_*` draw every page: `scripts/gallery.sh` writes the pictures and compares two
sets of them, for a rebuild that must not change what is seen. No difference says that the look is
the same, not the behaviour: focus, Enter, what a button sends, scrolling and open lists are on no
picture (the full list: `scripts/gallery.sh` without arguments), so they need tests of their own.
`crates/easy_harvest_store/tests/persisted_format.rs` holds the persisted files byte for byte;
`crates/easy_harvest_harvest/tests/stub_server.rs` runs the client against a local stub server;
`crates/easy_harvest_update/tests/no_env.rs` checks that the update crate reads no `env!`;
`crates/easy_harvest_update/tests/channel_selection.rs` runs `newer_release` against a local server for both channels;
`tests/prune_prereleases.rs`, `tests/apply_release_version.rs` and `tests/prepare_release.rs` run `scripts/prune-prereleases.sh` (which betas a stable release deletes), `scripts/apply-release-version.sh` (the release tag becomes the built version) and `scripts/prepare-release.sh` (the notes, and whether the release becomes "Latest");
`tests/harvest_api.rs` runs against the live API (ignored by default);
`tests/harvest_user_agent.rs` checks that the Harvest client sends the app version;
`tests/workflows.rs`, `tests/expect_budget.rs`, `tests/check_budgets.rs`, `tests/structure` and
`tests/software_renderer.rs` check the source tree, the workflows and the budgets;
`tests/ci_runs.rs` checks that CI runs every check on each system, leaves tags to the release and lets only main fill its caches;
`tests/rule_paths.rs` checks that the rules on errors and security load for every crate with I/O.
