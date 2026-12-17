---
paths:
  - "**/*.rs"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on every Rust file · the rules that matter most; each line cites the ids that hold the detail -->
# Rust rules digest

1. A rule marked `check` is enforced by a lint, test or script that `scripts/quality-gate.sh` or CI runs; a `review` rule is for the reviewer. Lint decisions: `docs/decisions/0002-lint-profile.md`.
2. Errors crossing a module are `thiserror` enums that keep their cause; never `Result<_, String>` in a function signature. An async result in a `Message` carries the `Display` string built at the `Task` boundary (ADR-0004), a small `Clone` enum only where the receiver matches on its variants. (RSERR-01, RSUI-02)
3. A secret lives in a redacting newtype and never reaches a log, error text or URL; credentials go to the OS credential store, any other secret-bearing file is created with mode 0600. (RSSEC-01, RSSEC-02, RSSEC-04, RSSEC-05)
4. HTTP clients come from `reqwest::Client::builder()` with timeouts and `https_only(true)`; TLS verification is never switched off. (RSSEC-09, RSSEC-10, RSSEC-11)
5. Views are pure; network, keyring and multi-file I/O run in a `Task`, and blocking calls inside a future go through `spawn_blocking`. (RSUI-01, RSUI-08, RSUI-09)
6. Persisted data is written to a temp file in the same directory, synced and renamed over the target, and stays readable by older and newer app versions. (RSSEC-17, RSSEC-18, RSSEC-19)
7. A test fails when its behaviour is reverted; disk tests run in a `tempfile::tempdir()`. (RSTEST-01, RSTEST-02)
8. Detail: `rust-code.md` (all Rust), `rust-errors.md` and `rust-security.md` (I/O modules), `rust-ui.md` (iced layer and threads), `rust-tests.md`, `rust-deps.md` (manifests, CI), `rust-design.md` (specs and plans).
