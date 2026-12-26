> **Status (2026-12-26):** current — draft, waits for the owner's approval of the spec and of this plan

# Carryover from Facts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The shared files hold only what people entered, and every computer calculates what a year starts with itself.

**Architecture:** `easy_harvest_core` gets the facts of a person (`Employment`), the bookings of a year without details (`BookedHours`) and one function, `year_starts`. The app keeps the bookings of past years in memory and calculates while drawing. `employment.json` takes the place of `pensum_history.json`; one module copies to and compares with the fields v1.13.0 reads.

**Tech Stack:** Rust 2024, iced 0.14, serde, tokio, reqwest. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-26-carryover-from-facts-design.md`

**Order:** The calculation is built first beside the old one (1 to 4), then the pages and the last page of the setup switch to it and the stored results go (5), then the facts move to their new file (6). After each task all tests are green. Nothing goes to `main` before task 7 is done.

## Global Constraints

- No new function for users. Texts exactly as in the spec.
- `settings.json`, `team_settings.json` and `overtime_adjustments.json` get no new field except `employment_since` in place of the unreleased `pensum_history_since`. The fixtures of released versions stay byte-identical, and v1.13.0 can read every file.
- Nothing in one file depends on what was saved in another. No rollback, no mark, no note about how a result came to be.
- "Not loaded" is `None` or a missing key, never 0 and never an empty year.
- `easy_harvest_core`: no I/O, no clock, no app state. Limits are named constants.
- No `unwrap`/`expect`/`panic!`/indexing outside tests, no `#[allow]`. New files under 800 lines, functions under 150. The numbers in `structure-budget.txt` and `file-size-budget.txt` only go down.
- Tests first, and seen to fail for the named reason. A test that goes is named in the commit with the rule of the spec that makes it unnecessary; a test whose behaviour stays keeps its expected figures. Comparisons of bits become comparisons within 1e-9, because hours are summed by day now.
- While working only the tests concerned. The whole check of CI runs once per task before its commit. Commit locally, never push.
- Invented data is from Portal 2. Documents name no company and no person.

## Review Focus

- The computer wakes up on a new day without a network → the bookings of yesterday go on counting, the banner says why. (Task 4)
- Midnight of 31 December with the app open → last year is loaded and carried, without a restart. (Task 4)
- A member is removed while their years are on the way → the answer is dropped, no entry and no message. (Task 4)
- A sync program locks `employment.json` during a save → the form says "not saved" and the figures stay those of the file. (Task 6)
- A start day in 1990, or more than 100 pages → a plain error for this person, the others are shown. (Task 4)

## Files

| File | Task | Holds |
|---|---|---|
| `crates/easy_harvest_core/src/booked.rs` (new) | 1 | `BookedHours` |
| `crates/easy_harvest_core/src/stats.rs`, `stats/overview.rs` | 1 | balance and vacation from `BookedHours` |
| `crates/easy_harvest_core/src/state/employment.rs` (new), `state/employment/import.rs` (new) | 2 | facts of a person and their changes, import from the old fields |
| `crates/easy_harvest_core/src/carryover.rs` (new) | 3 | `year_starts` |
| `src/app/past_years.rs` (new) | 4 | loading and keeping past bookings |
| `src/app/{person,stats,vacation,team,empty_years,late_booking}.rs`, `src/ui/{stats_view,vacation_view,team_view,carryover_view,member_card_view}.rs` | 5 | figures calculated when drawn |
| `src/app/carryover.rs`, `src/app/carryover/new_day.rs`, `src/app/pensum/due.rs` | 5 | gone |
| `crates/easy_harvest_store/src/employment.rs` (new, for `pensum_history.rs`), `merge.rs`, `files.rs`, `migrate.rs`, `leftovers.rs`, `rights.rs` | 6 | the file |
| `src/app/old_versions.rs` (new, for `pensum/{old_fields,adopt,take_back}.rs`), `src/app/pensum/*`, `carryover_form.rs`, `profile.rs`, `adjustments.rs` | 6 | copy and questions; forms write facts |
| `src/app/setup/{preview,look}.rs` | 5 | the last page calculates with the draft |
| `src/app/setup/{question,finish,folder}.rs` | 6 | saving the draft |
| `docs/decisions/0008-shared-files-hold-facts.md` (new), `docs/usage.md`, `docs/architecture/*.md` | 7 | documents |

---

### Task 1: Bookings by day and task

Model: mid tier, a change of types with the same results. Review: mid tier.

**Interfaces, produces:**

```rust
// easy_harvest_core::booked
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BookedHours { days: BTreeMap<Date, BTreeMap<i64, f64>> }
impl BookedHours {
    pub fn of(entries: &[TimeEntry]) -> Self;                          // an id that comes twice counts once
    pub fn by_year(entries: &[TimeEntry], years: RangeInclusive<i32>) -> BTreeMap<i32, Self>; // a key for each year, also an empty one
    pub fn total(&self, from: Date, to: Date) -> f64;
    pub fn on_tasks(&self, tasks: &[i64], from: Date, to: Date) -> f64;
    pub fn days_with_entries(&self, from: Date, to: Date) -> u32;
}
// stats: `entries: &[TimeEntry]` becomes `booked: &BookedHours` in period_stats, holiday_stats, YearBalanceInput, balance_until, year_overview
```

- [ ] **Step 0:** The test helpers `entry` (`stats.rs`) and `worked` (`carryover/tests.rs`) give each entry an id of its own; all tests stay green.
- [ ] **Step 1: Tests in `booked.rs`.**

```rust
#[test] fn an_entry_that_comes_twice_counts_once()      // ids 1, 1, 2 with 8.0, 8.0, 4.0 h on 2025-03-03: total 12.0
#[test] fn each_year_asked_for_is_there_also_an_empty_one() // entries of 2024 only, 2023..=2025: keys [2023, 2024, 2025], 2023 == BookedHours::default()
#[test] fn a_day_with_zero_hours_is_a_day_with_entries() // one entry of 0.0 h: days_with_entries 1, total 0.0
#[test] fn a_range_that_ends_before_it_begins_has_no_hours() // 2024-06-01 to 2023-12-31: total 0.0, no panic (a start day after the year, today before it)
#[test] fn an_entry_without_a_valid_date_is_left_out()   // "2025-13-40": total 0.0, as period_stats does today
```

- [ ] **Step 2:** `cargo test -p easy_harvest_core booked` fails: no module `booked`.
- [ ] **Step 3:** Implement `BookedHours`; change the functions of `stats`. `entries_until` goes: `balance_until` passes the last day as `to`.
- [ ] **Step 4:** Callers in `src/app/tasks.rs` and `setup/preview.rs` pass `BookedHours::of(&entries)`. The tests of `stats` keep every figure; `cargo test -p easy_harvest_core` and the tests of `app::stats`, `app::team`, `app::setup` are green.
- [ ] **Step 5:** Commit `refactor(core): balance and vacation are calculated from hours by day and task`.

### Task 2: The facts of a person

Model: strongest tier, the format is frozen by the release. Review: strongest tier.

**Interfaces, produces:**

```rust
// easy_harvest_core::state::employment
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Employments { version: Version1, pub own: Option<Employment>, pub members: BTreeMap<i64, Employment> }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Employment {
    pub first_work_day: Option<Date>, pub pensum: Pensum, pub vacation_days_per_year: DaysPerYear,
    pub extra_vacation: ExtraVacationDays, pub figures: BTreeMap<i32, Figure>, pub written: Written,
}
pub struct DaysPerYear { initial: u32, changes: BTreeMap<i32, u32> }      // constant(days), of_year(year), enter(year, days, first_year)
pub struct Figure { pub origin: FigureOrigin, pub vacation: CarriedVacation, pub overtime_hours: f64 } // serde through a private struct with two optional keys
pub enum FigureOrigin { Typed, Imported }                                  // "typed", "imported"
pub enum CarriedVacation { Days(f64), Hours(f64) }                         // keys "vacation_days", "holiday_hours"
pub struct Written { pub percentage: Vec<Percentage>, pub first_work_day: Vec<Date>, pub vacation_days_per_year: Vec<u32>, pub typed: BTreeMap<i32, Vec<OldTyped>> } // add(..): each value once
impl Employment {
    /// Applies `edit` and removes the imported figures it makes wrong. The only way a fact is changed.
    pub fn edited(&self, this_year: i32, weekly_hours: f64, edit: impl FnOnce(&mut Self)) -> Self;
    pub fn recalculate_all(&self, this_year: i32) -> Self;
    pub fn imported(old: &OldPerson<'_>) -> Self;                          // import.rs; OldPerson borrows the fields of Settings or TeamMember and the full-time week
}
```

`Version1` serialises as `1` and refuses any other number while parsing. The store turns that into its text for a file of a newer version.

- [ ] **Step 1: Format tests.** `the_file_of_version_1_reads_and_writes_the_same` with the JSON of the spec, `version_2_is_refused` (`serde_json::from_str` is `Err`), `a_figure_has_days_or_hours` (both keys or none: `Err`), `no_own_entry_leaves_no_key` (no `"own"` in the text).
- [ ] **Step 2: Tests, when an imported figure goes.** Person with start day 2022-01-01, imported figures into 2023, 2024, 2025, 2026, this year 2026. A table with one row per change; the last column is what is left:

```rust
let table = [
    ("nothing",                         same,                              vec![2023, 2024, 2025, 2026]),
    ("pensum from 2024-07-01",          pensum_from(2024, 7, 1),           vec![2023, 2024]),
    ("pensum from 2020-01-01, replaced before the start", before_start,    vec![2023, 2024, 2025, 2026]),
    ("extra days in 2023",              extra_days(2023),                  vec![2023]),
    ("typed into 2024",                 typed_into(2024),                  vec![2023, 2024]),       // 2024 is the typed one
    ("typed into 2026, pensum 2023",    typed_2026_pensum_2023,            vec![2023, 2026]),       // up to the next typed one
    ("figure of 2023 deleted",          deleted(2023),                     vec![]),
    ("another start day 2023-06-01",    start(2023, 6, 1),                 vec![]),
    ("27 days from this year on",       days_from(2026, 27),               vec![2023, 2024, 2025, 2026]),
];
```

  `without_a_start_day_only_the_delete_button_removes_a_figure`: the same table without a start day leaves all four except the deleted one; only the row that enters a start day gives `[]`. `recalculate_all` changes nothing. `hours_that_mean_the_same_days_remove_nothing`: `Hours(82.0)` into 2024 replaced by `Days(10.0)` at 41 h and 100 %, all others stay. `recalculate_all_leaves_typed_figures_and_that_of_the_first_year`, and gives `vacation_days_per_year == constant(of_year(2026))`. `a_first_start_day_on_1_january_keeps_what_was_carried_as_typed`: no start day, imported 35 h into 2026, start day 2026-01-01 entered: figure into 2026 is `Typed`, 35 h.
- [ ] **Step 3: Tests, import.** `computed_entries_become_days_and_typed_ones_keep_their_hours`: 41 h week, 80 %, computed 65.6 h into 2025 → `Imported`, `Days(10.0)`; typed 82 h into 2026 → `Typed`, `Hours(82.0)`; days within 1e-9. `zeros_are_left_out_when_a_start_day_is_known`, `zeros_stay_out_of_the_first_year`, `a_percentage_out_of_range_is_100`.
- [ ] **Step 4: Test, days per year.** `another_number_counts_from_this_year_on`: 25, `enter(2026, 27, first_year: 2022)` → 2025: 25, 2026: 27. In the first year (`enter(2026, 25, first_year: 2026)` on 30) → `constant(25)`.
- [ ] **Step 5:** `cargo test -p easy_harvest_core employment` fails, implement, green. `edited` compares per year from the first one on `pensum.of_year`, `extra_vacation.total`, `vacation_days_per_year.of_year` and the figure into the year, its vacation in days.
- [ ] **Step 6:** Commit `feat(core): the facts of a person in one type`.

### Task 3: What each year starts with

Model: strongest tier, every balance depends on it. Review: strongest tier.

**Interfaces, consumes:** tasks 1 and 2. **Produces:** `Facts`, `YearStart`, `YearStarts`, `Origin`, `year_starts` with the signatures of the spec, and

```rust
impl Facts<'_> {
    pub fn needed_years(&self, this_year: i32) -> Option<RangeInclusive<i32>>;   // first year to last year; None without a start day
    pub fn year(&self, year: i32, start: YearStart) -> YearFacts;               // entitlement, hours, corrections, extra days
}
pub fn empty_years(facts: &Facts<'_>, booked: &BTreeMap<i32, BookedHours>, this_year: i32) -> Option<RangeInclusive<i32>>;
```

- [ ] **Step 1: Tests as a table.** 40 h week, 25 days, `booked` is `expected + n` hours for each year, vacation task 7. `starts(…)` gives `(days, hours, origin)` per year.

```rust
#[test] fn each_year_starts_with_what_is_left_of_the_one_before()  // +10, +5, 20 and 25 days taken, from 2023: 2024 (5, 10), 2025 (5, 15)
#[test] fn a_figure_takes_the_place_of_the_result()               // typed (3, 12.5) into 2025 of 2023..=2026: 2025 (3, 12.5, Typed), 2026 follows from it
#[test] fn a_year_that_is_not_loaded_ends_the_chain_until_the_next_figure() // 2024 missing, imported into 2026: into(2025) None, into(2026) Imported
#[test] fn without_a_start_day_only_figures_count()               // typed 10 h into 2025, 2025 ends at -40: into(2026) is Some(0, 0, Nothing), also with nothing loaded
#[test] fn years_before_the_first_and_after_this_one_start_with_0()   // Some, never None
#[test] fn a_figure_before_the_first_year_counts_nowhere()
#[test] fn hours_typed_in_v1_13_0_follow_the_pensum_of_1_january() // Hours(82.0) at 41 h: constant 80 % 12.5 days, corrected to 100 % until June 10.0 days
#[test] fn a_past_year_keeps_its_number_of_vacation_days()         // 25, from 2026 on 27: 2026 starts with 25 - taken
```

- [ ] **Step 2: Test against v1.13.0.** `without_a_change_every_balance_is_that_of_v1_13_0`: the formula of v1.13.0 (`overtime = start + booked − expected at one percentage + corrections`, `holiday_hours ÷ hours per day`) written out in the test, for 100, 80 and 50 %, start in mid-year, three years; equal within 1e-9.
- [ ] **Step 3: Tests, empty years.** The cases of `src/app/empty_years/tests.rs` that hold without stored results, among them a part-time year booked in full (none) and a first year with 4 % (that year).
- [ ] **Step 4:** Red, implement, green.
- [ ] **Step 5: Measure.** An ignored test `twenty_members_with_ten_years` in a release build prints the time of 20 calls of `year_starts` with ten years of 250 days and three tasks. Up to 5 ms nothing more is built. Above, task 5 keeps the result in the app and forgets it at the start of each `update`. The number goes into the commit message.
- [ ] **Step 6:** Commit `feat(core): one function says what each year starts with`.

### Task 4: Past years are loaded and kept in memory

Model: strongest tier, requests and answers in any order. Review: strongest tier.

**Interfaces, consumes:** `Facts::needed_years`, `BookedHours::by_year`. For this task the facts come from `fn employment_of(&self, who: Person) -> Option<Employment>`, a temporary view of `pensum_history.json` and the old fields that task 6 replaces, with its way back `store_employment`.
**Produces:**

```rust
// src/app/past_years.rs
pub(crate) struct PastYears { /* per person: years, running request, failure with the time of the next try */ }
pub(crate) enum YearsState { Known, Loading, Failed }
impl EasyHarvest {
    pub(super) fn load_missing_years(&mut self) -> Task<Message>;          // the one condition; task 5 calls it at the end of each update
    pub(super) fn read_past_years_again(&mut self, who: Person) -> Task<Message>;
    pub(crate) fn booked(&self, who: Person) -> &BTreeMap<i32, BookedHours>;
    pub(crate) fn years_state(&self, who: Person, year: i32) -> YearsState; // Known when year_starts gives a start into `year`
    pub(crate) fn years_progress(&self) -> Option<(usize, usize)>;         // loaded and wanted members
}
const FIRST_WAIT: Duration = Duration::from_secs(5 * 60);  const NEXT_WAIT: Duration = Duration::from_secs(60 * 60);
```

- [ ] **Step 1: Tests in `src/app/past_years/tests.rs`** with the stub server. They call `load_missing_years` themselves, because the old jobs still run; the asserted value is the list of requests `(user, from, to)`.

```rust
async fn past_years_are_one_request_per_person()      // start 2022-03-01, today 2026-12-26: [(own, "2022-01-01", "2025-12-31")]
async fn nothing_is_asked_without_a_start_day()        // []
async fn an_earlier_start_day_from_the_other_computer_loads_the_years_before() // second request from "2020-01-01"
async fn members_are_read_one_after_the_other_and_counted() // never two at once; years_progress (1, 3) after the first answer
async fn an_own_booking_of_a_past_year_reads_them_again()   // and the answer that was on its way is dropped
async fn after_an_error_the_next_try_waits()           // 4 min: none, 5 min: one, 64 min: none, 65 min: one
async fn a_new_day_without_a_network_keeps_the_bookings_of_yesterday() // years_state Known, one banner line, next try after 5 min
async fn a_late_booking_whose_answer_fails_is_read_later()  // still due after the error
async fn at_new_year_last_year_is_loaded_without_a_restart()  // tick 2027-01-01: request to "2026-12-31", also when the overtime page had loaded 2026 before
async fn the_answer_for_a_removed_member_is_dropped()  // no key, no banner
async fn too_many_pages_fail_for_this_person_only()    // own Failed, member Known
```

- [ ] **Step 2:** Red, implement, green. The page requests of the overtime page and the team cards put their `BookedHours` into the same store.
- [ ] **Step 3:** Commit `feat(app): the bookings of past years are read once per person and kept in memory`.

### Task 5: Pages and setup calculate, stored results go

Model: strongest tier, most code goes here. Review: strongest tier, with the list of removed tests.

Flow: See the balance (trace: `the_overtime_page_starts_with_what_the_years_before_left`; query-count: `past_years_are_one_request_per_person`)
Flow: See the vacation left (trace: `the_vacation_page_counts_the_days_of_the_years_before`; query-count: `past_years_are_one_request_per_person`)
Flow: See the team (trace: `a_card_shows_loading_until_the_years_of_the_member_are_there`; query-count: `members_are_read_one_after_the_other_and_counted`)
Flow: Check before saving (trace: `the_last_page_shows_what_the_pages_show_after_saving`; query-count: `other_numbers_need_no_new_request`)

**Interfaces, produces:**

```rust
fn draft_facts(&self) -> Result<Employment, ProfileError>;                            // setup: the present entry or an imported one, changed by `edited`
pub(crate) fn year_starts_of(&self, who: Person) -> Option<YearStarts>; // None while the facts cannot be used
pub(crate) fn overtime(&self) -> Load<YearOverview>;                                  // was Load<&YearOverview>
pub(crate) fn vacation_summary(&self) -> Load<VacationSummary>;                       // was a stored field
pub(crate) fn member_figures(&self, id: i64) -> Load<MemberFigures>;
```

- [ ] **Step 0:** `load_missing_years` is called at the end of `update`. The stubs answer a range of years, and logs of requests are compared with one request for the past years.
- [ ] **Step 1: Tests.** The first three traces above; each cell of the table "Place" in the spec as a drawn text (`drawn::shown`), among them `Loading earlier years… 3 of 10` and `not loaded`. `a_changed_pensum_shows_at_once_without_a_request`: the figure differs after the save and the log of the stub has no new line.
- [ ] **Step 2: Test, the banner.** `a_change_before_an_imported_figure_is_named`: a booking, a correction, another full-time week and another vacation task, each with an imported figure after it → one line that names "Recalculate All"; without an imported figure none. Without a start day the line asks for the right figure. For the full-time week and the lead's tasks it names the members.
- [ ] **Step 2a: Tests, setup.** Balance of the last page equals that of the overtime page after "Start", for a new person, the yellow bar and a second computer. `other_numbers_need_no_new_request`: another pensum gives another balance and no request; an earlier start day gives one.
- [ ] **Step 3:** `year_inputs` takes start, entitlement and corrections from `Facts::year`. `stats`, `vacation` and `team` keep what Harvest answered and calculate when asked; `recompute_vacation_summary`, `reload_shown_balance` and `reload_changed_balances` go. `employment_of` gives only typed and `adopted` entries as figures. `PersonPensum` gets the field `vacation_days_per_year` for this task. All changes go through `edited` and `store_employment`, so imported figures already go by the new rule. `copy_carryover` takes the years from `year_starts_of`. `setup/preview.rs` and `setup/look.rs` use `draft_facts`; `try_out` goes.
- [ ] **Step 4:** Remove `carryover.rs`, `carryover/new_day.rs`, `pensum/due.rs`, `ComputedCarryover::{stale, calculated_with}`, `CalculatedWith`, `corrected_years`, `JustRead`, `AdjustmentsFile`, the results in `merge.rs` (`is_result` to `is_only_made_stale`). `late_booking.rs` keeps the line only.
- [ ] **Step 5:** `carryover/tests/any_order.rs` stays and is the main proof: the expected figures come from `year_starts` with the facts in the files, for both computers and all people, after each has looked once more. Run it 100 times with other seeds.
- [ ] **Step 6:** The commit lists the removed tests by rule. Commit `refactor(app): pages and setup calculate what a year starts with, no result is stored`.

### Task 6: `employment.json`, and older versions in one module

Model: strongest tier, file format and merge. Review: strongest tier.

Flow: Enter a fact (trace: `a_change_is_in_the_file_and_on_the_page`; query-count: none: no work grows per row)
Flow: Answer a change of an older version (trace: `use_takes_the_start_day_of_the_older_version`; query-count: none: no work grows per row)

**Interfaces, consumes:** `Employment::{edited, imported}`, `Written::add`. **Produces:**

```rust
// easy_harvest_store::employment
pub fn load(data_dir: &Path) -> (Tracked<Employments>, EmploymentFile);    // Found, Missing, Unusable(LoadProblem), as HistoryFile today
// src/app/old_versions.rs: the only module that names the old fields
pub(crate) enum ChangedThere { Pensum(Percentage), FirstWorkDay(Date), DaysPerYear(u32), Typed(i32, OldTyped) }
pub(super) fn changed_there(employment: &Employment, file: &OldFields, hours: &WorkHours, today: Date) -> Vec<ChangedThere>;
pub(super) fn copy(employment: &Employment, starts: &YearStarts, hours: &WorkHours, today: Date) -> OldPersonFields;
// src/app/pensum.rs: saves, and only then changes what is in memory
pub(super) fn change_facts(&mut self, who: Person, edit: impl FnOnce(&mut Employment)) -> Result<(), FactsSaveError>;
```

- [ ] **Step 1: Store tests.** `two_computers_change_different_facts_and_both_stay`, `the_last_save_of_a_figure_wins_as_a_whole` (3 days/12 h here, 5 days/−4 h there → never 3 days/−4 h), `a_newer_version_is_neither_used_nor_overwritten` (version 2 arrives between load and save: `Err`, file unchanged), `a_field_of_a_newer_version_stays`. The file and its copy `.before-setup` are in the lists of `files`, `migrate`, `leftovers` and `rights`; `seen_of_person` in `merge.rs` follows the new shape (`two_computers_import_the_same_person_and_one_entry_is_left`).
- [ ] **Step 1a: Tests, files that are missing or unusable.** `a_missing_file_that_is_expected_gives_no_balance`, `employment_since_is_written_only_after_the_file`, `the_import_reads_the_file_again_and_replaces_no_entry`, `unreadable_settings_or_team_give_no_balance_and_no_import`.
- [ ] **Step 2: Tests, changed there.** Pure, one row per case: as the facts now → none; in `written` → none (25 while 25, 27, 26 were written); empty → none; another value → that question; another typed figure → `Typed`; the same value after "Ignore" → none. `both_files_of_the_other_computer_in_either_order_leave_no_question`.
- [ ] **Step 3: Tests, copy.** `an_open_question_is_not_written_over`, `two_computers_with_other_bookings_write_once_each` (count the writes over ten looks each: 1 and 1), `v1_13_0_saves_what_it_had_in_memory_and_nothing_changes` (start day, typed entry and percentage of before: no question, same figures, the four fields are written again).
- [ ] **Step 4: Tests, saves.** `a_change_is_in_the_file_and_on_the_page`; `a_locked_file_leaves_the_figures_of_the_file` (save fails: form open, `Save failed: …`, figures as before); `the_second_file_that_fails_is_saved_by_pressing_save_again` (profile with start day and full-time week); `a_correction_that_is_not_saved_is_not_counted_and_not_doubled`; `an_unreadable_corrections_file_gives_no_balance`; `a_typed_figure_saved_untouched_keeps_its_hours`; `the_first_of_january_brings_a_colleague_no_figures_of_somebody_else` stays.
- [ ] **Step 4a: Tests, setup.** `a_setup_that_ends_between_the_two_files_starts_again_with_the_same_person`, `set_up_anew_over_an_entry_asks_nothing_about_older_versions`, `after_an_error_start_works_with_both_fields_filled`.
- [ ] **Step 5:** Red, implement, green: the forms call `change_facts`; `Settings` and `TeamMember` name the old fields `old_…` with `#[serde(rename)]`; `pensum_history.rs`, `adopt.rs`, `old_fields.rs`, `take_back.rs`, `TypedVacation`, `employment_of`, `store_employment`, `take_back_history`, `ProfileSaveError::Half` and `FoundAdjustments` go; `setup/finish.rs` and `setup/folder.rs` use the new file. A member's start day can no longer be emptied (`Enter the day like 01.07.2026.`).
- [ ] **Step 6:** New measure `old-fields` in `tests/structure/measures.rs`: `old_…` fields of these two types outside `old_versions.rs`; budget 0, with an example in `examples.rs`.
- [ ] **Step 7:** `any_order` gets the steps "v1.13.0 starts and saves", "v1.13.0 types a carryover", "Use" and "Ignore". 100 seeds.
- [ ] **Step 8:** Commit `feat: employment.json holds the facts, one module speaks with older versions`.

### Task 7: Documents, whole check, two computers

Model: mid tier for the documents, the session itself for the checks. Review of the whole branch: strongest tier.

- [ ] **Step 1:** ADR-0008 "Shared files hold facts, every computer calculates" (`proposed`, the owner accepts it); ADR-0007 gets `accepted; partly superseded by ADR-0008`; the index; the design of 22 December gets a status line that points here.
- [ ] **Step 2:** `docs/usage.md` (Carryover, Recalculate All, Older versions), `docs/architecture/runtime.md` ("Carryover jobs" becomes "Past years"), `building-blocks.md`, the release notes draft with "What users notice" and "Known limits".
- [ ] **Step 3:** The whole check of CI, the pictures of all pages compared with those before (only the texts of the spec differ), `any_order` with 700 seeds.
- [ ] **Step 4:** Two copies of the app and a v1.13.0 on one folder against the stub server: start day, pensum, typed carryover changed in turn. What each file says and each page shows goes into the hand-over.
- [ ] **Step 5:** Review of the whole branch, fixes, commit `docs: carryovers are calculated from facts`. Then the owner is asked about the merge.

What only the owner can test with a real account: how long the balance waits after a start, for the user and for the team.
