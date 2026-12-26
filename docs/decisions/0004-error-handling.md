---
status: accepted
date: 2026-12-16
decision-makers: owner
category: quality
accepted-risk: false
---

# Error handling per layer

## Context and Problem Statement

easy_harvest reports errors in three ways at once: three typed enums
(`HarvestError`, `InstallError`, `TokenStoreError`), plain `String` errors in
the app and platform code, and results that are dropped on purpose or by
accident. The Rust quality rebuild
([design](../superpowers/specs/2026-12-16-rust-quality-design.md), section 6.3)
puts this in theme `errors` ([ADR-0002](0002-lint-profile.md)), which waits for
three decisions: which error type each layer uses, how an error crosses a
`Message`, and whether a logging crate comes in. The tasks of theme `errors`
in plan 2 implement this record.

Inventory on the tree after merging `main` into the integration branch (clippy 0.1.100, counts with
`-W clippy::<lint>` on both targets):

| What | Count |
|---|---:|
| `Result<_, String>` in a function signature (`autostart` 10, `update_installer` 2, `app/settings` 2, `app/project_tracking` 1, `app/stats` 1, `app/tasks` 1) | 17 |
| `Result<_, String>` in other type positions (message variants, closure parameters, a channel) | 28 |
| typed error enums | 3 (`HarvestError`, `InstallError`, `TokenStoreError`) |
| `clippy::let_underscore_must_use` (Linux / Windows; 169 of the Linux sites are in `src/app/tests.rs`, 2 in `tests/expect_budget.rs`) | 192 / 190 |
| `clippy::print_stderr` (both targets) | 14 |
| `clippy::map_err_ignore` (both targets) | 2 |
| `clippy::print_stdout` | 0 |

## Decision Drivers

* A user can say what went wrong, and a bug report carries enough to find it.
* No secret ever reaches a log, a message, a `Debug` print or the synced folder.
* An error that crosses a `Message` is `Clone`, because iced messages are.
* Behaviour unchanged: user-facing texts stay as they are unless a task names the change.
* Few dependencies; each one needs a reason (EHDEP-05).
* A lint that is switched on stays clean on both targets without blanket `#[expect]`.

## Considered Options

Error types per layer:

* One `thiserror` enum per module, named `<Area>Error`, in client, store and platform code. (chosen)
* `anyhow` at the edges, `thiserror` inside.
* Keep `String` as the error type outside the client.

Errors in a `Message`:

* The `Display` string, built at the `Task` boundary in the app. (chosen as the default)
* A `Clone` enum from the module that produced it. (chosen only where the receiver matches on its variants)

Logging (decided by the owner, 2026-12-16: option (c)):

* (a) No logging crate.
* (b) The `log` facade with a small file logger.
* (c) `tracing`. (chosen)

## Decision Outcome

Chosen: typed enums per module, `Display` strings at the `Task` boundary, no
`anyhow`, and option (c) for logging. The options below were decided at the
checkpoint and revised after an independent review (owner decisions of
2026-12-16, marked A to D below); accepted by the owner on 2026-12-16.

### Error types per layer

| Layer | Error type | Crosses a `Message` as |
|---|---|---|
| `harvest` client | `HarvestError` (exists) | not at all: the app maps it at the `Task` boundary |
| `state` stores (settings, work days, favorites, templates, caches, budgets, bootstrap) | `StoreError` (new, in `state`, which becomes the store crate later), replacing `std::io::Error` in the 13 signatures below | the `Display` string |
| API token storage (`state/token`) | `TokenStoreError` (exists, merged from `main`; its own error, not a `StoreError` variant: the credential store is a different backend from the JSON files, and the type already separates the keyring failures from the legacy-file failures). Its hand-written `Display` and `Error` impls are replaced by a `thiserror` derive in the `errors` theme with the displayed texts unchanged; its hand-written `Debug` stays: it redacts, because `keyring::Error` can carry raw credential bytes, and only `thiserror::Error` is derived | the `Display` string (`TokenLoad::notice`, the persistent token notice) |
| `autostart` | `AutostartError` (new, in `autostart`) | the `Display` string |
| `update_installer` | `InstallError` (exists; keeps the replace/relaunch split and its `String` fields, see the exception below) plus `UpdateError` (new, in `update_installer`) for `http_get` and `download_bytes` | `InstallError` as itself (`Clone`); `UpdateError` as the `Display` string |
| `tray` | `TrayError` (new, in `tray`) for start-up failures sent over the ready channel | the `Display` string |
| `app` form validators (`app/settings`, `app/stats`, `app/project_tracking`, `app/tasks`) | one validation enum per validating module, `Display` equal to today's exact text: `ProfileError` and `CarryoverError` (`validate_profile`, `validate_carryover`), `AdjustmentError` (`app/stats` `validate`), `BudgetError` (`app/project_tracking` `validate`), `VacationEntriesError` (`build_vacation_entries`); all new, each in the module of its validator | not at all while the form is validated synchronously; a `Message` carries the `Display` string |
| `app` (update functions, `Task` builders) | no further enum: `report` (new, in `app`) turns a module error into the user-facing string | the `String` returned by `report` at the `Task` boundary |

`StoreError` variants name the file operation and carry the path and the cause:

* `Read { path: PathBuf, source: std::io::Error }`: the file exists but cannot be read.
* `Write { path: PathBuf, source: std::io::Error }`: creating the directory, writing, syncing or renaming the file.
* `Serialize { path: PathBuf, source: serde_json::Error }`: the value cannot be turned into JSON.
* `Copy { from: PathBuf, to: PathBuf, source: std::io::Error }`: one file of the data-folder migration; its `Display` is the cause's text, as today.
* `NotLoaded { year: i32, month: u32 }`: `WorkDayStore::save` refuses to write a month whose file could not be read when it was loaded (today an `std::io::Error` of kind `Other`; the displayed text stays).

`StoreError` is a user-facing enum (see Rules): the `Display` of `Read`, `Write`
and `Serialize` is the cause's text, as the banners show it today.

The path stays out of `Display`, so no banner changes. `StoreError::path(&self)
-> Option<&Path>` returns the file the operation was on (`path` for `Read`,
`Write` and `Serialize`, `from` for `Copy`, `None` for `NotLoaded`); `report`
adds it to the log event as the field `path = %path.display()`, so the log
names the file without a user-visible change.

There is no `Parse` variant: no load function returns a parse error. Corrupt
JSON is backed up to `<file>.json.corrupt` and the load falls back to defaults
(see "How the app reports"); the load says so through its return value:

* `state::io` gets `enum Loaded<T> { Missing, Found(T), Corrupt(CorruptFile) }`
  (new), where `CorruptFile { file: PathBuf, backup: Option<PathBuf> }` has
  `backup: None` when the backup copy failed. `load_json_checked` returns
  `Result<Loaded<T>, StoreError>`; `load_json` returns `Loaded<T>` and, as
  today, treats a read error as `Missing` after logging it at `warn` with the
  path field. A corrupt file is logged at `warn` with the path field as well;
  the log carries the parser's message (persisted files hold no secrets).
* The store `load` functions that read through them return
  `(Self, Option<CorruptFile>)`, the second value reporting a corrupt file and
  its backup, if any: `BootstrapConfig::load`, `Settings::load`,
  `WorkDayStore::load`, `Favorites::load`, `Templates::load`,
  `TeamSettings::load`, `OvertimeAdjustmentStore::load`,
  `ProjectTrackingLayout::load` and `ProjectBudgetStore::load` (its legacy
  format goes through `load_json`). `ProjectTrackingPageState::new` passes the
  `CorruptFile` reports of the layout and the budgets on.
* `ProjectCache::load` and `UserDirectoryCache::load` keep `Option<Self>`: a
  corrupt cache is backed up and logged at `warn` but not shown, because the
  next API call downloads it again. The first attempt in
  `ProjectBudgetStore::load` uses `try_load_json`, which makes no backup.

The 13 `state` signatures that change from `std::io::Error` to `StoreError`:
`atomic_write` and `load_json_checked` (both `state/io.rs`;
`load_json_checked` returns `Result<Loaded<T>, StoreError>`), `save` in
`state/overtime_adjustments`, `favorites`, `project_budgets`, `persistence`,
`bootstrap`, `cache` (two types), `templates`, `project_tracking_layout` and
`team`, and `save` in `state/settings`. The token no longer lives in
`state/settings` (`main` moved it to `state/token`, see above), so there is no
`save_token` here. `load_json`, `try_load_json` and the `load` functions return
no `StoreError`; their return values are the ones listed above.

The data-folder migration helper `migrate_data_files` (`app/settings`), which
returns `Vec<String>` today, is included: it returns `Vec<StoreError>` (`Write`
for a directory it cannot create, `Copy` for a file), and the app renders the
list at the boundary into today's banner text, unchanged: each error passes
through `report` (which logs it) and gets today's prefix. A `Copy` is prefixed
with the path of `to` relative to `new_dir`, its components joined with `/`
(`favorites.json: …`, `work_days/2026-01.json: …`); a `Write` on `new_dir`
reads `create destination directory: …` and one on `new_dir/work_days` reads
`work_days/ (mkdir): …`.

The "`Task` boundary" is the closure passed to `Task::perform` (or `.map`) that
turns a module result into a `Message`: the only place where a `String` error
is built, by `report` on a typed error. Inside a function signature the
error is always a typed enum.

Rules:

* Every enum is `#[derive(Debug, thiserror::Error)]`; I/O and parse failures are
  `#[source]` or `#[from]`, never flattened to a string inside the module.
  Exceptions:
  * An error type that can carry credential bytes (today `TokenStoreError`,
    through `keyring::Error`) derives only `thiserror::Error` and keeps a
    hand-written `Debug` that redacts them, with a test that its `Debug` output
    contains no raw bytes.
  * `InstallError` keeps its `String` fields, because it must be `Clone` to
    cross the `Message` that the app matches on; the cause is logged before it
    is converted to a string.
* A user-facing error enum may include its cause in `Display` (the texts stay as
  today). Such an error is logged with `%e` only, never with its source chain, so
  the cause is not written twice.
* `pub(crate) fn report(e: &(dyn std::error::Error + 'static)) -> String`
  (new, in `app`) is the one function that turns an error into a user text: it
  logs the error with `%e` at `error` level, adds the `path` field when
  `e.downcast_ref::<StoreError>()` has one (`StoreError::path`), and returns
  `e.to_string()`.
* A `Message` payload is `Clone`. An enum that wraps `std::io::Error` or
  `reqwest::Error` is not, so it crosses as its `Display` string. A `Clone` enum
  crosses only where the receiver matches on the variant (today:
  `InstallError`, to tell a retryable failure from one after the binary was replaced).
* No `anyhow` (EHERR-04): the app has few error kinds, each named by a module
  enum, and an error that crosses a `Message` has to become text there anyway,
  so a type-erased error type would pay for nothing. `anyhow` may stay in
  `Cargo.lock` as a transitive dependency; it is never a direct dependency and
  never used.
* `map_err(|_| ...)` is removed (`clippy::map_err_ignore`): the typed error keeps its source.
* A `JoinError` from `spawn_blocking` is logged and reported as an error, never
  unwrapped (decision B).
* A user-facing text changes only in a commit that names the change.

### How the app reports

* A failed background action adds a line to the red banner (`Notices`, each line with a `Topic`), as today; the banner is transient.
* A failed form action sets that form's own error field, as today.
* A store changes on a copy (`EasyHarvest::change_store`), which is saved and only then taken over. After a
  failed save the page shows what the file holds, and a form stays open with its text. The settings do
  the same (`change_settings`): a switch jumps back. What the app has learned and goes on with stays in
  memory, for example the account id, the day the midnight split began or a member's first work day
  found in Harvest; the next save writes it.
* A change over two files saves the pensum history first. When the other file cannot be saved, `take_back`
  takes the change back in the history: the file is again what the save had found there, with what another
  computer had written. A copy made before the save would undo that too.
* The bullet above is replaced by [ADR-0008](0008-shared-files-hold-facts.md) (proposed): the file is
  `employment.json`, what is saved stays, and nothing is taken back.
* A Disconnect failure is shown in the persistent token notice, not the
  transient banner (owner decision 2).
* `HarvestError::Api { status: u16 }` keeps no response body and displays
  `API error ({status})`, so a body never reaches a banner, a `Debug` print or
  the log (decision C, a named user-visible change).
* A persisted file that `load_json` or `load_json_checked` finds corrupt is
  backed up to `<file>.json.corrupt`, the load falls back to defaults, the
  event is logged at `warn`, and the app shows it once in the banner
  (decision D, a named new user-visible report). `EasyHarvest::new` collects
  the corrupt-file reports of all its loads and sets one banner: `Some saved
  data could not be read and was reset. Backups: <path1>, <path2>`, where a
  file whose backup copy failed is listed as `<file> (no backup)` so the banner
  never names a missing file. Every later load that the app keeps (the month
  change in `maybe_reload_work_day_store`, the data-folder change, the reload
  on Disconnect) reports the same way for its own paths. A corrupt-file banner
  is appended, after a newline, to an existing banner and never replaces it. A
  load that is only read and dropped (`sync_tray_phase`) does not report: the
  file stays as it is, so the next kept load reports it.
* When `settings.json` could not be read at startup (`SettingsFile::Unreadable`),
  the app runs on defaults and never writes the file that session: every
  settings save, which goes through `EasyHarvest::change_settings`, and every
  data-folder change (in Settings or on the setup's first page after a log
  out, which then stays open) writes nothing and appends, once, `Settings file could
  not be read: changes are not saved. Restart the app once the file is
  available.` to the banner.
* When a vacation booking fails part-way, the bookings already created are
  deleted again. If they are all deleted, the form's error text stays the
  booking error as today; if a deletion fails, it reads `{e} — some days could
  not be removed again; check Harvest.` (a named user-visible change).
* Everything that is not for the user goes to the log (below); no
  `eprintln!` remains (14 sites, `print_stderr` goes on in the `errors` theme).

### Logging

#### Options

| | (a) no crate | (b) `log` + small file logger | (c) `tracing` (chosen) |
|---|---|---|---|
| Cost | one `report` function, one `#[expect]` over the stderr lines | a 50-100 line file logger to write and test (rotation, size cap, the path) | `tracing-subscriber` and `tracing-appender` added; the file writer and its filter live in one module |
| New dependencies | none | `log` is already in the lock file through iced; a logger crate or hand-written code | `tracing` and `tracing-core` are already in the lock file; new: `tracing-subscriber`, `tracing-appender` and their dependencies (below) |
| Bug report | a screenshot or the user's description; stderr is invisible to a GUI or tray user | a log file the user can attach | a log file with levels and spans (which request, which store) the user can attach |
| Fits the rules | stderr stays a lint exception | structured fields need hand-made formatting | structured fields; the iced and reqwest dependencies already emit `tracing`/`log` events that the same file then carries, through the `tracing-log` bridge of `tracing-subscriber` for `log` events |

#### Setup

* Crates: `tracing-subscriber` with `default-features = false` and the features
  `fmt`, `std`, `registry` and `tracing-log` (no `env-filter`, no `ansi`), and
  `tracing-appender`. Expected new crates in `Cargo.lock`: `tracing-subscriber`,
  `tracing-appender`, `tracing-log`, `time` (with `deranged`, `powerfmt`,
  `num-conv`), `sharded-slab` and `thread_local`; the adding commit counts the
  exact list.
* Filter: `tracing_subscriber::filter::Targets` with `easy_harvest` at `info`
  and every other target at `warn`.
* Writer: a blocking `tracing_appender::rolling::RollingFileAppender` that
  rotates daily, without `non_blocking` (the app logs little, and a blocking
  writer loses nothing at exit). The number of files kept is a named `const`
  with its reason, for example `LOG_FILES_KEPT = 14`: two weeks covers the time
  between a problem and its bug report.
* Panics (decision B): the logging module installs a `std::panic::set_hook`
  that logs the panic message, its location and the thread name at `error`
  level and then calls the previous hook.

#### Where the log is written

* The directory is resolved per OS, under the directory name `easy_harvest`
  that `state/bootstrap.rs` already uses:
  * Linux: `dirs::state_dir()/easy_harvest/logs` (`~/.local/state/easy_harvest/logs`).
  * Windows: `dirs::data_local_dir()/easy_harvest/logs`
    (`%LOCALAPPDATA%\easy_harvest\logs`).
  * macOS: `dirs::cache_dir()/easy_harvest/logs`
    (`~/Library/Caches/easy_harvest/logs`); there `state_dir()` is `None` and
    `data_local_dir()` is the parent of the default data directory, so neither fits.
* The log is never written into the synced folder. At start-up the logging
  module checks that the resolved log directory is not `settings.data_dir` or
  `BootstrapConfig::data_dir` and not under either (the user-chosen data
  directory defaults to the OneDrive folder on Windows); if it is, logging is
  off for that run and the app shows one notice in the banner: "Logging is
  off: the log folder is inside the data folder." So two machines never share a
  log.
* If the log directory cannot be created or written, or `dirs` returns `None`
  for it, the app starts without a log file; it never panics for it.
* Start-up order in `EasyHarvest::new`: `BootstrapConfig::load`,
  then logging starts (checked against `BootstrapConfig::data_dir`), then
  `Settings::load`, then the log directory is checked again against
  `settings.data_dir`; if it is that directory or under it, the log file is
  closed and the notice above is shown.
* The log never contains a token, a password or a request or response body, and
  spans and events carry no URL with a query secret; log call sites pass
  identifiers and counts only.

### Secrets in `Debug` (decision A)

The API token lives in a newtype `ApiToken(String)` (new, in a leaf module
`secret`, `crate::secret::ApiToken`, which uses nothing else of the crate).
Both the client (`HarvestClient::new`) and the token store (`state::token`)
use it, and in the planned crate split (plan 2, Task 32) the API client and the
store are both infrastructure on the core crate and neither depends on the
other (EHDESIGN-02). So the type can live in neither of them: in `state::token`
the client would depend on the store, in `harvest` the store would depend on
the client. A leaf module moves to the core crate unchanged.
Its `Debug` and `Display` print `<redacted>`; `expose(&self) -> &str` is the
only access to the value. It is used in `SettingsFormState.token_input`,
`SettingsMsg::TokenChanged`, `TokenLoad.token`, `HarvestClient::new`,
`token::save` and `CredentialStore::set`. Because the field redacts itself, the
settings form state and the settings messages keep their `derive(Debug)`; a
test checks that `format!("{:?}", …)` of the form state and of a
`TokenChanged` message contains no token. This satisfies EHSEC-01 and replaces
a hand-written `Debug` per type that holds a token. `HarvestClient::new` marks
the `Authorization` header value with `HeaderValue::set_sensitive(true)`
(RS-64). `TokenStoreError` keeps its hand-written redacting `Debug` (the
exception above).

### Deliberate discards

A discarded result gets a decision at each site of `let _ = ...`
(`clippy::let_underscore_must_use`):

* The result matters: handle it, report it through the layers above.
* The failure is worth a line in the log but not a user report: log it at `warn`.
* The discard is the intended behaviour (a best-effort cleanup, a send to a
  receiver that may be gone): `#[expect(clippy::let_underscore_must_use, reason = "...")]`
  with a reason a reviewer can check; it is counted in the
  `clippy::let_underscore_must_use <n>` budget line (a rise needs owner approval
  and an ADR-0002 row).
* Test code that discards a returned `Task` or `Command` uses `drop(task)`, not
  `let _ = task`, so the lint can go on without an `#[expect]` per test site.

The non-test sites, measured with
`cargo clippy --all-targets --locked [--target x86_64-pc-windows-gnu] --message-format=short -- -W clippy::let_underscore_must_use 2>&1 | grep ': warning:'`
without `src/app/tests.rs` and `tests/`: 21 on Linux, 19 on Windows, 22 sites
in all.

| Site (module, function) | What is discarded | Targets | Decision |
|---|---|---|---|
| `tray`, `build_menu` (9 sites) | `menu.append` of each menu item | both | `#[expect]`: the menu has no channel to report a failed item, and a missing item is visible to the user |
| `tray`, `Tray::start` (3 sites) | `ready_tx.send` of an icon or tray build error, and of `Ok(())` | both | `#[expect]`: the receiver may already be gone; the thread ends right after |
| `tray`, `Tray::start` (1 site) | `ready_tx.send` of the GTK start-up error | Linux | `#[expect]`, same reason |
| `tray`, `stream` | `cmd_tx.send` of the new work phase | both | `#[expect]`: the tray thread has ended when the receiver is gone |
| `autostart`, `install_icon` | `std::fs::write` of the icon file | Linux | log |
| `autostart`, `install_icon` | status of `gtk-update-icon-cache` | Linux | log |
| `main`, `main` | `autostart::enable` that refreshes the autostart entry | Windows | log |
| `update_installer`, `install_and_relaunch` | `std::fs::remove_file` of the temporary binary | both | log |
| `app/update`, `Message::OpenReleases` | `open::that_detached` of the releases page | both | log |
| `app/tasks`, `save_project_cache` | `easy_harvest_store::cache::save_projects` | both | log |
| `app/tasks`, `submit_vacation_task` | `delete_time_entry` while undoing a failed booking | both | handle: the error result reports a partial undo, with the text given above under "How the app reports" (a named user-visible change) |
| `app/settings`, `migrate_data_files` | `std::fs::copy` of a `cache/` file | both | `#[expect]`: the cache is downloaded again on the next API call |

That is 15 `#[expect]` sites (14 compiled on Windows), 6 logged and 1 handled.
The test `test_month_summaries_balance_correct` in `src/stats.rs` binds
`let _ = entries;` to an unused value; the binding and the value go.

### Consequences

* Good, because each module's failure modes are named, so `missing_errors_doc`
  stays satisfied after the crate split without rewriting signatures twice.
* Good, because a bug report carries a log file, not only a banner text, and a
  panic leaves a line in it.
* Good, because the only suppression for a discard is `#[expect]` with a reason, and it is budgeted.
* Good, because the token is redacted by its type, not by each type that holds it.
* Bad, because `tracing-subscriber` and `tracing-appender` add dependencies and
  a module that has to be kept free of secrets; the review rule is "no value of
  a secret type in a log call".
* Bad, because converting 17 signatures, 13 store signatures and 28 message
  positions touches many files; the `errors` theme does it one module group at a time.

### Confirmation

Theme `errors` in plan 2 implements this record, in these parts:

* Types: `StoreError`, `AutostartError`, `UpdateError`, `TrayError` and the
  validation enums; `TokenStoreError` on `thiserror`; no `Result<_, String>` in
  any of the 17 function signatures counted above (the 10 `autostart`, 2
  `update_installer` and 5 app validator signatures return typed errors, with
  displayed texts unchanged; the tests that compare them keep passing); the 13
  store signatures and `migrate_data_files` return `StoreError`.
* Reporting: `report` in `app`; a `String` error appears only in a `Message`
  payload, built at the `Task` boundary.
* Discards: the table above; `clippy::let_underscore_must_use` on, its budget
  line in `tests/expect_budget.rs`.
* Logging: the logging module with the setup above, the log directory check and
  the panic hook; `clippy::print_stderr` and `clippy::map_err_ignore` on
  (ADR-0002 rows).
* Secrets: `ApiToken`, `set_sensitive(true)` on the `Authorization` header, and
  the `Debug` test of the form state and the message.
* User-visible changes, each named in its commit: `HarvestError::Api` without
  the body, the corrupt-file report, the partial-undo text of a vacation
  booking, the logging-off notice.

Revisit if the log file turns out to be needed on a machine that cannot write
the local state or data directory, or if the owner moves the app to a
different logging stack.

## More Information

Sources: `thiserror` 2 documentation; `tracing-subscriber` and
`tracing-appender` documentation; the rust stack research for agent-buenzli
(2026-12-16). Related: [ADR-0002](0002-lint-profile.md), theme `errors`.

## Amendment 1 (2026-12-23): texts of failed requests

A banner showed the whole address of a failed request, with the user id and the dates in its
query, and so did the log. Changed, for `HarvestError` and `UpdateError` only:

* `Display` is a plain text without address and cause: a certificate this computer does not
  trust, no connection, no answer in time, a connection that broke off, no permission (403), a
  failure of the server (5xx). `easy_harvest_http::no_answer_text` decides the first four for both
  services. The certificate has its own text because only the IT of a company can help there; a
  proxy that refuses looks like no connection, so that text names VPN and proxy. The other texts
  stay, and so does every other error type.
* The query is removed from the address when the `reqwest::Error` is taken over, so neither
  `Display`, `Debug` nor `source()` holds it.
* The cause is reached through `source()`. `report` writes the chain to the log for these two
  types; for all others `Display` still holds the cause and is logged alone.
* `UpdateError` has one variant for a request without a whole answer (`Http`) instead of three.
