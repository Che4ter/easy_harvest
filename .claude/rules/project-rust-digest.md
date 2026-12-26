---
paths:
  - "**/*.rs"
---
<!-- the own rules of this project; where one differs from a rule of the playbook, the own one counts · loads on every Rust file · the rules that matter most; each line cites the ids that hold the detail -->
# Rust rules digest

1. A rule marked `check` is enforced by a lint, test or script that `scripts/quality-gate.sh` or CI runs; a `review` rule is for the reviewer. Lint decisions: `docs/decisions/0002-lint-profile.md`.
2. Errors crossing a module are `thiserror` enums that keep their cause; never `Result<_, String>` in a function signature. An async result in a `Message` carries the `Display` string built at the `Task` boundary (ADR-0004), a small `Clone` enum only where the receiver matches on its variants. (EHERR-01, RSUI-02)
3. A secret lives in a redacting newtype and never reaches a log, error text or URL; credentials go to the OS credential store, any other secret-bearing file is created with mode 0600. (EHSEC-01, EHSEC-02, RSSEC-08, EHSEC-05)
4. HTTP clients come from `reqwest::Client::builder()` with timeouts and `https_only(true)`; TLS verification is never switched off. (EHSEC-09, EHSEC-10, EHSEC-11)
5. Views are pure; network, keyring and multi-file I/O run in a `Task`, and blocking calls inside a future go through `spawn_blocking`. (RSUI-01, RSUI-08, RSUI-09)
6. Persisted data is written to a temp file in the same directory, synced and renamed over the target, and stays readable by older and newer app versions. (RSERR-05, EHSEC-18, EHSEC-19)
7. A test fails when its behaviour is reverted; disk tests run in a `tempfile::tempdir()`. (RSTEST-01, RSTEST-09)
8. Detail, own rules: `project-rust-code.md` (all Rust), `project-rust-errors.md` and `project-rust-security.md` (I/O crates), `rust-ui.md` (iced layer and threads), `rust-tests.md`, `rust-deps.md` (manifests, CI), `project-rust-design.md` (specs and plans). The other files come from the playbook (`buenzli fetch-rules`) and are not edited here.
