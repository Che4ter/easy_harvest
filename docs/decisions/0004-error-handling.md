---
status: proposed
date: 2026-12-16
decision-makers: owner
category: quality
accepted-risk: false
---

# Error handling per layer

## Context and Problem Statement

easy_harvest reports errors in three ways at once: two typed enums
(`HarvestError`, `InstallError`), plain `String` errors in the app and platform
code, and results that are dropped on purpose or by accident. The Rust quality
rebuild ([design](../superpowers/specs/2026-12-16-rust-quality-design.md),
section 6.3) puts this in theme `errors` ([ADR-0002](0002-lint-profile.md)),
which waits for three decisions: which error type each layer uses, how an error
crosses a `Message`, and whether a logging crate comes in. The tasks of theme `errors`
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
* Few dependencies; each one needs a reason (RSDEP-05).
* A lint that is switched on stays clean on both targets without blanket `#[expect]`.

## Considered Options

Error types per layer:

* One `thiserror` enum per module, named `<Area>Error`, in client, store and platform code. (chosen)
* `anyhow` at the edges, `thiserror` inside.
* Keep `String` as the error type outside the client.

Errors in a `Message`:

* A `Clone` enum from the module that produced it. (chosen where the app needs to branch on it)
* The `Display` string, built at the `Task` boundary in the app. (chosen where the app only shows it)

Logging (decided by the owner, 2026-12-16: option (c)):

* (a) No logging crate.
* (b) The `log` facade with a small file logger.
* (c) `tracing`. (chosen)

## Decision Outcome

Chosen: typed enums per module, `Display` strings at the `Task` boundary, no
`anyhow`, and option (c) for logging. The options below were decided at the
checkpoint; the status stays `proposed` until the owner accepts at merge.

### Error types per layer

| Layer | Error type | Crosses a `Message` as |
|---|---|---|
| `harvest` client | `HarvestError` (exists) | not at all: the app maps it at the `Task` boundary |
| `state` stores (settings, work days, favorites, templates, caches, budgets, bootstrap) | one `state::StoreError` (`thiserror` enum, defined in `state`, which becomes the store crate later) replacing `std::io::Error` in the 12 signatures below; variants name the file operation and carry `std::io::Error` or `serde_json::Error` as `#[source]` | the `Display` string |
| API token storage (`state/token`) | `TokenStoreError` (exists, merged from `main`; its own error, not a `StoreError` variant: the credential store is a different backend from the JSON files, and the type already separates the keyring failures from the legacy-file failures). Its hand-written `Display` and `Error` impls are replaced by a `thiserror` derive in the `errors` theme with the displayed texts unchanged; its hand-written `Debug` stays: it redacts, because `keyring::Error` can carry raw credential bytes, and only `thiserror::Error` is derived | the `Display` string (`TokenLoad::notice`, the persistent token notice) |
| `autostart` | `AutostartError` | the `Display` string |
| `update_installer` | `InstallError` (exists; keeps the replace/relaunch split) plus `UpdateError` (new, in `update_installer`) for `http_get` and `download_bytes` | `InstallError` stays `Clone`; `UpdateError` as the `Display` string |
| `tray` | `TrayError` for start-up failures sent over the ready channel | `Display` string |
| `app` form validators (`app/settings`, `app/stats`, `app/project_tracking`, `app/tasks`) | one validation enum per validating module, `Display` equal to today's exact text: `ProfileError` and `CarryoverError` (`validate_profile`, `validate_carryover`), `AdjustmentError` (`app/stats` `validate`), `BudgetError` (`app/project_tracking` `validate`), `VacationEntriesError` (`build_vacation_entries`); all new, each in the module of its validator | not at all while the form is validated synchronously; a `Message` carries the `Display` string |
| `app` (update functions, `Task` builders) | no further enum: it maps module errors to the user-facing string | `String` built by `to_string()` at the `Task` boundary |

The 12 `state` signatures that change from `std::io::Error` to `StoreError`:
`atomic_write` (`state/io.rs`), `save` in `state/overtime_adjustments`,
`favorites`, `project_budgets`, `persistence`, `bootstrap`, `cache` (two types),
`templates`, `project_tracking_layout` and `team`, and `save` in
`state/settings`. The token no longer lives in `state/settings` (`main` moved it
to `state/token`, see above), so there is no `save_token` here.
The `load` functions return values or `Option` and stay.

The "`Task` boundary" is the closure passed to `Task::perform` (or `.map`) that
turns a module result into a `Message`: the only place where a `String` error
is built, by `to_string()` on a typed error. Inside a function signature the
error is always a typed enum.

Rules:

* Every enum is `#[derive(Debug, thiserror::Error)]`; I/O and parse failures are
  `#[source]` or `#[from]`, never flattened to a string inside the module.
  Exception: an error type that can carry credential bytes (today `TokenStoreError`,
  through `keyring::Error`) derives only `thiserror::Error` and keeps a hand-written
  `Debug` that redacts them, with a test that its `Debug` output contains no raw bytes.
* A `Message` payload is `Clone`. An enum that wraps `std::io::Error` or
  `reqwest::Error` is not, so it crosses as its `Display` string. A `Clone` enum
  crosses only where the receiver matches on the variant (today:
  `InstallError`, to tell a retryable failure from one after the binary was replaced).
* No `anyhow`: the library crates that the crate split creates need typed errors
  for `missing_errors_doc`, and the app has no call chain where a type-erased
  error pays for itself.
* `map_err(|_| ...)` is removed (`clippy::map_err_ignore`): the typed error keeps its source.
* A user-facing text changes only in a commit that names the change.

### How the app reports

* A failed background action sets `error_banner`, as today; the banner is transient.
* A failed form action sets that form's own error field, as today.
* A Disconnect failure is shown in the persistent token notice, not the
  transient banner (owner decision 2).
* Everything that is not for the user goes to the log (below); no
  `eprintln!` remains (14 sites, `print_stderr` goes on in the `errors` theme).

### Logging: options

| | (a) no crate | (b) `log` + small file logger | (c) `tracing` (chosen) |
|---|---|---|---|
| Cost | one `report` function, one `#[expect]` over the stderr lines | a 50-100 line file logger to write and test (rotation, size cap, the path) | `tracing-subscriber` and `tracing-appender` added; the file writer and its filter live in one module |
| New dependencies | none | `log` is already in the lock file through iced; a logger crate or hand-written code | `tracing` and `tracing-core` are already in the lock file; new: `tracing-subscriber`, `tracing-appender` and their dependencies (counted in the adding commit) |
| Bug report | a screenshot or the user's description; stderr is invisible to a GUI or tray user | a log file the user can attach | a log file with levels and spans (which request, which store) the user can attach |
| Fits the rules | stderr stays a lint exception | structured fields need hand-made formatting | structured fields; the iced and reqwest dependencies already emit `tracing`/`log` events that the same file then carries, through the `tracing-log` bridge of `tracing-subscriber` (feature enabled) for `log` events |

The log file is written to `dirs::data_local_dir()/easy_harvest/logs`
(`easy_harvest` is the directory name `state/bootstrap.rs` already uses). It is
never `settings.data_dir`, `BootstrapConfig::data_dir` or anything under the
user-chosen data directory, which defaults to the OneDrive folder on Windows;
so two machines never share a log. The writer rotates by day
and keeps a fixed number of files. The log never contains a token, a password
or a request or response body, and spans and events carry no URL with a query
secret; log call sites pass identifiers and counts only. The `errors` theme
applies this.

### Secrets in `Debug`

No type that holds the API token derives `Debug` without redacting it. This
covers the settings form state and the settings messages too. A type with such a
field gets a manual `Debug` that prints the field as redacted (the pattern
`HarvestClient` already uses). Because a `Message` derives `Debug` and can be
printed, a message that carries a token needs the same treatment.

### Deliberate discards

A discarded result gets a decision at each site of `let _ = ...`
(`clippy::let_underscore_must_use`):

* The result matters: handle it, report it through the layers above.
* The discard is the intended behaviour (a best-effort cleanup, a send to a
  receiver that may be gone): `#[expect(clippy::let_underscore_must_use, reason = "...")]`
  with a reason a reviewer can check; it is counted in the
  `clippy::let_underscore_must_use <n>` budget line (a rise needs owner approval
  and an ADR-0002 row).
* Test code that discards a returned `Task` or `Command` uses `drop(task)`, not
  `let _ = task`, so the lint can go on without 150 `#[expect]` lines.

### Consequences

* Good, because each module's failure modes are named, so `missing_errors_doc`
  can be satisfied after the crate split without rewriting signatures twice.
* Good, because a bug report carries a log file, not only a banner text.
* Good, because the only suppression for a discard is `#[expect]` with a reason, and it is budgeted.
* Bad, because `tracing-subscriber` and `tracing-appender` add dependencies and
  a module that has to be kept free of secrets; the review rule is "no value of
  a secret type in a log call".
* Bad, because converting 17 signatures and 28 message positions touches many
  files; the `errors` theme does it one module group at a time.

### Confirmation

Theme `errors` switches on `clippy::let_underscore_must_use`,
`clippy::print_stderr` and `clippy::map_err_ignore` (ADR-0002 rows) and leaves
no `Result<_, String>` in any of the 17 function signatures counted above: the
10 `autostart`, 2 `update_installer` and 5 app validator signatures return
typed errors, with displayed texts unchanged (the tests that compare them keep
passing). A `String` error appears only in a `Message` payload, built at the
`Task` boundary defined above. `tests/expect_budget.rs` holds the number of `let_underscore_must_use`
expectations. A search for `derive(Debug)` on a type with a token field is part
of the `errors` theme's review. Revisit if the log file turns out to be needed on a
machine that cannot write the local data directory, or if the owner moves the
app to a different logging stack.

## More Information

Sources: `thiserror` 2 documentation; the rust stack research
for agent-buenzli (2026-12-16). Related: [ADR-0002](0002-lint-profile.md),
theme `errors`.
