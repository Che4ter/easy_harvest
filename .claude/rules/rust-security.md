---
paths:
  - "**/src/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 426eceb118d36726a876a849d4dee7947deaf172 stacks/rust/rules/security.md
-->

<!-- stacks/rust/rules/security.md · loads on every Rust file below src/ · rules for every Rust file: rust-code.md -->

# Security

- **RSSEC-01** Read outside data into memory through `take(limit + 1)` and refuse it when more than `limit` bytes arrive: `take(limit)` alone cuts it off silently, `fs::read` and `read_to_end` have no limit. *(test: one byte over)*
- **RSSEC-02** Check a number from outside before use: a float with `is_finite()` (`"nan"` and `"inf"` parse), an integer with `try_from` and `checked_*`, never `as`, and a size against a cap before it sizes an allocation.
- **RSSEC-03** Join an outside file name to a folder only if it has at least one `components()` item and each is `Component::Normal`: `""` gives the folder itself, an absolute path replaces it, `starts_with` accepts `..`. *(test: `""`, `../x` and `/x`)*
- **RSSEC-04** Start a program by a name only the code or the user's own settings choose, one `.arg()` per outside value, after `--` where supported; never through `sh -c` or `cmd /C`, never a `.bat` file with outside arguments.
- **RSSEC-05** Make keys, tokens and session ids with `getrandom::fill`, `rand::rng()` or `SysRng` (its name from rand 0.10 on, before it `OsRng`), never with `SmallRng` or a seeded generator.
- **RSSEC-06** Write no `unsafe`: the lint table denies `unsafe_code`, and a crate root without a named reason for it adds `#![forbid(unsafe_code)]`; never lower either to make code compile. *(check: rustc unsafe_code)*
- **RSSEC-07** Hold a secret in a type of its own (such as `secrecy::SecretString`) whose `Debug` prints a placeholder, and keep it out of logs, error texts, URLs and panic messages. *(test: the `Debug` output)*
- **RSSEC-08** Create temp files (fresh random name) and secret files (mode `0o600` on Unix) with `create_new(true)`, as `tempfile` does; replace a secret by renaming such a file onto the path itself, without the link target and old mode of RSERR-05.
- **RSSEC-09** A module that parses outside data starts with `#![cfg_attr(not(test), warn(clippy::indexing_slicing, clippy::cast_possible_truncation))]`, less a lint the table sets (RSDEP-07); an `[i]` needs `#[expect]` and a bound checked in the same function. *(check: clippy indexing_slicing)*
