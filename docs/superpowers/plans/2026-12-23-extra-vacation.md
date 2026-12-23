> **Status (2026-12-23):** history — implementation plan for the list of extra vacation days (done, not released yet)

# Extra Vacation Days Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The user and each team member have a list of extra vacation days (year, days, note) that count once in their year and are carried over.

**Architecture:** The list is a field of each person in `pensum_history.json`, so entry and recalculation mark are one save and the existing merge, damage, folder and member handling apply. `YearInputs` adds the days to the entitlement; every figure follows from there. One module holds form and messages for the user and the members.

**Tech Stack:** Rust 2024, iced 0.14, serde. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-23-extra-vacation-design.md` (until Task 3: `design.md` beside this plan)

## Global Constraints

- Days from -100 to 100, not 0, at most two decimals, comma or point. Note required. Year 1950 to 2100. Texts exactly as in the spec's Input table.
- Extra days are not reduced by the first work day; before the first work year they count 0.
- `settings.json`, `team_settings.json` and `overtime_adjustments.json` get no new field. Existing fixtures stay byte-identical.
- With an empty list every figure keeps its bits (`the_first_start_changes_no_figure_of_v1_13_0`).
- No `unwrap`/`expect`/`panic!`/indexing outside tests, no `#[allow]`, no new `#[expect]`. Core has no I/O and no clock.
- New files under 800 lines. `src/ui.rs` has 793 counted lines: only its `mod` line may be added. `src/ui/settings_view.rs` (1714) may not grow; `file-size-budget.txt` gets its exact new number.
- Every test step: write the tests, run them with the one-test command, see them fail for the named reason (missing item or wrong number), implement, see them pass.
- Work in the worktree and with the commands of `.superpowers/sdd/2026-12-22-pensum-history/common.md`; full check: `check.sh pre-rollout`. Commit locally, never push. Documents name no company and no person.

## Review Focus

- An entry for last year is added in January, after the carryover was calculated → the years after it follow. (Task 1 calculation, Task 2 form)
- Two computers add an entry at the same time, both with id 0 → both stay, each can be deleted. (Task 1)
- Another computer finishes a calculation without the new entry and clears the mark → it is calculated again. (Task 1)
- The save fails, or the history is damaged → nothing changes, the form stays with the reason. (Task 2)
- The lead has a member's form open while another computer removes the member → the form closes, the member does not come back. (Task 3)

## Files

| File | Task | Holds |
|---|---|---|
| `crates/easy_harvest_core/src/state/extra_vacation.rs` (new) | 1 | the list and its sums |
| `crates/easy_harvest_core/src/state/pensum_history.rs`, `state.rs` | 1 | the field in `PersonPensum` |
| `crates/easy_harvest_store/src/merge.rs` | 1 | a changed list keeps the mark |
| `src/app/pensum.rs`, `pensum/{marks,adopt,other_computers}.rs`, `carryover.rs`, `person.rs`, `vacation.rs` | 1 | marks, basis of a job, entitlement, summary |
| `src/app/pensum/extra_vacation.rs` (new), `pensum/form.rs`, `src/app.rs`, `update.rs` | 2, 3 | form, messages, saving |
| `src/ui/extra_vacation_view.rs` (new), `ui/{vacation_view,settings_view,pensum_view}.rs`, `ui.rs` | 2, 3 | section and card part |

---

### Task 1: Extra days in the file and in every figure

**Interfaces — produces:**

```rust
// core: state/extra_vacation.rs
pub struct ExtraVacation { pub id: u64, pub days: f64, pub note: String }
pub struct ExtraVacationDays { pub next_id: u64, pub years: BTreeMap<i32, Vec<ExtraVacation>> } // Default, Clone, PartialEq, serde
impl ExtraVacationDays {
    pub fn is_unused(&self) -> bool;                              // next_id 0 and no year; for skip_serializing_if
    pub fn of_year(&self, year: i32) -> &[ExtraVacation];
    pub fn total(&self, year: i32) -> f64;
    pub fn add(&mut self, year: i32, days: f64, note: String);
    pub fn remove(&mut self, id: u64) -> bool;                    // leaves an emptied year as []
    pub fn first_difference(&self, other: &Self) -> Option<i32>;  // first year whose totals differ by more than 1e-9
}
// core: PersonPensum gets, with #[serde(default, skip_serializing_if = "ExtraVacationDays::is_unused")]
pub extra_vacation: ExtraVacationDays
// app
YearInputs.extra_days: f64           // 0 before the year of the first work day
VacationSummary.extra_days: f64
Basis::new(person: &PersonPensum, computed_for: ComputedFor, old: &OldCarryover) // also holds extra_vacation
fn entitlement_text(year: i32, summary: &VacationSummary, daily_hours: f64) -> String  // ui/vacation_view.rs
```

- [ ] **Step 1: Core tests** in `extra_vacation.rs`; then implement.
  - `add(2027, 5.0)`, `add(2027, -1.5)`, `add(2026, 2.0)`: ids 0, 1, 2; `total(2027) == 3.5`, `total(2025) == 0.0`.
  - `remove(2)` is true and `years[&2026]` is still there and empty; `remove(7)` is false.
  - `first_difference`: equal lists → `None`; other note or other id, same days → `None`; 5.0 against 4.0 in 2026 and 2027 → `Some(2026)`; an entry only in the other list in 2024 → `Some(2024)`.
- [ ] **Step 2: Store tests** in `crates/easy_harvest_store/src/pensum_history.rs`; then add `"extra_vacation"` to the fields `["initial", "changes"]` in `seen_of_person` (`merge.rs`).
  - A person with one entry is saved as `"extra_vacation": {"next_id": 1, "years": {"2027": [{"id": 0, "days": 5.0, "note": "gift"}]}}` and loads again; without one the key is missing. The fixture test stays green untouched.
  - Two sessions each add their first entry for 2027 (5.0 and 2.0): the file holds both, ids 0 and 1, `next_id` 2, total 7.0. Same for member 7.
  - One session deletes the only entry of 2027 while the other has added one there: the other's entry stays.
  - `a_changed_pensum_keeps_the_mark_another_session_cleared`: a third edit `|own| own.extra_vacation.add(2025, 5.0, "gift".into())`, same table.
- [ ] **Step 3: Tests of the entitlement** in `src/app/person/tests.rs` (today is 15 January 2025); then implement in `year_inputs` and `total_holiday_days`. Pass `carried + extra_days` as the last days argument of `effective_holiday_days` (rename that parameter `unreduced_days`); its formula does not change.
  - The user with 25 days, first work day 1 July 2025 and 5 extra days in 2024, 2025, 2026: totals 0.0, 17.602739726 (25 × 184 ÷ 365 + 5), 30.0.
  - A cut of -3 gives 22.0. The member's 5 days change the member's total (20 → 25) and not the user's.
- [ ] **Step 4: Tests of the carryover** in the new `src/app/carryover/tests/extra_vacation.rs`, with `all_days_taken` and `assert_days` of `vacation_days.rs` made `pub(super)`, for the user and the member; then implement. In `change_history` a changed list marks its first different year **if it is a past one**; `mark_superseded` marks the first year that differs from the job's basis; `Arrived::between` counts a changed list as changed.
  - Added in a past year, and removed again:

```rust
change(&mut app, who, |person| person.extra_vacation.add(2022, 5.0, "gift".into()));
assert_eq!(stored(&app, who).recalculate_from, Some(2022));
calculate(&mut app, who).await;
assert_days(&app, who, [0.0, 5.0, 5.0, 5.0], [25; 5]);   // carried into 2022 to 2025; checks the mark too
assert!((old_field(&app, who)[&2025].holiday_hours - 41.0).abs() < 1e-6);
change(&mut app, who, |person| assert!(person.extra_vacation.remove(0)));
calculate(&mut app, who).await;
assert_days(&app, who, [0.0; 4], [25; 5]);
```

  - With that entry and 27 days a year, **"Recalculate All"** gives `[2, 9, 11, 13]`, `[27; 5]`; the entry is still in the file.
  - A typed carryover of 0 days into 2023: the entry of 2022 gives `[0; 4]`; after `on_carryover_delete(who, 2023)` `[0, 5, 5, 5]`.
  - An entry in 2025 or 2026 sets no mark.
  - A job for the mark 2022 runs; another session saves 5 days for 2022 with the same mark; after the answer the job has run a second time and the result is `[0, 5, 5, 5]`, no mark.
  - **Into the following year:** first work day 1 January 2025, no bookings, 5 days in 2025 and 2 in 2026; the clock moves to 2 January 2026: 30.0 carried into 2026, entitlement of 2026 is 57.0.
- [ ] **Step 5: Test of the mix with v1.13.0** in the new `src/app/pensum/tests/extra_vacation.rs`, with `old_folder` and `started`: 5 days in 2025 for the user and the member. Then v1.13.0 saves: write `SETTINGS` and `TEAM` again as they were, the user's carryover into 2025 changed to `"holiday_hours": 0.0`. Start again on 20 January: `pensum_history.json` byte-identical, entitlement 2025 is 35.0 (25 + 5 carried + 5) and 28.0 (20 + 3 + 5), and `settings.json` has no word `extra`.
- [ ] **Step 6: Test of the caption**, then `entitlement_text` in place of the text in `entitlement_caption`; base = total - carried - extra. At 8.2 h a day, year 2027:
  - base 25, extra 5, carried 3: `25.00d base + 5.00d extra + 3.00d (24.60h) carried over from 2026 = 33.00 days  (270.60h)`
  - base 25, extra -3: `25.00d base - 3.00d extra = 22.00 days  (180.40h)`
  - no extra days: the two texts of today, unchanged.
- [ ] **Step 7:** `check.sh pre-rollout` green; commit `feat: extra vacation days count in the entitlement and are carried over`.

### Task 2: The user's list on the vacation page

**Interfaces — consumes:** Task 1. **Produces:**

```rust
// src/app/pensum/extra_vacation.rs
pub(crate) struct ExtraVacationForm { pub who: Person, pub year_input: String, pub days_input: String, pub note_input: String, pub error: Option<String> }
pub enum ExtraVacationMsg { Open(Person), Cancel, DaysChanged(String), NoteChanged(String), Save, Delete(Person, u64) }
pub enum ExtraVacationError { Days, TooMany, Note, Year, BeforeFirstWorkDay(i32) }   // Display = the spec's texts
struct ValidExtraVacation { year: i32, days: f64, note: String }
impl ExtraVacationForm { fn validate(&self, first_work_day: Option<Date>) -> Result<ValidExtraVacation, ExtraVacationError>; }
impl EasyHarvest {
    pub(crate) fn extra_vacation(&self, who: Person) -> Option<&ExtraVacationDays>;
    pub(crate) fn extra_vacation_form(&self, who: Person) -> Option<&ExtraVacationForm>;
}
Message::ExtraVacation(ExtraVacationMsg)
PensumEdit::ExtraVacation(ExtraVacationForm)   // closes where the pensum form closes: other page, log out, folder, viewing, removed member
// src/ui/extra_vacation_view.rs
pub(super) fn year_section(state: &EasyHarvest, year: i32) -> Element<'_, Message>;
```

`Open(Own)` takes the year of the vacation page, a member's form this year. `Save` works like `store_pensum_form`: `is_still_in_team_or_warn`, validate, `change_history` with `add`, "Save your work profile first." when the person has no entry; then `copy_pensum_to_old_fields`, `recompute_vacation_summary`, and for a past year `start_carryover_job`. `Delete` does the same through `change_history_or_warn`. While a member is viewed, `Open`, `Save` and `Delete` of `Person::Own` do nothing. "Previous" and "next year" set `pensum.edit` to `None`. `pensum_effect` returns `None` for the new variant, `close_pensum_edit_of` closes it.

- [ ] **Step 1: Test `validate`** (table): `5` → 5.0, ` 2,5 ` → 2.5, `-3` → -3.0, `2.08` → 2.08, `100` → 100.0; `Days` for empty, `x`, `0`, `NaN`, `inf`, `2.083`, `0.004`; `TooMany` for `100.5`, `-101`; `Note` for blanks; `Year` for `27`, `2101`, empty; first work day in 2024 and year 2023 → `BeforeFirstWorkDay(2023)`, year 2024 is fine. Every text compared with the spec. Then implement.
- [ ] **Step 2: Tests of the messages** in `src/app/pensum/tests/extra_vacation.rs` (`started(old_folder)`); then implement.
  - Vacation page on 2025, `5` and `ten years`: in the file under `own`, form closed, summary total 35.0 and `extra_days` 5.0, no job. `Delete` brings back 30.0.
  - Page on 2024 (carryover into 2025 known): `is_carryover_updating(Own)`.
  - `pensum_history.json` replaced by a folder: form open with an error that starts with `Save failed: `, list unchanged; a `Delete` leaves the entry and sets the banner. With each of the `WAYS` of `unusable.rs` (made `pub(super)`, with `folder`) the error is `Save failed: ` + `HISTORY_UNUSABLE`.
  - While the member is viewed nothing opens, saves or deletes. Next year, another page and log out close the form; log out leaves the file as it is.
- [ ] **Step 3: The section** `year_section` below `entries_list`: heading "Extra vacation days", button "+ Add days" / "Cancel", form with "Days (negative to take away)" and "Note", Enter saves; rows `+5.00 days`, note, "Delete"; empty: "No extra vacation days for this year." It shows `shown_person()`; without buttons and form while a member is viewed. `carryover_note` goes above the summary as on the overtime page. In `problem_notice` the text becomes "Changes and extra vacation days entered before are lost."
- [ ] **Step 4:** Look at the page in the running app at 520 px width: empty list, an entry with a long note, form with an error, a member viewed.
- [ ] **Step 5:** `check.sh pre-rollout` green; commit `feat: a list of extra vacation days on the vacation page`.

### Task 3: The list of team members, documents

**Interfaces — consumes:** Task 2. **Produces:** `ExtraVacationMsg::YearChanged(String)`; `pub(super) fn member_section(state: &EasyHarvest, id: i64) -> Element<'_, Message>`.

- [ ] **Step 1: Tests**; then implement.
  - Settings, member 9, year `2027`, `5`, `gift`: under `members.9` in the file; `team_settings.json` byte-identical; entitlement 2027 is 25.0 for the member and 25 for the user. Year `2024` starts the member's job, `2023` gives the text about the first work year (they started on 1 July 2024).
  - An entry of 2024 and one of 2027 both are in the card's list, newest year first, and both can be deleted.
  - In `removed.rs`: the form is open here, the member is removed there, `Save` here: `assert_gone`, banner `GONE`. Removing the member here removes the list; adding them again starts with an empty one.
  - In `other_computer.rs`: an entry added there is in the summary here after each of the `MOMENTS`; with a past year the job starts.
- [ ] **Step 2: The card part** `member_section` after the overtime adjustments: caption "Extra vacation days", rows with the year in front, form with "Year" preset to this year. In `settings_view.rs` the style that stands twice (`SURFACE`, radius 8, in `carryover_section` and `team_member_settings_card`) becomes one private function `surface_style`; that makes room for the new line. Lower the number in `file-size-budget.txt` to the exact count.
- [ ] **Step 3:** Look at the card in the running app at 520 px width.
- [ ] **Step 4: Documents.** Copy the spec to `docs/superpowers/specs/` and this plan (status `history`) to `docs/superpowers/plans/2026-12-23-extra-vacation.md`; both into `docs/README.md`; a row in `docs/roadmap.md`. ADR-0007: `## Amendment 1 (2026-12-23): extra vacation days` with the choice and the price from "Approaches". `building-blocks.md`: `extra_vacation` in the row `state`. `runtime.md`: the list as a reason for a job and in step 4. `README.md`: the list under Notes, the known limit, that v1.13.0 does not count the days, and that members' data is also in `pensum_history.json`. Run the docs check of `common.md`.
- [ ] **Step 5:** `check.sh pre-rollout` green, `scripts/quality-gate.sh` steps for docs and budgets green; commit `feat: extra vacation days of team members` and `docs: extra vacation days`.
