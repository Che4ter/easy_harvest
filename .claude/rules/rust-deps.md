---
paths:
  - "**/Cargo.toml"
  - "Cargo.lock"
  - "deny.toml"
  - "**/clippy.toml"
  - ".github/workflows/**"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on manifests, lint and deny config, CI workflows -->
# Dependencies, build and CI

- **EHDEP-01** Lint levels are set once in `[lints.rust]`, `[lints.clippy]` and `[lints.cargo]`, groups at `priority = -1`; a lint enters only in the commit that makes it clean. *(review: does the change add a lint that warns today?)*
- **EHDEP-02** The warning gate is `-D warnings` on the command line of CI and the local gate script, for the Linux and the Windows target, and `CARGO_BUILD_WARNINGS=deny` on every clippy step (linux, windows, macOS) for cargo's own lints. A plain `cargo check --workspace --locked` with `CARGO_BUILD_WARNINGS=deny` runs in the same three CI jobs, because `--all-targets` hides what only tests use. *(review: does every clippy run in CI cover both targets with -D warnings and CARGO_BUILD_WARNINGS=deny?)*
- **EHDEP-03** Never allow cargo's `unused_dependencies`. *(check: `cargo shear --locked --deny-warnings`, CI job `linux` and `scripts/quality-gate.sh`; cargo::unused_dependencies under `CARGO_BUILD_WARNINGS=deny` on the clippy steps)*
- **EHDEP-04** Every `disallowed-methods` entry in `clippy.toml` has a `reason`, and a `replacement` where one exists. *(review: does the new entry tell the reader what to do instead?)*
- **EHDEP-05** The commit that adds a direct dependency says its purpose, its maintainer and why std or an existing dependency does not do. *(review: is the new dependency justified in the commit message?)*
- **EHDEP-06** Every advisory `ignore` in `deny.toml` has an id and a reason, and `cargo deny check` runs in CI. *(check: `cargo deny check`, CI job `deny` (also weekly, `.github/workflows/deny.yml`) and `scripts/quality-gate.sh`; review: does each ignore name its id, a reason and the theme that removes it?)*
- **EHDEP-19** `allow` in `deny.toml` and `accepted` in `about.toml` name the same licenses, `about.toml` and `scripts/sbom.sh` the same platforms; a crate whose package holds no license text has one in `licenses/sources.txt`, and a crate that holds files under a copyleft license is explained in `licenses/copyleft-files.txt`. *(check: `scripts/check-license-lists.sh`, CI job `linux` and `scripts/quality-gate.sh`; `scripts/third-party-licenses.sh`, CI job `documents` and the release)*
- **RSDEP-02** Dependencies come only from crates.io: unknown registries and git sources are denied. *(check: `cargo deny check` sources, CI job `deny` and `scripts/quality-gate.sh`)*
- **EHDEP-08** One TLS stack: `reqwest` with `default-features = false` and `rustls`; `openssl-sys` and `native-tls` are banned. *(check: `cargo deny check bans` with `openssl-sys` and `native-tls` in `deny.toml`, CI job `deny` and `scripts/quality-gate.sh`)*
- **EHDEP-09** Every `cargo build`, `check`, `test` and `clippy` step in CI runs with `--locked`. `cargo bundle` is the one exemption: cargo-bundle 0.12.0 has no `--locked` flag, so the release step runs `cargo build --release --locked` first. *(check: tests/workflows.rs)*
- **EHDEP-10** `[profile.dev]` and `[profile.test]` do not override `debug-assertions` or `overflow-checks`. *(review: does a dev or test profile switch off a runtime check?)*
- **EHDEP-11** Keep the default `panic = "unwind"` in every profile. *(review: does a profile set panic = "abort"?)*
- **EHDEP-12** CI runs `cargo fmt --check`. *(check: `cargo fmt --check`, CI job `linux` and `scripts/quality-gate.sh`)*
- **EHDEP-13** Every `actions/checkout` step sets `persist-credentials: false`. *(check: zizmor artipacked, CI job zizmor and scripts/quality-gate.sh)*
- **EHDEP-14** A workflow grants `contents: read` at the top level. *(check: tests/workflows.rs, `every_workflow_grants_read_only_contents_at_the_top`)*
- **EHDEP-18** A job asks only for the write scopes its own steps use. *(check: zizmor excessive-permissions for the scopes it flags, CI job zizmor and scripts/quality-gate.sh; tests/workflows.rs, `no_job_compiles_with_write_access`; review: does each write scope have a step that uses it?)*
- **RSDEP-07** Every workspace member sets `[lints] workspace = true`. *(check: cargo::missing_lints_inheritance, a failure under `CARGO_BUILD_WARNINGS=deny` on every clippy step of `scripts/quality-gate.sh` and of the CI jobs `linux`, `windows` and `macos`)*
- **RSDEP-06** Every package sets `rust-version`. *(review: does each `[package]` declare rust-version?)*
- **EHDEP-17** Every package uses the latest stable edition. *(review: is the edition older than the latest stable one?)*
