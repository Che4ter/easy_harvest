> **Status (2026-12-16):** history — implementation plan for the unsubmitted-weeks warning

# Unsubmitted-Weeks Warning Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show an amber in-app banner whenever any past week of the signed-in user still contains unsubmitted Harvest time, with buttons to open that week in Harvest, recheck, or dismiss until restart.

**Architecture:** A pure module `src/unsubmitted.rs` groups unsubmitted entries into weeks and formats banner text and URLs. The Harvest client gains an `approval_status` filter and `GET /v2/company`. A new app sub-module `src/app/unsubmitted_warning.rs` owns the message enum, the throttled check task and state transitions. `src/app/view.rs` renders the banner through a new shared `action_banner` helper. Settings gain a "Harvest web address" field. There is deliberately no on/off switch.

**Tech Stack:** Rust 2024, iced 0.14, reqwest 0.13, chrono 0.4, serde.

**Spec:** `docs/superpowers/specs/2026-10-05-unsubmitted-weeks-warning-design.md`

## Global Constraints

- `cargo build` and `cargo clippy --all-targets` must produce **zero warnings**.
- Commit messages: imperative subject, short body. **No `Co-Authored-By` trailer.** Commits are GPG-signed — if signing fails, stop and ask the user to unlock the key; never pass `--no-gpg-sign`.
- Only `approval_status == "unsubmitted"` counts; the week containing today never counts.
- Weeks are Monday-based (ISO).
- The check always uses `harvest_user_id` (signed-in user), never `effective_user_id()`.
- A failed check never writes `error_banner`; it is logged with `eprintln!`.
- Dismiss is in-memory only (until app restart).
- Week URL: `{base_uri}/time/week/YYYY/MM/DD`, zero-padded, Monday of the week.
- `GET /v2/company` is admin-only: call it only when `harvest_user_is_admin` and no web address is configured.
- Existing `settings.json` files must keep loading (`#[serde(default…)]` on new fields).

## Deviations from the spec (decided while planning)

- No separate `harvest_base_uri` state field: `settings.harvest_web_address` is the single source; a fetched company `base_uri` is written into it.
- More than 5 weeks collapse to "W1, W2, W3, W4, W5 +N more"; weeks from a different ISO year than today are labelled `W52/2025`.

## Review Focus

1. **Approvals enabled late / long backlog** — an account where dozens of old weeks are unsubmitted must produce a short, readable banner, not a wall of text → Task 1 `banner_text_caps_long_lists`.
2. **Year boundary** — an entry on 2025-12-29 (ISO week 1 of 2026) must group with 2026-01-04, and a previous-year week must not be confused with this year's week of the same number → Task 1 `groups_across_iso_year_boundary`, `banner_text_marks_other_year`.
3. **Sunday "today"** — on a Sunday the current week's entries (Mon–Sun) must not trigger; the previous week must → Task 1 `drops_current_week_on_sunday`.
4. **Dismiss then recheck** — after ✕, a Recheck/background result must not bring the banner back this session → Task 4 `dismiss_survives_later_results`.
5. **User types the web address with scheme / trailing slash / spaces** — the URL must still be valid → Task 1 `normalize_web_address_variants`.

## Task grouping

| Task | Files | Gate |
|---|---|---|
| 1 | `src/unsubmitted.rs`, `src/lib.rs` | pure logic, own gate |
| 2 | `src/harvest/client.rs`, `src/harvest/models.rs` | small, own gate |
| 3 | `src/state/settings.rs` | small, own gate |
| 4 | `src/app/unsubmitted_warning.rs`, `src/app/mod.rs`, `src/app/update.rs`, `src/app/settings.rs`, `src/app/tests.rs` | state machine |
| 5 | `src/app/view.rs`, `src/ui/settings_view.rs` | UI |

---

### Task 1: Pure week grouping, text and URL helpers

**Files:**
- Create: `src/unsubmitted.rs`
- Modify: `src/lib.rs` (add `pub mod unsubmitted;` after `pub mod stats;`)

**Interfaces:**
- Consumes: `crate::harvest::models::TimeEntry` (fields `spent_date: String`, `hours: f64`, `approval_status: Option<String>`).
- Produces:
  - `pub struct UnsubmittedWeek { pub monday: NaiveDate, pub hours: f64 }` (derives `Debug, Clone, PartialEq`)
  - `pub fn last_completed_sunday(today: NaiveDate) -> NaiveDate`
  - `pub fn unsubmitted_weeks(entries: &[TimeEntry], today: NaiveDate) -> Vec<UnsubmittedWeek>`
  - `pub fn banner_text(weeks: &[UnsubmittedWeek], today: NaiveDate) -> String`
  - `pub fn week_url(base_uri: &str, monday: NaiveDate) -> String`
  - `pub fn normalize_web_address(input: &str) -> Option<String>`

- [ ] **Step 1: Create the module with the tests first**

Create `src/unsubmitted.rs` containing only the test module and stub signatures that `todo!()`:

```rust
//! Detection of past weeks that still contain unsubmitted time.
//!
//! Harvest's API cannot submit a timesheet, so the app can only warn and link
//! to the web timesheet. Everything here is pure so it is unit-testable
//! without a network.

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate};

use crate::harvest::models::TimeEntry;

/// Weeks named in the banner before the rest collapse into "+N more".
const MAX_LISTED_WEEKS: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct UnsubmittedWeek {
    pub monday: NaiveDate,
    pub hours: f64,
}

pub fn last_completed_sunday(today: NaiveDate) -> NaiveDate { todo!() }
pub fn unsubmitted_weeks(entries: &[TimeEntry], today: NaiveDate) -> Vec<UnsubmittedWeek> { todo!() }
pub fn banner_text(weeks: &[UnsubmittedWeek], today: NaiveDate) -> String { todo!() }
pub fn week_url(base_uri: &str, monday: NaiveDate) -> String { todo!() }
pub fn normalize_web_address(input: &str) -> Option<String> { todo!() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harvest::models::{ClientRef, ProjectRef, TaskRef, UserRef};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn entry(date: &str, hours: f64, status: Option<&str>) -> TimeEntry {
        TimeEntry {
            id: 0,
            spent_date: date.to_string(),
            hours,
            hours_without_timer: None,
            rounded_hours: None,
            notes: None,
            is_locked: false,
            is_running: false,
            is_billed: false,
            approval_status: status.map(str::to_string),
            billable: false,
            timer_started_at: None,
            project: ProjectRef { id: 1, name: "P".into(), code: None },
            task: TaskRef { id: 1, name: "T".into() },
            client: ClientRef { id: 1, name: "C".into() },
            user: UserRef { id: 1, name: None },
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn week(monday: NaiveDate, hours: f64) -> UnsubmittedWeek {
        UnsubmittedWeek { monday, hours }
    }

    const U: Option<&str> = Some("unsubmitted");

    #[test]
    fn last_completed_sunday_is_before_current_week() {
        // Wed 2026-10-07 → Sun 2026-10-04
        assert_eq!(last_completed_sunday(d(2026, 10, 7)), d(2026, 10, 4));
        // Monday itself → the day before
        assert_eq!(last_completed_sunday(d(2026, 10, 5)), d(2026, 10, 4));
        // Sunday → the Sunday a week earlier (today's week is still open)
        assert_eq!(last_completed_sunday(d(2026, 10, 11)), d(2026, 10, 4));
    }

    #[test]
    fn groups_monday_and_sunday_into_one_week_and_sums_hours() {
        let entries = [entry("2026-07-06", 3.0, U), entry("2026-07-12", 5.0, U)];
        assert_eq!(unsubmitted_weeks(&entries, d(2026, 10, 7)), vec![week(d(2026, 7, 6), 8.0)]);
    }

    #[test]
    fn sorts_multiple_weeks_oldest_first() {
        let entries = [entry("2026-09-01", 1.0, U), entry("2026-07-07", 2.0, U)];
        assert_eq!(
            unsubmitted_weeks(&entries, d(2026, 10, 7)),
            vec![week(d(2026, 7, 6), 2.0), week(d(2026, 8, 31), 1.0)],
        );
    }

    #[test]
    fn drops_current_week_on_sunday() {
        // today = Sun 2026-10-11; its week starts Mon 2026-10-05.
        let entries = [entry("2026-10-05", 4.0, U), entry("2026-10-04", 2.0, U)];
        assert_eq!(unsubmitted_weeks(&entries, d(2026, 10, 11)), vec![week(d(2026, 9, 28), 2.0)]);
    }

    #[test]
    fn groups_across_iso_year_boundary() {
        // Mon 2025-12-29 and Sun 2026-01-04 are both ISO week 1 of 2026.
        let entries = [entry("2025-12-29", 1.0, U), entry("2026-01-04", 1.0, U)];
        assert_eq!(unsubmitted_weeks(&entries, d(2026, 3, 1)), vec![week(d(2025, 12, 29), 2.0)]);
    }

    #[test]
    fn ignores_other_statuses_and_bad_dates() {
        let entries = [
            entry("2026-07-06", 1.0, Some("submitted")),
            entry("2026-07-06", 1.0, Some("approved")),
            entry("2026-07-06", 1.0, None),
            entry("not-a-date", 1.0, U),
        ];
        assert!(unsubmitted_weeks(&entries, d(2026, 10, 7)).is_empty());
    }

    #[test]
    fn empty_input_gives_no_weeks() {
        assert!(unsubmitted_weeks(&[], d(2026, 10, 7)).is_empty());
    }

    #[test]
    fn banner_text_single_week() {
        assert_eq!(
            banner_text(&[week(d(2026, 7, 6), 8.0)], d(2026, 10, 7)),
            "Week 28 (6–12 Jul) has 8.0h unsubmitted",
        );
    }

    #[test]
    fn banner_text_single_week_spanning_months() {
        assert_eq!(
            banner_text(&[week(d(2026, 6, 29), 1.5)], d(2026, 10, 7)),
            "Week 27 (29 Jun–5 Jul) has 1.5h unsubmitted",
        );
    }

    #[test]
    fn banner_text_several_weeks() {
        let weeks = [week(d(2026, 7, 6), 1.0), week(d(2026, 8, 31), 1.0), week(d(2026, 9, 21), 1.0)];
        assert_eq!(banner_text(&weeks, d(2026, 10, 7)), "3 weeks unsubmitted: W28, W36, W39");
    }

    #[test]
    fn banner_text_marks_other_year() {
        let weeks = [week(d(2025, 12, 22), 1.0), week(d(2026, 7, 6), 1.0)];
        assert_eq!(banner_text(&weeks, d(2026, 10, 7)), "2 weeks unsubmitted: W52/2025, W28");
        assert_eq!(
            banner_text(&[week(d(2025, 12, 22), 2.0)], d(2026, 10, 7)),
            "Week 52/2025 (22–28 Dec) has 2.0h unsubmitted",
        );
    }

    #[test]
    fn banner_text_caps_long_lists() {
        let weeks: Vec<_> = (0..8).map(|i| week(d(2026, 1, 5) + Duration::weeks(i), 1.0)).collect();
        assert_eq!(
            banner_text(&weeks, d(2026, 10, 7)),
            "8 weeks unsubmitted: W2, W3, W4, W5, W6 +3 more",
        );
    }

    #[test]
    fn week_url_is_zero_padded() {
        assert_eq!(
            week_url("https://acme.harvestapp.com", d(2026, 7, 6)),
            "https://acme.harvestapp.com/time/week/2026/07/06",
        );
        assert_eq!(
            week_url("https://acme.harvestapp.com/", d(2026, 7, 6)),
            "https://acme.harvestapp.com/time/week/2026/07/06",
        );
    }

    #[test]
    fn normalize_web_address_variants() {
        let want = Some("https://acme.harvestapp.com".to_string());
        assert_eq!(normalize_web_address("acme.harvestapp.com"), want);
        assert_eq!(normalize_web_address("  https://acme.harvestapp.com/ "), want);
        assert_eq!(normalize_web_address("https://acme.harvestapp.com"), want);
        assert_eq!(normalize_web_address("   "), None);
        assert_eq!(normalize_web_address(""), None);
    }
}
```

Add `pub mod unsubmitted;` to `src/lib.rs` after `pub mod stats;`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib unsubmitted::`
Expected: all tests FAIL with `not yet implemented` panics.

- [ ] **Step 3: Implement**

Replace the five `todo!()` stubs with:

```rust
fn week_monday(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

/// Sunday ending the week before the one containing `today` — the upper bound
/// for the check, so the still-open current week is excluded.
pub fn last_completed_sunday(today: NaiveDate) -> NaiveDate {
    week_monday(today) - Duration::days(1)
}

/// Group unsubmitted entries by ISO week, sum hours, drop the week containing
/// `today`, oldest first. Filters on `approval_status` itself so it is correct
/// even without the server-side filter.
pub fn unsubmitted_weeks(entries: &[TimeEntry], today: NaiveDate) -> Vec<UnsubmittedWeek> {
    let current = week_monday(today);
    let mut by_week: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for e in entries {
        if e.approval_status.as_deref() != Some("unsubmitted") {
            continue;
        }
        let Ok(date) = NaiveDate::parse_from_str(&e.spent_date, "%Y-%m-%d") else {
            continue;
        };
        let monday = week_monday(date);
        if monday < current {
            *by_week.entry(monday).or_insert(0.0) += e.hours;
        }
    }
    by_week
        .into_iter()
        .map(|(monday, hours)| UnsubmittedWeek { monday, hours })
        .collect()
}

/// "28", or "52/2025" when the week's ISO year differs from today's.
fn week_number(monday: NaiveDate, today: NaiveDate) -> String {
    let iso = monday.iso_week();
    if iso.year() == today.iso_week().year() {
        iso.week().to_string()
    } else {
        format!("{}/{}", iso.week(), iso.year())
    }
}

/// "6–12 Jul", or "29 Jun–5 Jul" when the week spans two months.
fn date_range(monday: NaiveDate) -> String {
    let sunday = monday + Duration::days(6);
    if monday.month() == sunday.month() {
        format!("{}–{} {}", monday.day(), sunday.day(), sunday.format("%b"))
    } else {
        format!("{} {}–{} {}", monday.day(), monday.format("%b"), sunday.day(), sunday.format("%b"))
    }
}

pub fn banner_text(weeks: &[UnsubmittedWeek], today: NaiveDate) -> String {
    match weeks {
        [] => String::new(),
        [w] => format!(
            "Week {} ({}) has {:.1}h unsubmitted",
            week_number(w.monday, today),
            date_range(w.monday),
            w.hours,
        ),
        _ => {
            let listed: Vec<String> = weeks
                .iter()
                .take(MAX_LISTED_WEEKS)
                .map(|w| format!("W{}", week_number(w.monday, today)))
                .collect();
            let mut text = format!("{} weeks unsubmitted: {}", weeks.len(), listed.join(", "));
            if weeks.len() > MAX_LISTED_WEEKS {
                text.push_str(&format!(" +{} more", weeks.len() - MAX_LISTED_WEEKS));
            }
            text
        }
    }
}

/// Harvest web timesheet for the week starting `monday`.
pub fn week_url(base_uri: &str, monday: NaiveDate) -> String {
    format!("{}/time/week/{}", base_uri.trim_end_matches('/'), monday.format("%Y/%m/%d"))
}

/// Trim, strip trailing slashes and default to `https://`; `None` when empty.
pub fn normalize_web_address(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        None
    } else if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Some(trimmed.to_string())
    } else {
        Some(format!("https://{trimmed}"))
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib unsubmitted::`
Expected: 14 passed. Then `cargo build 2>&1 | grep -c warning` → `0` (the module is not yet used from the binary; if `dead_code` warnings appear, they disappear in Task 4 — do **not** add `#[allow]`; instead proceed and recheck at the end of Task 4).

- [ ] **Step 5: Commit**

```bash
git add src/unsubmitted.rs src/lib.rs
git commit -m "Add unsubmitted-week grouping and banner helpers"
```

---

### Task 2: Harvest client — approval filter and company endpoint

**Files:**
- Modify: `src/harvest/client.rs` (`list_time_entries`, `list_all_time_entries`, new methods after it)
- Modify: `src/harvest/models.rs` (new `Company` struct after `UsersResponse`)

**Interfaces:**
- Produces:
  - `HarvestClient::list_unsubmitted_time_entries(&self, user_id: i64, to: &str) -> Result<Vec<TimeEntry>, HarvestError>`
  - `HarvestClient::get_company(&self) -> Result<Company, HarvestError>`
  - `models::Company { pub base_uri: String }` (derives `Debug, Clone, Deserialize`)

No unit tests: these are thin HTTP wrappers with no logic beyond query building; the network layer has no mock server in this repo. They are exercised in Task 4's manual check.

- [ ] **Step 1: Add the `approval_status` parameter**

In `list_time_entries`, insert the parameter after `to` and the query after the `to` block:

```rust
    async fn list_time_entries(
        &self,
        user_id: Option<i64>,
        from: Option<&str>,
        to: Option<&str>,
        approval_status: Option<&str>,
        page: Option<i64>,
    ) -> Result<TimeEntriesResponse, HarvestError> {
```

```rust
                if let Some(status) = approval_status {
                    req = req.query(&[("approval_status", status)]);
                }
```

Update the only existing caller in `list_all_time_entries`:

```rust
            let resp = self.list_time_entries(user_id, Some(from), Some(to), None, Some(page)).await?;
```

- [ ] **Step 2: Add the two new methods directly after `list_all_time_entries`**

```rust
    /// Fetch every unsubmitted time entry of `user_id` up to and including
    /// `to`, across all history (no `from`). Normally a single page.
    pub async fn list_unsubmitted_time_entries(
        &self,
        user_id: i64,
        to: &str,
    ) -> Result<Vec<TimeEntry>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self
                .list_time_entries(Some(user_id), None, Some(to), Some("unsubmitted"), Some(page))
                .await?;
            Ok((resp.time_entries, resp.total_pages))
        })
        .await
    }

    // --- Company ---

    /// `GET /v2/company`. Harvest documents this as admin-only.
    pub async fn get_company(&self) -> Result<Company, HarvestError> {
        let resp = self
            .send_with_retry(|| self.request(reqwest::Method::GET, "/company"))
            .await?;
        Ok(resp.json().await?)
    }
```

Add `Company` to the `use crate::harvest::models::{…}` import at the top of `client.rs`.

- [ ] **Step 3: Add the model** in `src/harvest/models.rs` after `UsersResponse`:

```rust
// --- Company ---

/// Subset of `GET /v2/company` — only the web address is used.
#[derive(Debug, Clone, Deserialize)]
pub struct Company {
    /// e.g. "https://acme.harvestapp.com"
    pub base_uri: String,
}
```

- [ ] **Step 4: Build**

Run: `cargo build 2>&1 | grep -E '^(warning|error)'`
Expected: only `dead_code` warnings for `list_unsubmitted_time_entries` / `get_company` (used in Task 4); no errors.

- [ ] **Step 5: Commit**

```bash
git add src/harvest/client.rs src/harvest/models.rs
git commit -m "Add approval_status filter and company endpoint to Harvest client"
```

---

### Task 3: Settings field

**Files:**
- Modify: `src/state/settings.rs` (`Settings` struct after `admin_hint_dismissed`, `Default` impl, tests module)

**Interfaces:**
- Produces: `Settings::harvest_web_address: Option<String>` (default `None`).

- [ ] **Step 1: Write failing tests** at the end of the `mod tests` block in `src/state/settings.rs`:

```rust
    #[test]
    fn old_settings_files_load_without_web_address() {
        // A settings.json written before the field existed.
        let json = r#"{"account_id":"1","default_break_minutes":60,"holiday_task_ids":[]}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.harvest_web_address, None);
        assert_eq!(Settings::default().harvest_web_address, None);
    }
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test --lib old_settings_files_load_without_web_address`
Expected: compile error `no field harvest_web_address`.

- [ ] **Step 3: Implement.** Add to `Settings` after `admin_hint_dismissed`:

```rust
    /// Harvest web address, e.g. "https://acme.harvestapp.com" — used to
    /// link the unsubmitted-weeks banner to the web timesheet. Entered by the
    /// user, or filled once from `GET /v2/company` for admins.
    #[serde(default)]
    pub harvest_web_address: Option<String>,
```

In `impl Default for Settings`, after `admin_hint_dismissed: false,`:

```rust
            harvest_web_address: None,
```

- [ ] **Step 4: Run tests**

Run: `cargo test --lib settings::`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add src/state/settings.rs
git commit -m "Add Harvest web address setting"
```

---

### Task 4: App state, messages and check task

**Files:**
- Create: `src/app/unsubmitted_warning.rs`
- Modify: `src/app/mod.rs` (mod decl + re-export, `Message`, `EasyHarvest` fields, both struct literals in `new` and `test_instance`)
- Modify: `src/app/update.rs` (dispatch arm, `CurrentUserLoaded` Ok arm, `TrayToggle` reopen branch)
- Modify: `src/app/settings.rs` (`SettingsFormState::web_address_input`, three `SettingsMsg` variants + handlers)
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: Task 1 functions; Task 2 `list_unsubmitted_time_entries`, `get_company`; Task 3 settings fields.
- Produces (used by Task 5):
  - `pub enum UnsubmittedMsg { Check { force: bool }, Loaded(Result<Vec<UnsubmittedWeek>, String>), CompanyLoaded(Result<String, String>), OpenInHarvest, Dismiss }`
  - `Message::Unsubmitted(UnsubmittedMsg)`
  - `EasyHarvest::unsubmitted_weeks: Vec<UnsubmittedWeek>`, `unsubmitted_checked_at: Option<std::time::Instant>`, `unsubmitted_dismissed: bool`
  - `EasyHarvest::show_unsubmitted_banner(&self) -> bool`
  - `SettingsMsg::WebAddressChanged(String)`, `SettingsMsg::SaveWebAddress`
  - `SettingsFormState::web_address_input: String`

- [ ] **Step 1: Write failing tests** — append to `src/app/tests.rs`:

```rust
// ── Unsubmitted-weeks warning ──────────────────────────────────────────────

use crate::unsubmitted::UnsubmittedWeek;
use super::unsubmitted_warning::CHECK_INTERVAL;

fn one_week() -> Vec<UnsubmittedWeek> {
    vec![UnsubmittedWeek { monday: NaiveDate::from_ymd_opt(2026, 7, 6).unwrap(), hours: 8.0 }]
}

#[test]
fn loaded_weeks_show_banner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    assert!(!app.show_unsubmitted_banner());

    let _ = app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week())));

    assert_eq!(app.unsubmitted_weeks, one_week());
    assert!(app.show_unsubmitted_banner());
}

#[test]
fn dismiss_survives_later_results() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let _ = app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week())));

    let _ = app.update_unsubmitted(UnsubmittedMsg::Dismiss);
    assert!(!app.show_unsubmitted_banner());

    let _ = app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week())));
    assert!(!app.show_unsubmitted_banner(), "dismiss lasts until restart");
}

#[test]
fn failed_check_keeps_previous_result_and_error_banner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let _ = app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week())));

    let _ = app.update_unsubmitted(UnsubmittedMsg::Loaded(Err("boom".into())));

    assert_eq!(app.unsubmitted_weeks, one_week());
    assert_eq!(app.error_banner, None);
}

#[test]
fn check_throttle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let now = std::time::Instant::now();

    assert!(app.should_check_unsubmitted(false, now), "never checked → check");
    app.unsubmitted_checked_at = Some(now);
    assert!(!app.should_check_unsubmitted(false, now), "just checked → skip");
    assert!(app.should_check_unsubmitted(true, now), "force bypasses throttle");
    assert!(app.should_check_unsubmitted(false, now + CHECK_INTERVAL));
}

#[test]
fn company_address_fills_empty_setting_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    let _ = app.update_unsubmitted(UnsubmittedMsg::CompanyLoaded(Ok("https://acme.harvestapp.com/".into())));
    assert_eq!(app.settings.harvest_web_address.as_deref(), Some("https://acme.harvestapp.com"));
    assert_eq!(app.settings_form.web_address_input, "https://acme.harvestapp.com");

    let _ = app.update_unsubmitted(UnsubmittedMsg::CompanyLoaded(Ok("https://other.harvestapp.com".into())));
    assert_eq!(app.settings.harvest_web_address.as_deref(), Some("https://acme.harvestapp.com"));
}

#[test]
fn save_web_address_normalizes_and_clears() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    let _ = app.update_settings(SettingsMsg::WebAddressChanged(" acme.harvestapp.com/ ".into()));
    let _ = app.update_settings(SettingsMsg::SaveWebAddress);
    assert_eq!(app.settings.harvest_web_address.as_deref(), Some("https://acme.harvestapp.com"));
    assert_eq!(app.settings_form.web_address_input, "https://acme.harvestapp.com");

    let _ = app.update_settings(SettingsMsg::WebAddressChanged(String::new()));
    let _ = app.update_settings(SettingsMsg::SaveWebAddress);
    assert_eq!(app.settings.harvest_web_address, None);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test --lib app::tests::`
Expected: compile errors (`UnsubmittedMsg`, `update_unsubmitted`, … not found).

- [ ] **Step 3: Create `src/app/unsubmitted_warning.rs`**

```rust
use std::time::{Duration, Instant};

use super::*;
use crate::unsubmitted::{last_completed_sunday, unsubmitted_weeks, week_url, normalize_web_address, UnsubmittedWeek};

/// Minimum gap between non-forced checks (window re-opened from the tray).
pub(super) const CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone)]
pub enum UnsubmittedMsg {
    /// Run the check unless throttled; `force` bypasses the throttle.
    Check { force: bool },
    Loaded(Result<Vec<UnsubmittedWeek>, String>),
    /// `base_uri` from `GET /v2/company`.
    CompanyLoaded(Result<String, String>),
    OpenInHarvest,
    /// Hide the banner until the app restarts.
    Dismiss,
}

impl EasyHarvest {
    pub fn show_unsubmitted_banner(&self) -> bool {
        !self.unsubmitted_dismissed && !self.unsubmitted_weeks.is_empty()
    }

    pub(super) fn should_check_unsubmitted(&self, force: bool, now: Instant) -> bool {
        force
            || self
                .unsubmitted_checked_at
                .is_none_or(|at| now.duration_since(at) >= CHECK_INTERVAL)
    }

    pub(super) fn update_unsubmitted(&mut self, msg: UnsubmittedMsg) -> Task<Message> {
        match msg {
            UnsubmittedMsg::Check { force } => {
                let now = Instant::now();
                if !self.should_check_unsubmitted(force, now) {
                    return Task::none();
                }
                // Always the signed-in user — impersonation does not apply.
                let (Some(client), Some(user_id)) = (self.client.clone(), self.harvest_user_id) else {
                    return Task::none();
                };
                self.unsubmitted_checked_at = Some(now);
                let today = Local::now().naive_local().date();
                let to = last_completed_sunday(today).format("%Y-%m-%d").to_string();
                Task::perform(
                    async move {
                        client
                            .list_unsubmitted_time_entries(user_id, &to)
                            .await
                            .map(|entries| unsubmitted_weeks(&entries, today))
                            .map_err(|e| e.to_string())
                    },
                    |r| Message::Unsubmitted(UnsubmittedMsg::Loaded(r)),
                )
            }
            UnsubmittedMsg::Loaded(Ok(weeks)) => {
                self.unsubmitted_weeks = weeks;
                Task::none()
            }
            UnsubmittedMsg::Loaded(Err(e)) => {
                eprintln!("Unsubmitted-weeks check failed: {e}");
                Task::none()
            }
            UnsubmittedMsg::CompanyLoaded(Ok(base_uri)) => {
                if self.settings.harvest_web_address.is_none()
                    && let Some(addr) = normalize_web_address(&base_uri)
                {
                    self.settings_form.web_address_input = addr.clone();
                    self.settings.harvest_web_address = Some(addr);
                    if let Err(e) = self.settings.save() {
                        eprintln!("Failed to save Harvest web address: {e}");
                    }
                }
                Task::none()
            }
            UnsubmittedMsg::CompanyLoaded(Err(e)) => {
                eprintln!("Company lookup failed: {e}");
                Task::none()
            }
            UnsubmittedMsg::OpenInHarvest => {
                if let (Some(base), Some(oldest)) =
                    (&self.settings.harvest_web_address, self.unsubmitted_weeks.first())
                {
                    let _ = open::that_detached(week_url(base, oldest.monday));
                }
                Task::none()
            }
            UnsubmittedMsg::Dismiss => {
                self.unsubmitted_dismissed = true;
                Task::none()
            }
        }
    }

    /// Admins without a configured web address: look it up once.
    pub(super) fn load_company_task(&self) -> Task<Message> {
        if !self.harvest_user_is_admin || self.settings.harvest_web_address.is_some() {
            return Task::none();
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        Task::perform(
            async move {
                client.get_company().await.map(|c| c.base_uri).map_err(|e| e.to_string())
            },
            |r| Message::Unsubmitted(UnsubmittedMsg::CompanyLoaded(r)),
        )
    }
}
```

Note: `Option::is_none_or` is stable since Rust 1.82 (edition 2024 requires ≥ 1.85, so it is available). `if … && let` chains are already used in this codebase (`src/app/settings.rs`, `SaveDataDir`).

- [ ] **Step 4: Wire into `src/app/mod.rs`**

- After `mod project_tracking;` add `mod unsubmitted_warning;` and after `pub use vacation::VacationMsg;` add `pub use unsubmitted_warning::UnsubmittedMsg;`.
- In `enum Message`, after `Team(TeamMsg),`:

```rust

    // Unsubmitted-weeks warning
    Unsubmitted(UnsubmittedMsg),
```

- In `struct EasyHarvest`, after `pub update_state: UpdateState,`:

```rust

    /// Past weeks with unsubmitted time, oldest first (last successful check).
    pub unsubmitted_weeks: Vec<crate::unsubmitted::UnsubmittedWeek>,
    /// When the last check was started — throttles window-reopen checks.
    pub unsubmitted_checked_at: Option<std::time::Instant>,
    /// ✕ pressed this session; deliberately not persisted.
    pub unsubmitted_dismissed: bool,
```

- In **both** struct literals (`EasyHarvest::new` and `test_instance`), after `update_state: UpdateState::Idle,`:

```rust
            unsubmitted_weeks: Vec::new(),
            unsubmitted_checked_at: None,
            unsubmitted_dismissed: false,
```

- In `EasyHarvest::new`, next to `let init_first_work_day = …;` add
  `let init_web_address = settings.harvest_web_address.clone().unwrap_or_default();`
  and in the `settings_form: SettingsFormState { … }` literal add `web_address_input: init_web_address,`.

- [ ] **Step 5: Wire into `src/app/update.rs`**

- After `Message::Team(msg) => self.update_team(msg),` add:

```rust

            // ── Unsubmitted-weeks warning ──
            Message::Unsubmitted(msg) => self.update_unsubmitted(msg),
```

- In `Message::CurrentUserLoaded` → `Ok(info)`, extend the `Task::batch([…])` with:

```rust
                            self.update_unsubmitted(UnsubmittedMsg::Check { force: true }),
                            self.load_company_task(),
```

- In `Message::TrayToggle`, reopen branch (`else { … }`), replace the final expression with:

```rust
                    Task::batch([
                        open_task.map(|id| Message::WindowIdReceived(Some(id))),
                        self.update_unsubmitted(UnsubmittedMsg::Check { force: false }),
                    ])
```

- [ ] **Step 6: Settings messages in `src/app/settings.rs`**

- `SettingsFormState`: add after `data_dir_saved: bool,`:

```rust
    /// Text field for `Settings::harvest_web_address`.
    pub web_address_input: String,
```

  and in `SettingsFormState::new` add `web_address_input: String::new(),`.

- `SettingsMsg`: add after `DismissAdminHint,`:

```rust

    WebAddressChanged(String),
    /// Normalise and persist the Harvest web address field.
    SaveWebAddress,
```

- Handlers, after the `DismissAdminHint` arm:

```rust
            SettingsMsg::WebAddressChanged(v) => {
                self.settings_form.web_address_input = v;
                Task::none()
            }

            SettingsMsg::SaveWebAddress => {
                let addr = crate::unsubmitted::normalize_web_address(&self.settings_form.web_address_input);
                self.settings_form.web_address_input = addr.clone().unwrap_or_default();
                self.settings.harvest_web_address = addr;
                self.save_settings_or_warn();
                Task::none()
            }
```

- [ ] **Step 7: Run tests**

Run: `cargo test --lib app::tests:: && cargo test --lib unsubmitted::`
Expected: all pass, including the 6 new app tests.

- [ ] **Step 8: Zero warnings**

Run: `cargo build 2>&1 | grep -cE '^warning'` → `0` and `cargo clippy --all-targets 2>&1 | grep -cE '^(warning|error)'` → `0`. Fix any before committing.

- [ ] **Step 9: Commit**

```bash
git add src/app/unsubmitted_warning.rs src/app/mod.rs src/app/update.rs src/app/settings.rs src/app/tests.rs
git commit -m "Check for unsubmitted past weeks on connect and window reopen"
```

---

### Task 5: Banner and settings UI

**Files:**
- Modify: `src/app/view.rs` (`view`, `impersonation_banner`, new `action_banner`, `banner_btn`, `unsubmitted_banner`)
- Modify: `src/ui/settings_view.rs` (new `unsubmitted_section`, pushed before `startup_section`)

**Interfaces:**
- Consumes: Task 4 `show_unsubmitted_banner`, `UnsubmittedMsg`, `SettingsMsg::{WebAddressChanged, SaveWebAddress}`, `settings_form.web_address_input`; Task 1 `banner_text`.

No new unit tests: iced views are not unit-tested in this repo, and the visibility logic is covered by `show_unsubmitted_banner` tests in Task 4. Verification is manual (Step 4).

- [ ] **Step 1: Extract `action_banner` in `src/app/view.rs`** and rewrite `impersonation_banner` on top of it:

```rust
/// Full-width coloured bar: message on the left, buttons on the right.
fn action_banner<'a>(
    message: String,
    background: Color,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut content = row![
        text(message).font(FONT_REGULAR).size(13).color(Color::WHITE),
        Space::new().width(iced::Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    for action in actions {
        content = content.push(action);
    }
    container(content)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(background)),
            ..Default::default()
        })
        .padding([8, 16])
        .width(iced::Length::Fill)
        .into()
}

/// Translucent-dark button used inside coloured banners.
fn banner_btn(label: &str, msg: Message) -> Element<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(13).color(Color::WHITE))
        .style(|_, _| button::Style {
            background: Some(iced::Background::Color(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.20 })),
            text_color: Color::WHITE,
            border: iced::Border { radius: 4.0.into(), ..Default::default() },
            ..Default::default()
        })
        .padding([4, 10])
        .on_press(msg)
        .into()
}

fn impersonation_banner(name: &str) -> Element<'static, Message> {
    action_banner(
        format!("Viewing {name} — read-only"),
        ACCENT,
        vec![banner_btn("Exit", Message::Team(TeamMsg::ImpersonationExit))],
    )
}

fn unsubmitted_banner(state: &EasyHarvest) -> Element<'_, Message> {
    let today = Local::now().naive_local().date();
    let mut actions = Vec::new();
    if state.settings.harvest_web_address.is_some() {
        actions.push(banner_btn("Open in Harvest", Message::Unsubmitted(UnsubmittedMsg::OpenInHarvest)));
    }
    actions.push(banner_btn("Recheck", Message::Unsubmitted(UnsubmittedMsg::Check { force: true })));
    actions.push(banner_btn("✕", Message::Unsubmitted(UnsubmittedMsg::Dismiss)));
    action_banner(
        crate::unsubmitted::banner_text(&state.unsubmitted_weeks, today),
        WARNING,
        actions,
    )
}
```

If the compiler reports lifetime errors on `banner_btn` returning `Element<'_, …>` for a `'static` caller, change its signature to `fn banner_btn(label: &'static str, msg: Message) -> Element<'static, Message>`.

- [ ] **Step 2: Render it** in `view`, between the `error_banner` and `update_banner` blocks:

```rust
        if self.show_unsubmitted_banner() {
            col = col.push(unsubmitted_banner(self));
        }
```

- [ ] **Step 3: Settings section** in `src/ui/settings_view.rs`. Add before `fn startup_section`:

```rust
fn unsubmitted_section(state: &EasyHarvest) -> Element<'_, Message> {
    container(
        column![
            section_heading("Harvest Web Address"),
            row![
                text_input("yourcompany.harvestapp.com", &state.settings_form.web_address_input)
                    .on_input(|v| Message::Settings(SettingsMsg::WebAddressChanged(v)))
                    .on_submit(Message::Settings(SettingsMsg::SaveWebAddress))
                    .size(13)
                    .padding([8, 10])
                    .style(input_style),
                Space::new().width(8).height(8),
                primary_btn("Save").on_press(Message::Settings(SettingsMsg::SaveWebAddress)),
            ]
            .align_y(Alignment::Center),
            caption(
                "Used by the unsubmitted-weeks banner's \u{201c}Open in Harvest\u{201d} \
                 button. Filled in automatically for Harvest administrators.",
            ),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}
```

In `view`, before `sections = sections.push(startup_section(state));` add:

```rust
    sections = sections.push(unsubmitted_section(state));
```

- [ ] **Step 4: Build, full test suite, manual check**

Run: `cargo build 2>&1 | grep -cE '^warning'` → `0`; `cargo clippy --all-targets 2>&1 | grep -cE '^(warning|error)'` → `0`; `cargo test` → all pass.

Manual (`cargo run`), with an account that has an unsubmitted past week:
1. Amber banner appears after connect with correct week text.
2. Settings → enter the web address → Save → banner shows **Open in Harvest**; clicking opens `…/time/week/YYYY/MM/DD` on the right week.
3. Submit that week in Harvest → **Recheck** → banner disappears.
4. With a week unsubmitted again: ✕ hides the banner; Recheck elsewhere does not bring it back; restart → banner is back.
5. Impersonation banner still looks and behaves as before (Exit works).

- [ ] **Step 5: Commit**

```bash
git add src/app/view.rs src/ui/settings_view.rs
git commit -m "Show unsubmitted-weeks banner and settings section"
```
