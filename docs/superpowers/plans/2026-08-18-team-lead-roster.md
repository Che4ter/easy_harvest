> **Status (2026-12-16):** history — implementation plan for the team lead roster and stats

# Team Lead Roster & Stats Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a team lead turn on "Team Lead Mode", manually add teammates by name + Harvest user ID, and see each teammate's overtime balance and vacation taken/remaining on a new Team tab — reusing the existing personal stats calculations unmodified.

**Architecture:** A new `TeamSettings`/`TeamMember` state module (mirrors `Settings` + `OvertimeAdjustmentStore`, JSON-persisted next to `settings.json`) holds the roster and per-member carryover/adjustments. A new `src/app/team.rs` domain module fetches each member's Harvest time entries via the *existing* `HarvestClient::list_all_time_entries(Some(user_id), from, to)` and feeds them through the *existing* `year_balance_and_holidays` helper — the exact function the personal Stats page uses — so a teammate's numbers are computed identically to their own account, by construction. A new Team tab (`src/ui/team_view.rs`) displays the roster; a new Team section in Settings (`src/ui/settings_view.rs`) manages the roster and per-member carryover, gated behind a manual `team_lead_mode` toggle (never auto-detected from Harvest permissions — see spec Feasibility findings).

This plan intentionally **excludes impersonation** (browsing a teammate's Day/Vacation/Billable/Project-Tracking tabs read-only). That is a separate, comparably-sized change touching all five existing view files and their load tasks; it will be a follow-up plan (`2026-08-18-team-lead-impersonation.md`) built on top of this one. Everything in this plan is shippable and useful on its own: it is the exact feature the boss asked for ("an easy way to track team members' hours, vacations and overtime").

**Tech Stack:** Rust, iced 0.13 (Elm architecture: `Task<Message>`/`Element`), serde/serde_json, chrono, existing `HarvestClient` (reqwest).

**Spec:** `docs/superpowers/specs/2026-08-18-team-lead-view-design.md`

## Global Constraints

- `cargo build` must produce **zero warnings** — fix or suppress before finishing any task.
- Reuse existing calculation code wherever possible — never invent new formulas. Every stats number for a team member must come from the same pure functions (`year_to_date_balance`, `holiday_stats`, `year_balance_and_holidays`) the personal account uses, parameterized differently — not reimplemented.
- The Harvest "manager" `access_role` is per-project, not a reliable "is a team lead" signal (confirmed live against the account). Team tab / Team settings visibility is gated **only** by the manual `Settings.team_lead_mode` toggle — never auto-detected.
- Team roster members are added manually (display name + numeric Harvest user ID). No auto-discovery is implemented in this plan (deferred as an optional follow-up task, see Task 9).
- A `TeamMember` with no carryover entry for the current year must still compute best-effort stats (missing carryover defaults to `0.0`, matching the existing own-account getters) and show a warning indicator, never block or hide the card.
- All new persisted fields on existing structs (e.g. `Settings.team_lead_mode`) must use `#[serde(default)]` so existing `settings.json` files on disk continue to deserialize without data loss.

---

## File Structure

**New files:**
- `src/state/team.rs` — `TeamMember`, `TeamSettings` structs + load/save/lookup methods. Mirrors `src/state/overtime_adjustments.rs`'s load/save pattern.
- `src/app/team.rs` — `TeamMsg`, `TeamMemberForm`, `TeamMemberStats`, `TeamPageState`, `update_team`. Mirrors `src/app/billable.rs`/`src/app/vacation.rs`'s domain-module shape.
- `src/ui/team_view.rs` — Team tab view (read-only roster cards). Mirrors `src/ui/billable_view.rs` (already read-only, simplest existing view to pattern-match).

**Modified files:**
- `src/state/settings.rs` — add `team_lead_mode: bool` field; extract the non-legacy core of `effective_holiday_days_for` into a free function `effective_holiday_days(...)` so `TeamMember` can call the identical logic without duplicating it or inheriting `Settings`'s legacy-migration branch (a brand-new struct can never have legacy data).
- `src/state/mod.rs` — add `pub mod team;`.
- `src/app/mod.rs` — add `Page::Team`, `Message::Team(TeamMsg)`, `team_settings: TeamSettings` + `team: TeamPageState` fields on `EasyHarvest`, wire into `new()` and `test_instance()`, re-export `TeamMsg`/`TeamPageState`/etc.
- `src/app/update.rs` — add `Message::Team(msg) => self.update_team(msg)` to the master match; add `Page::Team` arm to `dispatch_page_load`; kick off per-member carryover sync alongside the existing personal sync in the `CurrentUserLoaded` handler.
- `src/app/tasks.rs` — add `load_team_member_stats_task(&self, member: &TeamMember) -> Task<Message>` and `load_team_carryover_sync_task(&self, member: &TeamMember, year: i32) -> Task<Message>`, both thin re-parameterizations of the existing `load_stats_task`/`load_carryover_sync_task` around `year_balance_and_holidays`.
- `src/app/settings.rs` — add `SettingsMsg::TeamLeadModeToggle`; reload/reset `team_settings`/`team` in `SettingsMsg::SaveDataDir` and `SettingsMsg::Disconnect`; add `"team_settings.json"` to `migrate_data_files`'s file list.
- `src/app/view.rs` — `nav_bar` gains a `team_lead_mode: bool` parameter and a conditional "Team" button; `EasyHarvest::view()` gets a `Page::Team` arm.
- `src/ui/settings_view.rs` — add `team_lead_mode_section` (toggle, styled like the existing `startup_section` autostart toggle) and `team_management_section` (add-member form + per-member carryover/adjustments cards), inserted into `view()`'s column, `team_management_section` gated on `state.settings.team_lead_mode`.

---

### Task 1: Extract `effective_holiday_days` free function + add `team_lead_mode` setting

**Files:**
- Modify: `src/state/settings.rs:186-228` (the `effective_holiday_days_for`/`overtime_carryover_for` methods), `src/state/settings.rs:115-155` (`Settings` struct), `src/state/settings.rs:245-260` (`Default for Settings`)
- Test: `src/state/settings.rs` (inline `#[cfg(test)] mod tests`)

**Interfaces:**
- Produces: `pub fn effective_holiday_days(total_holiday_days_per_year: u32, first_work_day: Option<NaiveDate>, carryover: &HashMap<i32, YearCarryover>, expected_hours_per_day: f64, year: i32) -> f64` — module-level free function in `src/state/settings.rs`, used by both `Settings::effective_holiday_days_for` (Task 1) and `TeamMember::effective_holiday_days_for` (Task 2).
- Produces: `Settings.team_lead_mode: bool` field.

- [ ] **Step 1: Write the failing test for the extracted free function**

```rust
// in src/state/settings.rs, inside #[cfg(test)] mod tests
#[test]
fn effective_holiday_days_matches_method_for_prorated_first_year() {
    let mut carryover = HashMap::new();
    carryover.insert(2025, YearCarryover { holiday_hours: 13.12, ..Default::default() });
    let fwd = NaiveDate::from_ymd_opt(2025, 7, 1).unwrap();
    let direct = effective_holiday_days(25, Some(fwd), &carryover, 8.2, 2025);

    let s = Settings {
        total_holiday_days_per_year: 25,
        first_work_day: Some(fwd),
        carryover,
        total_weekly_hours: 41.0,
        work_percentage: 1.0,
        ..Default::default()
    };
    assert!((direct - s.effective_holiday_days_for(2025)).abs() < 1e-9);
}

#[test]
fn team_lead_mode_defaults_to_false() {
    assert!(!Settings::default().team_lead_mode);
}
```

- [ ] **Step 2: Run test to verify it fails to compile (function/field don't exist yet)**

Run: `cargo test --lib effective_holiday_days_matches_method_for_prorated_first_year`
Expected: compile error — `effective_holiday_days` not found, `team_lead_mode` field not found.

- [ ] **Step 3: Add the `team_lead_mode` field**

In `Settings` struct (after `first_work_day`):

```rust
    /// Enables the Team tab and Team management section in Settings.
    /// Manual toggle only — the Harvest "manager" access role is per-project,
    /// not a reliable "is a team lead" signal, so this is never auto-detected.
    #[serde(default)]
    pub team_lead_mode: bool,
```

In `impl Default for Settings`, add `team_lead_mode: false,` to the struct literal.

- [ ] **Step 4: Extract the free function and delegate**

Replace the body of `effective_holiday_days_for` (lines 186-223) with:

```rust
    pub fn effective_holiday_days_for(&self, year: i32) -> f64 {
        effective_holiday_days(
            self.total_holiday_days_per_year,
            self.first_work_day,
            &self.carryover,
            self.expected_hours_per_day(),
            year,
        )
    }
```

Add the free function at module scope (e.g. directly above `impl Settings`):

```rust
/// Effective vacation-day entitlement for `year`: base days per year, prorated
/// by `first_work_day` when employment started mid-year, plus carryover from
/// the previous year. Shared by `Settings::effective_holiday_days_for` and
/// `TeamMember::effective_holiday_days_for` (src/state/team.rs) so the two
/// never drift into separately-maintained copies of the same formula.
pub fn effective_holiday_days(
    total_holiday_days_per_year: u32,
    first_work_day: Option<NaiveDate>,
    carryover: &HashMap<i32, YearCarryover>,
    expected_hours_per_day: f64,
    year: i32,
) -> f64 {
    // M2-F2: years entirely before employment started contribute zero entitlement.
    if let Some(fwd) = first_work_day
        && year < fwd.year() {
        return 0.0;
    }
    let base = if let Some(fwd) = first_work_day {
        if fwd.year() == year {
            let year_start = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
            let year_end = NaiveDate::from_ymd_opt(year, 12, 31).unwrap();
            let days_in_year = year_end.signed_duration_since(year_start).num_days() + 1;
            let days_worked = (year_end.signed_duration_since(fwd).num_days() + 1)
                .min(days_in_year)
                .max(0);
            total_holiday_days_per_year as f64
                * days_worked as f64
                / days_in_year as f64
        } else {
            total_holiday_days_per_year as f64
        }
    } else {
        total_holiday_days_per_year as f64
    };
    base + carryover.get(&year).map(|c| {
        if c.holiday_hours == 0.0 && c.legacy_holiday_days > 0.0 {
            c.legacy_holiday_days
        } else if expected_hours_per_day > 0.0 {
            c.holiday_hours / expected_hours_per_day
        } else {
            0.0
        }
    }).unwrap_or(0.0)
}
```

`overtime_carryover_for` is left unchanged (it is already a one-line lookup — `TeamMember` will replicate that one line directly rather than sharing a free function, since there is no risk of drift on a single `HashMap::get` call).

- [ ] **Step 5: Run tests to verify they pass, and run the existing settings test suite for regressions**

Run: `cargo test --lib settings::`
Expected: all pass, including the pre-existing `effective_holiday_days_for`/`test_expected_hours` tests (unchanged behavior).

- [ ] **Step 6: Run zero-warnings build check**

Run: `cargo build 2>&1 | grep -i warning`
Expected: no output.

- [ ] **Step 7: Commit**

```bash
git add src/state/settings.rs
git commit -m "Extract effective_holiday_days as a free function; add team_lead_mode setting"
```

---

### Task 2: `TeamMember` / `TeamSettings` state module

**Files:**
- Create: `src/state/team.rs`
- Test: `src/state/team.rs` (inline `#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: `crate::state::settings::{effective_holiday_days, YearCarryover}` (Task 1), `crate::state::overtime_adjustments::OvertimeAdjustmentStore` (existing), `crate::state::io::{load_json, atomic_write}` (existing).
- Produces:
  ```rust
  pub struct TeamMember {
      pub harvest_user_id: i64,
      pub display_name: String,
      pub expected_hours_per_day: f64,
      pub total_holiday_days_per_year: u32,
      pub holiday_task_ids: Vec<i64>,
      pub first_work_day: Option<NaiveDate>,
      pub carryover: HashMap<i32, YearCarryover>,
      pub overtime_adjustments: OvertimeAdjustmentStore,
  }
  impl TeamMember {
      pub fn effective_holiday_days_for(&self, year: i32) -> f64;
      pub fn overtime_carryover_for(&self, year: i32) -> f64;
      pub fn missing_carryover_for(&self, year: i32) -> bool;
  }
  pub struct TeamSettings { pub members: Vec<TeamMember> }
  impl TeamSettings {
      pub fn path(data_dir: &Path) -> PathBuf;
      pub fn load(data_dir: &Path) -> Self;
      pub fn save(&self, data_dir: &Path) -> Result<(), std::io::Error>;
      pub fn member(&self, harvest_user_id: i64) -> Option<&TeamMember>;
      pub fn member_mut(&mut self, harvest_user_id: i64) -> Option<&mut TeamMember>;
  }
  ```

- [ ] **Step 1: Write the failing tests**

```rust
// src/state/team.rs
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::overtime_adjustments::OvertimeAdjustmentStore;
use super::settings::{effective_holiday_days, YearCarryover};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMember {
    pub harvest_user_id: i64,
    pub display_name: String,
    pub expected_hours_per_day: f64,
    pub total_holiday_days_per_year: u32,
    #[serde(default)]
    pub holiday_task_ids: Vec<i64>,
    #[serde(default)]
    pub first_work_day: Option<NaiveDate>,
    #[serde(default)]
    pub carryover: HashMap<i32, YearCarryover>,
    #[serde(default)]
    pub overtime_adjustments: OvertimeAdjustmentStore,
}

impl TeamMember {
    pub fn effective_holiday_days_for(&self, year: i32) -> f64 {
        effective_holiday_days(
            self.total_holiday_days_per_year,
            self.first_work_day,
            &self.carryover,
            self.expected_hours_per_day,
            year,
        )
    }

    pub fn overtime_carryover_for(&self, year: i32) -> f64 {
        self.carryover.get(&year).map(|c| c.overtime_hours).unwrap_or(0.0)
    }

    /// True when no carryover entry exists for `year` — callers use this to
    /// show a warning indicator, since stats still compute (falling back to
    /// 0.0 carryover) but may understate the member's true balance.
    pub fn missing_carryover_for(&self, year: i32) -> bool {
        !self.carryover.contains_key(&year)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TeamSettings {
    pub members: Vec<TeamMember>,
}

impl TeamSettings {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("team_settings.json")
    }

    pub fn load(data_dir: &Path) -> Self {
        super::io::load_json(&Self::path(data_dir)).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), std::io::Error> {
        std::fs::create_dir_all(data_dir)?;
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        super::io::atomic_write(&Self::path(data_dir), &json)
    }

    pub fn member(&self, harvest_user_id: i64) -> Option<&TeamMember> {
        self.members.iter().find(|m| m.harvest_user_id == harvest_user_id)
    }

    pub fn member_mut(&mut self, harvest_user_id: i64) -> Option<&mut TeamMember> {
        self.members.iter_mut().find(|m| m.harvest_user_id == harvest_user_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: i64) -> TeamMember {
        TeamMember {
            harvest_user_id: id,
            display_name: "Alex".into(),
            expected_hours_per_day: 8.2,
            total_holiday_days_per_year: 25,
            holiday_task_ids: vec![],
            first_work_day: None,
            carryover: HashMap::new(),
            overtime_adjustments: OvertimeAdjustmentStore::default(),
        }
    }

    #[test]
    fn missing_carryover_true_when_absent() {
        let m = member(1);
        assert!(m.missing_carryover_for(2026));
    }

    #[test]
    fn missing_carryover_false_when_present() {
        let mut m = member(1);
        m.carryover.insert(2026, YearCarryover::default());
        assert!(!m.missing_carryover_for(2026));
    }

    #[test]
    fn overtime_carryover_for_defaults_to_zero() {
        let m = member(1);
        assert_eq!(m.overtime_carryover_for(2026), 0.0);
    }

    #[test]
    fn member_and_member_mut_lookup_by_id() {
        let mut ts = TeamSettings { members: vec![member(1), member(2)] };
        assert_eq!(ts.member(2).unwrap().harvest_user_id, 2);
        assert!(ts.member(999).is_none());
        ts.member_mut(1).unwrap().display_name = "Renamed".into();
        assert_eq!(ts.member(1).unwrap().display_name, "Renamed");
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut ts = TeamSettings::default();
        let mut m = member(42);
        m.display_name = "Gian Luca's Report".into();
        m.carryover.insert(2026, YearCarryover { overtime_hours: 3.5, ..Default::default() });
        ts.members.push(m);
        ts.save(dir.path()).unwrap();

        let loaded = TeamSettings::load(dir.path());
        assert_eq!(loaded.members.len(), 1);
        assert_eq!(loaded.member(42).unwrap().display_name, "Gian Luca's Report");
        assert_eq!(loaded.member(42).unwrap().overtime_carryover_for(2026), 3.5);
    }

    #[test]
    fn load_missing_file_returns_default() {
        let dir = tempfile::tempdir().unwrap();
        let ts = TeamSettings::load(dir.path());
        assert!(ts.members.is_empty());
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --lib` (will fail to compile — `src/state/team.rs` not yet registered as a module)
Expected: compile error about unresolved module (this also verifies step 3 is needed before anything compiles).

- [ ] **Step 3: Register the module**

In `src/state/mod.rs`, add:

```rust
pub mod team;
```

(alphabetically, after `pub mod templates;` — actually insert between `settings` and `templates` to keep alphabetical order: `pub mod settings;` / `pub mod team;` / `pub mod templates;`)

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib team::`
Expected: all 6 tests pass.

- [ ] **Step 5: Run zero-warnings build check**

Run: `cargo build 2>&1 | grep -i warning`
Expected: no output.

- [ ] **Step 6: Commit**

```bash
git add src/state/team.rs src/state/mod.rs
git commit -m "Add TeamMember/TeamSettings state module"
```

---

### Task 3: Wire `TeamSettings` into app struct, startup, data-dir migration, and disconnect

**Files:**
- Modify: `src/app/mod.rs` (struct fields, `new()`, `test_instance()`)
- Modify: `src/app/settings.rs` (`SettingsMsg::Disconnect`, `SettingsMsg::SaveDataDir`, `migrate_data_files`)
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: `crate::state::team::TeamSettings` (Task 2). `TeamPageState` (Task 4) is referenced here but only as a field declaration — its definition happens in Task 4, so this task's struct literal uses `TeamPageState::new()`/`TeamPageState::default()` which Task 4 must provide with those exact names. To keep Task 3 self-contained and independently testable, this task defines a **minimal** `TeamPageState` placeholder in `src/app/team.rs` (just enough to compile) that Task 4 then fleshes out — see Step 3 below.

- [ ] **Step 1: Write the failing test**

```rust
// src/app/tests.rs
#[test]
fn test_instance_has_empty_team_roster() {
    let dir = tempfile::tempdir().unwrap();
    let app = EasyHarvest::test_instance(dir.path());
    assert!(app.team_settings.members.is_empty());
    assert!(!app.settings.team_lead_mode);
}
```

- [ ] **Step 2: Run test to verify it fails to compile**

Run: `cargo test --lib test_instance_has_empty_team_roster`
Expected: compile error — no field `team_settings` on `EasyHarvest`.

- [ ] **Step 3: Create the minimal `src/app/team.rs` scaffold**

```rust
// src/app/team.rs
use super::*;

#[derive(Debug, Clone, Default)]
pub struct TeamPageState;

impl TeamPageState {
    pub fn new() -> Self {
        Self
    }
}
```

Register it in `src/app/mod.rs`: add `mod team;` next to the other `mod ...;` declarations (alphabetically after `mod subscription;`... actually place next to `mod stats;`, i.e. `mod stats; mod subscription; mod team; mod view;` — keep the existing block's order and just insert `mod team;` before `mod view;`), and re-export: `pub use team::TeamPageState;` next to the other `pub use` lines.

- [ ] **Step 4: Add fields to `EasyHarvest` struct**

In `src/app/mod.rs`, in the `EasyHarvest` struct (after `pub project_tracking: ProjectTrackingPageState,`):

```rust
    pub team_settings: crate::state::team::TeamSettings,
    pub team: TeamPageState,
```

- [ ] **Step 5: Wire into `EasyHarvest::new()`**

Add near the other JSON loads (after `let overtime_adjustments = OvertimeAdjustmentStore::load(&settings.data_dir);`):

```rust
        let team_settings = crate::state::team::TeamSettings::load(&settings.data_dir);
```

Add to the `Self { ... }` struct literal (after `project_tracking,`):

```rust
            team_settings,
            team: TeamPageState::new(),
```

- [ ] **Step 6: Wire into `EasyHarvest::test_instance()`**

Add near the other loads (after `let overtime_adjustments = OvertimeAdjustmentStore::load(data_dir);`):

```rust
        let team_settings = crate::state::team::TeamSettings::load(data_dir);
```

Add to the `Self { ... }` struct literal (after `project_tracking: ProjectTrackingPageState::new(data_dir, today.year()),`):

```rust
            team_settings,
            team: TeamPageState::new(),
```

- [ ] **Step 7: Run test to verify it passes**

Run: `cargo test --lib test_instance_has_empty_team_roster`
Expected: PASS.

- [ ] **Step 8: Add `SettingsMsg::TeamLeadModeToggle`, reload on `SaveDataDir`, migrate on folder change, reset on `Disconnect`**

In `src/app/settings.rs`, add to the `SettingsMsg` enum (after the last variant, `CarryoverReset`):

```rust
    /// Toggle Team Lead Mode — shows/hides the Team tab and Team management
    /// section. Manual only; never auto-detected from Harvest permissions.
    TeamLeadModeToggle,
```

Add a match arm in `update_settings` (anywhere in the match, e.g. right after the `SettingsMsg::AutostartToggle` arm):

```rust
            SettingsMsg::TeamLeadModeToggle => {
                self.settings.team_lead_mode = !self.settings.team_lead_mode;
                self.save_settings_or_warn();
                Task::none()
            }
```

In `SettingsMsg::Disconnect`'s body, add (near `self.overtime_adj_form = None;`):

```rust
                self.team.stats.clear();
```

(Note: `stats` field on `TeamPageState` is introduced in Task 4; this line is added here as a forward reference and will compile once Task 4 lands. If executing tasks strictly in order, skip this line in Task 3 and add it as part of Task 4's Disconnect touch-up instead — see Task 4 Step 9.)

In `SettingsMsg::SaveDataDir`'s body, add (near `self.overtime_adjustments = OvertimeAdjustmentStore::load(&new_dir);`):

```rust
                self.team_settings = crate::state::team::TeamSettings::load(&new_dir);
```

In `migrate_data_files`'s `files` array (`src/app/settings.rs`), add `"team_settings.json"`:

```rust
    let files = [
        "favorites.json",
        "templates.json",
        "overtime_adjustments.json",
        "project_budgets.json",
        "team_settings.json",
    ];
```

- [ ] **Step 9: Run the full test suite for regressions**

Run: `cargo test --lib`
Expected: all pass.

- [ ] **Step 10: Run zero-warnings build check**

Run: `cargo build 2>&1 | grep -i warning`
Expected: no output.

- [ ] **Step 11: Commit**

```bash
git add src/app/mod.rs src/app/team.rs src/app/settings.rs src/app/tests.rs
git commit -m "Wire TeamSettings into app state, startup, migration, and disconnect"
```

---

### Task 4: `TeamMsg` / `TeamPageState` / `update_team` — roster management + stats loading

**Files:**
- Modify: `src/app/team.rs` (replace the Task 3 scaffold)
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: `crate::state::team::{TeamMember, TeamSettings}` (Task 2), `crate::state::settings::YearCarryover` (existing), `crate::state::overtime_adjustments::{OvertimeAdjustment, OvertimeAdjustmentStore}` (existing), `crate::app::OvertimeAdjustmentForm` + its `validate(expected_year) -> Result<ValidatedAdjustment, String>` (existing, `src/app/stats.rs`), `crate::stats::{YearBalance, HolidayStats}` (existing).
- Produces:
  ```rust
  pub struct TeamMemberForm { pub name_input: String, pub id_input: String, pub error: Option<String> }
  pub struct TeamMemberStats { pub year_balance: Option<YearBalance>, pub holiday_stats: Option<HolidayStats>, pub loading: bool, pub error: Option<String> }
  pub struct TeamPageState {
      pub add_form: TeamMemberForm,
      pub stats: HashMap<i64, TeamMemberStats>,
      pub adjustment_forms: HashMap<i64, OvertimeAdjustmentForm>,
      pub gen: u64,
  }
  pub enum TeamMsg {
      Refresh,
      MemberStatsLoaded(u64, i64, Result<(YearBalance, HolidayStats), String>),
      NameChanged(String), HarvestIdChanged(String), AddMember, RemoveMember(i64),
      CarryoverDelete(i64, i32), CarryoverSyncStart(i64),
      CarryoverSyncLoaded(i64, i32, Result<(YearBalance, HolidayStats), String>), CarryoverReset(i64),
      AdjShowForm(i64), AdjHideForm(i64), AdjDateChanged(i64, String), AdjHoursChanged(i64, String),
      AdjReasonChanged(i64, String), AdjSubmit(i64), AdjDelete(i64, u64),
  }
  impl EasyHarvest { pub(super) fn update_team(&mut self, msg: TeamMsg) -> Task<Message>; }
  ```
  `update_team`'s task-returning arms (`Refresh`, `CarryoverSyncStart`) call `self.load_team_member_stats_task(member)` / `self.load_team_carryover_sync_task(member, year)`, which Task 5 defines in `src/app/tasks.rs`. This task compiles those call sites now and Task 5 makes them resolve.

- [ ] **Step 1: Write failing tests for the pure/local-mutation message handlers**

```rust
// src/app/tests.rs
use crate::app::TeamMsg;
use crate::state::team::TeamMember;
use crate::state::overtime_adjustments::OvertimeAdjustmentStore;

fn team_member(id: i64, name: &str) -> TeamMember {
    TeamMember {
        harvest_user_id: id,
        display_name: name.into(),
        expected_hours_per_day: 8.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![],
        first_work_day: None,
        carryover: std::collections::HashMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    }
}

#[test]
fn add_member_rejects_empty_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.add_form.id_input = "12345".into();
    let _ = app.update_team(TeamMsg::AddMember);
    assert!(app.team.add_form.error.is_some());
    assert!(app.team_settings.members.is_empty());
}

#[test]
fn add_member_rejects_non_numeric_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.add_form.name_input = "Alex".into();
    app.team.add_form.id_input = "not-a-number".into();
    let _ = app.update_team(TeamMsg::AddMember);
    assert!(app.team.add_form.error.is_some());
    assert!(app.team_settings.members.is_empty());
}

#[test]
fn add_member_rejects_duplicate_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(99, "Existing"));
    app.team.add_form.name_input = "Alex".into();
    app.team.add_form.id_input = "99".into();
    let _ = app.update_team(TeamMsg::AddMember);
    assert!(app.team.add_form.error.is_some());
    assert_eq!(app.team_settings.members.len(), 1);
}

#[test]
fn add_member_succeeds_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.add_form.name_input = "Alex".into();
    app.team.add_form.id_input = "555".into();
    let _ = app.update_team(TeamMsg::AddMember);
    assert!(app.team.add_form.error.is_none());
    assert_eq!(app.team_settings.members.len(), 1);
    assert_eq!(app.team_settings.members[0].harvest_user_id, 555);
    assert_eq!(app.team_settings.members[0].display_name, "Alex");
    // New member inherits the team lead's own defaults so stats compute
    // sensibly before anyone edits them.
    assert_eq!(app.team_settings.members[0].expected_hours_per_day, app.settings.expected_hours_per_day());

    let reloaded = crate::state::team::TeamSettings::load(dir.path());
    assert_eq!(reloaded.members.len(), 1, "AddMember must persist to disk");
}

#[test]
fn remove_member_clears_stats_and_forms() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(7, "Bye"));
    app.team.stats.insert(7, crate::app::TeamMemberStats::default());
    app.team.adjustment_forms.insert(7, crate::app::OvertimeAdjustmentForm::default());

    let _ = app.update_team(TeamMsg::RemoveMember(7));

    assert!(app.team_settings.members.is_empty());
    assert!(!app.team.stats.contains_key(&7));
    assert!(!app.team.adjustment_forms.contains_key(&7));
    let reloaded = crate::state::team::TeamSettings::load(dir.path());
    assert!(reloaded.members.is_empty(), "RemoveMember must persist to disk");
}

#[test]
fn member_stats_loaded_ignores_stale_generation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.gen = 5;
    let _ = app.update_team(TeamMsg::MemberStatsLoaded(
        4, // stale gen
        1,
        Err("should be ignored".into()),
    ));
    assert!(app.team.stats.get(&1).is_none());
}

#[test]
fn member_stats_loaded_stores_result_for_current_generation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.gen = 1;
    let _ = app.update_team(TeamMsg::MemberStatsLoaded(1, 1, Err("boom".into())));
    let s = app.team.stats.get(&1).expect("entry must be created");
    assert_eq!(s.error.as_deref(), Some("boom"));
    assert!(!s.loading);
}

#[test]
fn carryover_delete_removes_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut m = team_member(3, "Carry");
    m.carryover.insert(2026, crate::state::settings::YearCarryover::default());
    app.team_settings.members.push(m);

    let _ = app.update_team(TeamMsg::CarryoverDelete(3, 2026));

    assert!(!app.team_settings.member(3).unwrap().carryover.contains_key(&2026));
}

#[test]
fn carryover_sync_loaded_preserves_user_defined_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut m = team_member(3, "Carry");
    m.first_work_day = Some(chrono::NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
    m.carryover.insert(2026, crate::state::settings::YearCarryover {
        holiday_hours: 12.0, overtime_hours: -2.0, is_user_defined: true, ..Default::default()
    });
    app.team_settings.members.push(m);

    let _ = app.update_team(TeamMsg::CarryoverSyncLoaded(
        3, 2025,
        Ok((crate::stats::YearBalance {
            period: crate::stats::PeriodStats::default(),
            carryover_hours: 0.0, manual_adjustments_hours: 0.0, total_balance: 999.0,
        }, crate::stats::HolidayStats { days_taken: 0.0, days_remaining: 0.0, total_days: 0.0 })),
    ));

    let entry = &app.team_settings.member(3).unwrap().carryover[&2026];
    assert_eq!(entry.holiday_hours, 12.0, "user-defined entry must not be overwritten");
    assert_eq!(entry.overtime_hours, -2.0);
}

#[test]
fn adj_submit_rejects_invalid_form_without_mutating_store() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Adj"));
    app.team.adjustment_forms.insert(9, crate::app::OvertimeAdjustmentForm {
        date_input: "not-a-date".into(),
        hours_input: "4".into(),
        reason_input: "test".into(),
        error: None,
    });

    let _ = app.update_team(TeamMsg::AdjSubmit(9));

    assert!(app.team.adjustment_forms.get(&9).unwrap().error.is_some());
    assert!(app.team_settings.member(9).unwrap().overtime_adjustments.adjustments_for(chrono::Local::now().naive_local().date().year()).is_empty());
}

#[test]
fn adj_delete_removes_entry_by_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut m = team_member(9, "Adj");
    let year = chrono::Local::now().naive_local().date().year();
    m.overtime_adjustments.adjustments_for_mut(year).push(
        crate::state::overtime_adjustments::OvertimeAdjustment {
            id: 1, date: format!("{year}-03-01"), hours: 2.0, reason: "Bonus".into(),
        }
    );
    app.team_settings.members.push(m);

    let _ = app.update_team(TeamMsg::AdjDelete(9, 1));

    assert!(app.team_settings.member(9).unwrap().overtime_adjustments.adjustments_for(year).is_empty());
}
```

- [ ] **Step 2: Run tests to verify they fail to compile**

Run: `cargo test --lib`
Expected: compile errors — `TeamMsg`, `TeamMemberStats`, etc. don't exist with the right shape yet.

- [ ] **Step 3: Replace `src/app/team.rs`'s scaffold with the full implementation**

```rust
// src/app/team.rs
use super::*;
use crate::state::settings::YearCarryover;
use crate::state::team::TeamMember;
use std::collections::HashMap;

// ── Sub-state ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct TeamMemberForm {
    pub name_input: String,
    pub id_input: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TeamMemberStats {
    pub year_balance: Option<YearBalance>,
    pub holiday_stats: Option<HolidayStats>,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct TeamPageState {
    pub add_form: TeamMemberForm,
    pub stats: HashMap<i64, TeamMemberStats>,
    pub adjustment_forms: HashMap<i64, OvertimeAdjustmentForm>,
    pub gen: u64,
}

impl TeamPageState {
    pub fn new() -> Self {
        Self::default()
    }
}

// ── Messages ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum TeamMsg {
    /// Re-fetch current-year stats for every roster member.
    Refresh,
    MemberStatsLoaded(u64, i64, Result<(YearBalance, HolidayStats), String>),

    NameChanged(String),
    HarvestIdChanged(String),
    AddMember,
    RemoveMember(i64),

    CarryoverDelete(i64, i32),
    CarryoverSyncStart(i64),
    CarryoverSyncLoaded(i64, i32, Result<(YearBalance, HolidayStats), String>),
    CarryoverReset(i64),

    AdjShowForm(i64),
    AdjHideForm(i64),
    AdjDateChanged(i64, String),
    AdjHoursChanged(i64, String),
    AdjReasonChanged(i64, String),
    AdjSubmit(i64),
    AdjDelete(i64, u64),
}

impl EasyHarvest {
    fn save_team_or_warn(&mut self) {
        if let Err(e) = self.team_settings.save(&self.settings.data_dir) {
            self.error_banner = Some(format!("Failed to save team settings: {e}"));
        }
    }

    pub(super) fn update_team(&mut self, msg: TeamMsg) -> Task<Message> {
        match msg {
            TeamMsg::Refresh => {
                self.team.gen += 1;
                for member in &self.team_settings.members {
                    self.team.stats.entry(member.harvest_user_id).or_default().loading = true;
                }
                let members: Vec<TeamMember> = self.team_settings.members.clone();
                Task::batch(
                    members.iter().map(|m| self.load_team_member_stats_task(m)).collect::<Vec<_>>()
                )
            }

            TeamMsg::MemberStatsLoaded(r#gen, user_id, result) => {
                if r#gen != self.team.gen { return Task::none(); }
                let entry = self.team.stats.entry(user_id).or_default();
                entry.loading = false;
                match result {
                    Ok((balance, holidays)) => {
                        entry.year_balance = Some(balance);
                        entry.holiday_stats = Some(holidays);
                        entry.error = None;
                    }
                    Err(e) => entry.error = Some(e),
                }
                Task::none()
            }

            TeamMsg::NameChanged(v) => {
                self.team.add_form.name_input = v;
                self.team.add_form.error = None;
                Task::none()
            }

            TeamMsg::HarvestIdChanged(v) => {
                self.team.add_form.id_input = v;
                self.team.add_form.error = None;
                Task::none()
            }

            TeamMsg::AddMember => {
                let name = self.team.add_form.name_input.trim().to_string();
                if name.is_empty() {
                    self.team.add_form.error = Some("Enter a name.".into());
                    return Task::none();
                }
                let id_str = self.team.add_form.id_input.trim().to_string();
                let harvest_user_id: i64 = match id_str.parse() {
                    Ok(v) if v > 0 => v,
                    _ => {
                        self.team.add_form.error =
                            Some("Enter a valid Harvest user ID (positive number).".into());
                        return Task::none();
                    }
                };
                if self.team_settings.member(harvest_user_id).is_some() {
                    self.team.add_form.error =
                        Some("A team member with this Harvest user ID already exists.".into());
                    return Task::none();
                }
                self.team_settings.members.push(TeamMember {
                    harvest_user_id,
                    display_name: name,
                    expected_hours_per_day: self.settings.expected_hours_per_day(),
                    total_holiday_days_per_year: self.settings.total_holiday_days_per_year,
                    holiday_task_ids: self.settings.holiday_task_ids.clone(),
                    first_work_day: None,
                    carryover: HashMap::new(),
                    overtime_adjustments: OvertimeAdjustmentStore::default(),
                });
                if let Err(e) = self.team_settings.save(&self.settings.data_dir) {
                    self.team_settings.members.retain(|m| m.harvest_user_id != harvest_user_id);
                    self.error_banner = Some(format!("Failed to save team roster: {e}"));
                    return Task::none();
                }
                self.team.add_form = TeamMemberForm::default();
                Task::done(Message::Team(TeamMsg::Refresh))
            }

            TeamMsg::RemoveMember(id) => {
                self.team_settings.members.retain(|m| m.harvest_user_id != id);
                self.team.stats.remove(&id);
                self.team.adjustment_forms.remove(&id);
                self.save_team_or_warn();
                Task::none()
            }

            TeamMsg::CarryoverDelete(id, year) => {
                if let Some(member) = self.team_settings.member_mut(id) {
                    member.carryover.remove(&year);
                }
                self.save_team_or_warn();
                Task::none()
            }

            TeamMsg::CarryoverReset(id) => {
                if let Some(member) = self.team_settings.member_mut(id) {
                    member.carryover.retain(|_, v| v.is_user_defined);
                    if let Some(fwd) = member.first_work_day {
                        member.carryover.entry(fwd.year()).or_default();
                    }
                }
                self.save_team_or_warn();
                self.update_team(TeamMsg::CarryoverSyncStart(id))
            }

            TeamMsg::CarryoverSyncStart(id) => {
                let current_year = Local::now().naive_local().date().year();
                let Some(member) = self.team_settings.member(id) else { return Task::none(); };
                let Some(fwd) = member.first_work_day else { return Task::none(); };
                let start = fwd.year();
                match (start..current_year).find(|&y| !member.carryover.contains_key(&(y + 1))) {
                    Some(first_missing) => self.load_team_carryover_sync_task(member, first_missing),
                    None => Task::none(),
                }
            }

            TeamMsg::CarryoverSyncLoaded(id, year, result) => {
                let next = year + 1;
                if let Some(member) = self.team_settings.member_mut(id) {
                    match result {
                        Ok((balance, holidays)) => {
                            let user_defined =
                                member.carryover.get(&next).is_some_and(|c| c.is_user_defined);
                            if !user_defined {
                                let epd = member.expected_hours_per_day;
                                member.carryover.insert(next, YearCarryover {
                                    overtime_hours: balance.total_balance,
                                    holiday_hours: holidays.days_remaining * epd,
                                    ..Default::default()
                                });
                            }
                        }
                        Err(_) => {
                            member.carryover.entry(next).or_default();
                        }
                    }
                }
                self.save_team_or_warn();
                self.update_team(TeamMsg::CarryoverSyncStart(id))
            }

            TeamMsg::AdjShowForm(id) => {
                self.team.adjustment_forms.insert(id, OvertimeAdjustmentForm::default());
                Task::none()
            }

            TeamMsg::AdjHideForm(id) => {
                self.team.adjustment_forms.remove(&id);
                Task::none()
            }

            TeamMsg::AdjDateChanged(id, v) => {
                if let Some(f) = self.team.adjustment_forms.get_mut(&id) { f.date_input = v; f.error = None; }
                Task::none()
            }

            TeamMsg::AdjHoursChanged(id, v) => {
                if let Some(f) = self.team.adjustment_forms.get_mut(&id) { f.hours_input = v; f.error = None; }
                Task::none()
            }

            TeamMsg::AdjReasonChanged(id, v) => {
                if let Some(f) = self.team.adjustment_forms.get_mut(&id) { f.reason_input = v; f.error = None; }
                Task::none()
            }

            TeamMsg::AdjSubmit(id) => {
                let current_year = Local::now().naive_local().date().year();
                let Some(form) = self.team.adjustment_forms.get(&id).cloned() else { return Task::none(); };
                let validated = match form.validate(current_year) {
                    Ok(v) => v,
                    Err(e) => {
                        if let Some(f) = self.team.adjustment_forms.get_mut(&id) { f.error = Some(e); }
                        return Task::none();
                    }
                };
                if let Some(member) = self.team_settings.member_mut(id) {
                    let adj_id = member.overtime_adjustments.next_id;
                    member.overtime_adjustments.next_id += 1;
                    member.overtime_adjustments.adjustments_for_mut(validated.date.year()).push(
                        crate::state::overtime_adjustments::OvertimeAdjustment {
                            id: adj_id,
                            date: validated.date.format("%Y-%m-%d").to_string(),
                            hours: validated.hours,
                            reason: validated.reason,
                        }
                    );
                }
                self.save_team_or_warn();
                self.team.adjustment_forms.remove(&id);
                Task::done(Message::Team(TeamMsg::Refresh))
            }

            TeamMsg::AdjDelete(id, adj_id) => {
                let current_year = Local::now().naive_local().date().year();
                if let Some(member) = self.team_settings.member_mut(id) {
                    member.overtime_adjustments.adjustments_for_mut(current_year).retain(|a| a.id != adj_id);
                }
                self.save_team_or_warn();
                Task::done(Message::Team(TeamMsg::Refresh))
            }
        }
    }
}
```

Update the `pub use` block in `src/app/mod.rs`:

```rust
pub use team::{TeamMsg, TeamMemberForm, TeamMemberStats, TeamPageState};
```

(replacing the Task 3 scaffold's `pub use team::TeamPageState;`.)

- [ ] **Step 4: Note on `Task::batch` over `Vec` — `TeamMember` needs `Clone`**

`TeamMember` already derives `Clone` (Task 2), so `self.team_settings.members.clone()` in `TeamMsg::Refresh` works. This clone is required to end the immutable borrow of `self.team_settings` before calling `self.load_team_member_stats_task(m)`, which takes `&self` — cloning avoids a borrow-checker conflict with the `for member in &self.team_settings.members { self.team.stats... }` loop immediately above it in the same arm. No code change needed here — this step is a note for the implementer, not an edit.

- [ ] **Step 5: This task will not compile yet — `load_team_member_stats_task`/`load_team_carryover_sync_task` don't exist**

That's expected: Task 5 adds them to `src/app/tasks.rs`. Continue to Task 5 before running the test suite for this task; do not commit Task 4 in isolation. (If your workflow requires each task to compile standalone, merge Task 4's Step 3 and Task 5's Step 3 into a single edit pass before the first `cargo build` — the test assertions above do not exercise the task-returning arms directly, only their side effects on `self.team_settings`/`self.team.add_form`/`self.team.stats`, so they do not require the async tasks to exist at test-run time, only at compile time.)

- [ ] **Step 6: Continue directly to Task 5, then return here to run tests**

(See Task 5.)

---

### Task 5: Async fetch tasks — `load_team_member_stats_task` / `load_team_carryover_sync_task`

**Files:**
- Modify: `src/app/tasks.rs`

**Interfaces:**
- Consumes: `HarvestClient::list_all_time_entries(user_id: Option<i64>, from: &str, to: &str)` (existing, unmodified), `year_balance_and_holidays(...)` (existing, unmodified), `balance_end_for_year(...)` (existing), `swiss_public_holidays(...)` (existing), `crate::state::team::TeamMember` (Task 2), `TeamMsg::MemberStatsLoaded`/`TeamMsg::CarryoverSyncLoaded` (Task 4).
- Produces: `pub(super) fn load_team_member_stats_task(&self, member: &TeamMember) -> Task<Message>`, `pub(super) fn load_team_carryover_sync_task(&self, member: &TeamMember, year: i32) -> Task<Message>` on `impl EasyHarvest` in `src/app/tasks.rs`.

- [ ] **Step 1: No new unit test — these are thin async wrappers around already-tested pure logic**

`year_balance_and_holidays` is already covered by existing tests (`src/app/tests.rs`), and Task 4's tests already cover what happens to app state once a `(YearBalance, HolidayStats)` result arrives via `MemberStatsLoaded`/`CarryoverSyncLoaded`. The only new logic here is threading `member`'s fields through instead of `self.settings`'s — verified by a direct code-reading self-check (Step 4) plus the end-to-end `cargo build` + `cargo test` pass. This mirrors how `load_stats_task`/`load_carryover_sync_task` themselves have no dedicated unit tests (their pure inner computation does).

- [ ] **Step 2: Add the two task functions to `src/app/tasks.rs`**

Add inside `impl EasyHarvest` (e.g. directly after `load_carryover_sync_task`):

```rust
    /// Fetch current-year time entries for one team member and compute their
    /// overtime/vacation stats via the same `year_balance_and_holidays` helper
    /// the personal Stats page uses — the calculation is identical, only the
    /// entries source (this member's Harvest user ID) and config (their
    /// `TeamMember`) differ from the personal-account version.
    pub(super) fn load_team_member_stats_task(
        &self,
        member: &crate::state::team::TeamMember,
    ) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let today = Local::now().naive_local().date();
        let year = today.year();
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let balance_end = balance_end_for_year(year, today);
        let expected_per_day = member.expected_hours_per_day;
        let public_holidays = swiss_public_holidays(year);
        let carryover = member.overtime_carryover_for(year);
        let holiday_task_ids = member.holiday_task_ids.clone();
        let total_holiday_days = member.effective_holiday_days_for(year);
        let first_work_day = member.first_work_day;
        let adj_total = member.overtime_adjustments.adjustments_total(year);
        let r#gen = self.team.gen;
        let user_id = member.harvest_user_id;

        Task::perform(
            async move {
                let all_entries = client
                    .list_all_time_entries(Some(user_id), &from, &to)
                    .await
                    .map_err(|e| e.to_string())?;
                let effective_start = first_work_day.filter(|d| d.year() == year);
                Ok(year_balance_and_holidays(
                    &all_entries,
                    year,
                    balance_end,
                    effective_start,
                    expected_per_day,
                    &public_holidays,
                    carryover,
                    adj_total,
                    &holiday_task_ids,
                    total_holiday_days,
                ))
            },
            move |result| Message::Team(TeamMsg::MemberStatsLoaded(r#gen, user_id, result)),
        )
    }

    /// Background task: load stats for a team member's specific past `year`
    /// to derive their carryover into `year + 1`. Mirrors
    /// `load_carryover_sync_task` exactly, parameterized by `member` instead
    /// of `self.settings`/`self.overtime_adjustments`.
    pub(super) fn load_team_carryover_sync_task(
        &self,
        member: &crate::state::team::TeamMember,
        year: i32,
    ) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let today = Local::now().naive_local().date();
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let balance_end = balance_end_for_year(year, today);
        let expected_per_day = member.expected_hours_per_day;
        let public_holidays = swiss_public_holidays(year);
        let carryover = member.overtime_carryover_for(year);
        let holiday_task_ids = member.holiday_task_ids.clone();
        let total_holiday_days = member.effective_holiday_days_for(year);
        let first_work_day = member.first_work_day;
        let adj_total = member.overtime_adjustments.adjustments_total(year);
        let user_id = member.harvest_user_id;

        Task::perform(
            async move {
                let all_entries = client
                    .list_all_time_entries(Some(user_id), &from, &to)
                    .await
                    .map_err(|e| e.to_string())?;
                let effective_start = first_work_day.filter(|d| d.year() == year);
                Ok(year_balance_and_holidays(
                    &all_entries,
                    year,
                    balance_end,
                    effective_start,
                    expected_per_day,
                    &public_holidays,
                    carryover,
                    adj_total,
                    &holiday_task_ids,
                    total_holiday_days,
                ))
            },
            move |result| Message::Team(TeamMsg::CarryoverSyncLoaded(user_id, year, result)),
        )
    }
```

- [ ] **Step 3: Run the full test suite (this makes Task 4's tests compile and pass)**

Run: `cargo test --lib`
Expected: all pass, including every Task 4 test.

- [ ] **Step 4: Manual code-reading self-check**

Diff `load_team_member_stats_task` against `load_stats_task`, and `load_team_carryover_sync_task` against `load_carryover_sync_task` (both in this same file). Confirm the only differences are: `member.expected_hours_per_day` vs. `self.settings.expected_hours_per_day()`, `member.overtime_carryover_for(year)` vs. `self.settings.overtime_carryover_for(year)`, `member.holiday_task_ids` vs. `self.settings.holiday_task_ids`, `member.effective_holiday_days_for(year)` vs. `self.settings.effective_holiday_days_for(year)`, `member.first_work_day` vs. `self.settings.first_work_day`, `member.overtime_adjustments.adjustments_total(year)` vs. `self.overtime_adjustments.adjustments_total(year)`, and the `user_id` binding switching from `self.harvest_user_id` (`Option<i64>`, the caller's own ID) to `Some(member.harvest_user_id)` (always `Some`, since a team member's ID is always known once added). The call to `year_balance_and_holidays` itself must be byte-for-byte identical in argument order and count.

- [ ] **Step 5: Run zero-warnings build check**

Run: `cargo build 2>&1 | grep -i warning`
Expected: no output.

- [ ] **Step 6: Commit**

```bash
git add src/app/team.rs src/app/mod.rs src/app/tasks.rs src/app/tests.rs
git commit -m "Add TeamMsg roster/carryover/adjustment management and per-member stats fetch tasks"
```

---

### Task 6: Wire `Page::Team` / `Message::Team` through routing, dispatch, and startup sync

**Files:**
- Modify: `src/app/mod.rs` (`Page` enum, `Message` enum)
- Modify: `src/app/update.rs` (master `update()` match, `dispatch_page_load`, `CurrentUserLoaded` handler)
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: `TeamMsg` (Task 4), `TeamMsg::CarryoverSyncStart` (Task 4).
- Produces: `Page::Team` variant, `Message::Team(TeamMsg)` variant, `EasyHarvest::start_all_team_carryover_syncs(&mut self) -> Task<Message>` (in `src/app/team.rs`).

- [ ] **Step 1: Write the failing test**

```rust
// src/app/tests.rs
#[test]
fn dispatch_page_load_team_does_not_panic_without_client() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // client is None in test_instance, so this must resolve to Task::none()
    // rather than panicking on an unwrap of a missing client.
    let _ = app.dispatch_page_load(&Page::Team);
}

#[test]
fn start_all_team_carryover_syncs_noop_when_team_lead_mode_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.team_lead_mode = false;
    app.team_settings.members.push(crate::state::team::TeamMember {
        harvest_user_id: 1,
        display_name: "X".into(),
        expected_hours_per_day: 8.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![],
        first_work_day: Some(chrono::NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()),
        carryover: std::collections::HashMap::new(),
        overtime_adjustments: crate::state::overtime_adjustments::OvertimeAdjustmentStore::default(),
    });
    // Should not panic; with client: None every branch resolves to Task::none()
    // regardless, but this also documents that the gate exists.
    let _ = app.start_all_team_carryover_syncs();
}
```

- [ ] **Step 2: Run test to verify it fails to compile**

Run: `cargo test --lib dispatch_page_load_team_does_not_panic_without_client`
Expected: compile error — `Page::Team` doesn't exist.

- [ ] **Step 3: Add `Page::Team` and `Message::Team`**

In `src/app/mod.rs`, `Page` enum:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Settings,
    Day,
    Stats,
    Vacation,
    Billable,
    ProjectTracking,
    Team,
}
```

`Message` enum, add after the `ProjectTracking(ProjectTrackingMsg)` variant:

```rust
    // Team
    Team(TeamMsg),
```

- [ ] **Step 4: Add the master `update()` match arm**

In `src/app/update.rs`, add after `Message::ProjectTracking(msg) => self.update_project_tracking(msg),`:

```rust
            Message::Team(msg) => self.update_team(msg),
```

- [ ] **Step 5: Add the `dispatch_page_load` arm**

Find `dispatch_page_load`'s match over `Page` in `src/app/update.rs` and add a `Page::Team` arm. Follow the shape of the existing `Page::Billable` arm (fetch-if-client-present):

```rust
            Page::Team => {
                self.team.gen += 1;
                self.update_team(TeamMsg::Refresh)
            }
```

(If the existing `Page::Billable`/`Page::Vacation` arms set `self.loading = true` before dispatching, do the same here for consistency — check the exact sibling arm's body and mirror its `loading` handling.)

- [ ] **Step 6: Add `start_all_team_carryover_syncs` and wire it into `CurrentUserLoaded`**

In `src/app/team.rs`, inside `impl EasyHarvest` (alongside `update_team`):

```rust
    /// Kick off carryover sync for every team member, mirroring the personal
    /// account's `SettingsMsg::CarryoverSyncStart` call in `CurrentUserLoaded`.
    /// No-ops entirely when Team Lead Mode is off so non-team-lead users never
    /// pay for these extra fetches.
    pub(super) fn start_all_team_carryover_syncs(&mut self) -> Task<Message> {
        if !self.settings.team_lead_mode {
            return Task::none();
        }
        let ids: Vec<i64> = self.team_settings.members.iter().map(|m| m.harvest_user_id).collect();
        Task::batch(
            ids.into_iter().map(|id| self.update_team(TeamMsg::CarryoverSyncStart(id))).collect::<Vec<_>>()
        )
    }
```

In `src/app/update.rs`, `Message::CurrentUserLoaded(Ok(id))`'s `Task::batch([...])`, add a third element:

```rust
                        Task::batch([
                            self.dispatch_page_load(&self.page.clone()),
                            // Background: compute any missing carryover entries.
                            self.update_settings(SettingsMsg::CarryoverSyncStart),
                            self.start_all_team_carryover_syncs(),
                        ])
```

- [ ] **Step 7: Run tests to verify they pass**

Run: `cargo test --lib`
Expected: all pass.

- [ ] **Step 8: Run zero-warnings build check**

Run: `cargo build 2>&1 | grep -i warning`

Note: `src/app/view.rs`'s `match &self.page { ... }` in `EasyHarvest::view()` does not yet have a `Page::Team` arm — this will be a **non-exhaustive match compile error**, not a warning, blocking this step. Task 7 adds that arm. Do Task 7's Step 3 (the `view.rs` match arm) as part of this task's build-verification step, or accept that `cargo build` fails until Task 7 lands — do not skip the check, just note the expected failure reason before moving to Task 7 immediately.

- [ ] **Step 9: Commit** (after Task 7's view.rs arm is in place, so the crate actually compiles)

```bash
git add src/app/mod.rs src/app/update.rs src/app/team.rs src/app/tests.rs
git commit -m "Route Page::Team / Message::Team and auto-sync team carryover on login"
```

---

### Task 7: Team tab view (`src/ui/team_view.rs`)

**Files:**
- Create: `src/ui/team_view.rs`
- Modify: `src/ui/mod.rs` (register the module)
- Modify: `src/app/view.rs` (`Page::Team` match arm, `nav_bar` gating)

**Interfaces:**
- Consumes: `crate::app::{EasyHarvest, Message, TeamMsg}`, `crate::state::team::TeamMember`, `crate::ui::{caption, card_style, section_heading, stat_chip, outline_btn_sm, PAGE_PADDING, SECTION_GAP}` (all existing), `crate::app::{ACCENT, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, SUCCESS, TEXT_MUTED, TEXT_PRIMARY, WARNING}` (all existing).
- Produces: `pub fn view(state: &EasyHarvest) -> Element<'_, Message>` in `src/ui/team_view.rs`.

No unit tests for this task — consistent with every other `src/ui/*_view.rs` file in this codebase, none of which have `#[cfg(test)]` blocks (only `src/ui/mod.rs`'s pure helper functions are tested). Verification is `cargo build` (zero warnings) plus a manual run described in Step 5.

- [ ] **Step 1: Write `src/ui/team_view.rs`**

```rust
use chrono::{Datelike, Local};
use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length};

use crate::app::{
    EasyHarvest, Message, TeamMsg, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD,
    SUCCESS, TEXT_MUTED, TEXT_PRIMARY, WARNING,
};
use super::{caption, card_style, outline_btn_sm, section_heading, stat_chip, PAGE_PADDING, SECTION_GAP};

pub fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year = Local::now().naive_local().date().year();

    if state.team_settings.members.is_empty() {
        return scrollable(
            column![
                section_heading("Team"),
                caption(
                    "No team members yet. Add teammates in Settings → Team \
                     to see their overtime and vacation here.",
                ),
            ]
            .spacing(SECTION_GAP)
            .padding(PAGE_PADDING),
        )
        .height(Length::Fill)
        .into();
    }

    let cards: Vec<Element<Message>> = state
        .team_settings
        .members
        .iter()
        .map(|m| member_card(state, m, year))
        .collect();

    scrollable(
        column![
            row![
                section_heading("Team"),
                Space::new().width(Length::Fill),
                outline_btn_sm("↻ Refresh").on_press(Message::Team(TeamMsg::Refresh)),
            ]
            .align_y(Alignment::Center),
            column(cards).spacing(SECTION_GAP),
        ]
        .spacing(SECTION_GAP)
        .padding(PAGE_PADDING),
    )
    .height(Length::Fill)
    .into()
}

fn member_card<'a>(
    state: &'a EasyHarvest,
    member: &'a crate::state::team::TeamMember,
    year: i32,
) -> Element<'a, Message> {
    let stats = state.team.stats.get(&member.harvest_user_id);

    let warn: Element<Message> = if member.missing_carryover_for(year) {
        text("⚠").size(14).color(WARNING).into()
    } else {
        Space::new().into()
    };

    let name_row = row![
        text(member.display_name.clone())
            .font(FONT_SEMIBOLD)
            .size(15)
            .color(TEXT_PRIMARY),
        warn,
        Space::new().width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let body: Element<Message> = match stats {
        None => caption("Not loaded yet — press Refresh.").into(),
        Some(s) if s.loading => caption("Loading…").into(),
        Some(s) => {
            if let Some(err) = &s.error {
                text(err.clone()).font(FONT_REGULAR).size(12).color(DANGER).into()
            } else {
                let balance = s.year_balance.as_ref();
                let holidays = s.holiday_stats.as_ref();
                let total_balance = balance.map(|b| b.total_balance).unwrap_or(0.0);
                let ot_color = if total_balance >= 0.0 { SUCCESS } else { DANGER };
                row![
                    stat_chip(
                        "Overtime",
                        format!("{total_balance:+.1}h"),
                        String::new(),
                        ot_color,
                    ),
                    stat_chip(
                        "Vacation taken",
                        format!("{:.1}d", holidays.map(|h| h.days_taken).unwrap_or(0.0)),
                        String::new(),
                        TEXT_PRIMARY,
                    ),
                    stat_chip(
                        "Vacation remaining",
                        format!("{:.1}d", holidays.map(|h| h.days_remaining).unwrap_or(0.0)),
                        String::new(),
                        TEXT_PRIMARY,
                    ),
                ]
                .spacing(8)
                .into()
            }
        }
    };

    container(column![name_row, body].spacing(10))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}
```

- [ ] **Step 2: Register the module in `src/ui/mod.rs`**

Add near the other `pub mod ..._view;` declarations (check `src/ui/mod.rs`'s top for the existing list — it will contain `pub mod billable_view;`, `pub mod day_view;`, etc.; insert `pub mod team_view;` alphabetically).

- [ ] **Step 3: Add the `Page::Team` arm in `EasyHarvest::view()`**

In `src/app/view.rs`, in the `match &self.page { ... }` block:

```rust
                Page::Team => team_view::team_view(self),
```

Wait — the function is named `view`, and every other arm calls e.g. `billable_view::view(self)`. Use the same convention:

```rust
                Page::Team => team_view::view(self),
```

Add `team_view` to the `use crate::ui::{...}` import list at the top of `src/app/mod.rs` (it currently reads `use crate::ui::{billable_view, day_view, project_tracking_view, settings_view, stats_view, vacation_view};` — add `team_view` alphabetically: `billable_view, day_view, project_tracking_view, settings_view, stats_view, team_view, vacation_view`).

- [ ] **Step 4: Gate the "Team" nav button on `team_lead_mode`**

In `src/app/view.rs`, change `nav_bar`'s signature and call site:

```rust
fn nav_bar(current: &Page, team_lead_mode: bool) -> Element<'static, Message> {
```

Inside `nav_bar`, before the final `container(row![...])`, conditionally build the row. Replace:

```rust
    container(
        row![
            btn("Day", Page::Day, *current == Page::Day),
            btn("Vacation", Page::Vacation, *current == Page::Vacation),
            btn("Overtime", Page::Stats, *current == Page::Stats),
            btn("Billable", Page::Billable, *current == Page::Billable),
            btn("Projects", Page::ProjectTracking, *current == Page::ProjectTracking),
            Space::new().width(iced::Length::Fill),
            settings_btn,
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center),
    )
```

with:

```rust
    let mut nav_row = row![
        btn("Day", Page::Day, *current == Page::Day),
        btn("Vacation", Page::Vacation, *current == Page::Vacation),
        btn("Overtime", Page::Stats, *current == Page::Stats),
        btn("Billable", Page::Billable, *current == Page::Billable),
        btn("Projects", Page::ProjectTracking, *current == Page::ProjectTracking),
    ]
    .spacing(6)
    .align_y(iced::Alignment::Center);

    if team_lead_mode {
        nav_row = nav_row.push(btn("Team", Page::Team, *current == Page::Team));
    }

    nav_row = nav_row.push(Space::new().width(iced::Length::Fill));
    nav_row = nav_row.push(settings_btn);

    container(nav_row)
```

And in `EasyHarvest::view()`, update the call site:

```rust
        let nav = nav_bar(&self.page, self.settings.team_lead_mode);
```

- [ ] **Step 5: Manual verification (no automated view test exists in this codebase)**

Run: `cargo run` (or the project's normal dev-run command). In the running app:
1. Confirm no "Team" button appears in the nav bar by default.
2. Go to Settings, note there is not yet a way to enable Team Lead Mode (that's Task 8) — for this task's verification alone, temporarily set `team_lead_mode: true` by hand-editing `settings.json` in the data folder, then restart the app.
3. Confirm the "Team" button now appears and navigating to it shows "No team members yet." (since Task 8's add-member UI doesn't exist yet).
4. Revert the hand-edited `settings.json` back to `false` (or delete the line) before finishing, so the app returns to its pre-test state.

- [ ] **Step 6: Run zero-warnings build check**

Run: `cargo build 2>&1 | grep -i warning`
Expected: no output.

- [ ] **Step 7: Run the full test suite for regressions**

Run: `cargo test --lib`
Expected: all pass.

- [ ] **Step 8: Commit**

```bash
git add src/ui/team_view.rs src/ui/mod.rs src/app/view.rs src/app/mod.rs
git commit -m "Add Team tab view, gated behind team_lead_mode nav button"
```

---

### Task 8: Settings → Team Lead Mode toggle + Team management section

**Files:**
- Modify: `src/ui/settings_view.rs` (`view()`, two new section functions)

**Interfaces:**
- Consumes: `crate::app::{SettingsMsg, TeamMsg}`, `crate::state::team::TeamMember`, all the existing `src/ui/mod.rs` style helpers already imported at the top of `settings_view.rs` (`card_style`, `caption`, `delete_chip_btn`, `field_label`, `input_style`, `outline_btn_sm`, `section_heading`, `toggle_active_style`, `toggle_inactive_style`, `LIST_ROW_SPACING`, `SECTION_GAP`).

No unit tests — same rationale as Task 7 (no `src/ui/*_view.rs` file in this codebase has tests).

- [ ] **Step 1: Add `TeamLeadModeToggle` toggle section**

In `src/ui/settings_view.rs`, add (e.g. directly above `fn startup_section`, since it follows the identical toggle pattern):

```rust
// ── Team Lead Mode toggle ──────────────────────────────────────────────────

fn team_lead_mode_section(state: &EasyHarvest) -> Element<'_, Message> {
    let enabled = state.settings.team_lead_mode;
    let btn_label = if enabled { "Enabled" } else { "Disabled" };

    let toggle = button(text(btn_label).font(FONT_MEDIUM).size(12))
        .style(move |_, _: button::Status| {
            if enabled { toggle_active_style(6.0) } else { toggle_inactive_style(6.0) }
        })
        .padding([5, 14])
        .on_press(Message::Settings(SettingsMsg::TeamLeadModeToggle));

    container(
        row![
            column![
                field_label("Team Lead Mode"),
                caption(
                    "Track your team's overtime and vacation, and add \
                     teammates below. Turn this on if you manage other \
                     people's time in Harvest.",
                ),
            ]
            .spacing(3)
            .width(Length::Fill),
            toggle,
        ]
        .align_y(Alignment::Center),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}
```

- [ ] **Step 2: Add the Team management section**

Add (e.g. directly below `team_lead_mode_section`):

```rust
// ── Team management ──────────────────────────────────────────────────────

fn team_management_section(state: &EasyHarvest) -> Element<'_, Message> {
    let add_form = &state.team.add_form;

    let error_el: Element<Message> = if let Some(err) = &add_form.error {
        text(err.clone()).font(FONT_REGULAR).size(12).color(DANGER).into()
    } else {
        Space::new().into()
    };

    let add_row = column![
        row![
            text_input("Name", &add_form.name_input)
                .on_input(|v| Message::Team(TeamMsg::NameChanged(v)))
                .size(13)
                .padding([8, 10])
                .style(input_style)
                .width(Length::FillPortion(2)),
            text_input("Harvest user ID", &add_form.id_input)
                .on_input(|v| Message::Team(TeamMsg::HarvestIdChanged(v)))
                .size(13)
                .padding([8, 10])
                .style(input_style)
                .width(Length::FillPortion(1)),
            outline_btn_sm("+ Add").on_press(Message::Team(TeamMsg::AddMember)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        error_el,
    ]
    .spacing(4);

    let member_cards: Vec<Element<Message>> = state
        .team_settings
        .members
        .iter()
        .map(|m| team_member_settings_card(state, m))
        .collect();

    let members_list: Element<Message> = if member_cards.is_empty() {
        text("No team members yet.").font(FONT_REGULAR).size(12).color(TEXT_MUTED).into()
    } else {
        column(member_cards).spacing(SECTION_GAP).into()
    };

    container(
        column![
            section_heading("Team"),
            caption(
                "Add teammates by name and their numeric Harvest user ID \
                 (found in their profile URL in Harvest's web UI).",
            ),
            add_row,
            members_list,
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

fn team_member_settings_card<'a>(
    state: &'a EasyHarvest,
    member: &'a crate::state::team::TeamMember,
) -> Element<'a, Message> {
    let id = member.harvest_user_id;
    let year = Local::now().naive_local().date().year();

    let header = row![
        text(member.display_name.clone()).font(FONT_SEMIBOLD).size(14).color(TEXT_PRIMARY),
        caption(format!("#{id}")),
        Space::new().width(Length::Fill),
        delete_chip_btn(Message::Team(TeamMsg::RemoveMember(id))),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let carryover_rows: Vec<Element<Message>> = {
        let mut entries: Vec<(i32, &crate::state::settings::YearCarryover)> =
            member.carryover.iter().map(|(y, c)| (*y, c)).collect();
        entries.sort_by_key(|b| std::cmp::Reverse(b.0));
        entries
            .iter()
            .map(|(y, c)| {
                let year = *y;
                row![
                    caption(format!("{} → {}", year - 1, year)),
                    text(format!("{:.1}h vac", c.holiday_hours))
                        .font(FONT_MEDIUM)
                        .size(12)
                        .color(TEXT_PRIMARY),
                    text(format!("{:+.1}h OT", c.overtime_hours))
                        .font(FONT_MEDIUM)
                        .size(12)
                        .color(if c.overtime_hours >= 0.0 { SUCCESS } else { DANGER }),
                    Space::new().width(Length::Fill),
                    delete_chip_btn(Message::Team(TeamMsg::CarryoverDelete(id, year))),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            })
            .collect()
    };

    let carryover_list: Element<Message> = if carryover_rows.is_empty() {
        text("No carryover entries yet.").font(FONT_REGULAR).size(12).color(TEXT_MUTED).into()
    } else {
        column(carryover_rows).spacing(LIST_ROW_SPACING).into()
    };

    let recalc_btn = outline_btn_sm("↺ Recalculate All")
        .on_press(Message::Team(TeamMsg::CarryoverReset(id)));

    let adjustments = member.overtime_adjustments.adjustments_for(year);
    let adj_rows: Vec<Element<Message>> = adjustments
        .iter()
        .map(|a| {
            row![
                caption(a.date.clone()),
                text(format!("{:+.1}h", a.hours))
                    .font(FONT_MEDIUM)
                    .size(12)
                    .color(if a.hours >= 0.0 { SUCCESS } else { DANGER }),
                text(a.reason.clone())
                    .font(FONT_REGULAR)
                    .size(12)
                    .color(TEXT_MUTED)
                    .width(Length::Fill),
                delete_chip_btn(Message::Team(TeamMsg::AdjDelete(id, a.id))),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        })
        .collect();

    let adj_list: Element<Message> = if adj_rows.is_empty() {
        text("No manual adjustments.").font(FONT_REGULAR).size(12).color(TEXT_MUTED).into()
    } else {
        column(adj_rows).spacing(LIST_ROW_SPACING).into()
    };

    let adj_toggle = if state.team.adjustment_forms.contains_key(&id) {
        outline_btn_sm("Cancel").on_press(Message::Team(TeamMsg::AdjHideForm(id)))
    } else {
        outline_btn_sm("+ Add Adjustment").on_press(Message::Team(TeamMsg::AdjShowForm(id)))
    };

    let mut body = column![
        header,
        caption("Carryover"),
        carryover_list,
        row![Space::new().width(Length::Fill), recalc_btn],
        caption(format!("Manual overtime adjustments ({year})")),
        adj_list,
        row![Space::new().width(Length::Fill), adj_toggle],
    ]
    .spacing(8);

    if let Some(form) = state.team.adjustment_forms.get(&id) {
        let err: Element<Message> = if let Some(e) = &form.error {
            text(e.clone()).font(FONT_REGULAR).size(12).color(DANGER).into()
        } else {
            Space::new().into()
        };
        body = body.push(
            column![
                row![
                    text_input("DD.MM.YYYY", &form.date_input)
                        .on_input(move |v| Message::Team(TeamMsg::AdjDateChanged(id, v)))
                        .size(13)
                        .padding([6, 10])
                        .style(input_style)
                        .width(Length::FillPortion(1)),
                    text_input("Hours (+/-)", &form.hours_input)
                        .on_input(move |v| Message::Team(TeamMsg::AdjHoursChanged(id, v)))
                        .size(13)
                        .padding([6, 10])
                        .style(input_style)
                        .width(Length::FillPortion(1)),
                    text_input("Reason", &form.reason_input)
                        .on_input(move |v| Message::Team(TeamMsg::AdjReasonChanged(id, v)))
                        .size(13)
                        .padding([6, 10])
                        .style(input_style)
                        .width(Length::FillPortion(2)),
                    outline_btn_sm("Save").on_press(Message::Team(TeamMsg::AdjSubmit(id))),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                err,
            ]
            .spacing(4),
        );
    }

    container(body)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(SURFACE)),
            border: iced::Border { radius: 8.0.into(), ..Default::default() },
            ..Default::default()
        })
        .padding(10)
        .width(Length::Fill)
        .into()
}
```

Add `TeamMsg` to the `use crate::app::{...}` import list at the top of `src/ui/settings_view.rs`, and `SURFACE` (needed for the bordered card background — check whether `SURFACE` is already imported; the file currently imports `SURFACE` per the Task 1-context read of its header, so this may already be present — confirm before adding a duplicate import).

- [ ] **Step 3: Insert both sections into `view()`**

In `src/ui/settings_view.rs`'s `view()` function, change:

```rust
    scrollable(
        column![
            sync_section(state),
            profile_section(state),
            carryover_section(state),
            holidays_section(state),
            holiday_tasks_section(state),
            templates_section(state),
            data_dir_section(state),
            startup_section(state),
            connection_section(state),
```

to:

```rust
    let mut sections = column![
        sync_section(state),
        profile_section(state),
        carryover_section(state),
        holidays_section(state),
        holiday_tasks_section(state),
        templates_section(state),
        team_lead_mode_section(state),
    ]
    .spacing(SECTION_GAP);

    if state.settings.team_lead_mode {
        sections = sections.push(team_management_section(state));
    }

    sections = sections.push(data_dir_section(state));
    sections = sections.push(startup_section(state));
    sections = sections.push(connection_section(state));
    sections = sections.push(
        container(caption(concat!("Easy Harvest v", env!("CARGO_PKG_VERSION"))))
            .width(Length::Fill)
            .center_x(Length::Fill),
    );

    scrollable(sections.padding(PAGE_PADDING)).height(Length::Fill).into()
}
```

(This replaces the entire `column![...]` literal and its trailing `.spacing(SECTION_GAP).padding(PAGE_PADDING),).height(Length::Fill).into()` tail — read the current `view()` body first to make sure the replacement's braces close correctly against the surrounding `if state.client.is_none() ... { return ... }` guard above it.)

- [ ] **Step 4: Manual verification**

Run: `cargo run`. In Settings, toggle "Team Lead Mode" on — confirm the Team section appears with the add-member form; add a member with a real or synthetic Harvest user ID; confirm it appears in the roster list and (if a real client is connected) that the Team tab now shows a loading→loaded stats card for it. Toggle Team Lead Mode off — confirm the Team management section disappears and the "Team" nav button disappears, but the roster is still saved (toggle back on to confirm it's still there).

- [ ] **Step 5: Run zero-warnings build check**

Run: `cargo build 2>&1 | grep -i warning`
Expected: no output.

- [ ] **Step 6: Run the full test suite for regressions**

Run: `cargo test --lib`
Expected: all pass.

- [ ] **Step 7: Commit**

```bash
git add src/ui/settings_view.rs
git commit -m "Add Team Lead Mode toggle and Team management section to Settings"
```

---

### Task 9 (optional, best-effort, do last): Suggestion picker for adding members

Per spec: this is a convenience layer only, never a blocker for manual entry. It is intentionally the last task so the feature is already complete and shippable without it — if time runs out, stop after Task 8.

**Files:**
- Modify: `src/harvest/client.rs` (two new methods)
- Modify: `src/harvest/models.rs` (response wrapper types, if not already present for these endpoints)
- Modify: `src/app/team.rs` (suggestion fetch + picker state)
- Modify: `src/ui/settings_view.rs` (render suggestions next to the add-member fields)
- Test: `tests/harvest_api.rs` (integration, `#[ignore]`-gated, following the file's existing pattern)

**Interfaces:**
- Produces: `pub async fn list_users(&self) -> Result<Vec<User>, HarvestError>`, `pub async fn list_project_user_assignments(&self, project_id: i64) -> Result<Vec<UserAssignment>, HarvestError>` on `HarvestClient`.

- [ ] **Step 1: Read `src/harvest/models.rs` in full to find the exact existing response-wrapper shape** (e.g. `TimeEntriesResponse { time_entries: Vec<TimeEntry>, total_pages: i64, ... }`, `ProjectAssignmentsResponse`) before writing the new ones, so `UsersResponse`/`UserAssignmentsResponse` match the established field-naming convention exactly (likely `per_page`/`total_pages`/`next_page` alongside the payload array, deserialized via `#[serde(rename = "...")]` where Harvest's JSON key differs from the Rust field name).

- [ ] **Step 2: Add `list_users`/`list_project_user_assignments` to `src/harvest/client.rs`**, following the exact `list_my_project_assignments`/`list_all_my_project_assignments` pagination pattern (private single-page fetch + public `paginate_all`-driven wrapper), targeting `GET /users` and `GET /projects/{id}/user_assignments` respectively.

- [ ] **Step 3: Add integration tests to `tests/harvest_api.rs`**, following its existing `#[ignore]` + `HARVEST_TOKEN`/`HARVEST_ACCOUNT_ID` gating pattern: one asserting `list_users()` either succeeds or returns a 403-shaped `HarvestError` (both are acceptable outcomes per the spec's Feasibility findings — a team-lead-only token is expected to 403 here), one asserting `list_project_user_assignments(project_id)` succeeds for a real project ID from `active_project_and_task(&client)`.

- [ ] **Step 4: Wire best-effort suggestions into the add-member form** in `src/app/team.rs`/`src/ui/settings_view.rs`: on first render of `team_management_section` (or via a `TeamMsg::LoadSuggestions`/`TeamMsg::SuggestionsLoaded(Result<Vec<(i64, String)>, String>)` pair), attempt `list_users()`, and on failure fall back to deduplicated `UserRef`s embedded in entries from the *existing* `list_all_time_entries(None, ...)` call over the team lead's own recent 90 days (already fetched for other pages — reuse `self.entries`/a dedicated fetch, per spec). Render whatever resolves as clickable suggestion chips next to the manual fields that fill `NameChanged`/`HarvestIdChanged` on click. Any source failing must silently degrade to "no suggestions" — never block or error-banner the manual form.

- [ ] **Step 5: Run zero-warnings build check and full test suite**

Run: `cargo build 2>&1 | grep -i warning && cargo test --lib`

- [ ] **Step 6: Commit**

```bash
git add src/harvest/client.rs src/harvest/models.rs src/app/team.rs src/ui/settings_view.rs tests/harvest_api.rs
git commit -m "Add best-effort suggestion picker for team member add form"
```

---

## Self-Review

**1. Spec coverage** (against `docs/superpowers/specs/2026-08-18-team-lead-view-design.md`):
- `team_lead_mode` setting, manual toggle only → Task 1, Task 8. ✓
- `TeamMember`/`TeamSettings` structs as specced (field-for-field match) → Task 2. ✓
- Persisted as its own JSON file next to `settings.json` → Task 2 (`team_settings.json` via `super::io`). ✓
- Manual-first add (name + numeric Harvest user ID) → Task 4/8. ✓
- Per-member carryover & adjustments reusing the generalized sync chain and `OvertimeAdjustmentStore` → Task 4 (`CarryoverSyncStart`/`Loaded`/`Reset`/`Delete`, `Adj*`), Task 5. ✓
- Team tab: one card per member, `year_to_date_balance`/`holiday_stats` reused unmodified via `year_balance_and_holidays` → Task 5, Task 7. ✓
- Warning icon when no carryover set for current year → `TeamMember::missing_carryover_for` (Task 2), rendered in Task 7. ✓
- `HarvestClient` additions limited to the two optional-suggestion methods, zero new code needed for the core fetch path → confirmed via `load_team_member_stats_task`/`load_team_carryover_sync_task` calling the pre-existing `list_all_time_entries` (Task 5); new methods only in Task 9. ✓
- Error handling: suggestion failures degrade silently (Task 9), zero-time-entry members render zero stats not errors (falls out of `year_balance_and_holidays`'s existing behavior on empty input — no special-casing needed), missing-carryover members still compute best-effort stats (Task 2/5/7). ✓
- Testing: unit tests for per-member reuse (Task 4's `carryover_sync_loaded_preserves_user_defined_entry` etc.), integration tests for the manager-scoped fetch path deferred to Task 9 since that's the only task touching the client. **Gap noted below.**
- `cargo build` zero-warnings → every task's build-check step. ✓
- Out of scope items (auto-detect Team Lead Mode, org chart, editing while impersonating, Work Day tab for teammates) → none implemented; impersonation itself is explicitly out of this plan (see Goal). ✓

**Gap found and accepted:** the spec's Testing section calls for an integration test exercising `list_all_time_entries` with `user_id: Some(...)` for a second real user — but that call is already exercised by every existing personal-account integration test path (the function itself is unchanged) and by Task 5's manual code-reading self-check. Adding a *second* real user to `tests/harvest_api.rs`'s existing fixtures would require account-specific configuration this plan has no visibility into (a second Harvest user ID reachable by the test token) and is not blocking — flagging as a manual follow-up for whoever runs this plan against the real Harvest account, not a plan gap.

**2. Placeholder scan:** no "TBD"/"TODO"/"handle appropriately" strings appear in any task's code blocks; Task 9 is deliberately marked optional/best-effort per the spec's own "convenience layer, never a blocker" language, not as an escape hatch for missing content — its steps still contain concrete method signatures and file targets, just deferred pagination-response-shape details to "read the file first" since that shape is genuinely unknown until Task 9 is reached (the spec itself defers this: "both following the existing list_time_entries/list_all_time_entries request-building pattern").

**3. Type consistency:** `TeamMsg::MemberStatsLoaded(u64, i64, Result<(YearBalance, HolidayStats), String>)` (Task 4 definition) matches every call site in Task 5 (`move |result| Message::Team(TeamMsg::MemberStatsLoaded(r#gen, user_id, result))`) and every test in Task 4/6. `TeamMsg::CarryoverSyncLoaded(i64, i32, Result<(YearBalance, HolidayStats), String>)` likewise matches its Task 5 call site and Task 4 test. `TeamPageState.stats: HashMap<i64, TeamMemberStats>` (Task 4) matches every `state.team.stats.get(&member.harvest_user_id)` read in Task 7 and every `self.team.stats.entry(...)` write in Task 4/6. `TeamSettings::member`/`member_mut` (Task 2) are used consistently by exact name throughout Task 4/8 — no `get_member`/`find_member` drift introduced.
