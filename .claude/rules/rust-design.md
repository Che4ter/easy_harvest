---
paths:
  - "docs/**/specs/*.md"
  - "docs/**/plans/*.md"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 0cc6840c268b9de5f4fb49e78d78ad6be87730e9 stacks/rust/rules/design.md
-->

<!-- stacks/rust/rules/design.md · loads on specs and plans · the decisions a Rust spec or plan records before code; the code rules they point at load on the code -->

# Design decisions in a Rust spec

`(policy)` marks a rule that rests on a project decision, not on an official doc; a project overlay may record a different decision.

Each rule names a decision the spec (or, where the spec leaves it open, the plan) writes down before code; where a rule cites ids, those rules hold the detail. The neutral spec rules (`core-spec.md`) still apply: a Rust change without screens (a library, a command, a hook) writes SPEC-01's `not applicable: <reason>` line, and the decisions below are what it records instead; with `[spec] ui = false` it has, in place of that line, the section `## Structure and boundaries` of SPEC-10 (RSDESIGN-09 to RSDESIGN-11 say what a Rust spec records there) or SPEC-10's not-applicable line. A section that does not apply says so in one line with the reason.

## Files and formats

- **RSDESIGN-01** For each file the program writes, the spec names where it lies, who else may change it (another process: a lock file or one writer; a synced folder: FS-03), and what a missing, corrupt or unreadable one leads to (FS-02); for files that only count together also how a reader tells a whole set from a mixed one, since a cut between two renames leaves both kinds: the files get new names and the one renamed into place last names them, or a folder is renamed as a whole; logs and caches lie elsewhere.
- **RSDESIGN-02** A program that replaces itself: the spec names the signature check against a built-in public key, the refusal of a version not greater than its own, the size limit, and how the old program stays until the new one has run once. *(test: bad signature, older version, oversized body)*
- **RSDESIGN-05** For each persisted format the spec says whether versions read each other's files; if so, the file carries a version, new fields get `#[serde(default)]`, and an older program keeps unknown fields (a `#[serde(flatten)]` map in each struct) or refuses to save. *(test: one fixture per version; an older reader saves a newer file and nothing is lost)*

## Targets and inputs

- **RSDESIGN-03** The spec lists each target the project ships with its oldest system (Linux: the glibc version, checked on the built file), keeps `#[cfg(target_os)]` code in platform modules behind one API, and Clippy runs per target, in the gate or in a CI job on that system.
- **RSDESIGN-04** The spec lists every input from outside (files, network, arguments, environment, output of other programs) with its size limit and the check it passes (RSSEC-01, RSSEC-02, RSSEC-03, RSSEC-04), and each secret with where it is stored and whether it is erased from memory.

## Toolchain, features, `unsafe` and lints

- **RSDESIGN-06** The spec lists the Cargo features it adds, the `rust-version` and the edition, and says for each optional part whether it is a crate (usable alone) or a feature (an extra).
- **RSDESIGN-07** The spec keeps `unsafe_code` denied, or names the reason for `unsafe`, the one module or `-sys` crate that holds it, and whether Miri runs in CI. *(check: rustc unsafe_code)*
- **RSDESIGN-08** The spec names which of the two lint tables the workspace takes (all libraries, or at least one binary), the extra `#![warn(…)]` line of each library beside a binary, and whether a binary prints its result or is a service. *(check: cargo missing_lints_inheritance)*

## Crates and API

- **RSDESIGN-09** The spec lists every crate the change adds or changes with one line of responsibility and draws the dependencies between the project's crates, which point one way.
- **RSDESIGN-10** Workspace members sit flat under `crates/<name>/`, with `publish = false` unless published; a package with a binary keeps its logic in `src/lib.rs` behind a thin `src/main.rs`.
- **RSDESIGN-11** For a library the spec lists the public items (one path each), which types are `#[non_exhaustive]`, which traits are sealed or usable as `dyn`, every third-party type in the API, and `Send`/`Sync` of the main types.
- **RSDESIGN-12** Per crate the spec names its error type, the failures callers match on and what the type shows of its cause; a third-party error in a public variant is a stated decision.
- **RSDESIGN-20** The spec names the crates that stay free of I/O, runtime and GUI dependencies, and the gate checks each with `cargo tree -p <crate> -e normal --target all`. *(check: cargo tree in the gate)*

## Seams, async and servers

- **RSDESIGN-13** The spec names the test seam for time, random numbers, files, network and child processes (a parameter; then a concrete type, an enum, a narrow trait, `dyn` last) and any `test-util` feature.
- **RSDESIGN-14** For async code the spec names the runtime and its flavour, the owner of every spawned task and how it ends, the shutdown signal, order and deadline, and for each kind of work whether quitting may cut it off.
- **RSDESIGN-15** For async or server code the spec gives each channel's capacity and what a sender does when it is full, the limit on concurrent work, the timeout of every inbound and outbound call, and the shared state with its lock.

## Release profile and command line

- **RSDESIGN-16** `(policy)` An application's spec records the panic strategy (`unwind` where panics are caught), the release profile and the global allocator, each off its default only with a measurement; profiles sit in the workspace root only. *(review: `[profile.*]`)*
- **RSDESIGN-17** For a command-line program the spec lists arguments and subcommands, the exit codes, what goes to stdout and any machine format, the order of settings (flag, environment, file, default), and the clean-up on signals.

## Dependencies and bans

- **RSDESIGN-18** The spec lists each new direct dependency with its reason and how it is vetted: a review note, or `cargo vet` in CI with its criteria level.
- **RSDESIGN-19** `(policy)` The spec turns each "use X, not Y" decision into a `disallowed-methods` or `disallowed-types` entry with the full path of one item and a `reason`; a wildcard or a module path bans nothing. *(check: clippy disallowed_methods, disallowed_types)*
