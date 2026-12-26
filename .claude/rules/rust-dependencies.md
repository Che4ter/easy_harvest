---
paths:
  - "**/Cargo.toml"
  - "Cargo.lock"
  - "**/.cargo/**"
  - "**/build.rs"
  - "**/clippy.toml"
  - "**/rustfmt.toml"
  - "**/deny.toml"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli f455fa1990c4514ee9998f4ed75608c634829a8c stacks/rust/rules/dependencies.md
-->

<!-- stacks/rust/rules/dependencies.md · loads on manifests, the lock file, .cargo/, build scripts, clippy.toml, rustfmt.toml and deny.toml -->

# Cargo, dependencies and the gate

`(policy)` marks a rule that rests on a project decision, not on an official doc; a project overlay may record a different decision.

- **RSDEP-01** The gate fails on warnings through `CARGO_BUILD_WARNINGS=deny` (from cargo 1.97) on every clippy, check, test and doc run; never through `-- -D warnings` (misses cargo's own lints, re-checks every member), `RUSTFLAGS` or `#![deny(warnings)]`. *(review: the gate script)*
- **RSDEP-02** `deny.toml` denies unknown registries, unknown git sources and yanked versions, and gives every advisory it ignores an `id`, a `reason` and an `expiry`. *(check: cargo-deny)*
- **RSDEP-03** Take a new crate's name, version and features from the registry (`cargo info <crate>`, `cargo add <crate>`), not from memory, and read the docs of the version in `Cargo.lock`. *(review: the manifest diff)*
- **RSDEP-04** `(policy)` `Cargo.lock` is committed in every repository, a library's too (it does not bind the library's users); a scheduled job builds and tests against the latest dependency versions.
- **RSDEP-05** `(policy)` `.cargo/config.toml` sets `[registry] global-min-publish-age = "3 days"` (SUPPLY-02; cargo 1.100 or newer); a SUPPLY-03 fix is taken with `cargo update -p <crate> --precise <v> --config 'resolver.incompatible-publish-age="allow"'`. *(check: cargo, from 1.100)*
- **RSDEP-06** Every package sets `rust-version`, `clippy.toml` sets no other `msrv`, and no dependency is pinned to an old version by hand for it: resolver 3 picks versions that fit; a virtual workspace sets `resolver = "3"` itself. *(check: clippy incompatible_msrv; cargo warns on a missing resolver)*
- **RSDEP-07** Lint levels live in `[workspace.lints]` (one package: `[lints]`), groups at `priority = -1`, and every member has `lints.workspace = true`: Cargo rejects a partial override, so a library beside a binary adds its extra lints with `#![warn(…)]` in `lib.rs`. Any other inner attribute only makes a level stricter; the test line of RSTEST-03 is the one exception. *(check: cargo missing_lints_inheritance; clippy lint_groups_priority)*
- **RSDEP-08** The gate runs `cargo fmt --check`, Clippy with `--all-targets`, `cargo test` and `cargo doc --no-deps`; where tests run through nextest or `--all-targets`, which skip doc tests, also `cargo test --doc` if the workspace has a library (without one it fails); in a workspace Clippy, test and doc take `--workspace`, in CI also `--locked` (SUPPLY-01). *(review: the gate script)*
- **RSDEP-09** `(policy)` A lint is off only by name in the table, with the reason beside it; the dated block of lints still to clean only shrinks, and no level is set by a flag in CI. *(review: the `[lints]` diff)*
- **RSDEP-10** A workspace has one `clippy.toml`, at its root, with the `allow-*-in-tests` keys and `allow-unwrap-types`: Clippy reads the first file it finds and merges nothing, so a member's own file must repeat every root key.
- **RSDEP-11** The commit that adds a direct dependency says why (purpose, maintenance, why std is not enough) and names any build script or procedural macro it brings: both run as programs on every build machine. *(review: the commit)*
- **RSDEP-12** A change updates only the lock entries it needs (`cargo update -p <crate>`, or `--precise <version>`); a bare `cargo update` is a commit of its own. *(review: the `Cargo.lock` diff)*
- **RSDEP-13** Features only add: none removes or changes a public item, none is named `no-…`, `default` stays small, and two features that cannot combine fail with `compile_error!`.
- **RSDEP-14** A `build.rs` writes only below `OUT_DIR`, emits `cargo::rerun-if-changed` or `rerun-if-env-changed`, reads the target from `CARGO_CFG_*` (never `cfg!`), and needs no network.
- **RSDEP-15** `(policy)` At least `cargo deny --offline check bans licenses sources` runs in the local gate and `cargo deny check advisories` in CI, where the network is. *(check: cargo-deny)*
- **RSDEP-16** A crate that only tests, examples or benches use is a `[dev-dependencies]` entry; one that only one platform needs sits under `[target.'cfg(…)'.dependencies]`. *(check: cargo unused_dependencies, in part)*
- **RSDEP-17** A crate with features checks each in CI (`cargo hack check --each-feature --no-dev-deps`, with exclusive features also `--exclude-all-features`), and a workspace checks each published crate alone (`-p <crate>`), since a joint build unifies features. *(check: cargo-hack)*
- **RSDEP-18** A dependency that members share, a sibling crate included, is declared once in `[workspace.dependencies]`; members write `<dep>.workspace = true` and add features. *(check: cargo unused_workspace_dependencies, unused entries)*
