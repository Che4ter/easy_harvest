> **Status (2026-12-16):** history — implementation plan for impersonation

# Impersonation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a team lead click "Impersonate" on a Team tab card to browse one teammate's Day/Stats/Vacation data read-only, without touching Billable, Project Tracking, Settings, Team, or the Work Day widget.

**Architecture:** Add `impersonating: Option<i64>` (a `TeamMember.harvest_user_id`) to `EasyHarvest`. While set, `load_entries_task`/`load_stats_task`/`load_vacation_task` re-scope their `user_id` and config source (from `Settings` to the matching `TeamMember`, via a new `EasyHarvest::impersonated_member()` helper). Every mutating message on Day/Stats/Vacation gets an `update()`-level guard that no-ops while impersonating; the corresponding view-layer triggers are visually disabled with `on_press_maybe`. Billable and Project Tracking become entirely unreachable (nav tabs disabled, `NavMsg::PageChanged` no-ops for them) rather than merely read-only. A persistent banner with an Exit button renders across all pages while impersonating.

**Tech Stack:** Rust, iced 0.13 (Elm architecture), existing `HarvestClient::list_all_time_entries(user_id: Option<i64>, from, to)` — no new HTTP endpoints.

**Spec:** `docs/superpowers/specs/2026-08-18-team-lead-view-design.md`, primarily the "### Impersonation" section (plus the "Team tab" section's "Impersonate" button and the Testing/Error-handling bullets that reference impersonation). Team Lead Mode, the Team tab, `work_percentage`, `first_work_day` + auto-detect, carryover sync, and overtime adjustments are already shipped in `main` — this plan does not touch them except where `TeamMsg::RemoveMember` needs a one-line interaction with the new `impersonating` field.

## Global Constraints

- `cargo build --all-targets` must remain zero-warnings (existing project requirement).
- Impersonation is read-only: no mutating message on Day, Stats, or Vacation may change local or remote state while `impersonating.is_some()`. Every such message gets an `update()`-level guard, not just a view-layer disable — the guard is what makes this unit-testable without an Iced runtime.
- Navigation messages stay live while impersonating: `NavMsg::{DatePrev,DateNext,DateToday,DatePickerToggle,DatePickerMonthPrev,DatePickerMonthNext,DatePickerSelect}` and `{Stats,Vacation}Msg::{YearPrev,YearNext}` are never guarded.
- `WorkDayMsg::*` is never guarded — the Work Day widget is omitted from the view while impersonating, so its messages are already unreachable through the UI.
- Billable and Project Tracking are entirely unreachable while impersonating: nav tabs disabled, `NavMsg::PageChanged` no-ops for `Page::Billable`/`Page::ProjectTracking`. Their generation counters (`billable_gen`, `project_tracking_gen`) and `assignments_gen` must never be bumped by `TeamMsg::ImpersonationStart`/`ImpersonationExit`.
- Starting or exiting impersonation must bump `entries_gen`, `stats_gen`, and `vacation_gen` by exactly one each.
- Settings and Team pages are never gated by `impersonating` — they always show the team lead's own config.

---

### Task 1: Core impersonation state, start/exit, Team tab button, banner

**Files:**
- Modify: `src/app/mod.rs` (new field on `EasyHarvest`, both constructors, new `impersonated_member()` helper)
- Modify: `src/app/team.rs` (new `TeamMsg` variants + handlers, `RemoveMember` interaction)
- Modify: `src/ui/team_view.rs` (Impersonate button)
- Modify: `src/app/view.rs` (persistent banner)
- Test: `src/app/tests.rs`

**Interfaces:**
- Produces: `EasyHarvest.impersonating: Option<i64>` — `Some(harvest_user_id)` of the `TeamMember` being viewed, `None` otherwise.
- Produces: `EasyHarvest::impersonated_member(&self) -> Option<&crate::state::team::TeamMember>` — looks up `self.impersonating` in `self.team_settings.members`. Tasks 3-5 call this to pick their data source.
- Produces: `TeamMsg::ImpersonationStart(i64)`, `TeamMsg::ImpersonationExit`.
- Consumes: `TeamSettings::member(&self, harvest_user_id: i64) -> Option<&TeamMember>` (already shipped, `src/state/team.rs:81`).

- [ ] **Step 1: Add the `impersonating` field to `EasyHarvest`**

In `src/app/mod.rs`, add the field right after `pub error_banner: Option<String>,` (around line 294):

```rust
    pub error_banner: Option<String>,
    /// `Some(harvest_user_id)` of the `TeamMember` currently being viewed
    /// read-only via the Team tab's "Impersonate" button; `None` when the
    /// team lead is viewing their own data (the normal state).
    pub impersonating: Option<i64>,
```

Initialize it in both constructors — in `EasyHarvest::new()` right after `error_banner: None,` (around line 467):

```rust
            error_banner: None,
            impersonating: None,
```

and identically in `EasyHarvest::test_instance()` (around line 568):

```rust
            error_banner: None,
            impersonating: None,
```

- [ ] **Step 2: Add the `impersonated_member()` helper**

In `src/app/mod.rs`, inside the `impl EasyHarvest` block that contains `run()`/`new()`/`test_instance()` (the block starting around line 402), add:

```rust
    /// The `TeamMember` currently being viewed via impersonation, if any.
    /// `None` both when not impersonating and when `self.impersonating`
    /// points at an id no longer present in the roster (defensive; the
    /// Team tab only ever dispatches `ImpersonationStart` with a live id).
    pub fn impersonated_member(&self) -> Option<&crate::state::team::TeamMember> {
        self.impersonating.and_then(|id| self.team_settings.member(id))
    }
```

- [ ] **Step 3: Write the failing tests for start/exit**

In `src/app/tests.rs`, add near the other `TeamMsg` tests (e.g. after `member_stats_loaded_stores_result_for_current_generation`):

```rust
#[test]
fn impersonation_start_sets_id_navigates_to_day_and_bumps_gens() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.page = Page::Stats;
    let before_entries = app.entries_gen;
    let before_stats = app.stats_gen;
    let before_vacation = app.vacation_gen;
    let before_assignments = app.assignments_gen;
    let before_billable = app.billable_gen;
    let before_project_tracking = app.project_tracking_gen;

    let _ = app.update_team(TeamMsg::ImpersonationStart(9));

    assert_eq!(app.impersonating, Some(9));
    assert_eq!(app.page, Page::Day);
    assert_eq!(app.entries_gen, before_entries + 1);
    assert_eq!(app.stats_gen, before_stats + 1);
    assert_eq!(app.vacation_gen, before_vacation + 1);
    assert_eq!(app.assignments_gen, before_assignments, "assignments_gen must not be bumped");
    assert_eq!(app.billable_gen, before_billable, "billable_gen must not be bumped");
    assert_eq!(app.project_tracking_gen, before_project_tracking, "project_tracking_gen must not be bumped");
}

#[test]
fn impersonation_start_clears_open_forms_and_pending_delete() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.entry_form = Some(EntryForm::new());
    app.pending_delete = Some(1);
    app.overtime_adj_form = Some(OvertimeAdjustmentForm::default());
    app.vacation.form = Some(VacationForm::new());

    let _ = app.update_team(TeamMsg::ImpersonationStart(9));

    assert!(app.entry_form.is_none());
    assert!(app.pending_delete.is_none());
    assert!(app.overtime_adj_form.is_none());
    assert!(app.vacation.form.is_none());
}

#[test]
fn impersonation_exit_clears_id_keeps_page_and_bumps_gens() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);
    app.page = Page::Stats;
    let before_entries = app.entries_gen;
    let before_stats = app.stats_gen;
    let before_vacation = app.vacation_gen;

    let _ = app.update_team(TeamMsg::ImpersonationExit);

    assert_eq!(app.impersonating, None);
    assert_eq!(app.page, Page::Stats, "exit must not force navigation");
    assert_eq!(app.entries_gen, before_entries + 1);
    assert_eq!(app.stats_gen, before_stats + 1);
    assert_eq!(app.vacation_gen, before_vacation + 1);
}

#[test]
fn remove_member_clears_impersonation_of_removed_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);

    let _ = app.update_team(TeamMsg::RemoveMember(9));

    assert_eq!(app.impersonating, None);
}

#[test]
fn remove_member_leaves_other_impersonation_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.team_settings.members.push(team_member(10, "Alex"));
    app.impersonating = Some(9);

    let _ = app.update_team(TeamMsg::RemoveMember(10));

    assert_eq!(app.impersonating, Some(9));
}

#[test]
fn impersonated_member_looks_up_by_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));

    assert!(app.impersonated_member().is_none());
    app.impersonating = Some(9);
    assert_eq!(app.impersonated_member().unwrap().display_name, "Sam");
    app.impersonating = Some(404);
    assert!(app.impersonated_member().is_none());
}
```

- [ ] **Step 4: Run the tests to verify they fail**

Run: `cargo test --quiet impersonation_start_sets_id_navigates_to_day_and_bumps_gens`
Expected: FAIL to compile — `TeamMsg::ImpersonationStart` doesn't exist yet.

- [ ] **Step 5: Add the `TeamMsg` variants and handlers**

In `src/app/team.rs`, add two variants to `enum TeamMsg` (after `RemoveMember(i64),`):

```rust
    RemoveMember(i64),
    /// Start read-only impersonation of a roster member. Navigates to the
    /// Day page and bumps `entries_gen`/`stats_gen`/`vacation_gen` so any
    /// in-flight fetch for the team lead's own identity is discarded when
    /// it resolves. Deliberately does not bump `assignments_gen`,
    /// `billable_gen`, or `project_tracking_gen` — see Global Constraints.
    ImpersonationStart(i64),
    /// Exit impersonation and return to the team lead's own data. Does not
    /// force navigation — the lead stays on whatever page they were
    /// viewing. Bumps the same three generation counters as `ImpersonationStart`.
    ImpersonationExit,
```

Then modify the `TeamMsg::RemoveMember(id)` arm (currently around line 200) to clear a matching impersonation:

```rust
            TeamMsg::RemoveMember(id) => {
                self.team_settings.members.retain(|m| m.harvest_user_id != id);
                self.team.stats.remove(&id);
                self.team.adjustment_forms.remove(&id);
                self.team.first_work_day_inputs.remove(&id);
                self.team.work_percentage_inputs.remove(&id);
                self.team.r#gen += 1;
                self.save_team_or_warn();
                if self.impersonating == Some(id) {
                    self.impersonating = None;
                }
                Task::none()
            }
```

Then add the two new arms right after it:

```rust
            TeamMsg::ImpersonationStart(id) => {
                self.impersonating = Some(id);
                self.page = Page::Day;
                self.date_picker.open = false;
                self.entry_form = None;
                self.pending_delete = None;
                self.overtime_adj_form = None;
                self.vacation.form = None;
                self.error_banner = None;
                self.entries.clear();
                self.year_balance = None;
                self.holiday_stats = None;
                self.month_summaries = None;
                self.vacation.entries.clear();
                self.vacation.entries.shrink_to_fit();
                self.vacation.summary = None;
                self.entries_gen += 1;
                self.stats_gen += 1;
                self.vacation_gen += 1;
                self.loading = true;
                Task::batch([
                    self.load_entries_task(),
                    self.load_stats_task(),
                    self.load_vacation_task(),
                ])
            }

            TeamMsg::ImpersonationExit => {
                self.impersonating = None;
                self.entry_form = None;
                self.pending_delete = None;
                self.overtime_adj_form = None;
                self.vacation.form = None;
                self.error_banner = None;
                self.entries.clear();
                self.year_balance = None;
                self.holiday_stats = None;
                self.month_summaries = None;
                self.vacation.entries.clear();
                self.vacation.entries.shrink_to_fit();
                self.vacation.summary = None;
                self.entries_gen += 1;
                self.stats_gen += 1;
                self.vacation_gen += 1;
                self.loading = true;
                Task::batch([
                    self.load_entries_task(),
                    self.load_stats_task(),
                    self.load_vacation_task(),
                ])
            }
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `cargo test --quiet impersonation_ remove_member_clears remove_member_leaves impersonated_member_looks_up`
Expected: PASS (5 new tests), plus the existing `add_member_succeeds_and_persists`/`remove` tests still pass.

- [ ] **Step 7: Add the "Impersonate" button to the Team tab card**

In `src/ui/team_view.rs`, the `member_card` function currently ends with `name_row` and `body` stacked in a `container`. Add an action row with the Impersonate button. Replace:

```rust
    container(column![name_row, body].spacing(10))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}
```

with:

```rust
    let impersonate_btn = outline_btn_sm("Impersonate")
        .on_press(Message::Team(TeamMsg::ImpersonationStart(member.harvest_user_id)));

    let actions_row = row![Space::new().width(Length::Fill), impersonate_btn]
        .align_y(Alignment::Center);

    container(column![name_row, body, actions_row].spacing(10))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}
```

- [ ] **Step 8: Add the persistent impersonation banner**

In `src/app/view.rs`, add a new private function near `error_banner`/`update_banner`:

```rust
fn impersonation_banner(name: &str) -> Element<'_, Message> {
    let exit_btn = button(
        text("Exit").font(FONT_MEDIUM).size(13).color(Color::WHITE),
    )
    .style(|_, _| button::Style {
        background: Some(iced::Background::Color(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.20 })),
        text_color: Color::WHITE,
        border: iced::Border { radius: 4.0.into(), ..Default::default() },
        ..Default::default()
    })
    .padding([4, 10])
    .on_press(Message::Team(TeamMsg::ImpersonationExit));

    container(
        row![
            text(format!("Viewing {name} — read-only"))
                .font(FONT_REGULAR)
                .size(13)
                .color(Color::WHITE),
            Space::new().width(iced::Length::Fill),
            exit_btn,
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center),
    )
    .style(|_| container::Style {
        background: Some(iced::Background::Color(ACCENT)),
        ..Default::default()
    })
    .padding([8, 16])
    .width(iced::Length::Fill)
    .into()
}
```

Then wire it into `view()`, right after the `nav` is pushed and before `error_banner`:

```rust
        let nav = nav_bar(&self.page, self.settings.team_lead_mode, self.impersonating.is_some());

        let mut col = column![nav].spacing(0).height(iced::Length::Fill);

        if let Some(id) = self.impersonating {
            let name = self.team_settings.member(id)
                .map(|m| m.display_name.clone())
                .unwrap_or_else(|| "member".to_string());
            col = col.push(impersonation_banner(&name));
        }

        if let Some(err) = &self.error_banner {
```

(The `nav_bar` signature change to accept `impersonating: bool` is made in Task 2 — until Task 2 lands, pass `self.impersonating.is_some()` as a dead third argument is not possible since the function doesn't accept it yet. Do Task 2's Step 1 signature change together with this step, or defer this call-site edit to Task 2. Recommended: do this call-site line as part of Task 2 Step 1 instead, to keep the build green after every step — see Task 2.)

For this task, leave the `nav_bar(&self.page, self.settings.team_lead_mode)` call unchanged (two args) and only add the banner block above it. Task 2 updates the call site to three args in the same edit that changes `nav_bar`'s signature.

- [ ] **Step 9: Build and run the full suite**

Run: `cargo build --all-targets && cargo test --quiet`
Expected: zero warnings, all tests pass (existing + 6 new from this task).

- [ ] **Step 10: Commit**

```bash
git add src/app/mod.rs src/app/team.rs src/ui/team_view.rs src/app/view.rs src/app/tests.rs
git commit -m "Add impersonation start/exit, Team tab button, and banner"
```

---

### Task 2: Lock out Billable and Project Tracking while impersonating

**Files:**
- Modify: `src/app/view.rs` (`nav_bar` signature + call site)
- Modify: `src/app/update.rs` (`NavMsg::PageChanged` guard)
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: `EasyHarvest.impersonating` (Task 1).
- Produces: `nav_bar(current: &Page, team_lead_mode: bool, impersonating: bool) -> Element<'static, Message>` (signature change from Task 1's two-arg version).

- [ ] **Step 1: Write the failing tests**

In `src/app/tests.rs`:

```rust
#[test]
fn page_changed_to_billable_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.page = Page::Day;
    let before_gen = app.billable_gen;

    let _ = app.update(Message::Nav(NavMsg::PageChanged(Page::Billable)));

    assert_eq!(app.page, Page::Day, "navigation to Billable must be rejected while impersonating");
    assert_eq!(app.billable_gen, before_gen);
}

#[test]
fn page_changed_to_project_tracking_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.page = Page::Day;
    let before_gen = app.project_tracking_gen;

    let _ = app.update(Message::Nav(NavMsg::PageChanged(Page::ProjectTracking)));

    assert_eq!(app.page, Page::Day);
    assert_eq!(app.project_tracking_gen, before_gen);
}

#[test]
fn page_changed_to_billable_still_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;
    app.page = Page::Day;

    let _ = app.update(Message::Nav(NavMsg::PageChanged(Page::Billable)));

    assert_eq!(app.page, Page::Billable);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test --quiet page_changed_to_billable_no_ops page_changed_to_project_tracking_no_ops`
Expected: FAIL — `app.page` becomes `Page::Billable`/`Page::ProjectTracking` since no guard exists yet.

- [ ] **Step 3: Add the `PageChanged` guard**

In `src/app/update.rs`, at the top of the `NavMsg::PageChanged(page) => { ... }` arm (around line 316), add:

```rust
            NavMsg::PageChanged(page) => {
                if self.impersonating.is_some()
                    && matches!(page, Page::Billable | Page::ProjectTracking)
                {
                    return Task::none();
                }
                // M4-F4: ensure the date-picker popup is always dismissed when the
```

(the existing comment and body continue unchanged below this new guard).

- [ ] **Step 4: Disable the Billable/Projects nav buttons visually**

In `src/app/view.rs`, change the `nav_bar` signature and body. Replace:

```rust
fn nav_bar(current: &Page, team_lead_mode: bool) -> Element<'static, Message> {
    let btn = |label: &'static str, page: Page, active: bool| {
        let style = if active {
            button::Style {
                background: Some(iced::Background::Color(ACCENT)),
                text_color: Color::WHITE,
                border: iced::Border {
                    radius: 6.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        } else {
            button::Style {
                background: Some(iced::Background::Color(SURFACE_RAISED)),
                text_color: TEXT_MUTED,
                border: iced::Border {
                    radius: 6.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        };
        button(
            text(label)
                .font(FONT_MEDIUM)
                .size(13),
        )
        .style(move |_, _| style)
        .padding([6, 14])
        .on_press(Message::Nav(NavMsg::PageChanged(page)))
    };
```

with:

```rust
fn nav_bar(current: &Page, team_lead_mode: bool, impersonating: bool) -> Element<'static, Message> {
    let btn = |label: &'static str, page: Page, active: bool, disabled: bool| {
        let style = if disabled {
            button::Style {
                background: Some(iced::Background::Color(SURFACE_RAISED)),
                text_color: Color { a: 0.35, ..TEXT_MUTED },
                border: iced::Border {
                    radius: 6.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        } else if active {
            button::Style {
                background: Some(iced::Background::Color(ACCENT)),
                text_color: Color::WHITE,
                border: iced::Border {
                    radius: 6.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        } else {
            button::Style {
                background: Some(iced::Background::Color(SURFACE_RAISED)),
                text_color: TEXT_MUTED,
                border: iced::Border {
                    radius: 6.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        };
        button(
            text(label)
                .font(FONT_MEDIUM)
                .size(13),
        )
        .style(move |_, _| style)
        .padding([6, 14])
        .on_press_maybe((!disabled).then_some(Message::Nav(NavMsg::PageChanged(page))))
    };
```

Then update the `nav_row` construction (around the old line 103-108) to pass `impersonating` for Billable/Projects and `false` for the others:

```rust
    let mut nav_row = row![
        btn("Day", Page::Day, *current == Page::Day, false),
        btn("Vacation", Page::Vacation, *current == Page::Vacation, false),
        btn("Overtime", Page::Stats, *current == Page::Stats, false),
        btn("Billable", Page::Billable, *current == Page::Billable, impersonating),
        btn("Projects", Page::ProjectTracking, *current == Page::ProjectTracking, impersonating),
    ]
    .spacing(6)
    .align_y(iced::Alignment::Center);

    if team_lead_mode {
        nav_row = nav_row.push(btn("Team", Page::Team, *current == Page::Team, false));
    }
```

Finally, update the call site in `view()` (the line added/left as two-arg in Task 1 Step 8) to pass the third argument:

```rust
        let nav = nav_bar(&self.page, self.settings.team_lead_mode, self.impersonating.is_some());
```

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test --quiet page_changed_to_billable page_changed_to_project_tracking`
Expected: PASS (3 tests).

- [ ] **Step 6: Build and run the full suite**

Run: `cargo build --all-targets && cargo test --quiet`
Expected: zero warnings, all tests pass.

- [ ] **Step 7: Commit**

```bash
git add src/app/view.rs src/app/update.rs src/app/tests.rs
git commit -m "Lock out Billable and Project Tracking while impersonating"
```

---

### Task 3: Day page — re-scope entries fetch, hide Work Day widget, guard mutations

**Files:**
- Modify: `src/app/tasks.rs` (`load_entries_task`)
- Modify: `src/app/entries.rs` (`update_entries` guards)
- Modify: `src/ui/day_view.rs` (omit `hours_summary`/`work_strip`, disable Add/Edit/Delete/Timer buttons)
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: `EasyHarvest.impersonating` (Task 1).

- [ ] **Step 1: Write the failing re-scoping test**

In `src/app/tests.rs`:

```rust
#[test]
fn load_entries_task_is_noop_without_client_regardless_of_impersonation() {
    // load_entries_task always short-circuits on `self.client.is_none()`
    // (test_instance has no client) — this documents that the
    // impersonation user_id swap is reached only once a client exists,
    // and that swapping it doesn't panic or change this early-return.
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);
    let _ = app.load_entries_task();
}
```

(The `user_id` swap itself is exercised end-to-end by the `#[ignore]` Harvest integration tests in `tests/harvest_api.rs`, per the spec's Testing section — `list_all_time_entries` already accepts `user_id: Some(...)` and is tested there. Unit tests here focus on the guard behavior in Steps 3-6, which is what's unit-testable without a live client.)

- [ ] **Step 2: Re-scope `load_entries_task`**

In `src/app/tasks.rs`, change the `user_id` line inside `load_entries_task` (around line 117):

```rust
    pub(super) fn load_entries_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let date = self.current_date.format("%Y-%m-%d").to_string();
        let r#gen = self.entries_gen;
        let user_id = self.impersonating.or(self.harvest_user_id);
        Task::perform(
            async move {
                client
                    .list_all_time_entries(user_id, &date, &date)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |result| Message::Entry(Box::new(EntryMsg::Loaded(r#gen, result))),
        )
    }
```

- [ ] **Step 3: Run the new test**

Run: `cargo test --quiet load_entries_task_is_noop_without_client_regardless_of_impersonation`
Expected: PASS (it only exercises the `client.is_none()` early return, so this should pass immediately — confirms no panic from the `user_id` swap).

- [ ] **Step 4: Write the failing guard tests for `EntryMsg`**

In `src/app/tests.rs`:

```rust
#[test]
fn entry_show_form_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    let _ = app.update_entries(EntryMsg::ShowForm);

    assert!(app.entry_form.is_none());
}

#[test]
fn entry_edit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entries = vec![make_entry(1, 10, 1, 5.0, false)];

    let _ = app.update_entries(EntryMsg::Edit(1));

    assert!(app.entry_form.is_none());
}

#[test]
fn entry_submit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entry_form = Some(EntryForm::new());
    let before = app.entries.clone();

    let _ = app.update_entries(EntryMsg::Submit);

    assert_eq!(app.entries.len(), before.len());
    assert!(app.entry_form.is_some(), "guard must return before touching the form");
}

#[test]
fn entry_delete_request_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    let _ = app.update_entries(EntryMsg::DeleteRequest(1));

    assert!(app.pending_delete.is_none());
}

#[test]
fn entry_delete_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entries = vec![make_entry(1, 10, 1, 5.0, false)];

    let _ = app.update_entries(EntryMsg::Delete(1));

    assert_eq!(app.entries.len(), 1, "entry must not be locally removed pre-confirm while impersonating");
}

#[test]
fn entry_timer_start_stop_no_op_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entries = vec![make_entry(1, 10, 1, 5.0, false)];

    let _ = app.update_entries(EntryMsg::TimerStart(1));
    let _ = app.update_entries(EntryMsg::TimerStop(1));

    assert!(!app.entries[0].is_running);
}

#[test]
fn entry_fill_remaining_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entry_form = Some(EntryForm::new());

    let _ = app.update_entries(EntryMsg::FillRemaining);

    assert!(app.entry_form.as_ref().unwrap().hours_input.is_empty());
}

#[test]
fn entry_show_form_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;

    let _ = app.update_entries(EntryMsg::ShowForm);

    assert!(app.entry_form.is_some());
}
```

- [ ] **Step 5: Run the tests to verify they fail**

Run: `cargo test --quiet entry_show_form_no_ops entry_edit_no_ops entry_submit_no_ops entry_delete_request_no_ops entry_delete_no_ops entry_timer_start_stop_no_op entry_fill_remaining_no_ops`
Expected: FAIL — no guards exist yet, so e.g. `entry_form` becomes `Some` after `ShowForm`.

- [ ] **Step 6: Add the guards to `update_entries`**

In `src/app/entries.rs`, add `if self.impersonating.is_some() { return Task::none(); }` as the first line of the following arms (leave `Loaded`, `AssignmentsLoaded`, `SyncAssignments`, `Created`, `Updated`, `Deleted`, `TimerStarted`, `TimerStopped` untouched — those are load/result callbacks, not user-triggered writes, and are unreachable in practice once their triggers are guarded):

```rust
            EntryMsg::ShowForm => {
                if self.impersonating.is_some() { return Task::none(); }
                self.entry_form = Some(EntryForm::new());
                Task::none()
            }

            EntryMsg::Edit(id) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    self.entry_form = Some(EntryForm::for_entry(entry, &self.cached_project_options));
                }
                Task::none()
            }

            EntryMsg::CancelForm => {
                if self.impersonating.is_some() { return Task::none(); }
                self.entry_form = None;
                Task::none()
            }

            EntryMsg::ProjectQueryChanged(q) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(form) = &mut self.entry_form {
                    form.project_query = q;
                    form.selected_project_idx = None;
                    form.selected_project_key = None;
                }
                Task::none()
            }

            EntryMsg::ProjectSelected(idx) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(form) = &mut self.entry_form {
                    let options = self.cached_project_options.clone();
                    if let Some(opt) = options.get(idx) {
                        form.project_query = opt.search_text.clone();
                        form.selected_project_idx = Some(idx);
                        form.selected_project_key = Some((opt.project_id, opt.task_id));
                    }
                }
                Task::none()
            }

            EntryMsg::HoursChanged(h) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(form) = &mut self.entry_form {
                    form.hours_input = h;
                }
                Task::none()
            }

            EntryMsg::NotesChanged(n) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(form) = &mut self.entry_form {
                    form.notes_input = n;
                }
                Task::none()
            }

            EntryMsg::FocusHours => {
                if self.impersonating.is_some() { return Task::none(); }
                iced::widget::operation::focus(iced::widget::Id::new("form_hours"))
            }

            EntryMsg::FocusNotes => {
                if self.impersonating.is_some() { return Task::none(); }
                iced::widget::operation::focus(iced::widget::Id::new("form_notes"))
            }

            EntryMsg::Submit => {
                if self.impersonating.is_some() { return Task::none(); }
                let Some(form) = &self.entry_form else {
```

(the rest of the `Submit` body is unchanged — only the guard line is inserted before the existing `let Some(form) = &self.entry_form else {`).

```rust
            EntryMsg::DeleteRequest(id) => {
                if self.impersonating.is_some() { return Task::none(); }
                self.pending_delete = Some(id);
                Task::none()
            }

            EntryMsg::DeleteCancel => {
                if self.impersonating.is_some() { return Task::none(); }
                self.pending_delete = None;
                Task::none()
            }

            EntryMsg::Delete(id) => {
                if self.impersonating.is_some() { return Task::none(); }
                self.pending_delete = None;
                let Some(client) = self.client.clone() else {
```

(rest of `Delete` unchanged).

```rust
            EntryMsg::TimerStart(id) => {
                if self.impersonating.is_some() { return Task::none(); }
                let Some(client) = self.client.clone() else {
```

(rest unchanged).

```rust
            EntryMsg::TimerStop(id) => {
                if self.impersonating.is_some() { return Task::none(); }
                let Some(client) = self.client.clone() else {
```

(rest unchanged).

```rust
            EntryMsg::FillRemaining => {
                if self.impersonating.is_some() { return Task::none(); }
                if self.entry_form.is_none() {
```

(rest unchanged).

```rust
            EntryMsg::TemplateApply(idx) => {
                if self.impersonating.is_some() { return Task::none(); }
                let Some(tpl) = self.templates.entries.get(idx).cloned() else {
```

(rest unchanged).

- [ ] **Step 7: Run the tests to verify they pass**

Run: `cargo test --quiet entry_show_form entry_edit_no_ops entry_submit_no_ops entry_delete_request_no_ops entry_delete_no_ops entry_timer_start_stop_no_op entry_fill_remaining_no_ops`
Expected: PASS (8 tests total including the "works when not impersonating" one).

- [ ] **Step 8: Omit the Work Day widget and hours bar in `day_view`**

In `src/ui/day_view.rs`, change `view()`:

```rust
pub fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let header = date_header(state);
    let body: Element<Message> = if state.entry_form.is_some() {
        entry_form_view(state)
    } else {
        entry_list(state)
    };

    let mut col = column![header].spacing(0).width(Length::Fill);

    if state.impersonating.is_none() {
        col = col.push(hours_summary(state));
        col = col.push(work_day_strip(state));
    }

    if state.date_picker.open {
        col = col.push(date_picker_view(state));
    }

    col.push(body).into()
}
```

- [ ] **Step 9: Disable the mutating buttons in `entry_list`/`entry_row`**

In `src/ui/day_view.rs`, change `entry_list`'s `add_btn` (around line 494):

```rust
    let add_btn = button(
        row![
            text("+").font(FONT_SEMIBOLD).size(16).color(Color::WHITE),
            Space::new().width(6).height(6),
            text("Add Entry").font(FONT_MEDIUM).size(14).color(Color::WHITE),
        ]
        .align_y(Alignment::Center),
    )
    .style(super::accent_btn_style)
    .padding([8, 18])
    .on_press_maybe((!state.impersonating.is_some()).then_some(Message::Entry(Box::new(EntryMsg::ShowForm))));
```

Then update the call to `entry_row` (around line 552) to pass `state.impersonating.is_some()`:

```rust
        let rows: Vec<Element<Message>> = state
            .entries
            .iter()
            .map(|e| entry_row(e, pending, state.impersonating.is_some()))
            .collect();
```

Then change `entry_row`'s signature and its `timer_btn`/`Edit`/`Delete` buttons (around line 568-653):

```rust
fn entry_row(entry: &TimeEntry, pending_delete: Option<i64>, impersonating: bool) -> Element<'_, Message> {
```

```rust
    let timer_btn: Element<Message> = if entry.is_running {
        compact_ghost_btn("■  Stop", SUCCESS)
            .on_press_maybe((!impersonating).then_some(Message::Entry(Box::new(EntryMsg::TimerStop(entry.id)))))
            .into()
    } else if !entry.is_locked && entry.approval_status.as_deref() != Some("submitted") {
        compact_ghost_btn("▶  Start", TEXT_MUTED)
            .on_press_maybe((!impersonating).then_some(Message::Entry(Box::new(EntryMsg::TimerStart(entry.id)))))
            .into()
    } else {
        Space::new().into()
    };
```

```rust
    } else {
        row![
            timer_btn,
            Space::new().width(2).height(2),
            compact_ghost_btn("Edit", TEXT_MUTED)
                .on_press_maybe((!impersonating).then_some(Message::Entry(Box::new(EntryMsg::Edit(entry.id))))),
            Space::new().width(2).height(2),
            compact_ghost_btn("Delete", DANGER)
                .on_press_maybe((!impersonating).then_some(Message::Entry(Box::new(EntryMsg::DeleteRequest(entry.id))))),
        ]
        .align_y(Alignment::Center)
        .into()
    };
```

(The `pending_delete == Some(entry.id)` confirm-row branch above it is left as-is — it's unreachable during impersonation since `DeleteRequest` is guarded and `pending_delete` is reset to `None` by `ImpersonationStart`, per Task 1.)

- [ ] **Step 10: Build and run the full suite**

Run: `cargo build --all-targets && cargo test --quiet`
Expected: zero warnings, all tests pass.

- [ ] **Step 11: Commit**

```bash
git add src/app/tasks.rs src/app/entries.rs src/ui/day_view.rs src/app/tests.rs
git commit -m "Re-scope Day page and guard entry mutations during impersonation"
```

---

### Task 4: Stats page — re-scope balance/holiday computation, guard adjustments

**Files:**
- Modify: `src/app/tasks.rs` (`load_stats_task`)
- Modify: `src/app/stats.rs` (`update_stats` guards)
- Modify: `src/ui/stats_view.rs` (disable "+ Add Adjustment" / "Delete")
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: `EasyHarvest::impersonated_member()` (Task 1), `TeamMember::expected_hours_per_day(lead_weekly_hours: f64) -> f64`, `TeamMember::overtime_carryover_for(year: i32) -> f64`, `TeamMember::effective_holiday_days_for(year: i32, lead_weekly_hours: f64) -> f64` (all already shipped, `src/state/team.rs`).

- [ ] **Step 1: Re-scope `load_stats_task`**

In `src/app/tasks.rs`, replace the config-gathering section of `load_stats_task` (the block between `let balance_end = ...` and `let public_holidays = ...`, currently lines 172-181):

```rust
        let balance_end = balance_end_for_year(year, today);
        let (user_id, expected_per_day, carryover, holiday_task_ids, total_holiday_days, first_work_day, adj_total) =
            match self.impersonated_member() {
                Some(member) => (
                    Some(member.harvest_user_id),
                    member.expected_hours_per_day(self.settings.total_weekly_hours),
                    member.overtime_carryover_for(year),
                    member.holiday_task_ids.clone(),
                    member.effective_holiday_days_for(year, self.settings.total_weekly_hours),
                    member.first_work_day,
                    member.overtime_adjustments.adjustments_total(year),
                ),
                None => (
                    self.harvest_user_id,
                    self.settings.expected_hours_per_day(),
                    self.settings.overtime_carryover_for(year),
                    self.settings.holiday_task_ids.clone(),
                    self.settings.effective_holiday_days_for(year),
                    self.settings.first_work_day,
                    self.overtime_adjustments.adjustments_total(year),
                ),
            };
        let public_holidays = swiss_public_holidays(year);
        let r#gen = self.stats_gen;
```

Then remove the now-duplicate old lines that followed (the original `let expected_per_day = self.settings.expected_hours_per_day();` through `let user_id = self.harvest_user_id;`, and the original `let r#gen = self.stats_gen;` that used to come after them) — the block above replaces all of them in one place. The `Task::perform` body below is unchanged (it already closes over `user_id`, `expected_per_day`, `carryover`, `holiday_task_ids`, `total_holiday_days`, `first_work_day`, `adj_total`, `public_holidays`, `balance_end`, `year`, `r#gen`, `from`, `to`, `client` by the same names).

- [ ] **Step 2: Write the re-scoping test**

In `src/app/tests.rs`, this exercises the branch selection directly since `load_stats_task` needs a live client to observe the network call — instead, test that the config values `load_stats_task` would use match the member's config by checking the pure inputs it reads are member-scoped when impersonating. Since the task itself is opaque (`Task::perform`), add a focused unit test on `impersonated_member()`-driven config resolution by asserting the same arithmetic `load_stats_task` performs:

```rust
#[test]
fn stats_config_resolution_uses_member_when_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.total_weekly_hours = 40.0;
    let mut member = team_member(9, "Sam");
    member.work_percentage = 0.5;
    member.total_holiday_days_per_year = 20;
    app.team_settings.members.push(member);
    app.impersonating = Some(9);

    let m = app.impersonated_member().expect("member must resolve");
    assert_eq!(m.expected_hours_per_day(app.settings.total_weekly_hours), 4.0);

    app.impersonating = None;
    assert!(app.impersonated_member().is_none());
}
```

- [ ] **Step 3: Run the test**

Run: `cargo test --quiet stats_config_resolution_uses_member_when_impersonating`
Expected: PASS once Step 1's `load_stats_task` change compiles (this test doesn't call `load_stats_task` directly since it needs a client, but confirms the same helper/arithmetic it now depends on).

- [ ] **Step 4: Write the failing guard tests for `StatsMsg`**

In `src/app/tests.rs`:

```rust
#[test]
fn stats_show_adj_form_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    let _ = app.update_stats(StatsMsg::ShowAdjForm);

    assert!(app.overtime_adj_form.is_none());
}

#[test]
fn stats_adj_submit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.overtime_adj_form = Some(OvertimeAdjustmentForm {
        date_input: format!("01.06.{}", app.overtime_year),
        hours_input: "2".into(),
        reason_input: "test".into(),
        error: None,
    });
    let before = app.overtime_adjustments.adjustments_for(app.overtime_year).len();

    let _ = app.update_stats(StatsMsg::AdjSubmit);

    assert_eq!(app.overtime_adjustments.adjustments_for(app.overtime_year).len(), before);
}

#[test]
fn stats_adj_delete_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let year = app.overtime_year;
    let id = app.overtime_adjustments.next_id;
    app.overtime_adjustments.next_id += 1;
    app.overtime_adjustments.adjustments_for_mut(year).push(
        crate::state::overtime_adjustments::OvertimeAdjustment {
            id, date: format!("{year}-06-01"), hours: 2.0, reason: "test".into(),
        },
    );
    app.impersonating = Some(9);

    let _ = app.update_stats(StatsMsg::AdjDelete(id));

    assert_eq!(app.overtime_adjustments.adjustments_for(year).len(), 1);
}

#[test]
fn stats_show_adj_form_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;

    let _ = app.update_stats(StatsMsg::ShowAdjForm);

    assert!(app.overtime_adj_form.is_some());
}
```

- [ ] **Step 5: Run the tests to verify they fail**

Run: `cargo test --quiet stats_show_adj_form_no_ops stats_adj_submit_no_ops stats_adj_delete_no_ops`
Expected: FAIL — no guards exist yet.

- [ ] **Step 6: Add the guards to `update_stats`**

In `src/app/stats.rs`, add `if self.impersonating.is_some() { return Task::none(); }` as the first line of these arms:

```rust
            StatsMsg::ShowAdjForm => {
                if self.impersonating.is_some() { return Task::none(); }
                self.overtime_adj_form = Some(OvertimeAdjustmentForm::default());
                Task::none()
            }

            StatsMsg::HideAdjForm => {
                if self.impersonating.is_some() { return Task::none(); }
                self.overtime_adj_form = None;
                Task::none()
            }

            StatsMsg::AdjDateChanged(v) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.overtime_adj_form { f.date_input = v; f.error = None; }
                Task::none()
            }

            StatsMsg::AdjHoursChanged(v) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.overtime_adj_form { f.hours_input = v; f.error = None; }
                Task::none()
            }

            StatsMsg::AdjReasonChanged(v) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.overtime_adj_form { f.reason_input = v; f.error = None; }
                Task::none()
            }

            StatsMsg::AdjSubmit => {
                if self.impersonating.is_some() { return Task::none(); }
                let Some(form) = &self.overtime_adj_form else { return Task::none(); };
```

(rest of `AdjSubmit` unchanged).

```rust
            StatsMsg::AdjDelete(id) => {
                if self.impersonating.is_some() { return Task::none(); }
                let year = self.overtime_year;
```

(rest unchanged).

- [ ] **Step 7: Run the tests to verify they pass**

Run: `cargo test --quiet stats_show_adj_form stats_adj_submit_no_ops stats_adj_delete_no_ops`
Expected: PASS (4 tests total).

- [ ] **Step 8: Disable the mutating buttons in `stats_view`**

In `src/ui/stats_view.rs`, change `build_adjustments_section` (around line 210):

```rust
fn build_adjustments_section(state: &EasyHarvest, year: i32) -> Element<'_, Message> {
    let adjustments = state.overtime_adjustments.adjustments_for(year);
    let impersonating = state.impersonating.is_some();

    let toggle_btn: Element<Message> = if state.overtime_adj_form.is_some() {
        Element::from(
            outline_btn_sm("Cancel")
                .on_press(Message::Stats(StatsMsg::HideAdjForm)),
        )
    } else {
        Element::from(
            outline_btn_sm("+ Add Adjustment")
                .on_press_maybe((!impersonating).then_some(Message::Stats(StatsMsg::ShowAdjForm))),
        )
    };
```

and further down, thread `impersonating` into the row-building closure and `adjustment_row`:

```rust
    } else {
        let rows: Vec<Element<Message>> = adjustments
            .iter()
            .map(|adj| adjustment_row(adj, impersonating))
            .collect();
        content = content.push(column(rows).spacing(4));
    }
```

Then change `adjustment_row`'s signature and its Delete button:

```rust
fn adjustment_row(adj: &crate::state::overtime_adjustments::OvertimeAdjustment, impersonating: bool) -> Element<'_, Message> {
```

```rust
            outline_btn_sm("Delete")
                .on_press_maybe((!impersonating).then_some(Message::Stats(StatsMsg::AdjDelete(id)))),
```

- [ ] **Step 9: Build and run the full suite**

Run: `cargo build --all-targets && cargo test --quiet`
Expected: zero warnings, all tests pass.

- [ ] **Step 10: Commit**

```bash
git add src/app/tasks.rs src/app/stats.rs src/ui/stats_view.rs src/app/tests.rs
git commit -m "Re-scope Stats page and guard overtime adjustments during impersonation"
```

---

### Task 5: Vacation page — re-scope entries fetch and summary, guard booking/delete

**Files:**
- Modify: `src/app/tasks.rs` (`load_vacation_task`, `recompute_vacation_summary`)
- Modify: `src/app/vacation.rs` (`update_vacation` guards)
- Modify: `src/ui/vacation_view.rs` (re-scope `expected_per_day`/`task_ids`, disable Add/Delete)
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: `EasyHarvest::impersonated_member()` (Task 1).

- [ ] **Step 1: Re-scope `load_vacation_task`**

In `src/app/tasks.rs`, change the `user_id` line inside `load_vacation_task` (around line 415):

```rust
    pub(super) fn load_vacation_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let year = self.vacation.year;
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let r#gen = self.vacation_gen;
        let user_id = self.impersonating.or(self.harvest_user_id);
        Task::perform(
            async move {
                client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |result| Message::Vacation(VacationMsg::EntriesLoaded(r#gen, result)),
        )
    }
```

- [ ] **Step 2: Re-scope `recompute_vacation_summary`**

In `src/app/tasks.rs`, replace the config-gathering lines at the top of `recompute_vacation_summary` (around line 552-553) and the two later `self.settings.` reads inside it. Note the carryover source is `YearCarryover.holiday_hours` (vacation-day carryover), not `overtime_carryover_for` (a different, overtime-hours concept) — `TeamMember.carryover` is a `HashMap<i32, YearCarryover>`, the same type as `Settings.carryover`, so `.get(&year).cloned()` returns the same type in both branches:

```rust
    pub(super) fn recompute_vacation_summary(&mut self) {
        let year = self.vacation.year;
        let (expected_per_day, task_ids, total_holiday_days, carryover) = match self.impersonated_member() {
            Some(member) => (
                member.expected_hours_per_day(self.settings.total_weekly_hours),
                member.holiday_task_ids.clone(),
                member.effective_holiday_days_for(year, self.settings.total_weekly_hours),
                member.carryover.get(&year).cloned(),
            ),
            None => (
                self.settings.expected_hours_per_day(),
                self.settings.holiday_task_ids.clone(),
                self.settings.effective_holiday_days_for(year),
                self.settings.carryover.get(&year).cloned(),
            ),
        };
        let today = chrono::Local::now().naive_local().date();
```

Then update the body below (originally lines 557-583) to use these local bindings instead of `self.settings`/`&self.settings.holiday_task_ids`:

```rust
        // Single pass: parse the date once per entry and bucket into used vs booked.
        let entries = &self.vacation.entries;
        let (used_days, booked_days) = entries
            .iter()
            .filter(|e| task_ids.contains(&e.task.id))
            .filter_map(|e| {
                NaiveDate::parse_from_str(&e.spent_date, "%Y-%m-%d")
                    .ok()
                    .map(|d| (d, if expected_per_day > 0.0 { e.hours / expected_per_day } else { 0.0 }))
            })
            .fold((0.0_f64, 0.0_f64), |(used, booked), (d, days)| {
                if d <= today { (used + days, booked) } else { (used, booked + days) }
            });

        let total_days = total_holiday_days;
        let days_remaining = total_days - used_days - booked_days;
        let carryover_days = carryover
            .map(|c| if expected_per_day > 0.0 { c.holiday_hours / expected_per_day } else { 0.0 })
            .unwrap_or(0.0);

        self.vacation.summary = Some(VacationSummary {
            used_days, booked_days, days_remaining, total_days, carryover_days,
        });
    }
```


- [ ] **Step 3: Re-scope the "no holiday tasks configured" guard in `vacation_view`**

In `src/ui/vacation_view.rs`, replace the guard and the `expected_per_day`/`task_ids` locals (around lines 46-77):

```rust
    let (expected_per_day, task_ids): (f64, Vec<i64>) = match state.impersonated_member() {
        Some(member) => (
            member.expected_hours_per_day(state.settings.total_weekly_hours),
            member.holiday_task_ids.clone(),
        ),
        None => (
            state.settings.expected_hours_per_day(),
            state.settings.holiday_task_ids.clone(),
        ),
    };

    // Guard: no holiday tasks configured
    if task_ids.is_empty() {
        return scrollable(
            column![
                year_row,
                text("Configure holiday tasks in Settings → Holiday Tasks to track vacation.")
                    .font(FONT_REGULAR)
                    .size(13)
                    .color(TEXT_MUTED),
            ]
            .spacing(SECTION_GAP)
            .padding(PAGE_PADDING),
        )
        .height(Length::Fill)
        .into();
    }

    if state.loading {
        return scrollable(
            column![
                year_row,
                text("Loading…").font(FONT_REGULAR).size(13).color(TEXT_MUTED),
            ]
            .spacing(SECTION_GAP)
            .padding(PAGE_PADDING),
        )
        .height(Length::Fill)
        .into();
    }

    let today = Local::now().naive_local().date();

    // Filter and sort vacation entries for this year
    let mut vac_entries: Vec<&TimeEntry> = state
        .vacation.entries
        .iter()
        .filter(|e| task_ids.contains(&e.task.id))
        .collect();
    vac_entries.sort_by(|a, b| a.spent_date.cmp(&b.spent_date));
```

(This drops the standalone `let task_ids = &state.settings.holiday_task_ids;` line entirely — `task_ids` above is now an owned `Vec<i64>` computed once, used by both the empty-check and the entry filter.)

- [ ] **Step 4: Write the failing guard tests for `VacationMsg`**

In `src/app/tests.rs`:

```rust
#[test]
fn vacation_show_form_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    let _ = app.update_vacation(VacationMsg::ShowForm);

    assert!(app.vacation.form.is_none());
}

#[test]
fn vacation_form_submit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let mut form = VacationForm::new();
    form.from_input = "01.06.2025".into();
    form.selected_task_id = Some(1);
    app.vacation.form = Some(form);

    let _ = app.update_vacation(VacationMsg::FormSubmit);

    assert!(!app.vacation.form.as_ref().unwrap().submitting);
}

#[test]
fn vacation_delete_entry_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    let task = app.update_vacation(VacationMsg::DeleteEntry(1));
    // No client is configured in test_instance either way, but the guard
    // must return before even checking for a client so this documents
    // intent; assert no local state changed as a proxy for "no-op".
    let _ = task;
    assert!(app.vacation.entries.is_empty());
}

#[test]
fn vacation_show_form_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;

    let _ = app.update_vacation(VacationMsg::ShowForm);

    assert!(app.vacation.form.is_some());
}
```

- [ ] **Step 5: Run the tests to verify they fail**

Run: `cargo test --quiet vacation_show_form_no_ops vacation_form_submit_no_ops vacation_delete_entry_no_ops`
Expected: FAIL — no guards exist yet (`vacation_show_form_no_ops` fails because `ShowForm` currently always sets the form).

- [ ] **Step 6: Add the guards to `update_vacation`**

In `src/app/vacation.rs`, add `if self.impersonating.is_some() { return Task::none(); }` as the first line of these arms:

```rust
            VacationMsg::ShowForm => {
                if self.impersonating.is_some() { return Task::none(); }
                let mut form = VacationForm::new();
                form.selected_task_id = self.settings.holiday_task_ids.first().copied();
                self.vacation.form = Some(form);
                Task::none()
            }

            VacationMsg::HideForm => {
                if self.impersonating.is_some() { return Task::none(); }
                self.vacation.form = None;
                Task::none()
            }

            VacationMsg::FromChanged(v) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.vacation.form {
                    f.from_input = v;
                    f.error = None;
                }
                Task::none()
            }

            VacationMsg::ToChanged(v) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.vacation.form {
                    f.to_input = v;
                    f.error = None;
                }
                Task::none()
            }

            VacationMsg::DayTypeFull => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.vacation.form { f.full_day = true; }
                Task::none()
            }

            VacationMsg::DayTypeHalf => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.vacation.form { f.full_day = false; }
                Task::none()
            }

            VacationMsg::TaskSelected(task_id) => {
                if self.impersonating.is_some() { return Task::none(); }
                if let Some(f) = &mut self.vacation.form {
                    f.selected_task_id = Some(task_id);
                    f.error = None;
                }
                Task::none()
            }

            VacationMsg::FormSubmit => {
                if self.impersonating.is_some() { return Task::none(); }
                let Some(form) = &mut self.vacation.form else { return Task::none(); };
```

(rest of `FormSubmit` unchanged).

```rust
            VacationMsg::DeleteEntry(id) => {
                if self.impersonating.is_some() { return Task::none(); }
                let Some(client) = self.client.clone() else { return Task::none(); };
```

(rest unchanged).

- [ ] **Step 7: Run the tests to verify they pass**

Run: `cargo test --quiet vacation_show_form vacation_form_submit_no_ops vacation_delete_entry_no_ops`
Expected: PASS (4 tests total).

- [ ] **Step 8: Disable the Add/Delete buttons in `vacation_view`**

In `src/ui/vacation_view.rs`, change the `add_msg`/button wiring near the top of `view()` (around lines 21-42):

```rust
    let impersonating = state.impersonating.is_some();
    let add_label = if state.vacation.form.is_some() { "✕ Cancel" } else { "+ Add" };
    let add_msg = if state.vacation.form.is_some() {
        Message::Vacation(VacationMsg::HideForm)
    } else {
        Message::Vacation(VacationMsg::ShowForm)
    };

    let year_row = row![
        nav_arrow_btn("‹").on_press(Message::Vacation(VacationMsg::YearPrev)),
        Space::new().width(10).height(10),
        text(year.to_string())
            .font(FONT_SEMIBOLD)
            .size(18)
            .color(TEXT_PRIMARY),
        Space::new().width(10).height(10),
        nav_arrow_btn("›").on_press(Message::Vacation(VacationMsg::YearNext)),
        Space::new().width(Length::Fill),
        refresh_btn("↻  Refresh").on_press_maybe(
            if state.loading { None } else { Some(Message::Vacation(VacationMsg::Refresh)) }
        ),
        Space::new().width(8).height(8),
        primary_btn(add_label).on_press_maybe((!impersonating).then_some(add_msg)),
    ]
    .align_y(Alignment::Center);
```

Then thread `impersonating` into the vacation-row mapping and `vacation_row` (around lines 118-129 and 300-334):

```rust
        let rows: Vec<Element<Message>> = vac_entries
            .iter()
            .map(|e| {
                let is_future = NaiveDate::parse_from_str(&e.spent_date, "%Y-%m-%d")
                    .map(|d| d > today)
                    .unwrap_or(false);
                vacation_row(e, expected_per_day, is_future, impersonating)
            })
            .collect();
```

```rust
fn vacation_row(
    entry: &TimeEntry,
    expected_per_day: f64,
    is_future: bool,
    impersonating: bool,
) -> Element<'_, Message> {
```

```rust
    let delete_btn: Element<Message> = if is_future && !impersonating {
        let id = entry.id;
        delete_chip_btn(Message::Vacation(VacationMsg::DeleteEntry(id)))
    } else {
        Space::new().into()
    };
```

- [ ] **Step 9: Build and run the full suite**

Run: `cargo build --all-targets && cargo test --quiet`
Expected: zero warnings, all tests pass.

- [ ] **Step 10: Commit**

```bash
git add src/app/tasks.rs src/app/vacation.rs src/ui/vacation_view.rs src/app/tests.rs
git commit -m "Re-scope Vacation page and guard booking/delete during impersonation"
```

---

### Task 6: Non-gating regression tests and final check

**Files:**
- Test: `src/app/tests.rs`

**Interfaces:**
- Consumes: everything from Tasks 1-5.

- [ ] **Step 1: Write the Settings/Team non-gating tests**

In `src/app/tests.rs`:

```rust
#[test]
fn settings_save_profile_unaffected_by_impersonation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);
    app.settings_form.weekly_hours_input = "42".into();
    app.settings_form.percentage_input = "100".into();
    app.settings_form.holidays_input = "25".into();
    app.settings_form.first_work_day_input = String::new();

    let _ = app.update_settings(SettingsMsg::SaveProfile);

    assert_eq!(app.settings.total_weekly_hours, 42.0, "Settings must remain editable while impersonating");
}

#[test]
fn team_add_member_unaffected_by_impersonation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);
    app.team.add_form.name_input = "Jamie".into();
    app.team.add_form.id_input = "42".into();

    let _ = app.update_team(TeamMsg::AddMember);

    assert!(app.team_settings.member(42).is_some(), "Team tab must remain editable while impersonating");
}

#[test]
fn nav_date_next_still_works_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let before = app.current_date;

    let _ = app.update(Message::Nav(NavMsg::DateNext));

    assert_eq!(app.current_date, before + chrono::Duration::days(1));
}

#[test]
fn stats_year_next_still_works_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let before = app.overtime_year;

    let _ = app.update_stats(StatsMsg::YearNext);

    assert_eq!(app.overtime_year, before + 1);
}

#[test]
fn vacation_year_next_still_works_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let before = app.vacation.year;

    let _ = app.update_vacation(VacationMsg::YearNext);

    assert_eq!(app.vacation.year, before + 1);
}
```

- [ ] **Step 2: Run the new tests**

Run: `cargo test --quiet settings_save_profile_unaffected team_add_member_unaffected nav_date_next_still_works stats_year_next_still_works vacation_year_next_still_works`
Expected: PASS — these should already pass without further code changes, since Tasks 1-5 only added guards to the specific mutating variants enumerated in the spec, never to Settings/Team messages or to `NavMsg::Date*`/`{Stats,Vacation}Msg::Year*`. A failure here means a guard from an earlier task was placed too broadly and must be narrowed.

- [ ] **Step 3: Full workspace check**

Run: `cargo build --all-targets && cargo test --quiet && cargo clippy --all-targets`
Expected: zero build warnings, all tests pass (existing + all new tests from Tasks 1-6), clippy shows only the single pre-existing `unnecessary use of get(&1).is_none()` warning already present on `main` before this plan (confirmed unrelated via `git stash` comparison in an earlier session) — no new clippy warnings.

- [ ] **Step 4: Commit**

```bash
git add src/app/tests.rs
git commit -m "Add non-gating regression tests for impersonation"
```

---

## Self-Review Notes

- **Spec coverage:** every bullet in the spec's "### Impersonation" section maps to a task — state/start/exit/banner (Task 1), Billable/Project Tracking lockout (Task 2), Day re-scoping + Work Day omission (Task 3), Stats re-scoping + adjustment guard (Task 4), Vacation re-scoping + booking guard (Task 5), non-gating regression + `cargo clippy`/zero-warnings check (Task 6). The "Team tab" section's Impersonate button is Task 1 Step 7. The spec's own shipped `FirstWorkDayDetected` tests and Team Lead Mode/roster features are explicitly out of scope per this plan's header, since they're already on `main`.
- **Navigation exemption:** `NavMsg::Date*`, `{Stats,Vacation}Msg::YearPrev/YearNext` are never guarded anywhere in Tasks 3-5, and Task 6 Step 1 has regression tests proving it.
- **`WorkDayMsg` exemption:** never touched by any task — the widget is omitted from the view (Task 3 Step 8), so no update-level guard is added, matching the spec's explicit call-out that such a guard would be dead code.
- **Gen-counter scope:** Task 1 bumps exactly `entries_gen`/`stats_gen`/`vacation_gen` and has a test asserting `assignments_gen`/`billable_gen`/`project_tracking_gen` are untouched.
