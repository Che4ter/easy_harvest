---
paths:
  - "**/src/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 85f0ce4e174db803b7ec299d98af19d64c3a1e17 stacks/rust/rules/errors.md
-->

<!-- stacks/rust/rules/errors.md · loads on every Rust file below src/ · test assertions on errors: rust-testing.md -->

# Errors and saved files

## Handling results

- **RSERR-01** `(policy)` Never turn an error into a value that looks like data (`.unwrap_or_default()`, `Err(_) => Vec::new()`, a stored `0`), apart from RSERR-02: return it, or keep the failure visible as a state of its own; a documented fallback that is no data (a thread count) may stand.
- **RSERR-02** When a persisted file is first loaded, only `ErrorKind::NotFound` means "nothing saved yet" (FS-02, FS-03); no `Path::exists()` before the read (`false` on any error), no `.ok()`, no `Err(_)` for all. *(test: an unreadable file)*
- **RSERR-03** Handle or return every `Result`; discard one only as `let _ = …` under `#[expect(clippy::let_underscore_must_use, reason = "…")]`, never as `_ = f()`, `drop(f())` or a bare `.ok();`. *(check: clippy let_underscore_must_use, unused_result_ok; not `drop`)*
- **RSERR-04** A finished call is not a success: `Command::output()` and `status()` are `Ok` when the program failed, an HTTP `send()` on status 500. Check the exit status or call `error_for_status()` first. *(test: a failing program)*

## Writing files

- **RSERR-05** Save a file the program reads back through a temp file beside it, `sync_all()` and `fs::rename` (FS-01): `fs::write` empties it first. If it exists, work on its real path (`fs::canonicalize`) and give the temp file its permissions. State also in memory: change and save a copy, then swap it in. *(test: a link and mode 0600 survive)*
- **RSERR-06** Call `flush()` on a `BufWriter` and handle its error, before `sync_all()` and before the drop, which loses it.

## Error types and text

- **RSERR-07** A fallible function that other modules call returns a `std::error::Error` type with its cause in `source()`, never `String` or `()`; an application may use one app-wide type (`anyhow::Error`).
- **RSERR-08** An error text is a lowercase phrase, no full stop, that names the step and its object (`read config {path}`: std's I/O errors have no path), never the cause: that stays in `source()`; logs print the chain, users read sentences.
