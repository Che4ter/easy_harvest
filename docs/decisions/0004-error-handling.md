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
crosses a `Message`, and whether a logging crate comes in. Tasks 9-16 and 38-41
of plan 2 implement this record.

Inventory on the tree at the base of this branch (clippy 0.1.100, counts with
`-W clippy::<lint>` on both targets):

| What | Count |
|---|---:|
| `Result<_, String>` in a function signature (`autostart` 10, `update_installer` 2, `app/settings` 2, `app/project_tracking` 1, `app/stats` 1, `app/tasks` 1) | 17 |
| `Result<_, String>` in other type positions (message variants, closure parameters, a channel) | 28 |
| typed error enums | 2 (`HarvestError`, `InstallError`) |
| `clippy::let_underscore_must_use` (Linux / Windows; 154 of the Linux sites are in `src/app/tests.rs`) | 180 / 178 |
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
| `state` stores (settings, work days, favorites, templates, caches, budgets) | `StoreError` per store module that does I/O, or one `StateError` for the module tree if the variants coincide; variants name the file operation and carry `std::io::Error` or `serde_json::Error` as `#[source]` | the `Display` string |
| `autostart` | `AutostartError` | the `Display` string |
| `update_installer` | `InstallError` (exists; keeps the replace/relaunch split) plus `UpdateError` for download and version check | `InstallError` stays `Clone`; `UpdateError` as the `Display` string |
| `tray` | `TrayError` for start-up failures sent over the ready channel | `Display` string |
| `app` (update functions, `Task` builders) | no new enum: it maps module errors to the user-facing string | `String` built by `to_string()` at the `Task` boundary |

Rules:

* Every enum is `#[derive(Debug, thiserror::Error)]`; I/O and parse failures are
  `#[source]` or `#[from]`, never flattened to a string inside the module.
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
  `eprintln!` remains (14 sites, `print_stderr` goes on in Task 16).

### Logging: options

| | (a) no crate | (b) `log` + small file logger | (c) `tracing` (chosen) |
|---|---|---|---|
| Cost | one `report` function, one `#[expect]` over the stderr lines | a 50-100 line file logger to write and test (rotation, size cap, the path) | `tracing-subscriber` and `tracing-appender` added; the file writer and its filter live in one module |
| New dependencies | none | `log` is already in the lock file through iced; a logger crate or hand-written code | `tracing` and `tracing-core` are already in the lock file; new: `tracing-subscriber`, `tracing-appender` and their dependencies (counted in the adding commit) |
| Bug report | a screenshot or the user's description; stderr is invisible to a GUI or tray user | a log file the user can attach | a log file with levels and spans (which request, which store) the user can attach |
| Fits the rules | stderr stays a lint exception | structured fields need hand-made formatting | structured fields; the iced and reqwest dependencies already emit `tracing`/`log` events that the same file then carries |

The log file is written under the local data directory (never the synced
OneDrive folder, so two machines do not share it). The writer rotates by day
and keeps a fixed number of files. The log never contains a token, a password
or a request or response body; log call sites pass identifiers and counts only.
Task 16 applies this.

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
  with a reason a reviewer can check, and one line in `expect-budget.txt`.
* A `Task` that a test drops: `drop(task)`, not `let _ = task`.
* Test code that discards a returned `Task` or `Command` uses `drop(...)`, so
  the lint can go on without 150 `#[expect]` lines.

### Consequences

* Good, because each module's failure modes are named, so `missing_errors_doc`
  can be satisfied after the crate split without rewriting signatures twice.
* Good, because a bug report carries a log file, not only a banner text.
* Good, because the only suppression for a discard is `#[expect]` with a reason, and it is budgeted.
* Bad, because `tracing-subscriber` and `tracing-appender` add dependencies and
  a module that has to be kept free of secrets; the review rule is "no value of
  a secret type in a log call".
* Bad, because converting 17 signatures and 28 message positions touches many
  files; Tasks 9-15 do it one module group at a time.

### Confirmation

Theme `errors` switches on `clippy::let_underscore_must_use`,
`clippy::print_stderr` and `clippy::map_err_ignore` (ADR-0002 rows) and leaves
no `Result<_, String>` in a function signature outside the app's `Task`
boundary. `tests/expect_budget.rs` holds the number of `let_underscore_must_use`
expectations. A search for `derive(Debug)` on a type with a token field is part
of Task 16's review. Revisit if the log file turns out to be needed on a
machine that cannot write the local data directory, or if the owner moves the
app to a different logging stack.

## More Information

Sources: `thiserror` 2 documentation; the rust stack research
for agent-buenzli (2026-12-16). Related: [ADR-0002](0002-lint-profile.md),
theme `errors`.
