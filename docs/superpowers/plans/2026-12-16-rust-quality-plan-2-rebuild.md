> **Status (2026-12-23):** history — plan 2 of the Rust quality rebuild: rebuild themes and crate split (done, released with v1.13.0)

# Rust quality, plan 2: rebuild themes — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every "rebuild theme" row of ADR-0002 is clean and switched on, every `planned check` in `.claude/rules/rust-*.md` is a real check, chrono is replaced by jiff with "now" passed in, and easy_harvest is split into workspace crates; ends with the owner's manual test and the final pull request to `main` (spec §6.6, §7 step 5).

**Architecture:** Integration branch `rebuild/rust-quality` (worktree `.worktrees/rust-quality`, plan 1 merged at `dcfcdb6`). Each theme is one short branch `rebuild/<theme>` off the current `rebuild/rust-quality`, in its own worktree `.worktrees/<theme>`, merged back by the owner after review. Small mechanical themes first, then panics and errors (after an error ADR), clock (golden format tests, a time facade, clock injection, then the jiff swap), async, in-crate structure, and the crate split last (ADR + short spec + stepwise migration).

**Tech Stack:** Rust 1.100 (edition 2024, toolchain 1.100.1 in CI), clippy, rustfmt, cargo-deny 0.22.3, iced 0.14, tokio, reqwest, serde/serde_json, thiserror, jiff (replaces chrono 0.4.46), GitHub Actions, zizmor, shellcheck, cargo-machete or cargo-shear.

**Spec:** `docs/superpowers/specs/2026-12-16-rust-quality-design.md` (§6.6 rebuild rules, §7 phasing). Work list: `docs/decisions/0002-lint-profile.md` (theme table, decision rows, Amendments 1 and 2). Format and conventions: `docs/superpowers/plans/2026-12-16-rust-quality-foundation.md`. Open questions carried over: `docs/quality/checkpoint-1.md`.

## Owner decisions (2026-12-16)

Binding for every task below; they close the plan's open questions.

1. **History:** no rewrite of `rebuild/rust-quality`. Task 44 scrubs the private path and branch name from the files at HEAD only; older commits keep them. Precondition for the first push: the token-storage fix is on `main` (done, `main` 1054fa5).
2. **Logging (ADR-0004):** option (c) `tracing`, with a file writer in a per-OS local log directory (Linux state dir, Windows local app data, macOS cache dir; never the synced folder, checked at start-up); no token, password or request/response body is ever logged. Task 16 applies it. In the same task: no type that holds the API token (the settings form state and the settings messages included) derives `Debug` without redacting it; a Disconnect failure is shown in the persistent token notice, not the transient banner.
3. **Exceptions:** accepted as proposed — `drag_event` (`needless_pass_by_value`, signature fixed by iced), the `TimeEntry` booleans (mirror the Harvest API), deliberate discards — each with a reason and a budget line. `float_cmp` sites use `to_bits()`. After clock injection "today" changes on the first message after midnight; accepted (the work-day timer ticks every second).
   *Amendment 2026-12-17:* the timer does not tick every second; as ADR-0005 states, it ticks every 30 s while the window is visible and not at all while it is hidden.
4. **Workflow:** theme branches are pushed by the owner after Task 44's scrub so CI runs on Linux and Windows; the per-page UI restructure is out of scope for plan 2 (own plan later); after the split the core crates take the library profile (`missing_docs`, no panics in public functions) and the app crate keeps the application profile; fix the plan numbering in `docs/roadmap.md` as part of Task 43.
5. **chrono:** replaced by jiff (Tasks 17–24), golden tests first.
6. **Self-update signing:** not planned — accepted risk (no signing key; GitHub account protected by a passkey).

## Global Constraints

- One theme per short branch `rebuild/<theme>` off `rebuild/rust-quality`; the owner reviews and merges each branch. Never push, never merge into `main`, never merge a theme branch yourself.
- Behaviour unchanged except recorded bugs (spec §6.6). A bug found goes to the private bug register (path known to the controller; never named, described or numbered in this repo); it is fixed on `main` only if the owner calls it important. No behaviour change hides in a refactor commit; an intended change (for example a midnight-rollover detail) is named in the commit message and in the theme's ADR.
- **Gate after every commit:** `scripts/quality-gate.sh` exits 0. It runs `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` for the host and for `--target x86_64-pc-windows-gnu`, the disallowed-path probe, `cargo test --locked`, the hook test and `cargo deny check`. Zero warnings on Linux and Windows. The test count (`cargo test --locked -- --list 2>/dev/null | grep -c ': test$'`) never falls.
- A lint is switched on (its `allow` line removed from `Cargo.toml`, or a restriction lint added at `warn`) only in the commit that makes it clean on both targets. Count a lint before and after with: the number of `': warning:'` lines of `cargo clippy --all-targets --locked [--target x86_64-pc-windows-gnu] --message-format=short -- -W clippy::<lint>` on an otherwise warning-clean tree (the short format has no lint name, so a `grep` for the lint finds nothing).
- `#[expect]` budget: `tests/expect_budget.rs` fails when a lint is over **or under** its line in `expect-budget.txt`, so a task that removes sites lowers the budget in the same commit. Per branch the total only falls. A new budget line, or a rise, needs the owner's approval at the branch review and a row in ADR-0002; the only pre-approved rises are Task 1 (`match_same_arms`) and Task 23 (one clock read, ADR-0002 Amendment 1). Every `#[expect]` carries a `reason` that a reviewer can check.
- A theme branch that switches a lint on turns the matching `*(planned check: …)*` in `.claude/rules/rust-*.md` into `*(check: …)*` in the same commit, and appends one line per lint to ADR-0002's theme log (Task 1 creates the `## Amendment 3 (…): theme log` section): lint, sites fixed, `#[expect]` added or removed, commit.
- Do not touch `src/tray.rs`, the token storage functions in `src/state/settings.rs` (`Settings::load_token`, `Settings::save_token`, the token file path helper) or the logout path in `src/app/settings.rs` before Task 8 (merge of `main`). Two bug-fix branches on `main` change those areas.
- Persisted JSON (`settings.json`, `work_days/YYYY-MM.json`, `favorites.json`, `templates.json`, `team_settings.json`, `overtime_adjustments.json`, `project_budgets.json`, `project_tracking_layout.json`, `cache/*.json`, `bootstrap.json`) stays byte-identical: files sync over OneDrive between machines on different app versions. From Task 17 on, `tests/persisted_format.rs` proves it; its fixtures are never regenerated after Task 17.
- `rust-version = "1.100"`, edition 2024; no toolchain change. A new dependency or tool version is at least 3 days old (`.cargo/config.toml` `global-min-publish-age`, dependabot cooldown); the adding commit states purpose, maintainer and why std or an existing dependency does not do (EHDEP-05).
- Public repo: no private paths, no private branch names, no bug-register ids, no description of an unfixed weakness in any committed file or commit message.
- Commits: no `Co-Authored-By` trailer, no `-S`/`--no-gpg-sign` on your own initiative. Signing follows the worktree's config, which the owner sets; if a commit fails on signing, stop and ask the owner.
- Plan rules: anchor on module, function and unique string names, never on line numbers; a task over ~600 changed lines (`git diff --stat -M`) stops and reports instead of committing a larger diff.

## Review Focus

1. **A file written by the new version is read wrongly by an older version on the other laptop, or the reverse** (OneDrive sync, mixed versions). Expected: every persisted file round-trips byte-identical, before and after the jiff swap and after the store crate moves. Tests: Task 17 `persisted_files_round_trip_byte_identical`, re-run unchanged in Tasks 24 and 40.
2. **The app stays on yesterday after midnight** once "now" is passed in: window open across midnight, or hidden at midnight and shown later. Expected: the next message after midnight shows the new day, as today where views read the clock at render. Tests: Task 23 `day_rolls_over_on_first_message_after_midnight`, `hidden_window_shown_after_midnight_shows_new_day`.
3. **Typed times and dates are accepted or rejected differently after the swap** (`8:05`, `08:05`, `24:00`, ` 08:00`, `1.2.2026`, `01.02.2026`, `2026-2-1`). Expected: exactly today's chrono behaviour. Test: Task 19 `parsers_match_recorded_chrono_behaviour`, recorded under chrono and re-run unchanged in Task 24.
4. **Update check or User-Agent reports a member crate's version** after the crate split. Expected: the app's `CARGO_PKG_VERSION` everywhere. Test: Task 39 `user_agent_carries_app_version`; Task 41 the same for the installer's agent string.
5. **A removed `expect`/`panic!`/discarded `Result` turns into a crash or a silent loss**: month navigation at year boundaries (December→January, January→December), a failed save, an unavailable keyring. Expected: same navigation results as today; a failed save still shows the error banner; nothing panics. Tests: Task 10 `month_navigation_crosses_year_boundaries`, Task 11 `swiss_holidays_unchanged_1900_to_2200`, Task 13's per-site tests (for example `logout_reports_failed_token_removal`); the regression tests the `main` fixes bring in stay green after every later task.

---

## Branch and task overview

| Branch (`rebuild/…`) | Tasks | Theme |
|---|---|---|
| `match-same-arms` | 1 | ADR-0002 reversal for `match_same_arms` |
| `numerics` | 2 | casts, float comparison |
| `api-shape` | 3 | owned vs borrowed parameters |
| `ci-hardening` | 4–6 | workflows, supply chain, scripts (independent; may run in parallel with any branch) |
| `error-adr` | 7 | ADR-0004: error types per layer, reporting, logging |
| — (owner) | 8 | merge `main` into `rebuild/rust-quality`; follow-up branch `post-merge` if the merged code warns |
| `docs` | 9 | `# Errors` docs |
| `panics` | 10–11 | unwrap/expect/panic/indexing/string slicing |
| `errors` | 12–16 | discarded results, typed errors, printing |
| `clock-facade` | 17–21 | golden format tests, ADR-0005, time facade |
| `clock-inject` | 22–24 | clock injection, jiff swap, chrono removed |
| `async` | 25 | no blocking sleeps or polling on the runtime or tray thread |
| `structure` | 26–31 | visibility, parameter structs, long functions, file size |
| `arch-adr` | 32 | ADR-0006 + crate-split spec + codemap |
| `arch-untangle` | 33–36 | in-crate preparation |
| `arch-crates` | 37–42 | workspace and crate extraction (one branch per task if the owner prefers) |
| `finish` | 43–44 | checkpoint 2, scrub of private references |
| — (owner) | 45–46 | manual test Linux + Windows, final PR |

Tasks 33–42 are provisional: the crate-split spec of Task 32 is binding where it differs, and the controller voids the differing lines here in writing before Task 33 starts. Voided per the crate-split spec on 2026-12-17; see the amendment line under each task.

Every task's verification is the Gate (Global Constraints) plus the task's own checks; every task ends with the gate exiting 0 before its last commit.

---

### Task 1: Reverse the `match_same_arms` drop

**Files:** Modify `Cargo.toml` (`[lints.clippy]` "Dropped" block), `src/app/update.rs` (`EasyHarvest::update`), `expect-budget.txt`, `docs/decisions/0002-lint-profile.md`.

**Interfaces:** Produces ADR-0002 `## Amendment 3 (2026-12-…): theme log` (later tasks append to it).

- [ ] **Step 1:** Count: `match_same_arms` reports 4 findings today, all in `EasyHarvest::update` (two duplicate groups: `Message::FontLoaded(_)` / `Message::TrayMenuRefreshed` returning `Task::none()`, and `Message::QuitApp` / `Message::UpdateInstalled(Ok(()))` returning `iced::exit()`).
- [ ] **Step 2:** Remove `match_same_arms = "allow"` from `Cargo.toml`. Put `#[expect(clippy::match_same_arms, reason = "unrelated messages that happen to share a body; merging them hides the dispatch")]` on the arms clippy reports, the fewest attributes that make the gate clean (expected 2, one per group; if clippy needs one per arm, 4 — say which in the commit). Add `clippy::match_same_arms <n>` to `expect-budget.txt` (sorted).
- [ ] **Step 3:** ADR-0002: change the `clippy::match_same_arms` row to `now` with reason "owner, 2026-12-16: on, the existing groups under `#[expect]`; new duplicates are reviewed", and add Amendment 3 with the theme-log table header `| Theme | Lint | Sites fixed | #[expect] ± | Commit |` and this task's row.
- [ ] **Step 4:** Gate. Commit `lints: match_same_arms on, existing groups under expect`.

### Task 2: Numerics

**Files:** Modify `Cargo.toml`, `.claude/rules/rust-code.md` (EH-05), sites in `src/ui/mod.rs`, `src/ui/day_view.rs`, `src/state/settings.rs` (`easter_sunday`, `effective_holiday_days`, and one in its tests module), `src/stats.rs`, `src/ui/project_tracking_view.rs`, `src/ui/billable_view.rs`, `src/app/entries.rs`, `src/state/work_day.rs`, `src/app/budget_split.rs`, `src/app/settings.rs` (`float_cmp` in the profile-save arm of `update_settings`), `src/app/tests.rs`, `tests/harvest_api.rs`.

**Interfaces:** Produces, if two or more sites share a conversion, `pub(crate)` helpers in the module that owns the unit, for example `fn hours_to_minutes(h: f64) -> i64` with the rounding stated in its doc comment. No helper module named `utils` (EHDESIGN-15).

Today: `cast_possible_truncation` 22, `cast_sign_loss` 9, `cast_precision_loss` 6, `cast_possible_wrap` 1, `float_cmp` 3 (one in `update_settings`, two test asserts in `src/app/tests.rs`).

- [ ] **Step 1:** For each cast site write down the input range it can see (where the value comes from). Widening → `From`; narrowing with a known bound → `TryFrom` with the out-of-range case handled as the surrounding code already handles bad input (empty, `None`, unchanged value); an intended rounding or truncation → one named helper whose doc states it, with a unit test at the boundary values (0, negative, `.5`, the largest value the source can produce).
- [ ] **Step 2:** `float_cmp`: the two test asserts compare with a stated tolerance (`(a - b).abs() < 1e-9`). For the change check in `update_settings` use the owner's answer to checkpoint question 7 (default: compare `to_bits()`, with a test that two parses of the same input compare equal; record in the commit that `-0.0` vs `0.0` now counts as a change). No new `#[expect]` without the owner's approval.
- [ ] **Step 3:** Remove the five `allow` lines (`cast_possible_truncation`, `cast_possible_wrap`, `cast_precision_loss`, `cast_sign_loss`, `float_cmp`); EH-05 becomes `*(check: …)*`; theme-log rows.
- [ ] **Step 4:** Gate. Commits: `numerics: checked conversions` (code + tests), `lints: cast and float_cmp lints on` (Cargo.toml, rule, ADR).

### Task 3: API shape

**Files:** Modify `src/harvest/client.rs` (`HarvestClient::new`), its callers (`rg -n 'HarvestClient::new' src tests`), `src/app/subscription.rs` (`drag_event`), `Cargo.toml`, `.claude/rules/rust-code.md` (EH-06).

**Interfaces:** Produces `HarvestClient::new(token: &str, account_id: &str) -> Result<Self, HarvestError>` (was `String, String`).

- [ ] **Step 1:** Change `HarvestClient::new` to borrow; callers drop their `.clone()`/`to_string()` where it only fed this call. `tests/harvest_api.rs` keeps compiling and passing.
- [ ] **Step 2:** `drag_event` is passed to `iced::event::listen_with` as a `fn` pointer, so its signature is fixed. Make the body consume the event (match by value and move the inner value) if that clears the lint without contortion; otherwise ask the owner for a `#[expect(clippy::needless_pass_by_value, reason = "signature fixed by iced::event::listen_with")]` (+1, new budget line).
- [ ] **Step 3:** Remove `needless_pass_by_value = "allow"`; EH-06 → check; theme log.
- [ ] **Step 4:** Gate. Commit `api-shape: borrow client constructor parameters, lint on`.

### Task 4: CI hardening — workflows

**Files:** Create `tests/workflows.rs`. Modify `.github/workflows/release.yml`, `.github/workflows/ci.yml`, `scripts/quality-gate.sh`, `.claude/rules/rust-deps.md` (EHDEP-09, EHDEP-13, EHDEP-14, EHDEP-18).

**Interfaces:** Produces CI jobs `zizmor` and `macos` in `ci.yml`; gate step `zizmor`.

- [ ] **Step 1: Failing test** `tests/workflows.rs`, no YAML dependency (line scan of `run:` values, block scalars included): `every_cargo_step_is_locked` — every command line in `.github/workflows/*.yml` that runs `cargo build`, `cargo test`, `cargo clippy`, `cargo bundle` or `cargo install` contains `--locked`; `toolchain_is_pinned` — every `dtolnay/rust-toolchain` step has `toolchain:` equal to the version in `ci.yml` (today `1.100.1`), never `stable`; unit tests of the scanner on inline strings: a `run: |` block with `cargo test` on its second line is found; a comment line `# cargo test` is not. Run: `cargo test --locked --test workflows` → FAIL on `release.yml`.
- [ ] **Step 2: `release.yml`:** toolchain `1.100.1` in both jobs (comment "bump deliberately with rust-version", as `ci.yml`); `--locked` on `cargo test`, `cargo build --release`, `cargo bundle --release`. `cargo bundle` 0.12.0 accepting `--locked` is not verified on this machine: check `cargo bundle --help` (install it in the scratchpad with `cargo install cargo-bundle --version 0.12.0 --locked --root <scratch>`); if it does not take the flag, the test exempts exactly that command with a comment saying why and the step runs `cargo build --release --locked` before bundling so the lock is still checked. Run the test → PASS.
- [ ] **Step 3: zizmor.** Pick a release ≥ 3 days old; run `uvx zizmor@<version> .github/workflows` locally. Fix every finding in the workflow (for example `persist-credentials: false`, cache steps in the release workflow, permissions) unless the fix changes what a release publishes; a finding left in place gets an inline `# zizmor: ignore[<audit>]` with the reason, and the owner sees the list at review. Add job `zizmor` to `ci.yml` (pinned action by full commit sha, or `uvx zizmor@<version> --format=github`), and a gate step that runs zizmor when `uvx` is available and says "skipped: uvx missing" otherwise. EHDEP-13, EHDEP-14, EHDEP-18 → `*(check: zizmor <audit>, CI job zizmor and scripts/quality-gate.sh)*`; EHDEP-09 → `*(check: tests/workflows.rs)*`.
- [ ] **Step 4: macOS clippy job** `macos` in `ci.yml` on `macos-latest`: same toolchain pin, `cargo clippy --all-targets --locked -- -D warnings`, cache like the other jobs. It runs only when the owner pushes; note in the commit that its first result is unknown and that macOS-only findings get fixed in a follow-up on this branch (spec non-goal: beyond compiling, no macOS work).
- [ ] **Step 5:** Gate. Commits: `ci: workflow test, release toolchain pin and --locked`, `ci: zizmor job and fixes`, `ci: macOS clippy job`.

### Task 5: CI hardening — supply chain

**Files:** Modify `deny.toml`, `.github/dependabot.yml`, `.github/workflows/ci.yml` (jobs `linux`, `deny`), `scripts/quality-gate.sh`, `Cargo.toml` (`[lints.cargo]` comment), `.claude/rules/rust-deps.md` (EHDEP-03, EHDEP-06, EHDEP-08), `docs/decisions/0002-lint-profile.md`.

- [ ] **Step 1: Unused dependencies.** Install both `cargo-machete` and `cargo-shear` (versions ≥ 3 days old, `--locked`, scratchpad root) and run them on today's tree. Pick the one with no false alarm on target-specific dependencies (`gtk`, `winreg`, `windows-sys`, `tray-icon`) and build dependencies (`winresource`); record both outputs and the choice in the theme log. Add it to the gate and to job `linux`; update the `[lints.cargo]` comment. EHDEP-03 → check. Probe: add an unused dependency in a scratch copy, the tool reports it.
- [ ] **Step 2: TLS ban.** `deny.toml` `[bans] deny = [{ crate = "openssl-sys", reason = "…" }, { crate = "native-tls", reason = "…" }]` (cargo-deny 0.22 syntax; check with `cargo deny check bans`). Probe in a scratch copy: adding `native-tls` fails the check. EHDEP-08 → check.
- [ ] **Step 3: Probe crate.** `scripts/clippy-probe/Cargo.lock` comes under `cargo deny --manifest-path scripts/clippy-probe/Cargo.toml check --config deny.toml` (gate and job `deny`) and under a dependabot `cargo` entry with `directory: /scripts/clippy-probe` and the same 3-day cooldown.
- [ ] **Step 4: EHDEP-06** gets a review half: `*(check: cargo deny check, CI job deny and scripts/quality-gate.sh; review: does each ignore name its id, a reason and the theme that removes it?)*` — cargo-deny checks the id, not the reason.
- [ ] **Step 5:** Gate. Commits: `ci: unused-dependency check`, `deny: ban openssl and native-tls, check the probe lockfile`, `rules: EHDEP-06 review half`.

### Task 6: CI hardening — scripts

**Files:** Modify `scripts/check-disallowed.sh`, `scripts/*.sh`, `.claude/hooks/clippy-feedback.sh`, `scripts/quality-gate.sh`, `.github/workflows/ci.yml`, `docs/decisions/0003-agent-lint-feedback.md`. Create `scripts/test-check-disallowed.sh`, fixtures under `scripts/fixtures/check-disallowed/`.

**Interfaces:** Produces `scripts/check-disallowed.sh --extract-only <clippy.toml>` (prints the sorted banned paths or fails, without running clippy).

- [ ] **Step 1: Failing tests** in `scripts/test-check-disallowed.sh` with fixture `clippy.toml` files: a one-line array `disallowed-methods = ["a::b"]` → fails with the plain-string message; `disallowed-methods = [{ path = "a::b", reason = "x" }]` on one line → prints `a::b`; the multi-line form of today's file → prints today's 11 paths; a commented-out entry → not printed. Run → FAIL (today the awk skips the opener line and has no `--extract-only`).
- [ ] **Step 2:** Implement `--extract-only` (the extraction becomes a function the normal run also uses) and the one-line detection. Run → PASS; gate calls the test script.
- [ ] **Step 3: shellcheck** (owner installs it, or `uvx --from shellcheck-py@<version> shellcheck`): clean `scripts/*.sh` and `.claude/hooks/clippy-feedback.sh` with no behaviour change; a kept warning gets `# shellcheck disable=SCxxxx` with a reason. Gate step and job `linux` step.
- [ ] **Step 4:** ADR-0003: one sentence that the hook falls back to `$PWD` when run from a subdirectory and then fails closed without findings.
- [ ] **Step 5:** Gate. Commits: `scripts: detect one-line disallowed arrays, extraction test`, `scripts: shellcheck clean, gate and CI step`.

### Task 7: ADR-0004 — error handling per layer

**Files:** Create `docs/decisions/0004-error-handling.md`; modify `docs/decisions/README.md`, `docs/README.md`.

**Interfaces:** Produces, for Tasks 9–16 and 38–41: the error type per layer by name, which errors cross `Message` (must be `Clone`) and how, how the app reports (the error banner, `error_banner` and the per-form error fields), whether a logging crate comes in, and the rule for a deliberate discard.

- [ ] **Step 1:** Inventory (counts in the ADR, no weakness descriptions): `Result<_, String>` 29 signatures (`autostart` 10, `app/entries` 5, `app/settings` 4, `app/project_tracking` 2, `app/team` 2, one each in `app/mod`, `app/stats`, `app/unsubmitted_warning`, `app/vacation`, `tray`, `update_installer`); existing enums `HarvestError`, `InstallError`; `let_underscore_must_use` 180 (155 in test code); `print_stderr` 14; `map_err_ignore` 2.
- [ ] **Step 2:** Options per layer and the recommendation: `thiserror` enums in client, store and platform code (one per module, named `<Area>Error`); errors in `Message` as `Clone` enums or the `Display` string built at the `Task` boundary in the app; no `anyhow`; `#[expect(clippy::let_underscore_must_use, reason)]` only for a discard that is the intended behaviour; tests drop a returned `Task` with `drop(…)`. Logging, as options for the owner (checkpoint question 2): (a) no logging crate, all reports go to the UI and the remaining stderr lines go through one `report` function with one `#[expect]`; (b) the `log` facade with a small file logger in the data directory; (c) `tracing`. State cost, dependency count and what a user can send in a bug report for each.
- [ ] **Step 3:** `status: proposed`; index rows. Commit `docs: ADR-0004 error handling per layer`. The owner decides the open options before Task 12 starts.

Note: ADR-0004's measured counts (17 `Result<_, String>` signatures; `let_underscore_must_use` 192 on Linux, 190 on Windows, 171 of them in tests, measured after merging `main`) replace the "Today" numbers of this plan.

### Task 8: Merge `main` into `rebuild/rust-quality` (owner) and make it clean

**Precondition:** both bug-fix branches (tray thread, token storage) and the template-chips change are merged into `main` by the owner (done: `main` 1054fa5, pushed 2026-12-16). Tasks 9–46 wait for this task; Tasks 1–7 do not.

- [ ] **Step 1 (owner):** `git merge main` on `rebuild/rust-quality`, signed by the owner. Conflicts in docs or lint config are resolved toward the integration branch; conflicts in code toward the fix.
- [ ] **Step 2:** On branch `rebuild/post-merge` off the merge: run the gate. The fix commits were written against `main`'s default clippy, so the profile may warn on them; fix those warnings without changing the fix's behaviour (its regression tests stay green and unchanged). No new `#[expect]`.
- [ ] **Step 3:** Re-measure the theme lints (command in Global Constraints) and update the counts in later tasks' "Today" lines in this plan if they moved; commit `plan 2: counts after merging main`.
- [ ] **Step 4:** Gate. Commit `lints: clean the merged fixes`. Owner review and merge.

### Task 9: Docs — `# Errors` sections

**Files:** Modify the 43 sites of `missing_errors_doc` (`src/harvest/client.rs` 15; `src/state/*` `save`/`load` functions, `src/state/io.rs`, `src/update_installer.rs`, `src/autostart.rs`, `src/app/settings.rs`), `Cargo.toml`.

- [ ] **Step 1:** Each public function returning `Result` gets a `# Errors` section naming each error variant (or, for `String` errors still there, each failure) and when it occurs, read from the code, not guessed. Signatures do not change.
- [ ] **Step 2:** Remove `missing_errors_doc = "allow"`; theme log.
- [ ] **Step 3:** Gate. Commit `docs: # Errors sections, missing_errors_doc on`.

### Task 10: Panics — date construction

**Files:** Create `src/time.rs` (added to `src/lib.rs`). Modify `src/app/tasks.rs` (month range in the year-balance task), `src/app/update.rs` (`update_navigation`, previous/next month), `src/stats.rs` (month and year bounds), `src/ui/day_view.rs` (month grid), `src/unsubmitted.rs` (last month's end), `src/state/settings.rs` (`effective_holiday_days`).

**Interfaces:** Produces in `crate::time` (chrono types for now; Task 19 wraps them):
- `pub fn month_start(year: i32, month: u32) -> Option<NaiveDate>`
- `pub fn next_month_start(year: i32, month: u32) -> Option<NaiveDate>`
- `pub fn month_end(year: i32, month: u32) -> Option<NaiveDate>`
- `pub fn year_bounds(year: i32) -> Option<(NaiveDate, NaiveDate)>` (1 January, 31 December)
- `pub fn shift_month(first_of_month: NaiveDate, delta: i32) -> Option<NaiveDate>`

- [ ] **Step 1: Failing tests** in `src/time.rs`: `month_navigation_crosses_year_boundaries` (`shift_month(2026-12-01, 1) == 2027-01-01`, `shift_month(2026-01-01, -1) == 2025-12-01`); `month_end` of February 2024 is the 29th, of February 2026 the 28th; `month_start(2026, 13) == None`, `month_start(2026, 0) == None`; `year_bounds(2026)`.
- [ ] **Step 2:** Implement with chrono's checked constructors; replace the 18 `expect` sites on date construction with the helpers. A `None` at a call site is handled as that code already treats an empty range (no entries, unchanged view, task returns early); write the handling down per site in the commit message.
- [ ] **Step 3:** Gate. Commit `panics: checked date construction helpers`.

### Task 11: Panics — the rest, lints on

**Files:** Modify `src/state/settings.rs` (`easter_sunday`, `swiss_public_holidays`, `effective_holiday_days`), `src/app/budget_split.rs`, `src/autostart.rs`, `src/state/persistence.rs` (`WorkDayStore::save`), `src/app/entries.rs` (3 indexing sites), `src/state/project_tracking_layout.rs`, `src/ui/project_tracking_view.rs` (palette index), `src/ui/mod.rs` (hour-string parsing), `tests/routing.rs`, `build.rs`, `Cargo.toml`, `.claude/rules/rust-code.md` (EH-03), `.claude/rules/rust-errors.md` (EHERR-06).

Today (non-test): `expect_used` 21 (18 done in Task 10, plus `budget_split`, `autostart`, `persistence`, and 1 in `build.rs`), `unwrap_used` 2, `panic` 2, `string_slice` 2 (+5 in `tests/routing.rs` helper code), `indexing_slicing` 5, `missing_panics_doc` 6.

- [ ] **Step 1:** Each site gets a test for the input that would have hit it, if one is reachable (that is a bug: private register first, then fix), and is rewritten without a panic: `.get()`, `split_once`, `?` into an existing error path, or a total function. `easter_sunday` returns the date without a panic path (the computed month and day are valid by construction; express it with `month_start`-style checked constructors and return `Option`, `swiss_public_holidays` skips nothing today and must return the same list for 1900–2200 — test `swiss_holidays_unchanged_1900_to_2200` compares against today's output captured before the change). `build.rs` follows the same rule (cargo reports a build-script error instead of a panic message). The `many_single_char_names` `#[expect]` on the Easter algorithm stays.
- [ ] **Step 2:** Turn on `unwrap_used`, `expect_used`, `panic`, `string_slice`, `indexing_slicing` (restriction lints, `warn`) and remove `missing_panics_doc = "allow"`. EH-03 and EHERR-06 → check. Checkpoint question 7 (indexing): fixed in code, lint crate-wide; the crate split may narrow it to parsing crates (ADR-0006).
- [ ] **Step 3:** Gate. Commits: `panics: remove the remaining panic paths`, `lints: panic lints on`.

### Task 12: Errors — discarded `Task`s in tests

**Files:** Modify `src/app/tests.rs` (169 sites), `tests/expect_budget.rs` (2 `writeln!` discards).

- [ ] **Step 1:** In `src/app/tests.rs` replace `let _ = app.update…(…);` with `drop(app.update…(…));` (the test asserts on state; the returned `Task` is not run), as ADR-0004 decides. In `tests/expect_budget.rs` the two `let _ = writeln!(…)` into a `String` are rewritten without a discard in a form the profile accepts outside `#[test]` functions (they sit in a helper, where `expect_used` from Task 11 applies): build the lines and `join` them.
- [ ] **Step 2:** `cargo clippy --all-targets --locked -- -W clippy::let_underscore_must_use` shows no site in test code on either target. Gate. Commit `tests: drop returned tasks explicitly`.

### Task 13: Errors — discarded results in non-test code

**Files:** Modify `src/tray.rs`, `src/app/settings.rs` (logout and data-directory move), `src/autostart.rs`, `src/app/tasks.rs` (project cache save, cleanup delete), `src/update_installer.rs`, `src/state/settings.rs`, `src/main.rs`, `src/app/update.rs` (opening the releases URL), `Cargo.toml`, `.claude/rules/rust-code.md` (RSERR-03).

Today: 21 sites on Linux, 19 on Windows (measured after Task 8; `src/tray.rs` 14/13, `src/autostart.rs` 2/0, `src/main.rs` 0/1, one each in `src/app/settings.rs`, `src/app/update.rs`, `src/update_installer.rs`, two in `src/app/tasks.rs`).

- [ ] **Step 1:** Per site decide, per ADR-0004: report (error banner or the form's error field; or the chosen logger), propagate, or a reasoned `#[expect(clippy::let_underscore_must_use, reason = "…")]` when ignoring is the behaviour today and stays it (for example best-effort cleanup). Decisions follow the ADR-0004 discard table (handle, log at `warn`, or `#[expect]` with a reason; test code uses `drop(task)`). Behaviour stays the same except two named changes: the vacation rollback (`submit_vacation_task`, `delete_time_entry` while undoing a failed booking) reports a partial result, and its error text is the ADR-0004 sentence (`{e} — some days could not be removed again; check Harvest.`); a failed `ProjectCache::save` and similar logged discards add a log line only. List each site and its decision in the commit message. Drop the review-finding ids from the comments you rewrite (for example the one above the rollback in `submit_vacation_task`). Tests: one per site whose handling changed, named after the site (`logout_reports_failed_token_removal`, …); for the token paths the regression tests from Task 8 stay green.
- [ ] **Step 2:** Turn on `let_underscore_must_use`; RSERR-03 → check; `#[expect]` added here are listed for the owner (budget line `clippy::let_underscore_must_use <n>`).
- [ ] **Step 3:** Gate. Commits: `errors: handle or reason every discarded result`, `lints: let_underscore_must_use on`.

### Task 14: Errors — typed errors in platform code

**Files:** Modify `src/autostart.rs` (`enable`, `disable`, per-OS modules), `src/tray.rs` (ready channel), `src/update_installer.rs` (`http_get`), their callers in `src/app/` and `src/main.rs`.

**Interfaces:** Produces the platform error enums ADR-0004 names: `autostart::AutostartError`, `tray::TrayError`, `update_installer::UpdateError` (new, for `http_get` and `download_bytes`); `InstallError` stays as it is (`Clone`, `String` fields, the one error the app matches on). Each new enum is `#[derive(Debug, thiserror::Error)]` with its I/O cause as `#[source]`; it crosses a `Message` as its `Display` string, built at the `Task` boundary, not as a `Clone` enum.

- [ ] **Step 1:** Tests: each enum's `Display` text equals the string the code shows today for that failure (the user sees the same message; the exception is `InstallError`, whose cause is logged before it becomes a string); one test per variant that can be produced without the OS (for example a path without parent).
- [ ] **Step 2:** Replace `Result<_, String>` in these modules; callers format as before. Both targets compile (the Windows `autostart` module is checked only by the Windows clippy run).
- [ ] **Step 3:** Gate. Commit `errors: typed errors in autostart, tray and installer`.

### Task 15: Errors — typed errors in the app

**Files:** Modify `src/state/io.rs` and the `state` store modules (`StoreError`, `Loaded`), `src/harvest/client.rs` (`HarvestError::Api`), `src/app/entries.rs`, `src/app/settings.rs` (incl. the `map_err_ignore` site and `migrate_data_files`), `src/app/project_tracking.rs`, `src/app/team.rs`, `src/app/stats.rs` (incl. the `map_err_ignore` site), `src/app/unsubmitted_warning.rs`, `src/app/vacation.rs`, `src/app/mod.rs` (`Message::CurrentUserLoaded`), `Cargo.toml`, `.claude/rules/rust-errors.md` (EHERR-03).

- [ ] **Step 1:** As Task 14 for the app's `Result<_, String>` signatures, following ADR-0004: one validation enum per validating module (`ProfileError`, `CarryoverError`, `AdjustmentError`, `BudgetError`, `VacationEntriesError`) with `Display` equal to today's text; `report(e: &(dyn std::error::Error + 'static)) -> String` (new, `pub(crate)` in `app`) logs the error and returns its `Display` string, with the `path` field for a `StoreError` (`StoreError::path`); a `Message` carries a `String` built by `report` at the `Task` boundary (no `Clone` enum rule except `InstallError`); a `JoinError` from `spawn_blocking` is logged and reported, never unwrapped. The store layer's `StoreError` (13 signatures and `migrate_data_files`) and `TokenStoreError` on `thiserror` (hand-written redacting `Debug` kept, with a test) land in this task or its split part. Displayed texts unchanged (tests compare them), including the data-folder migration banner that `migrate_data_files`' `Vec<StoreError>` is rendered into (ADR-0004 gives the prefixes); the log event for a `StoreError` carries the file path as a structured field, `Display` does not. `map_err` closures keep the cause.
- [ ] **Step 1b:** User-visible changes, each named in its own commit message, texts as ADR-0004 gives them: `HarvestError::Api { status }` displays `API error ({status})` (the variant keeps no response body); a corrupt persisted file is backed up to `<file>.json.corrupt` and the load falls back to defaults: `load_json_checked` returns `Result<Loaded<T>, StoreError>`, `load_json` returns `Loaded<T>`, the store `load` functions ADR-0004 lists return `(Self, Option<PathBuf>)`, and `EasyHarvest::new` collects the backup paths into one `error_banner` (`Some saved data could not be read and was reset. Backups: …`; the month change and the data-folder change report their own); tests: a corrupt file at start-up gives one banner naming its backup, a missing file gives none.
- [ ] **Step 2:** Turn on `map_err_ignore`; EHERR-03 → check. If this task passes ~600 changed lines, split by file group (`entries` + `settings` first) and commit each part green.
- [ ] **Step 3:** Gate. Commits: `errors: typed errors in app handlers`, `lints: map_err_ignore on`.

### Task 16: Errors — printing

**Files:** Modify `src/app/mod.rs`, `src/app/unsubmitted_warning.rs`, `src/state/io.rs`, `src/state/persistence.rs`, `src/tray.rs` (the 14 `eprintln!`); create `src/secret.rs` (`ApiToken`) and modify `src/lib.rs`, `src/state/token.rs`, `src/harvest/client.rs`, `src/app/settings.rs` (token form, Disconnect); `Cargo.toml` (and a logging dependency if ADR-0004 chose one), `.claude/rules/rust-errors.md` (EHERR-05).

- [ ] **Step 1:** Apply the ADR-0004 logging decision (`tracing`) to all 14 sites; same information as today. Setup: `tracing-subscriber` (default features off; `fmt`, `std`, `registry`, `tracing-log`) and `tracing-appender`, a `Targets` filter (`easy_harvest` at `info`, others at `warn`), a blocking daily rolling file writer with a named `LOG_FILES_KEPT`, and a `std::panic::set_hook` that logs the panic and calls the previous hook. Log directory per OS: Linux `dirs::state_dir()`, Windows `dirs::data_local_dir()`, macOS `dirs::cache_dir()`, each plus `easy_harvest/logs`; at start-up it is checked not to be the data directory or under it (otherwise logging is off for the run and `error_banner` shows one notice, "Logging is off: the log folder is inside the data folder." (named user-visible change, in the commit message)); start-up order and the `None` case as ADR-0004 gives them; an unwritable directory means no log file, never a panic. No secret or body is logged. EHDEP-05 commit message, `cargo deny check` green, licenses unchanged or one commented `allow` line.
- [ ] **Step 1b:** Secrets: `ApiToken(String)` newtype in the new leaf module `src/secret.rs` (`crate::secret::ApiToken`, no `use crate::`; it moves to the core crate in the split, because the client and the token store both use it) whose `Debug` and `Display` print `<redacted>` and whose `expose()` is the only access, used in the settings form state, `SettingsMsg::TokenChanged`, `TokenLoad`, `HarvestClient::new`, `token::save` and `CredentialStore::set` (the holders keep `derive(Debug)`; no hand-written `Debug` per type); `HeaderValue::set_sensitive(true)` on the `Authorization` header; a test that `format!("{:?}", …)` of the form state and of a `TokenChanged` message contains no token. Drop the review-finding ids from the comments you rewrite in `src/harvest/client.rs` (`HarvestClient::new`, `HarvestError::InvalidHeader`). A Disconnect failure shows in the persistent token notice, not the transient banner (named user-visible change, in the commit message; test).
- [ ] **Step 2:** Turn on `print_stdout` and `print_stderr`; EHERR-05 → check (rewrite its "until a logging crate is chosen" clause to the decision).
- [ ] **Step 3:** Gate. Commits: `errors: one reporting path for diagnostics`, `lints: print lints on`.

### Task 17: Golden tests on persisted files (before any time change)

**Files:** Create `tests/persisted_format.rs`, `tests/fixtures/persisted/` (one file per persisted kind, same relative paths as in a data directory, e.g. `work_days/2026-11.json`, `cache/project_assignments.json`).

**Interfaces:** Produces test `persisted_files_round_trip_byte_identical` and the fixture set that Tasks 24 and 40 must pass unchanged.

- [ ] **Step 1:** Fixture generator: an `#[ignore]`d test `generate_persisted_fixtures` that builds synthetic but complete values (every field set, at least one `Option` `None` and one `Some`, a time with non-zero seconds where the type allows it, a cache `fetched_at` with sub-second precision, a legacy project-budget file in the old format) and writes them with today's `save` functions (`WorkDayStore::save`, `Favorites::save`, … ; for `bootstrap.json`, whose `load`/`save` use a fixed path, `serde_json::to_string_pretty` exactly as `Bootstrap::save` does). Run it once into `tests/fixtures/persisted/`. No real user data: no real names, projects, ids or tokens.
- [ ] **Step 2:** `persisted_files_round_trip_byte_identical`: copy the fixture tree into a `tempfile` directory, `load` each kind through its public function, `save` it back, compare bytes with the fixture. `settings_written_by_this_version_loads_in_fixture_form`: a value built in code serialises to the fixture bytes. If a field does not round-trip today (for example a value recomputed on load), the test documents it by name and compares the rest; the owner sees the list at review.
- [ ] **Step 3:** The owner may run the round-trip once against a copy of his real data directory with `EASY_HARVEST_FORMAT_DIR=<copy> cargo test --test persisted_format -- --ignored real_data_round_trips`; nothing from it is committed.
- [ ] **Step 4:** Gate. Commit `tests: golden round-trip tests on persisted files` (records the commit sha in the test file's header comment as the fixture source).

### Task 18: ADR-0005 — time handling

**Files:** Create `docs/decisions/0005-time-handling.md`; index rows in `docs/decisions/README.md`, `docs/README.md`.

**Interfaces:** Produces the decisions Tasks 19–24 implement.

- [ ] **Step 1:** Record: chrono is replaced by jiff (owner, 2026-12-16; chrono's unmaintained advisory `RUSTSEC-2026-0543` is public); the seam is a time facade `crate::time` with newtypes (`Date`, `Time`, `Timestamp`, `LocalDateTime`, `Weekday`), so the swap changes one module; the facade's serde output is the fixture format of Task 17. Clock injection: domain and `state` functions take `today: Date` or `now: LocalDateTime`; `EasyHarvest` holds `clock: Clock` (`System` or `Fixed(LocalDateTime)` for tests) and `now: LocalDateTime`, refreshed at the top of `EasyHarvest::update` and on the existing 30 s tick; views read `state.now`. Midnight semantics: today the view reads the clock at every render; after the change the first message after midnight moves the day (renders happen after messages), which the owner accepts or rejects here. `Instant::now` (2 non-test sites, monotonic elapsed time) stays allowed. The only system-clock read is `time::system_now()` with one `#[expect(clippy::disallowed_methods)]`; it moves to the app crate at the crate split. Windows: jiff's time-zone source on Windows (check the `tzdb-bundle-platform`/platform features of the chosen version) gives the same local date as chrono's `Local` — verified by the owner's manual test (Task 45).
- [ ] **Step 2:** `status: proposed`. Commit `docs: ADR-0005 time handling`. Owner decides before Task 19.

### Task 19: Time facade — types, parsers, `state`

**Files:** Modify `src/time.rs`; `src/state/settings.rs`, `src/state/work_day.rs`, `src/state/persistence.rs`, `src/state/cache.rs`, `src/state/project_budgets.rs`, `src/state/team.rs`.

**Interfaces:** Produces in `crate::time` (chrono inside, never in a public signature):
- `Date`: `new(year: i32, month: u32, day: u32) -> Option<Date>`, `year() -> i32`, `month() -> u32`, `day() -> u32`, `weekday() -> Weekday`, `add_days(i64) -> Option<Date>`, `days_until(Date) -> i64`, `iso() -> String` (`%Y-%m-%d`), `swiss() -> String` (`%d.%m.%Y`), `slash() -> String` (`%Y/%m/%d`), `month_abbrev() -> &'static str` (`%b`), `parse_iso(&str) -> Option<Date>`, `parse_swiss(&str) -> Option<Date>`.
- `Time`: `new(h: u32, m: u32, s: u32) -> Option<Time>`, `hh_mm() -> String`, `parse_hh_mm(&str) -> Option<Time>`, `minutes_until(Time) -> i64`.
- `Timestamp` (UTC instant), `LocalDateTime { date(), time() }`, `Weekday` (own enum, Monday first).
- `Debug`/`Display` delegate to the inner value; `Serialize`/`Deserialize` delegate (same JSON as today); `Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash`.
- Task 10's helpers move onto these types. More methods as call sites need them, each with a test.

- [ ] **Step 1: Failing test** `parsers_match_recorded_chrono_behaviour`: a table of inputs for `Time::parse_hh_mm` (`"8:05"`, `"08:05"`, `"24:00"`, `" 08:00"`, `"08:5"`, `"0805"`, `""`) and for `Date::parse_swiss`/`parse_iso` (`"1.2.2026"`, `"01.02.2026"`, `"31.02.2026"`, `"2026-2-1"`, `"2026-02-01"`), each with the result chrono's `parse_from_str` with today's pattern gives — computed in the test's first run and then written into the table as literals, so the table no longer depends on chrono.
- [ ] **Step 2:** Implement the facade; port the `state` modules to it. `tests/persisted_format.rs` passes unchanged.
- [ ] **Step 3:** Gate. Commit `time: facade types, state on the facade`.

### Task 20: Time facade — domain and UI

**Files:** Modify `src/stats.rs`, `src/unsubmitted.rs`, `src/app/budget_split.rs`, `src/ui/day_view.rs`, `src/ui/stats_view.rs`, `src/ui/vacation_view.rs`, `src/ui/settings_view.rs`, `src/ui/team_view.rs`, `src/ui/mod.rs`.

- [ ] **Step 1:** Port to `crate::time`; formatting through the facade's named formatters. Existing tests unchanged and green.
- [ ] **Step 2:** Gate. Commit `time: domain and views on the facade`.

### Task 21: Time facade — app and integration tests

**Files:** Modify `src/app/*.rs` (incl. `tests.rs`; `tasks.rs` has most sites), `tests/harvest_api.rs`.

- [ ] **Step 1:** Port; afterwards `rg -n 'chrono' src tests build.rs` matches only `src/time.rs`.
- [ ] **Step 2:** Gate. Commit `time: app on the facade, chrono confined to src/time.rs`.

### Task 22: Clock injection — domain and state

**Files:** Modify `src/stats.rs`, `src/unsubmitted.rs`, `src/state/cache.rs` (`fetched_at`, freshness check), `src/state/project_budgets.rs` (current year), `src/time.rs`, callers in `src/app/`.

**Interfaces:** Produces `time::system_now() -> LocalDateTime` and `time::system_timestamp() -> Timestamp` (the only clock reads); every function in `stats`, `unsubmitted`, `state::*` that read the clock takes `today: Date`, `now: LocalDateTime` or `now: Timestamp` instead.

- [ ] **Step 1:** Tests with fixed dates for each changed function (cache freshness exactly at 24 h, project budgets on 31 December and 1 January).
- [ ] **Step 2:** Implement; callers pass `time::system_now()` for now (Task 23 replaces that with `state.now`).
- [ ] **Step 3:** Gate. Commit `clock: domain and state take now as a parameter`.

### Task 23: Clock injection — app and views, ban the reads

**Files:** Modify `src/app/mod.rs` (`EasyHarvest` fields `clock`, `now`; `new`), `src/app/update.rs` (`update` refreshes `now`), `src/app/*.rs` handlers, `src/ui/*.rs` (read `state.now`), `src/app/tests.rs`, `clippy.toml`, `scripts/clippy-probe/` (call each banned path), `expect-budget.txt`, `.claude/rules/rust-code.md` (EH-14), ADR-0002.

**Interfaces:** Produces `pub enum Clock { System, Fixed(LocalDateTime) }` with `fn now(&self) -> LocalDateTime`; tests build the app with `Clock::Fixed`.

- [ ] **Step 1: Failing tests** in `src/app/tests.rs`: `day_rolls_over_on_first_message_after_midnight` (fixed clock 23:59:59 on day D, advance to 00:00:01, send `WorkDayMsg::Tick` → `state.now.date() == D+1` and the day view's date is D+1); `hidden_window_shown_after_midnight_shows_new_day` (window hidden, clock advanced past midnight, the show-window message → new day); `timer_running_across_midnight_keeps_its_start_day` (as today's behaviour, read it before writing the assertion).
- [ ] **Step 2:** Implement per ADR-0005; tests use `Clock::Fixed` instead of reading the clock (the 8 reads in `src/app/tests.rs` and the reads in `tests/harvest_api.rs` become fixed dates unless a live-API test needs today, then it uses `time::system_now()`).
- [ ] **Step 3:** `clippy.toml` `disallowed-methods`: `chrono::Local::now`, `chrono::Utc::now`, `std::time::SystemTime::now`, each with reason and replacement `time::system_now()`; the probe calls each; `time::system_now`/`system_timestamp` carry the only `#[expect(clippy::disallowed_methods, reason = "the one place that reads the system clock (ADR-0005)")]` (budget line `clippy::disallowed_methods 2`, or 1 if one function serves both). EH-14 → check.
- [ ] **Step 4:** Gate. Commits: `clock: the app holds now and refreshes it per message`, `lints: ban direct clock reads`.

### Task 24: Swap chrono for jiff

**Files:** Modify `Cargo.toml`, `Cargo.lock`, `src/time.rs`, `clippy.toml` (ban paths become `jiff::Zoned::now`, `jiff::Timestamp::now`, `std::time::SystemTime::now`), `scripts/clippy-probe/Cargo.toml` + `src/lib.rs` + `Cargo.lock`, `deny.toml` (remove the `RUSTSEC-2026-0543` ignore), ADR-0002 (theme `clock` row → done), ADR-0005 (`accepted` once the owner merges).

- [ ] **Step 1:** Add jiff (version ≥ 3 days old, `serde` feature; EHDEP-05 message). Reimplement the facade on jiff; serde through jiff's formats only if Task 17's fixtures stay byte-identical, else explicit `serialize_with`/`deserialize_with` that write today's text.
- [ ] **Step 2:** Unchanged and green: `persisted_files_round_trip_byte_identical`, `parsers_match_recorded_chrono_behaviour`, the midnight tests. `git diff <Task 17 commit> -- tests/fixtures/persisted` is empty.
- [ ] **Step 3:** Remove chrono; `cargo tree -i chrono --target all` finds nothing; remove the advisory ignore; `cargo deny check` green (jiff's license is in the allow list; a new one gets a commented line).
- [ ] **Step 4:** Gate. Commits: `time: facade on jiff`, `deps: remove chrono and its advisory ignore`.

### Task 25: Async

**Files:** Modify `src/tray.rs` (whatever polling remains after the `main` fix), futures in `src/app/tasks.rs` and `src/update_installer.rs` that call blocking functions (`std::fs`, `keyring`, `ProjectCache::save`), `clippy.toml`, `scripts/clippy-probe/`, `.claude/rules/rust-ui.md` (RSUI-10), ADR-0002.

- [ ] **Step 1:** Re-read `src/tray.rs` after Task 8. Remaining `std::thread::sleep` loops become a blocking receive on the channel the loop polls (or the event source's own blocking wait); the tray behaves the same (menu, click, quit). Linux manual check by the owner at review: CPU idle with the window hidden.
- [ ] **Step 2:** Blocking calls inside `async` blocks run through `tokio::task::spawn_blocking`; list them in the commit. Test where one can run without the OS.
- [ ] **Step 3:** Ban `std::thread::sleep` in `clippy.toml` (reason, replacement); probe; RSUI-10 → check; `Instant::now` decision from ADR-0005 noted in ADR-0002.
- [ ] **Step 4:** Gate (both targets: the Windows tray path compiles only there). Commit `async: no sleeping or blocking on runtime threads, sleep banned`.

### Task 26: Structure — visibility, parameter structs, bools, dead fields

**Files:** Modify `src/autostart.rs`, `src/app/budget_split.rs`, `src/app/project_tracking.rs` (`unreachable_pub`, 12 sites), `src/state/project_budgets.rs` (`LegacyProjectBudget`), `src/app/tasks.rs` (`year_balance_and_holidays`), `src/stats.rs` (`year_to_date_balance`), `src/app/mod.rs` (`EasyHarvest`), `src/app/settings.rs` (`SettingsFormState`), `src/harvest/models.rs` (`TimeEntry`), `Cargo.toml`, `expect-budget.txt`, `.claude/rules/rust-design.md` (EHDESIGN-10).

**Interfaces:** Produces `stats::YearBalanceInput` (or the name that fits) as the parameter struct of `year_to_date_balance`; the task's own struct for `year_balance_and_holidays`.

- [ ] **Step 1:** `unreachable_pub` → `pub(crate)` (both targets; `autostart` has per-OS modules). Turn on `unreachable_pub` (`[lints.rust]`); EHDESIGN-10 → check.
- [ ] **Step 2:** Delete the two unused fields of `LegacyProjectBudget` (serde ignores unknown fields there; the legacy fixture of Task 17 still loads). Budget `dead_code` −2.
- [ ] **Step 3:** Parameter structs for the two `too_many_arguments` functions; budget −2 (line removed).
- [ ] **Step 4:** `struct_excessive_bools`: group related flags of `EasyHarvest` and `SettingsFormState` into small enums or structs where they encode one state; `TimeEntry` mirrors the Harvest API — owner decides (open question) between an `#[expect]` with the reason "mirrors the API object" and a `serde`-mapped enum. Remove the `allow` line.
- [ ] **Step 5:** Gate. Commits: `structure: narrow visibility, unreachable_pub on`, `structure: parameter structs, dead legacy fields`, `structure: struct_excessive_bools on`.

### Task 27: Structure — long functions, app dispatch (part 1)

**Files:** `src/app/update.rs` (`update`, `update_navigation`), `src/app/mod.rs` (`EasyHarvest::new`), `src/app/entries.rs` (`update_entries`, `submit_entry`), `src/app/work_day.rs` (`update_work_day`), `src/app/view.rs` (`nav_bar`).

- [ ] **Step 1:** Split each function under 100 lines by step or by message group (a dispatcher arm calls a named method `fn on_<message>(&mut self, …) -> Task<Message>`); no logic change, existing tests green; `git diff -M --stat` reviewed for moved-only blocks.
- [ ] **Step 2:** Gate. Commit `structure: split long app dispatch functions (1/2)`.

### Task 28: Structure — long functions, app dispatch (part 2)

**Files:** `src/app/project_tracking.rs` (`update_project_tracking`), `src/app/settings.rs` (`update_settings`), `src/app/stats.rs` (`update_stats`), `src/app/team.rs` (`update_team`), `src/app/vacation.rs` (`update_vacation`), `src/app/tests.rs` (`vacation_submit_prefers_non_billable_project`).

- [ ] **Step 1:** As Task 27. Gate. Commit `structure: split long app dispatch functions (2/2)`.

### Task 29: Structure — long view functions (part 1)

**Files:** `src/ui/day_view.rs` (`date_picker_view`, `work_day_strip`, `entry_row`, `entry_form_view`), `src/ui/stats_view.rs` (`build_monthly_breakdown`), `src/ui/billable_view.rs` (`view`).

- [ ] **Step 1:** Split into named sub-view functions returning `Element<'_, Message>`; same widget tree (no visual change — owner glance at review). Gate. Commit `structure: split long view functions (1/2)`.

### Task 30: Structure — long view functions (part 2), lint on

**Files:** `src/ui/settings_view.rs` (`team_member_settings_card`, `wizard_profile`, `holiday_tasks_section`, `roster_picker_el`), `src/ui/vacation_view.rs` (`vacation_form_view`, `view`), `src/ui/project_tracking_view.rs` (`budget_form`), `Cargo.toml`, `.claude/rules/rust-code.md` (EH-15).

- [ ] **Step 1:** As Task 29; then remove `too_many_lines = "allow"` (26 functions today, none left); EH-15 → check; theme log.
- [ ] **Step 2:** Gate. Commits: `structure: split long view functions (2/2)`, `lints: too_many_lines on`.

### Task 31: Structure — file-size ratchet

**Files:** Create `tests/file_size.rs`, `file-size-budget.txt`; modify `.claude/rules/rust-design.md` (EHDESIGN-15).

**Interfaces:** Produces `file-size-budget.txt`: `<path> <max lines>` for each non-test `.rs` file over 800 lines today, sorted; the test walks `src/` (later also `crates/`).

- [ ] **Step 1: Failing tests** in `tests/file_size.rs`: the counter skips `#[cfg(test)] mod tests { … }` blocks and files named `tests.rs`; `file_size_budget_holds` fails for a file over 800 lines that has no budget line, for a file over its budget, and for a budget line above the file's current size (ratchet, as `expect_budget.rs`). Run → FAIL.
- [ ] **Step 2:** Implement; generate the budget from today's sizes. EHDESIGN-15 → check.
- [ ] **Step 3:** Gate. Commit `structure: file-size ratchet over src`.

### Task 32: ADR-0006 crate structure, crate-split spec, codemap

**Files:** Create `docs/decisions/0006-crate-structure.md`, `docs/superpowers/specs/<date>-crate-split-design.md`; modify `docs/architecture/building-blocks.md` (codemap, invariants as absence rules with their check, EHDESIGN-17), index rows.

**Interfaces:** Produces the binding crate list, the move list per crate, the layer table the `use crate::` test of Task 33 enforces, and the decisions Tasks 33–42 consume.

- [ ] **Step 1: ADR** (options: stay one crate with module rules; 4–5 crates; finer crates), recommendation 5 crates under `crates/` plus the root app package:
  - `easy_harvest_core`: API data types (`harvest::models`), `stats`, `unsubmitted`, `app::budget_split`'s pure parts, `state::work_day`, public holidays and year carryover, the data halves of the `state` modules, `parse_semver`, `time` (without the clock reads), `secret` (`ApiToken`, ADR-0004); depends on serde, thiserror, jiff only.
  - `easy_harvest_harvest`: `HarvestClient`, `HarvestError`, injectable base URL; core, reqwest, serde_json, tokio (`time` only).
  - `easy_harvest_store`: file I/O (`state::io`, persistence, caches, bootstrap), the `load`/`save` halves, token storage; core, serde_json, keyring, dirs.
  - `easy_harvest_platform`: `autostart`, `tray` (emits its own `TrayEvent`), `update_installer` — or a separate `easy_harvest_update` crate for the installer (decide).
  - root package `easy_harvest`: `app`, `ui`, `main.rs`, `build.rs`, `assets/`, bundle metadata, the clock reads.
  Risks to record with their guard: `env!("CARGO_PKG_VERSION")`/`env!("CARGO_PKG_REPOSITORY")` resolve per crate (User-Agent, update check, installer agent) → `version.workspace = true`, `repository.workspace = true` and a test; persisted format → Task 17's test moves with the store; `release.yml`, `build.rs`, bundle metadata and `include_bytes!` paths → the root package stays where it is (no virtual manifest in this plan); test access (`src/app/tests.rs` uses crate-internal items) → move tests with their code, no blanket `pub`; orphan rule for `From` between crate errors → conversions in the app crate; Windows-only code → the Windows clippy run covers each crate.
- [ ] **Step 2: Spec** (short, design-doc form): target tree, per-crate `Cargo.toml` keys (`[lints] workspace = true`, `publish = false`, `rust-version`/`edition`/`version` from the workspace), the migration steps as in Tasks 33–42 with their checks, rollback per step.
- [ ] **Step 3:** Codemap in `docs/architecture/building-blocks.md`. `status: proposed`. Commit `docs: ADR-0006 crate structure, crate-split spec, codemap`. The owner accepts before Task 33.

### Task 33: Untangle — holidays, settings load, theme, layer test

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 1, 2, 3, 4 — the layer test checks every `crate::`/`super::`/`self::` path in code (not only `use` lines), treats app and ui as one root group (no `ui` → `app` failure, theme move stays unenforced), carries transitional allowances for `tray` → `app` (until Task 34) and core `state::*` → `state::{io, error, bootstrap}`/`state::StoreError` (until Task 36), and the new module is `holidays`, which also takes `effective_holiday_days`.

**Files:** Create `src/holidays.rs` ~~(or the ADR's name)~~, `src/ui/theme.rs`, `tests/layering.rs`; modify `src/state/settings.rs` (`PublicHoliday`, `swiss_public_holidays`, `easter_sunday`, `YearCarryover` move out; `Settings::load` stops calling `autostart::is_enabled`, the caller sets the flag), `src/app/mod.rs` (palette and fonts move to `ui::theme`), callers.

**Interfaces:** Produces `tests/layering.rs::dependencies_point_one_way`: for each module in the ADR's layer table, ~~`use crate::<m>` lines name only allowed layers.~~

- [ ] **Step 1: Failing test** `dependencies_point_one_way` (fails today on the `state::settings` → `autostart` edge ~~and the `ui` → `app` constants edge~~, per ADR table).
- [ ] **Step 2:** Moves; behaviour equal (the autostart flag shown in settings is the same; test).
- [ ] **Step 3:** EHDESIGN-02 → `*(check: tests/layering.rs until the crate split, then cargo)*`. Gate. Commit per move.

### Task 34: Untangle — tray emits its own event

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 5 — no per-`Message` `TrayEvent`; `tray` exports `Tray` (`start`, `next_event`, `set_phase`) and `TrayEvent { Action(TrayAction), PhaseChanged }`, and the iced `Recipe`, state machine and message mapping move to `app::subscription` so `tray` names no iced.

**Files:** Modify `src/tray.rs`, `src/app/subscription.rs`, `src/app/update.rs`, `src/app/mod.rs` (`Message` tray variants).

**Interfaces:** Produces ~~`tray::TrayEvent` (one variant per today's tray `Message`)~~, mapped to `Message` in `subscription`.

- [ ] **Step 1:** `tray` no longer names `app::Message`; ~~mapping test per variant.~~ Gate (Windows target!). Commit `tray: own event type`.

### Task 35: Untangle — `state` data vs load/save (part 1)

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 6, 7, 9, 20 — load/save become free functions `store::<name>::load`/`save` in a new `src/store/` module (with `state::{io, error, bootstrap, token}`), `WorkDayStore` moves whole to `store::persistence`, the persisted-format test keeps fixture bytes and assertions but its imports and call sites change, and the file-size budget rows are renamed and re-measured.

**Files:** `src/state/settings.rs`, `src/state/work_day.rs`, `src/state/persistence.rs`, `src/state/bootstrap.rs`, `src/state/io.rs`.

- [ ] **Step 1:** Per module: data types and pure functions in one file, ~~`load`/`save` in another as the spec names them~~; the JSON is untouched (~~golden test unchanged and green~~). Gate. Commit `state: separate data from file I/O (1/2)`.

### Task 36: Untangle — `state` data vs load/save (part 2)

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 6, 7, 8, 9, 20 — as Task 35 (free functions in `src/store/`, `Settings::new(data_dir)` with a `Default` ungated until Task 38, `Settings::normalized`, `store::settings::defaults()`), plus `app::settings::migrate_data_files` moves to `src/store/migrate.rs`.

**Files:** `src/state/favorites.rs`, `templates.rs`, `team.rs`, `overtime_adjustments.rs`, `project_budgets.rs`, `project_tracking_layout.rs`, `cache.rs`.

- [ ] **Step 1:** As Task 35. Gate. Commit `state: separate data from file I/O (2/2)`.

### Task 37: Workspace root

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 10, 11, 12 — `--workspace` goes on every `cargo clippy`/`cargo test` in the gate, `ci.yml` (all three jobs), `release.yml`'s test step and `scripts/quality-baseline.sh` (and `tests/workflows.rs` requires it); the clippy hook lints the package of the edited file via `--manifest-path`; `[workspace.package]` sets `license = "GPL-3.0-or-later"` and every member uses `license.workspace = true`.

**Files:** Modify `Cargo.toml` (`[workspace]` with `members = []` for now, `[workspace.package]` version/edition/rust-version/repository/~~license~~, `[workspace.dependencies]`, `[workspace.lints]` = today's `[lints]`, root `[lints] workspace = true`), `scripts/quality-gate.sh` and `ci.yml` (~~`--workspace` on clippy and test~~ → see amendment), `tests/expect_budget.rs` and `tests/file_size.rs` (also walk `crates/`), `scripts/clippy-probe` (still its own workspace).

- [ ] **Step 1:** Behaviour and binary unchanged: `cargo build --release --locked` produces `target/release/easy_harvest`; the `workflows` test still passes. Gate. Commit `build: workspace root, no members yet`.

### Task 38: Extract `easy_harvest_core`

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 13, 14, 15, 16, 20 — core also takes `holidays` and `app::budget_split`, `harvest::models` becomes `models`, `parse_semver` stays out, `time::system_now` moves to `app` with `Timestamp::from_system_time`, the check script takes the `clippy.toml` path and checks superset and extra paths, `cargo tree` checks run for host and Windows, and core's normal dependencies are serde and jiff.

**Files:** Create `crates/easy_harvest_core/{Cargo.toml,clippy.toml,src/lib.rs,…}`; move the modules ADR-0006 lists (with their tests; ~~`time::system_now`, `parse_semver` and the holiday fixture location~~ per the amendment); temporary `pub use easy_harvest_core::… as …;` shims in `src/lib.rs` (~~all of them~~ per the amendment of the crate-split spec's Task 38 row: the nested `harvest::models` and `app::budget_split` shims sit in `src/harvest/mod.rs` and `src/app/mod.rs`); gate step and CI step for the dependency checks.

- [ ] **Step 1:** Move; shims keep paths compiling. `crates/easy_harvest_core/clippy.toml`: the root keys copied (a per-crate file replaces the root one) plus `disallowed-methods` for each function in `std::fs`, each constructor in `std::net`, `std::process::Command::new`, `std::env::var`, `std::thread::spawn` and the clock reads (EHDESIGN-04); ~~`scripts/check-disallowed.sh` also checks this file.~~
- [ ] **Step 2:** Checks: `cargo tree -p easy_harvest_core -e normal` lists no tokio, reqwest, iced, keyring, dirs, gtk, tray-icon, windows-sys, winreg (EHDESIGN-03; ~~host only~~); `cargo tree -p easy_harvest_core -e dev` has no tempfile (EHDESIGN-05). Both as a gate step and CI step. EHDESIGN-03, EHDESIGN-04, EHDESIGN-05 → check.
- [ ] **Step 3:** Gate. Commits: `core: extract crate`, `core: dependency and clippy boundary checks`.

### Task 39: Extract `easy_harvest_harvest`

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 17, 20 — `with_base_url(self, base_url: &str) -> Self` stays the builder signature (made `pub`), `new` keeps `token: &ApiToken`, and the stub uses `std::net::TcpListener`.

**Files:** Create `crates/easy_harvest_harvest/`; move `src/harvest/client.rs`; modify `tests/harvest_api.rs` (stays live-API, `#[ignore]` as today) and create a stub-server test.

**Interfaces:** Produces ~~`HarvestClient::with_base_url(token: &str, account_id: &str, base_url: &str) -> Result<Self, HarvestError>`~~; `new` calls it with today's URL.

- [ ] **Step 1: Tests:** `user_agent_carries_app_version` (in the root package: the client's User-Agent equals `concat!("EasyHarvest/", env!("CARGO_PKG_VERSION"))` of the app; member versions come from `version.workspace = true`); one request against a local stub (~~a `tokio::net::TcpListener`~~ answering a canned response; no new dependency unless the spec chose one) that checks path, auth headers and parsing.
- [ ] **Step 2:** Move, shims, gate. EHDESIGN-13 → its test named. Commit `harvest: extract client crate with injectable base URL`.

### Task 40: Extract `easy_harvest_store`

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 7, 9, 19, 20 — `WorkDayStore` is not split, `StoreError` only moves (no signature change, no new variant), the in-memory credential store sits behind feature `test-utils` (which enables core's), and "passes unchanged" means fixture bytes and assertions, not imports.

**Files:** Create `crates/easy_harvest_store/`; move the file-I/O halves, caches, bootstrap, token storage; move `tests/persisted_format.rs` and its fixtures into the crate (fixture bytes unchanged: ~~`git diff -M` shows renames only~~).

**Interfaces:** Produces `StoreError` (`thiserror`) per ADR-0004 ~~replacing `std::io::Error` in `save` signatures where the ADR says so~~.

- [ ] **Step 1:** Move; `persisted_files_round_trip_byte_identical` passes ~~unchanged~~; the token-storage regression tests from Task 8 pass unchanged. Gate. Commit `store: extract crate`.

### Task 41: Extract `easy_harvest_platform`

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 18, 20 — a separate crate `easy_harvest_update` (installer, release check, `parse_semver`) is created, the platform crate holds `autostart` and `tray` only, and the update crate reads no `env!`.

**Files:** Create `crates/easy_harvest_platform/` (and `crates/easy_harvest_update/` ~~if ADR-0006 chose it~~); move `autostart`, `tray`, ~~`update_installer`~~.

- [ ] **Step 1:** Test: the installer's agent string carries the app version (as Task 39). Move; target-specific dependencies move with their `cfg` tables; the root keeps `tray` out on macOS as today.
- [ ] **Step 2:** Gate on both targets; owner checks autostart, tray and update download on Windows at review. Commit `platform: extract crate`.

### Task 42: Finish the split

> **Amended by the crate-split spec (ADR-0006, accepted 2026-12-17):** differences 21 — `src/harvest/` and `src/state/` are already gone and the new crates already use `foo.rs` + `foo/`; the only `mod.rs` renames are `src/app` and `src/ui`.

**Files:** `src/lib.rs` (remove shims; callers use crate paths), every `mod.rs` → `foo.rs` + `foo/` (~~4 today: `src/app`, `src/harvest`, `src/state`, `src/ui`, and any in the new crates~~), `Cargo.toml` (`mod_module_files` on in `[workspace.lints]`), `tests/layering.rs` (removed; cargo now enforces the edges, note in the rule), `.claude/rules/rust-deps.md` (RSDEP-07), `.claude/rules/rust-design.md` (EHDESIGN-02, EHDESIGN-16), `docs/architecture/building-blocks.md`.

- [ ] **Step 1:** Remove shims; rename `mod.rs` files; turn on `mod_module_files`; check `cargo::missing_lints_inheritance` is active for the members (RSDEP-07 → check); re-run `unreachable_pub` across crates (items only the app uses become `pub(crate)` or move).
- [ ] **Step 2:** Codemap final; ADR-0006 `accepted` after the owner's merge. Gate. Commits: `crates: remove shims`, `crates: one module layout, mod_module_files on`.

### Task 43: Checkpoint 2

**Files:** Create `docs/quality/checkpoint-2.md`, `docs/quality/checkpoint-2-measurements.md` (from `scripts/quality-baseline.sh`, both targets); modify `docs/README.md`, `docs/roadmap.md`, `.claude/rules/rust-digest.md` (item 1 when no `planned check` is left), ADR-0002 (status per the owner), `expect-budget.txt` review.

- [ ] **Step 1:** Numbers against baseline and checkpoint 1; every theme's lints and their state; `#[expect]` total vs 6 at checkpoint 1; `rg -n 'planned check' .claude/rules` empty or each remaining one explained; dropped lints with today's counts for the owner's second look (checkpoint question 6); bug register summary as counts only.
- [ ] **Step 2:** Gate. Commit `docs: checkpoint 2`.

### Task 44: Scrub private references before the push

**Files:** `docs/superpowers/plans/2026-12-16-rust-quality-foundation.md`, `docs/superpowers/specs/2026-12-16-rust-quality-design.md`, and any other tracked file a search finds.

- [ ] **Step 1:** The controller writes the patterns to a file **outside** the repository (the home-directory path of the private evidence repository, its worktree path, and the private branch name used for the stack work; plan 1's Architecture paragraph and Task 1 show them). `git grep -nF -f <patterns file>` over the whole tree; also a search for the projects-directory prefix of absolute home paths, and `git grep -nE '\b[MP][0-9]+-F[0-9]+\b' -- src/` for review-finding ids left in comments (each one is removed, the comment keeps its explanation).
- [ ] **Step 2:** Replace each hit with a neutral wording ("the private evidence repository", "the stack branch in the private repository"); keep the meaning of the sentence. Whether the bare repository name stays in the spec is the owner's call (open question). Re-run Step 1 → no hits.
- [ ] **Step 3:** History: the strings remain in earlier commits of `rebuild/rust-quality`, which a push publishes. The owner decides before the first push: rewrite the branch's own commits (`git filter-repo --replace-text <file> --refs main..rebuild/rust-quality`, all commit ids change, the sha references in `docs/quality/*.md` are updated) or accept them in history. Commit `docs: remove private paths and branch names`.

### Task 45: Owner manual test, Linux and Windows

- [ ] **Step 1 (owner):** On a release build (`cargo build --release --locked`) on Fedora and on Windows: login with the token from the keyring; book, edit and delete an entry; start and stop the timer; work-day start, break, end; the week/month and stats views; vacation and billable pages; team view; settings save and data-directory change; tray menu (open, quit; CPU idle with the window hidden on Linux); autostart on/off; update check against the real releases (no install unless a test release exists); leave the app open across midnight once (or set the clock) and see the new day. Midnight split: leave the app running across a real midnight with the work day running (Windows and Linux): yesterday ends 24:00, today runs from 00:00, the view follows; close the app before midnight with the day running, open it the next morning: the split is there; a Harvest timer left running from yesterday shows the 'running since' notice. With the window closed to the tray, end the work day from the tray menu after a real midnight: today's record ends, yesterday's file keeps 24:00. In edit mode, type `24:00` as an end and save: the day shows 24:00 after reopening the app. Over a daylight-saving weekend (or with the clock and zone set to one), a work day running across the switch shows the right total, and typing a time the switch skips (02:30 on the spring night) is refused with a message naming the switch.
- [ ] **Step 2 (owner):** Mixed versions: the release `1.12.0` on one machine and the rebuild on the other, sharing the OneDrive data directory: edit on each, the other reads it correctly. Start the rebuild (it writes `settings.json` once to record `midnight_split_since`), then open and save settings in `1.12.0`: both versions still read the settings unchanged apart from that field, and the next rebuild start records it again.
- [ ] **Step 3:** Findings go to the private register; fixes on a branch off `rebuild/rust-quality` with a regression test before the PR.

### Task 46: Final pull request (owner)

- [ ] **Step 1 (owner):** Push `rebuild/rust-quality`; open the PR to `main`; the new CI is green (Linux, Windows, macOS, deny, zizmor, docs). Merge per the owner's choice. No release carries rebuild work before this merge (spec §6.6).
