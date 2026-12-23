> **Status (2026-12-23):** history — implementation plan for the test versions (done, released with v1.13.0)

# Test Channel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Execution starts from the merged `rebuild/rust-quality`**, i.e. after the net-hardening branch (connect timeout, `https_only`, download size cap) has merged. Branch `feat/test-channel` is rebased onto it first. Where this plan says "the update crate's shared client builder", use whatever helper that branch left in `crates/easy_harvest_update` (do not call `reqwest::Client::builder()` a third time). Anchor on function names; line numbers are never cited.

**Goal:** An opt-in "Receive test versions" setting makes the existing update banner offer `-beta.N` pre-releases; a stable release removes the betas it supersedes.

**Architecture:** The update crate gets an ordered `Version` (with optional beta number) and a `Channel`; `newer_release` picks the endpoint and the release by channel. `Settings` gains one defaulted, skip-if-false field; the app passes it to the check and re-checks on toggle. The release workflow gets a prune job that deletes superseded pre-releases.

**Tech Stack:** Rust 2024 workspace, iced, reqwest, GitHub Actions, `gh` CLI, bash.

**Spec:** `docs/superpowers/specs/2026-12-17-test-channel-design.md` (binding).

## Global Constraints

- Branch `feat/test-channel`; never push, never merge. Commits: unsigned work commits unless the worktree config signs, no `Co-Authored-By` or other trailer, no stash.
- **Gate:** `scripts/quality-gate.sh` exits 0 after every commit (fmt, clippy `-D warnings` on host and `x86_64-pc-windows-gnu`, disallowed-path probe, `cargo test --locked`, hook test, `cargo deny check`, and `uvx zizmor@1.33.1 .github/workflows`, which CI also runs as job `zizmor`; the gate skips zizmor and shellcheck only when `uvx` is missing, so run with `uvx` available). Test count (`cargo test --locked -- --list 2>/dev/null | grep -c ': test$'`) never falls: change a test by editing or renaming it, never delete.
- `tests/expect_budget.rs` and `tests/file_size.rs` are exact ratchets (over or under fails). `src/ui/settings_view.rs`, `src/app/settings.rs`, `src/app/tasks.rs` are in `file-size-budget.txt` and must not grow; new code goes in new small modules, and a budget that shrinks is lowered in the same commit. No new `#[expect]`.
- Persisted JSON is byte-identical for every existing fixture; no `deny_unknown_fields` (RSSEC-19); the new field carries `#[serde(default)]` (RSSEC-18).
- No new dependency (a dev-dependency edge on the existing workspace `tokio` for the update crate's stub tests is not a new dependency; the lockfile must not change).
- Public repo: no private paths, private branch names, bug-register ids, or description of an unfixed weakness in any file or commit message.
- Workflow changes: top-level `permissions: contents: read` stays; only the new job elevates, to `contents: write` and nothing else; actions pinned by full SHA with `persist-credentials: false` where checked out; no `${{ }}` interpolation of untrusted values inside `run:` (pass via `env:`); zizmor clean without a new `ignore`. `tests/workflows.rs` stays green.
- Tag format (spec): exactly `vMAJOR.MINOR.PATCH` or `vMAJOR.MINOR.PATCH-beta.N`, N >= 1; every other tag is ignored. No downgrades. Setting off: `/releases/latest`, stable only.
- Plan rules: a task over ~600 changed lines (`git diff --stat -M`) stops and reports.

## Review Focus

1. Toggling the setting while a download or install is running must not reset `update_state` (`UpdateCheckResult` sets `Idle`/`Available` unconditionally today). Test in Task 2.
2. A check started under the old setting (the startup check) landing after a toggle must not show a beta to a user who just turned it off. Test in Task 2.
3. `-beta.0`, `-beta.01`, `-beta.1.2`, `-Beta.1`, `-beta.1+meta` are not test tags. Test in Task 1.
4. A non-array or error body from `releases?per_page=30` (rate limit) yields no offer, not a panic. Test in Task 1.
5. A prune that would delete a beta of a higher version, or a non-`-beta.N` pre-release, or run for a beta tag. Test in Task 3.

---

## File Structure

- `crates/easy_harvest_update/src/release.rs`: `Version`, `Channel`, `release_url`, `newer_release`.
- `crates/easy_harvest_update/tests/channel_selection.rs` (new): stub-server tests.
- `crates/easy_harvest_core/src/state/settings.rs`: `Settings.receive_test_versions`.
- `crates/easy_harvest_store/tests/persisted_format.rs`: round-trip tests.
- `src/app/update_check.rs` (new): moved `newer_release_at` and `check_for_update_task` out of `tasks.rs` (shrinks it) plus the toggle handler.
- `src/ui/update_channel_view.rs` (new): the checkbox section.
- `src/app.rs`, `src/app/update.rs`, `src/ui.rs`, `src/ui/settings_view.rs`: one-line wiring.
- `scripts/prune-prereleases.sh` (new), `.github/workflows/release.yml`, `tests/prune_prereleases.rs` (new), `.claude/rules/rust-security.md`.

Grouping: three gates, one per task (est. 250 / 200 / 130 changed lines).

---

### Task 1: Version, channel and release selection (update crate)

**Files:**
- Modify: `crates/easy_harvest_update/src/release.rs`, `crates/easy_harvest_update/Cargo.toml` (`[dev-dependencies] tokio = { workspace = true }`, same features the harvest crate's tests use)
- Create: `crates/easy_harvest_update/tests/channel_selection.rs`

**Interfaces:**
- Produces, in `release.rs`:
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct Version { pub major: u32, pub minor: u32, pub patch: u32, pub beta: Option<u32> }` with manual `Ord`/`PartialOrd`: compare `(major, minor, patch)`, then `beta` where `Some(_) < None` and `Some(a)` vs `Some(b)` compares numerically.
  - `fn parse_semver(v: &str) -> Option<Version>` (private; name kept so the RSSEC-15 marker stays valid): accepts an optional leading `v`, `M.m.p`, optionally `-beta.N` with N a canonical decimal >= 1 (no leading zero, no sign); rejects everything else including `+` build metadata.
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Channel { Stable, Test }` with `pub fn from_setting(receive_test_versions: bool) -> Channel`.
  - `pub fn release_url(repository: &str, channel: Channel) -> Option<String>`: replaces `latest_release_url`; `Stable` gives `.../repos/<slug>/releases/latest`, `Test` gives `.../repos/<slug>/releases?per_page=30`.
  - `pub async fn newer_release(url: &str, app_version: &str, channel: Channel) -> Option<(String, Option<UpdateAssets>)>`.
- Consumes: `find_update_assets`, `crate::user_agent`, the update crate's shared client builder (replace the `reqwest::Client::builder()` call in `newer_release` with it).

- [ ] **Step 1: Write the failing unit tests** in `release.rs` `mod tests`. Edit, do not delete, the existing four (the old `pre_release_and_build_tags_are_rejected` becomes `unsupported_pre_release_and_build_tags_are_rejected`: `v1.6.0-rc1` and `v1.6.0+build.5` stay `None`, the `-beta.1` line moves to the new test). Existing expectations become `Some(Version { major: 1, minor: 6, patch: 2, beta: None })`. New tests:

```rust
#[test]
fn beta_versions_order_below_their_stable_version() {
    let v = |s| parse_semver(s).unwrap();
    assert!(v("1.13.0-beta.1") < v("1.13.0-beta.2"));
    assert!(v("1.13.0-beta.2") < v("1.13.0-beta.10"), "numeric, not text");
    assert!(v("1.13.0-beta.2") < v("1.13.0"));
    assert!(v("1.12.9") < v("1.13.0-beta.1"));
    assert!(v("1.13.0-beta.1") < v("1.14.0-beta.1"));
}
#[test]
fn only_beta_n_with_canonical_n_of_at_least_one_is_a_test_tag() {
    assert_eq!(parse_semver("v1.13.0-beta.1").unwrap().beta, Some(1));
    for tag in ["v1.13.0-bta.1", "v1.13.0-rc1", "v1.13.0-beta.0", "v1.13.0-beta.01", "v1.13.0-beta",
        "v1.13.0-beta.", "v1.13.0-beta.1.2", "v1.13.0-beta.x", "v1.13.0-Beta.1", "v1.13.0-beta.1+meta",
        "v1.13.0-beta.-1"] {
        assert_eq!(parse_semver(tag), None, "{tag:?}");
    }
}
#[test]
fn release_url_depends_on_the_channel() {
    let repo = "https://github.com/acme/app.git";
    assert_eq!(release_url(repo, Channel::Stable).as_deref(), Some("https://api.github.com/repos/acme/app/releases/latest"));
    assert_eq!(release_url(repo, Channel::Test).as_deref(), Some("https://api.github.com/repos/acme/app/releases?per_page=30"));
    assert_eq!(release_url("nonsense", Channel::Test), None);
}
```

- [ ] **Step 2: Write the failing stub tests** in `tests/channel_selection.rs`: copy the one-shot `TcpListener` stub shape from `crates/easy_harvest_harvest/tests/stub_server.rs` (`serve_once`, `one_shot_stub`); asset objects follow what `find_update_assets` reads in `installer.rs` (read it for the field names and the `digest` value). If the shared builder is `https_only`, use the test seam that branch's installer stub tests use; if none exists, stop and report, do not loosen `https_only`. Each test is `#[tokio::test]` and calls `newer_release(&url, <running>, <channel>)`:

| test name | running | channel | stub body | assertion |
|---|---|---|---|---|
| `stable_channel_never_offers_a_beta_even_when_it_is_the_newest_release` | `1.12.0` | Stable | one object `v1.13.0-beta.2`, once with `prerelease:true` and once `false` | `None` both times |
| `test_channel_offers_the_highest_release_stable_or_beta` | `1.12.0` | Test | array `[v1.13.0-beta.1, v1.13.0-beta.2, v1.12.0]` with assets | `Some((tag, Some(_)))`, tag `"v1.13.0-beta.2"` |
| `test_channel_skips_drafts_and_unparseable_tags` | `1.12.0` | Test | `[draft v1.14.0, v1.13.0-bta.1, v1.12.1]` | tag `"v1.12.1"` |
| `test_channel_offers_nothing_unless_strictly_greater` | `1.13.0-beta.2` | Test | `[v1.13.0-beta.2, v1.13.0-beta.1]` | `None` |
| `a_running_beta_is_offered_its_stable_release` | `1.13.0-beta.1` | Test and Stable | Test: `[v1.13.0, v1.13.0-beta.1]`; Stable: object `v1.13.0` | `Some` with tag `"v1.13.0"` both |
| `test_channel_ignores_a_body_that_is_not_an_array` | `1.12.0` | Test | `{"message":"API rate limit exceeded"}` | `None` |
| `stable_channel_ignores_an_array_body` | `1.12.0` | Stable | `[v1.13.0]` | `None` |

- [ ] **Step 3: Run to verify they fail:** `cargo test -p easy_harvest_update --locked`. Expected: compile errors (`Version`, `Channel`, `release_url` missing).
- [ ] **Step 4: Implement** the interfaces above. `newer_release`: Stable parses one object as today (drop drafts and pre-releases, require `Version.beta == None`); Test parses an array, drops drafts, keeps entries whose `tag_name` parses, takes the maximum `Version`, offers it if `> current`. `current` is `parse_semver(app_version)?` (a beta build parses). Assets via `find_update_assets` unchanged. Update the module doc line ("a stable release") and the `latest_release_url` caller in `src/app/tasks.rs` only to the extent needed to compile (Task 2 moves it): pass `Channel::Stable`.
- [ ] **Step 5: Run:** `cargo test -p easy_harvest_update --locked`, then `scripts/quality-gate.sh`. Expected: PASS, exit 0.
- [ ] **Step 6: Commit**

```bash
git add crates/easy_harvest_update src/app/tasks.rs Cargo.lock
git commit -m "feat(update): order -beta.N versions and select a release by channel"
```

---

### Task 2: The setting, the checkbox and the re-check

**Files:**
- Modify: `crates/easy_harvest_core/src/state/settings.rs`, `crates/easy_harvest_store/tests/persisted_format.rs`, `src/app.rs`, `src/app/update.rs`, `src/app/tasks.rs`, `src/ui.rs`, `src/ui/settings_view.rs`, `src/app/tests.rs` (the one `newer_release_at` call), `file-size-budget.txt`
- Create: `src/app/update_check.rs`, `src/ui/update_channel_view.rs`

**Interfaces:**
- Consumes: `Channel`, `Channel::from_setting`, `release_url`, `newer_release` from Task 1.
- Produces:
  - `Settings.receive_test_versions: bool`, declared after `harvest_web_address`, `#[serde(default, skip_serializing_if = "is_false")]`; `Default` gives `false`; `fn is_false(v: &bool) -> bool` private to the module.
  - `Message::TestVersionsToggled(bool)`; `Message::UpdateCheckResult(Channel, Option<(String, Option<UpdateAssets>)>)` (channel the check ran under).
  - In `src/app/update_check.rs`: `pub(super) async fn newer_release_at(url: &str, channel: Channel) -> Option<(String, Option<UpdateAssets>)>`; `EasyHarvest::check_for_update_task(channel: Channel) -> Task<Message>`; `EasyHarvest::on_test_versions_toggled(&mut self, on: bool) -> Task<Message>`; `EasyHarvest::on_update_check_result(&mut self, channel: Channel, result: Option<(String, Option<UpdateAssets>)>) -> Task<Message>`.
  - `src/ui/update_channel_view.rs`: `pub fn section(state: &EasyHarvest) -> Element<'_, Message>`.

- [ ] **Step 1: Write failing tests.**
  - `settings.rs` tests: `receive_test_versions_defaults_to_false` (`!Settings::default().receive_test_versions`).
  - `persisted_format.rs` (add `receive_test_versions: false` to `sample_settings`):
    - `settings_without_the_test_versions_field_round_trip_byte_identical`: save `sample_settings`, assert the written text has no `receive_test_versions` key, load, save to a second dir, texts equal (the existing fixture-based test must pass unchanged).
    - `settings_with_test_versions_on_write_the_field_and_reload_it`: set `true`, save, `json["receive_test_versions"] == true`, load gives `true`.
  - `src/app/tests.rs` (state-level, following the file's existing style for `UpdateState` tests):
    - `toggling_test_versions_saves_the_setting_and_starts_a_check`: after `TestVersionsToggled(true)`: `settings.receive_test_versions`, the returned task is not `Task::none()` (use whatever the file uses to assert a task was produced), `settings.json` on disk has the field.
    - `toggling_test_versions_during_a_download_or_install_starts_no_check_and_keeps_the_state`: `update_state = Installing{..}`; toggle; state unchanged, setting still saved. (Review Focus 1.)
    - `a_check_result_from_the_old_channel_is_dropped`: setting on; `UpdateCheckResult(Channel::Stable, Some(("v1.13.0".into(), None)))` leaves `update_state` unchanged. (Review Focus 2.)
    - `turning_the_setting_off_clears_an_offered_beta_once_the_stable_check_reports_nothing`: `Available{tag:"v1.13.0-beta.2"}`, setting off, `UpdateCheckResult(Channel::Stable, None)` gives `Idle`.
- [ ] **Step 2: Run to verify they fail:** `cargo test --locked receive_test_versions test_versions old_channel clears_an_offered_beta`. Expected: compile errors / FAIL.
- [ ] **Step 3: Implement the core field and `Default`** in `settings.rs`; run `cargo test -p easy_harvest_core -p easy_harvest_store --locked`.
- [ ] **Step 4: Implement the app wiring.** Move `newer_release_at` and `check_for_update_task` from `tasks.rs` into `update_check.rs` (they take the channel; the URL is `release_url(REPOSITORY, channel)`); the startup call in `src/app.rs` passes `Channel::from_setting(settings.receive_test_versions)`. `on_test_versions_toggled`: set the field, `save_settings_or_warn()`, then re-check only when `update_state` is `Idle` or `Available` (also `Failed`), otherwise `Task::none()`. `on_update_check_result`: ignore when `channel` differs from `Channel::from_setting(self.settings.receive_test_versions)`, else the old `Idle`/`Available` assignment. One match arm each in `update.rs`. In `tasks.rs` lower the `file-size-budget.txt` line to the exact new count (it only shrinks); `settings.rs` (app) is untouched.
- [ ] **Step 5: Implement the view.** `update_channel_view::section` renders a checkbox (the widget style the other settings sections use) labelled "Receive test versions" with a caption saying test versions may be unfinished, emitting `Message::TestVersionsToggled`. Wire it into `settings_view.rs` with a net change of zero or less non-test lines there: fold the existing `sections = sections.push(startup_section(state)); sections = sections.push(connection_section(state));` pair into one chained expression that also pushes the new section, and lower the `settings_view.rs` budget line if it shrank. Verify with `cargo test --locked --test file_size`.
- [ ] **Step 6: Run** `cargo test --locked`, then `scripts/quality-gate.sh`. Expected: PASS, exit 0; test count higher than before.
- [ ] **Step 7: Commit**

```bash
git add -A crates src file-size-budget.txt
git commit -m "feat: receive-test-versions setting with re-check on toggle"
```

---

### Task 3: Release cleanup job and RSSEC-15

**Files:**
- Create: `scripts/prune-prereleases.sh`, `tests/prune_prereleases.rs`
- Modify: `.github/workflows/release.yml`, `.claude/rules/rust-security.md`

**Interfaces:**
- Produces: `scripts/prune-prereleases.sh <stable-tag>`: reads release tag names on stdin, prints (one per line) every tag matching exactly `^v[0-9]+\.[0-9]+\.[0-9]+-beta\.[1-9][0-9]*$` whose `MAJOR.MINOR.PATCH` is `<=` that of `<stable-tag>`; exits 2 if the argument is not exactly `vX.Y.Z`. Compares numerically per component (`sort -V` is not used on mixed tags).
- Workflow job `prune-prereleases`: `needs: build`, `if: ${{ !contains(github.ref_name, '-') }}`, `permissions: contents: write`, `runs-on: ubuntu-22.04`, checkout of the repo (SHA-pinned, `persist-credentials: false`) only to read the script. Steps: `gh release list --limit 200 --json tagName,isPrerelease --jq '.[] | select(.isPrerelease) | .tagName'` into the script, then `gh release delete "$tag" --cleanup-tag --yes` for each output line. `GH_TOKEN: ${{ github.token }}`, `GH_REPO: ${{ github.repository }}` and `STABLE_TAG: ${{ github.ref_name }}` come in through `env:`, never inline in `run:`.

- [ ] **Step 1: Write the failing test** `tests/prune_prereleases.rs`, running `bash scripts/prune-prereleases.sh` with stdin (std only):
  - `prune_lists_betas_up_to_the_stable_version_only`: stdin `v1.12.0-beta.1 v1.13.0-beta.1 v1.13.0-beta.2 v1.14.0-beta.1` (one per line), arg `v1.13.0`; stdout is exactly `v1.12.0-beta.1\nv1.13.0-beta.1\nv1.13.0-beta.2\n`; numeric check: arg `v1.13.0` keeps `v1.100.0-beta.1` out.
  - `prune_never_lists_stable_or_malformed_tags`: stdin `v1.13.0 v1.13.0-bta.1 v1.13.0-beta.0 v1.13.0-rc1 latest`; stdout empty.
  - `prune_rejects_a_non_stable_argument`: arg `v1.13.0-beta.1` and arg `foo` each exit code 2, stdout empty.
- [ ] **Step 2: Run to verify it fails:** `cargo test --locked --test prune_prereleases`. Expected: FAIL (script missing).
- [ ] **Step 3: Implement** the script (`#!/usr/bin/env bash`, `set -euo pipefail`, shellcheck clean, executable bit set) and the workflow job after `build`. Update the `prerelease:` comment in `release.yml` ("mirrors the app's parse_semver, which ignores such tags") to say the app offers `-beta.N` tags only to users who turned test versions on.
- [ ] **Step 4: Update RSSEC-15** in `.claude/rules/rust-security.md` to: "Install only a strictly greater `MAJOR.MINOR.PATCH` than the running version: a stable release, or a `-beta.N` pre-release when the user turned on test versions." Marker: `*(test: `parse_semver` and `newer_release` tests in `crates/easy_harvest_update/src/release.rs` and `crates/easy_harvest_update/tests/channel_selection.rs` cover equal, lower, beta ordering, malformed versions, and that a beta is never offered with the setting off)*`. Check that no test or doc elsewhere quotes the old wording: `grep -rn "RSSEC-15\|stable \`MAJOR" .`.
- [ ] **Step 5: Run** `cargo test --locked`, then `scripts/quality-gate.sh` with `uvx` available so zizmor and shellcheck run. Expected: PASS, exit 0, zizmor reports no findings and no new `zizmor: ignore`.
- [ ] **Step 6: Commit**

```bash
git add scripts/prune-prereleases.sh tests/prune_prereleases.rs .github/workflows/release.yml .claude/rules/rust-security.md
git commit -m "ci: delete superseded betas when a stable release is published"
```

---

## Self-review

- Spec coverage: tag format and ordering (T1), setting plus byte-identical bytes (T2), checkbox and re-check (T2), channel selection stub tests (T1), back-to-stable without downgrade (T1 `test_channel_offers_nothing_unless_strictly_greater`, T2 off-clears test), cleanup (T3), rule text (T3).
- Not covered by a test: the workflow job itself runs only on a real stable tag; the first stable release after merge is its live check (note for the owner).
