> **Status (2026-12-23):** history — implementation plan for the pensum history (done, not released yet)

# Pensum History Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A pensum change is entered with a date; balance, vacation, carryover, day target and booking use the pensum of the day they are about, and vacation on a half holiday is half a day.

**Architecture:** Core gets `Pensum` (dated percentages) and `WorkHours` (weekly hours × pensum), which replace the single `expected_hours_per_day` number everywhere. The history and the computed carryover live in the new store file `pensum_history.json`; the old fields keep a copy for older versions. One background job per person replaces the two hand-copied carryover chains.

**Tech Stack:** Rust 2024, iced 0.14, serde, `easy_harvest_core::time`. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-22-pensum-history-design.md`

**Branch:** `fix/pre-rollout`. Local only: nothing is pushed or tagged. Execution: native, with one fresh review of the whole at the end.

## Changes to the spec made while planning

1. `changes` is a map from date to `{ "percentage": … }`, not a list: sorted and unique by construction, and the field-wise merge of two computers works without a new identity rule.
2. **Adopted carryover is not recomputed on its own.** The spec recomputes last year at each start. For someone who changed the old field in the past, that would re-rate last year with today's pensum and move the balance although nobody changed anything (an anti-goal). Values taken over from the old files carry `adopted: true` and are only replaced by an explicit recalculation.
3. A history that cannot be used needs a way out: the Pensum section then shows the reason with "Try again" and "Start a new history".
4. The statistics page no longer stores a carryover: with a first work day the job fills every year anyway, without one nothing was stored.

## Global Constraints

- Pensum 1 to 100 %; no 0 %, no unpaid leave. Label "Pensum" everywhere. UI texts are English, dates `DD.MM.YYYY`.
- v1.12.0 and v1.13.0 may save `settings.json` and `team_settings.json` in between; they drop unknown fields and must keep working with today's pensum.
- With no change in the history and the same carryover, every balance equals v1.13.0 bit for bit.
- Core has no I/O and no clock. No `unwrap`/`expect`/`panic!` outside tests, no `#[allow]`, no new `#[expect]`.
- `file-size-budget.txt` and `expect-budget.txt` only go down; new files stay under 800 lines.
- Existing persisted fixtures stay byte-identical.
- After each task: `review/check.sh pre-rollout` green (clippy Linux and Windows, all tests), then commit.

## Review Focus

- The user enters today's change a month late, after vacation was booked and last year was calculated → old days keep their target, the job recalculates, bookings are offered for correction. (Tasks 5, 8)
- Two computers share the folder and both add a change → both changes are kept. (Task 3)
- The history file has not been synced yet at start → no balance, no carryover written, and "Try again" picks it up. (Task 4)
- Midnight brings a planned change into force while the app runs in the tray → the day target and the old field follow. (Task 4)
- The user saves a second change while the job for the first still runs → the older answer is dropped. (Task 5)

## Files

| File | Responsibility |
|---|---|
| `crates/easy_harvest_core/src/pensum.rs` (new) | `Percentage`, `Pensum`, `WorkHours`: pure |
| `crates/easy_harvest_core/src/state/pensum_history.rs` (new) | the persisted form: `PensumHistory`, `PersonPensum`, `ComputedCarryover` |
| `crates/easy_harvest_store/src/pensum_history.rs` (new) | `Stored` for it |
| `src/app/person.rs` (new) | `Person { Own, Member(i64) }` and what a calculation needs of one |
| `src/app/pensum.rs` (new) + `pensum/tests.rs` | loading, adoption, old-field copy, form, messages |
| `src/app/carryover.rs` | the one carryover job, own and member |
| `src/app/pensum_follow_up.rs` (new) | bookings, adjustments and typed carryovers to look at after a change |
| `src/ui/pensum_view.rs` (new) | list, form, notices |

---

### Task 1: `Pensum` and `WorkHours` in core

**Files:** create `crates/easy_harvest_core/src/pensum.rs`; modify `lib.rs`.

**Interfaces — produces:**

```rust
pub struct Percentage(f64);                 // serde as a number; Deserialize fails outside 0 < p <= 1
impl Percentage { pub const FULL: Self; pub fn new(share: f64) -> Option<Self>; pub fn share(self) -> f64; }
pub struct PensumChange { pub percentage: Percentage }
pub struct Pensum { pub initial: Percentage, pub changes: BTreeMap<Date, PensumChange> }
impl Pensum { pub fn constant(p: Percentage) -> Self; pub fn at(&self, date: Date) -> Percentage;
              pub fn first_difference(&self, other: &Self) -> Option<Difference>; }
pub enum Difference { FromStart, From(Date) }
pub struct WorkHours { pub weekly: f64, pub pensum: Pensum }
impl WorkHours {
    pub fn daily_hours(&self, date: Date) -> f64;                                   // weekly * share / 5.0
    pub fn target(&self, date: Date, holidays: &[PublicHoliday]) -> f64;            // 0 on weekends
    pub fn expected(&self, from: Date, to: Date, holidays: &[PublicHoliday]) -> f64; // never below 0
    pub fn days(&self, hours: f64, date: Date) -> f64;                              // 0 when daily_hours is 0
    pub fn vacation_hours(&self, date: Date, full_day: bool, holidays: &[PublicHoliday]) -> f64;
}
```

`expected` sums `working days × daily_hours` per part between two changes, then subtracts the holiday credits; with one part the arithmetic is exactly today's `period_stats`.

- [ ] Tests in the module: `at` before, on and after a change; July 2026 at 41 h with 80 % from the 1st and 60 % from the 15th expects 129.56; 100 % → 80 % on 1 July 2026: `expected` of the year equals the two halves computed alone; a full holiday on the first day of a change is credited with the new hours; `vacation_hours` on 24.12. is 4.1 for full and half day, on 23.12. 8.2 and 4.1; weekend target 0; `Percentage` refuses 0, 1.01, NaN also from JSON; `first_difference` for an edited start, an added, an edited and a removed change, and `None` for equal ones.
- [ ] Run, see them fail to compile; implement; run green; commit `feat(core): a pensum with dated changes and the hours it gives`.

### Task 2: calculate with `WorkHours`

**Files:** modify core `stats.rs`, `holidays.rs`, `state/settings.rs`, `state/team.rs`; app `tasks.rs`, `stats.rs`, `vacation.rs`, `settings.rs`, `team.rs`, `carryover.rs`; `ui/{settings_view,vacation_view}.rs`; `tests/harvest_api.rs`; create `src/app/person.rs`.

**Interfaces — produces:**

```rust
// core: the f64 parameter `expected_hours_per_day` becomes `hours: &WorkHours`
period_stats(entries, from, to, hours, holidays, as_of); month_summaries(…, hours, …);
holiday_stats(entries, year, task_ids, total_days, hours)        // each entry ÷ daily_hours of its date
YearBalanceInput { hours: &'a WorkHours, … }
effective_holiday_days(per_year, first_work_day, carried_days: f64, year)
// app
pub enum Person { Own, Member(i64) }
pub(super) struct YearInputs { user_id: Option<i64>, hours: WorkHours, carried: Carried, holiday_task_ids: Vec<i64>,
                               total_holiday_days: f64, first_work_day: Option<Date>, adjustments: f64 }
pub(super) struct Carried { vacation_days: f64, overtime_hours: f64 }
impl EasyHarvest { fn shown_person(&self) -> Person; fn work_hours(&self, who: Person) -> WorkHours; fn year_inputs(&self, who: Person, year: i32) -> Option<YearInputs>; }
```

`Settings::expected_hours_per_day` and `TeamMember::expected_hours_per_day` go; `work_hours` gives a constant pensum for now. The four copies of the seven-value tuple in `tasks.rs` become `year_inputs`.

- [ ] Change the existing tests to the new signatures without touching one expected number. Add: vacation booked before and after a change counts one day each (8.2 h in June, 6.56 h in July); the twelve months add up to the year with a change in mid-month; the day view target of a viewed member uses the member's pensum.
- [ ] Differential check outside the repository (`review/diff-v113/`): the v1.13.0 core crate and this one, 20 000 random years (entries, first work day, weekly hours, percentage, carryover); every field of `YearBalance`, `HolidayStats` and `MonthSummary` has the same bits.
- [ ] Green; lower the budgets; commit `refactor: balances and vacation are calculated from work hours per date`.

### Task 3: the file

**Files:** create core `state/pensum_history.rs`, store `pensum_history.rs`; modify store `merge.rs`, `migrate.rs` (`FILES`), `lib.rs`, `tests/persisted_format.rs`; core `state/settings.rs` (`pensum_history_since: Option<Date>`, left out while `None`).

**Interfaces — produces:**

```rust
pub struct PensumHistory { pub own: Option<PersonPensum>, pub members: BTreeMap<i64, PersonPensum> }
pub struct PersonPensum { #[serde(flatten)] pub pensum: Pensum, pub mirrored: Percentage,
                          pub carryover: BTreeMap<i32, ComputedCarryover>, pub recalculate_from: Option<i32> }
pub struct ComputedCarryover { pub vacation_days: f64, pub overtime_hours: f64, pub adopted: bool }
pub fn load(data_dir: &Path) -> (Tracked<PensumHistory>, HistoryFile);   // enum HistoryFile { Found, Missing, Unusable(LoadProblem) }
```

- [ ] Tests: a fixture round-trips byte-identical; two sessions that each add a change keep both; two sessions that computed the same year keep one whole result (new rule in `merge_fields` beside `is_user_defined`: an object with `vacation_days` is replaced as one); a percentage of 0 or 1.5 makes the file corrupt; the file is copied with the data folder and makes a folder count as holding data; settings without the marker serialise as before.
- [ ] Implement; green; commit `feat(store): pensum_history.json`.

### Task 4: load, adopt, keep the old field

**Files:** create `src/app/pensum.rs`; modify `app.rs`, `startup.rs`, `stores.rs`, `midnight.rs`, `team.rs` (add and remove a member), `carryover.rs` (`recheck_zero_carryovers` also clears the computed copy).

**Interfaces — produces:**

```rust
pub struct PensumState { pub(super) history: Tracked<PensumHistory>, pub(super) unusable: Option<String>, pub form: Option<PensumForm>, … }
impl EasyHarvest {
    fn person_pensum(&self, who: Person) -> Option<&PersonPensum>;
    fn has_usable_history(&self) -> bool;
    fn adopt_pensums(&mut self);          // entries for everyone who has none; at load and when a member is added
    fn copy_pensum_to_old_fields(&mut self); // today's pensum and the carryover in hours; at load, on save, at midnight
    fn save_pensum(&mut self) -> bool;
    fn pensum_changed_outside(&self, who: Person) -> Option<Percentage>;
}
```

- Unusable: the file is corrupt or unreadable, or missing while `pensum_history_since` is set. Then `year_inputs` is `None` (no balance, no vacation summary, no booking, no carryover written), nothing is saved to it, and the day view and holiday list use the old field. Banner: "Your pensum history could not be read, so no balance is shown. See Settings → Pensum." In the section: "Try again" loads again; "Start a new history" adopts the old field.
- Adoption only from files that were read. `vacation_days` = hours ÷ daily hours (or the legacy days), `adopted: true`; typed entries are not adopted. A percentage outside the range counts as 100 %. The wizard sets `own` when there is none.
- Carryover of a year: the typed entry of the old file (hours ÷ daily hours on 1 January), else the computed one, else zero.
- Changed outside: the old field differs by more than 1e-6 from `mirrored`, from today's pensum and from the one before the latest change. Then the old field is left alone and the notice shows until "Ignore" or until a change gives that pensum today.

- [ ] Tests: first start adopts own and members and leaves `settings.json` values as they were; a v1.13.0 save in between (marker and nothing else dropped) keeps the history; changed outside is noticed, ignored, and settled by a matching change; missing with marker, corrupt, unreadable: no balance, file untouched, no carryover saved, "Try again" after the file arrives shows the balance; "Start a new history"; data folder change loads the other history; midnight into a planned change moves `work_percentage` and the day target; removing a member removes the entry, adding it again starts fresh.
- [ ] Green; commit `feat: the pensum history is loaded and older versions keep working beside it`.

### Task 5: one carryover job

**Files:** modify `src/app/carryover.rs`, `tasks.rs`, `settings.rs`, `team.rs`, `stats.rs`, `update.rs`; core `stats.rs` (`first_missing_carryover_year` goes).

**Interfaces — produces:**

```rust
fn years_to_compute(person: &PersonPensum, typed: &BTreeSet<i32>, first_work_day: Option<Date>, current_year: i32) -> Vec<i32>;
fn start_carryover_job(&mut self, who: Person) -> Task<Message>;   // raises the person's number
Message::CarryoverComputed(Person, u64, Result<BTreeMap<i32, ComputedCarryover>, String>)
```

A year Y is computed when the carryover into Y+1 is not typed and: it is missing and a first work day ≤ Y is set; or `recalculate_from` ≤ Y (from the first work day, or without one only where the carryover into Y+1 is known); or Y is last year and its value is not `adopted`. The job reads the years in order in one task, starts each with the typed, just computed or known carryover, and returns all or an error. The answer replaces all years at once, clears the mark, writes the copies, and refreshes statistics, vacation summary and the member card. An answer with an old number is dropped. After an error the mark stays, the warning of today shows, the next start tries again. "Recalculate All", a changed first work day and changed weekly hours set the mark to the earliest year (weekly hours: also for members, as today).

- [ ] Tests on `years_to_compute`: fresh with first work day; adopted last year is left alone; computed last year is taken again; mark in mid-chain; mark without first work day; a typed year in the chain; mark in the current year gives none. Tests with the stub: 100 % → 80 % on 1 July of last year gives the balance 0, not 200 h; 10 carried days stay 10 after a change on 1 January; failure in the second of three years changes nothing and the mark survives a restart; an answer from before a second change is dropped; member and own give the same numbers for the same data.
- [ ] Port the existing carryover tests; green; commit `feat: carryover is calculated in one job and again after a pensum change`.

### Task 6: vacation on a half holiday

**Files:** modify `src/app/tasks.rs` (`build_vacation_entries` moves to `vacation_booking.rs`), `vacation.rs`, `vacation_booking.rs`.

**Interfaces:** `build_vacation_entries(from, to, year, hours: &WorkHours, full_day: bool, project_id, task_id)`: hours per entry from `vacation_hours`; days whose `target` is 0 are left out. `VacationBooking.full_day_hours` becomes `day_limits: BTreeMap<String, f64>` from `target`.

- [ ] Tests: 23 to 28 December 2026 books 8.2 on the 23rd and 4.1 on the 24th, nothing on the 25th (holiday) to the 27th, 8.2 on the 28th; a half day on the 24th is 4.1; a range across a pensum change books each day with its hours; on the 24th with 4.1 h booked already the double warning comes; the balance of a fully booked 24 December is 0.
- [ ] Green; commit `feat: vacation on a half holiday books half a day`.

### Task 7: list and form

**Files:** create `src/ui/pensum_view.rs`; modify `src/app/pensum.rs`, `settings.rs`, `team.rs`, `ui/settings_view.rs`, `ui/vacation_view.rs`.

**Interfaces — produces:**

```rust
pub enum PensumMsg { AddOpen(Person), EditOpen(Person, Row), DateChanged(String), PercentageChanged(String), Save, Cancel,
                     Delete(Person, Date), IgnoreOutside(Person), TryAgain, StartNew }
pub enum Row { Start, From(Date) }
pub enum PensumFormError { Date, Year, BeforeFirstWorkDay, Exists, Percentage }   // Display is the text shown
pub fn pensum_section(state: &EasyHarvest, who: Person) -> Element<'_, Message>;
```

Texts and rules as in the spec's Screen part: proposed date the first of next month; the row in force marked "now", a later one "planned", one before the first work day "inactive"; the sentence "From 1 July 2026 you work 6.6 h per day. Earlier days stay at 100 %."; the warning when editing the start; "Changing the weekly hours changes all past days too. Another number of vacation days counts from this year on; Recalculate All applies it to past years." under the profile form; the member card says "Your entries here do not change this person's own app." Saving sets `recalculate_from`, saves history before the old field, and starts the job. A failed save changes nothing and keeps the form open. Profile form and member card lose their percentage field; the wizard shows the pensum read-only when a history exists.

- [ ] Tests: each form error with its text; add, edit (also moving the date), delete with the resulting history and mark; a failed save keeps form and history; saving the profile form leaves the pensum alone; the wizard sets the start only without a history; nothing can be changed while viewing a member as the lead's own profile.
- [ ] Look at the screens once in the running app (`run` skill) at the default window size, own profile and member card.
- [ ] Green; commit `feat: pensum changes in the settings and on the team member card`.

### Task 8: what to look at after a change

**Files:** create `src/app/pensum_follow_up.rs`; modify core `pensum.rs`, `ui/pensum_view.rs`.

**Interfaces — produces:**

```rust
// core
pub struct StaleBooking { pub entry_id: i64, pub date: Date, pub booked: f64, pub correct: f64, pub is_locked: bool }
pub fn stale_bookings(entries: &[TimeEntry], task_ids: &[i64], before: &WorkHours, after: &WorkHours) -> Vec<StaleBooking>;
```

A booking is stale when it matches a full or a half day of the old hours within 0.02 and the new hours of its date differ. After a save the app reads the entries from the first changed day to 31 December of next year and shows: the bookings grouped by run of days ("03.08.2026 to 07.08.2026: 8.2 h per day, now 6.6 h"), locked ones as "locked in Harvest", manual adjustments and typed carryovers in the affected years. "Correct these bookings" sends only `hours`, one after the other; after an error it reads again and shows what is left. For a member the list has no button.

- [ ] Tests: full, half and half-holiday bookings; an entry of 3 h stays; a booking already at the new hours stays; locked is listed and not sent; the correction sends exactly the open ones; an error in the second of three leaves two in the list; the answer of an older change is dropped; adjustments and typed carryovers are named with their year.
- [ ] Green; commit `feat: after a pensum change the app names bookings that no longer fit`.

### Task 9: documents and whole check

**Files:** `docs/architecture/{building-blocks,runtime}.md`, `README.md`, the spec (the four changes above), its status.

- [ ] Update; run every step of `scripts/quality-gate.sh`; rerun the differential check of Task 2; commit `docs: pensum history`.
- [ ] One fresh reviewer for the whole (base: the commit of this plan), fix what it finds, run everything again.
