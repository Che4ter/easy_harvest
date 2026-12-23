> **Status (2026-12-23):** history — implementation plan for the first-time setup (done, not released yet)

# First-Time Setup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A person without help sets up the app in five short pages and starts with the right balance; existing users without a start day are asked for it once.

**Architecture:** The setup becomes a module of its own (`app/setup.rs`, `ui/setup_view.rs`) with named steps in place of `wizard_step: u8`. It collects a draft, calculates the balance from it with the functions of the carryover jobs, and saves once at the end through `store_profile`. A mark in `settings.json` says that a setup is not finished. Days somebody brings along are a typed carryover, with the days beside it in `pensum_history.json`.

**Tech Stack:** Rust 2024, iced 0.14, serde, reqwest. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-23-setup-flow-design.md`. The findings C, I and M are those of the review before it; the spec names what came of them.

**Changed while it was built:** there is no mark in `settings.json`: a setup that is not finished is a folder without settings. The question for existing users is in `app/setup/question.rs`. The spec says how it is now.

**Start:** after all tasks of the extra vacation plan and the fix of C4 (54f3661). Names below are those of 54f3661.

## Global Constraints

- UI texts exactly as in the spec. No text about the region of the public holidays, no company file, no login in the browser.
- The token is only in the credential store and in the `Authorization` header. HTTPS only, no redirect, no answer body in a log, an error or a `Debug` text.
- `default_data_dir()` does not change. No new field in `settings.json` or `team_settings.json`. Existing fixtures stay byte-identical, and v1.13.0 can read every file.
- Nothing changes a balance of an existing user before they press "Save".
- No `unwrap`/`expect`/`panic!`/indexing outside tests, no `#[allow]`, no new `#[expect]`, no `cfg` for a system outside the platform modules. Limits are named constants.
- New files under 800 lines. `src/ui.rs` (793) gets only `mod` lines. `file-size-budget.txt` gets the exact new, lower numbers; a file below 800 leaves the list.
- Every test step: write the tests, run them with the one-test command, see them fail for the named reason, implement, see them pass. Existing wizard tests move to the new messages with the same expectation, unless the spec changes the behaviour.
- Invented data is from Portal 2. The full check is that of CI: format, clippy for Linux and Windows, all tests, the docs check. Commit locally, never push. Documents name no company and no person.

## Review Focus

- The company blocks the new address, or Harvest refuses personal tokens there → the account ID field appears and connecting works as today. (Task 2)
- The pensum is corrected after "3 vacation days" were entered → they stay 3 days. (Task 3)
- The app ends in the middle of the setup, or a second computer opens the unfinished folder → the setup goes on, no default counts as the pensum. (Task 4)
- Somebody goes back, or a slow answer arrives after a value was changed → the check page never shows a balance of the old values. (Task 5)
- An existing user closes the yellow bar, or answers and confirms what is in the fields → every figure keeps its bits. (Task 6)

## Files

| File | Task | Holds |
|---|---|---|
| `src/ui/vacation_tasks_view.rs` (new, moved out of `settings_view.rs`) | 1 | chips, search and list of the vacation tasks |
| `src/app/{profile,settings,data_folder,team}.rs`, `ui/{day,vacation,stats}_view.rs`, core `unsubmitted.rs` | 1 | small fixes |
| `crates/easy_harvest_harvest/src/accounts.rs` (new) | 2 | which accounts a token has |
| `src/app/connect.rs` (new, out of `settings.rs`), `src/ui/connect_view.rs` (new) | 2 | connecting, for setup and settings |
| core `state/pensum_history.rs`, store `merge.rs`, `src/app/{person,carryover}.rs` | 3 | typed vacation in days |
| `src/ui/carryover_view.rs` (new, out of `settings_view.rs`) | 3 | carryover card with its form |
| `src/app/setup.rs`, `src/app/setup/tests.rs`, `src/ui/setup_view.rs` (new) | 4 | steps, draft, messages, pages |
| core `state/settings.rs`, store `bootstrap.rs`, `src/app/{startup,data_folder,view,update}.rs` | 4 | mark, suggested folder, tabs |
| `src/app/setup/{start,preview}.rs`, `src/app/setup/tests/people.rs` (new) | 5 | start page, balance before saving, walks |
| `src/app/{start_question,empty_years}.rs` (new) | 6 | yellow bar, years without bookings |

---

### Task 1: Small fixes that need no new setup

**Interfaces — produces:**

```rust
pub(super) fn check_start_day(date: Date, today: Date) -> Result<Date, ProfileError>;   // profile.rs; new ProfileError::TooFarAhead
pub fn harvest_address(text: &str) -> Option<String>;      // core unsubmitted.rs: completes a bare name, None if harvest_site refuses it
pub(super) fn section(state: &EasyHarvest) -> Element<'_, Message>;                     // ui/vacation_tasks_view.rs
pub(crate) fn vacation_task_matches(&self, query: &str) -> Vec<&(i64, String, String)>; // EasyHarvest; all when the query is empty
```

- [ ] **Step 1: Tests, start day (I6).** Today 23.12.2026: 23.12.2027 is fine, 24.12.2027 and 01.07.2062 give `This day is more than a year away. Check the year.` in the settings and for a member; nothing is saved.
- [ ] **Step 2: Tests, web address (M7).** `acme` and `acme.harvestapp.com` → `https://acme.harvestapp.com`; `https://acme.harvestapp.com/time` → the same without the path; `acme corp`, `http://` → error `Enter the address like yourcompany.harvestapp.com.` and the stored address stays; empty removes it.
- [ ] **Step 3: Tests, vacation task (I3, I7).** Tasks `Ferien` (Aperture Science — Absences) and `Testing` (Aperture Science — Test Chamber 17). Query empty: both; `absen`: Ferien; `vac`: none and the text `No task fits.` Assignments loaded and empty: the text of I7 in the settings and in the entry form. While loading: `Loading your tasks from Harvest…`; for that `EasyHarvest.assignments_loaded: bool` is set by the answer and reset where `assignments` is emptied.
- [ ] **Step 4: Tests, folder (M4, M5).** `StoreError::Write` with `PermissionDenied` on the new folder → `You may not write to this folder. Choose another one.`; other causes keep their text. `fn picked_folder(picked: &Path) -> PathBuf` in `data_folder.rs`: empty folder and folder with app data (`migrate::holds_data`) stay; a folder with other files → `<folder>/EasyHarvest`.
- [ ] **Step 5: Tests, displays (M6, M9, M11).** Day not started and 2.5 h booked: green `2:30 booked`, no `overbooked`. No entries: `drawn::shown` of the overtime page has `0.00h` and no `-0.00h` (`unsigned` in `stats_view.rs`). No `settings.json` and `NoStorageAccess` on load: no token notice; with `settings.json`: as today.
- [ ] **Step 6: Texts.** "Holiday Tasks" → "Vacation task" everywhere a user reads it; the vacation page gets a button `Choose the vacation task` to the settings. Settings: `Counts from` with the spec's text in place of "Optional — adjusts your vacation days …"; "Full-time hours a week"; an emptied start day is refused with `Enter the day like 01.07.2026.` when one is stored. README: the token comes from `id.getharvest.com/developers`.
- [ ] **Step 7:** the full check is green; budgets lowered; commit `fix: plain texts and checks for start day, vacation task, folder and web address`.

### Task 2: The account comes from the token

**Interfaces — produces:**

```rust
// crates/easy_harvest_harvest/src/accounts.rs
pub struct HarvestAccount { pub id: i64, pub name: String }
pub struct TokenAccounts { pub user_name: String, pub harvest: Vec<HarvestAccount> }   // other products are left out
pub struct AccountsClient { /* HttpClient, base_url */ }                                // Debug prints no fields
impl AccountsClient {
    pub fn new(token: &ApiToken) -> Result<Self, HarvestError>;                        // https://id.getharvest.com/api/v2
    pub fn for_stub(token: &ApiToken, base_url: &str) -> Result<Self, HarvestError>;   // like HarvestClient::for_stub
    pub async fn accounts(&self) -> Result<TokenAccounts, HarvestError>;               // GET {base}/accounts
}
// src/app/connect.rs
pub(crate) struct ConnectForm { pub token_input: ApiToken, pub account_input: String, pub needs_account_id: bool,
    pub choices: Vec<HarvestAccount>, pub connecting: bool, pub error: Option<String>, pub connected_as: Option<String> }
pub(crate) struct Connected { pub user_name: String, pub account: HarvestAccount }      // name empty after a typed ID
pub enum ConnectMsg { TokenChanged(ApiToken), AccountChanged(String), Submit, AccountsLoaded(u64, Result<TokenAccounts, String>),
    Choose(i64), Checked(u64, Result<Connected, String>), OpenHarvest }
Message::Connect(ConnectMsg)
pub(super) struct Hosts { /* cfg(test): stub: Option<String> */ }   // makes both clients; field EasyHarvest.hosts
fn finish_connect(&mut self, connected: Connected) -> Task<Message>; // today's on_settings_connected without the step
// src/ui/connect_view.rs
pub(super) fn form(state: &EasyHarvest) -> Element<'_, Message>;     // spec page 2; used by wizard step 1 and the settings
```

`Submit` asks for the accounts, unless `needs_account_id`; after the choice it calls `users/me` with token and ID as today, and only then saves token and `account_id`. The `u64` is a generation: a changed field makes older answers void. `connected_as` is `Chell Johnson, Aperture Science`, or the name alone. The error text for the user is built in `connect.rs`; the cause of `Err` goes to the log with `report`.

- [ ] **Step 1: Client tests** in `crates/easy_harvest_harvest/tests/accounts.rs`.
  - The request is `get /accounts http/1.1` with `authorization: bearer tok-1` and `user-agent: easyharvest/…`, without `harvest-account-id`.
  - Answer with user Chell Johnson and accounts `{10254, "Aperture Science", "harvest"}`, `{88888, "Aperture Science", "forecast"}`, `{7, "Black Mesa", "crystal"}` and an unknown field → name `Chell Johnson`, one account 10254. `"accounts": []` → empty.
  - `{"accounts": 5}`, HTML → `Unreadable`; 401 → `Unauthorized`; 302 to a second stub → `Api { status: 302 }` and the second stub gets no request; `new` refuses `http://` (as `HarvestClient`).
- [ ] **Step 2: Tests of the outcomes** in `src/app/connect/tests.rs` with a stub for both hosts; the token is `GLaDOS-1`.
  - One account: requests `/accounts`, `/users/me`; token and `account_id` `10254` saved, `connected_as` as above; no field for the ID was shown.
  - Two (`Aperture Science` 10254, `Black Mesa` 10255): nothing saved, both names shown without numbers; `Choose(10255)` connects. Two of the same name: `Aperture Science (10254)`, `Aperture Science (10255)`.
  - None: the Forecast text, nothing saved.
  - **`NO_ANSWER`, 401, 404 and HTML each:** `needs_account_id`, the spec's text; then token and ID 10254 connect with `/users/me` alone.
  - ID typed and 401, 403 or 404 from `/users/me`: `Harvest does not accept this. Copy the token again, or create a new one. Check the token and the account ID.`
  - Token `1234567`: the swap text, no request. A token with blanks and a line break around it works.
  - The token is changed while `/accounts` runs: the late answer changes nothing.
  - `format!("{:?}")` of client, form error and messages does not contain `GLaDOS-1`.
- [ ] **Step 3: Tests in the settings.** Stored account 10255, new token with 10254 and 10255: 10255 is kept without a question. Token with 10254 only: the account changes as today when another ID is typed. "Connection" shows `Connected as …`; the ID field appears only with `needs_account_id` and then holds the stored ID (M3).
- [ ] **Step 4: The view** with `on_submit` = `Submit` on both fields (M1) and `OpenHarvest` → `https://id.getharvest.com/developers`. Wizard step 1 uses it.
- [ ] **Step 5: Documents.** SECURITY.md "What it sends": three services; new row `id.getharvest.com`: `the token; the answer holds your name, e-mail address and accounts, and only the account ID is kept` · `when you connect`. README "Addresses": `id.getharvest.com` · `finds your account when you connect; without it you type the account ID`. README "First start": no account ID.
- [ ] **Step 6:** the full check is green; commit `feat: the account is found from the token`. Note for the owner: try it with a real personal token before the release.

### Task 3: What is brought along, in days, and correctable

Independent of Tasks 1 and 2.

**Interfaces — produces:**

```rust
// core: PersonPensum gets, with #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
pub typed_vacation: BTreeMap<i32, TypedVacation>
pub struct TypedVacation { pub vacation_days: f64, pub holiday_hours: f64 }   // serde, PartialEq, Copy
// app
pub(super) struct BroughtAlong { pub year: i32, pub vacation_days: f64, pub overtime_hours: f64 }
pub(super) fn save_typed_carryover(&mut self, typed: &BroughtAlong) -> Result<Task<Message>, ProfileSaveError>; // replaces (year, YearCarryover)
pub(super) fn parse_overtime(text: &str) -> Option<f64>;       // -1000 to 1000, comma or point; None for an empty text
pub(super) fn parse_vacation_days(text: &str) -> Option<f64>;  // -100 to 100
```

The old entry gets `holiday_hours = vacation_days × daily_hours(1 January)`. `carried_into` and `carried_vacation_text` take the days of `typed_vacation` while its `holiday_hours` equals the old entry's within 1e-9 and that entry `is_user_defined`; otherwise as today. History first, then settings.

- [ ] **Step 1: Core and store tests.** Saved as `"typed_vacation": {"2026": {"vacation_days": 3.0, "holiday_hours": 15.12}}`; missing key when empty; the v1.13.0 fixture stays untouched. Two sessions type 2026 and 2027: both stay. `a_changed_pensum_keeps_the_mark_another_session_cleared` gets this field as a further edit (`seen_of_person`).
- [ ] **Step 2: Tests of the days** in `src/app/carryover/tests/typed_days.rs`. 42 h, 60 %, 3 days and 12.5 h into 2026:
  - `settings.json`: `"holiday_hours": 15.12, "overtime_hours": 12.5, "is_user_defined": true`; entitlement of 2026 is 28.0.
  - **v1.13.0** saves the file unchanged: 28.0. It types 25.2 h (write `settings.json` with it): 5 days, entitlement 30.0.
  - From the first state: pensum corrected to 100 %, then the week to 41 h: still 28.0. `on_carryover_reset`: still 28.0 and 12.5 h.
  - `on_carryover_delete(Own, 2026)` removes both parts. The history cannot be saved: neither file changes. The settings cannot be saved: the days alone change no figure.
- [ ] **Step 3: Tests of the form** (existing `Carryover…` messages, days in place of hours; new `CarryoverEdit(i32)` fills the form). Year from 2000 to this year + 1, else `Enter a year from 2000 to 2027.` (today in 2026); blank fields: `Enter the days, or 0.`, `Enter the hours, or 0.`; `-4,5` h → -4.5; `2.5` days → 2.5; `1001` h, `101` days, `-1` day are refused. An existing calculated year asks once: `The app has calculated 2026. Press Save again to use your numbers.` `CarryoverEdit` of a typed year does not ask.
- [ ] **Step 4: The card.** Year, "Vacation days", "Overtime (hours)", Save, Enter saves; typed rows carry `entered by you` and "Edit"; caption: `What a year leaves goes into the next one. The app calculates it. Do you have an official figure? Enter it here, then it counts.`
- [ ] **Step 5:** ADR-0007 gets an amendment (days beside the typed hours: why, and what an older version does). the full check is green; commit `feat: a carryover can be entered in days and stays as entered`.

### Task 4: Pages 1 to 3, and a setup that is not lost

**Interfaces — consumes:** `vacation_task_matches`, `check_start_day` (Task 1); `connect_view::form`, `finish_connect`, `connected_as` (Task 2). **Produces:**

```rust
// core Settings: #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub setup_unfinished: bool
// store bootstrap.rs
pub fn suggested_data_dir() -> PathBuf;                                     // reads OneDriveCommercial, then calls the next one
fn suggestion(company: Option<&Path>, default: PathBuf, default_holds_data: bool) -> PathBuf;
pub fn company_folder() -> Option<PathBuf>;                                 // for the note on page 1
// src/app/setup.rs
pub(crate) enum SetupStep { Folder, Connect, Work, Start, Check }           // Copy, PartialEq
pub(crate) enum SetupReason { First, SecondComputer, StartDay }
pub(crate) enum TaskChoice { Open, Task(i64), NotInTheList }
pub(crate) struct SetupState { pub step: Option<SetupStep>, pub reason: SetupReason, pub is_changing: bool,
    pub week_input: String, pub pensum_input: String, pub days_input: String, pub task: TaskChoice, pub error: Option<String> }
pub enum SetupMsg { Next, Back, FitsMe, Change, WeekChanged(String), PensumChanged(String), DaysChanged(String), TaskPicked(TaskChoice), LoadTasks, NotMe }
Message::Setup(SetupMsg)
pub(super) fn first_step(is_connected: bool, is_unfinished: bool) -> Option<SetupStep>;  // replaces first_wizard_step
pub(crate) fn is_setup_open(&self) -> bool;                                 // hides tabs, stops page changes
fn preselected_task(tasks: &[(i64, String, String)]) -> Option<i64>;
// ValidatedProfile gets: pub vacation_task_ids: Option<Vec<i64>>           // None leaves them
```

`wizard_step`, the `Wizard…` messages, `wizard_hours_manual` and the web address in the wizard go away. `settings_known` = found and not `setup_unfinished`, in `startup.rs` and `use_settings`. The mark is set in memory when `settings.json` is missing or corrupt, and cleared by `store_profile`. Until Task 5, page 3 also shows `Counts from` (required, today's check of Task 1) and its button saves and opens the day page.
Names that fit: a task name that contains `vacation`, `holiday`, `ferien`, `urlaub`, `vacances`, `congé`, `vacanze` or `ferie`, case ignored, and not `public`, `feiertag`.

- [ ] **Step 1: Store tests.** `suggestion`: company folder exists → `<it>/EasyHarvest`; none → default; default holds data → default. A session clears the mark while another changes `autostart`: the mark is gone. A file without the mark is saved without the word `setup_unfinished`.
- [ ] **Step 2: Tests of the mark** in `src/app/setup/tests.rs` (`started_on(dir, 2026-12-23)`).
  - No file: step `Folder`; folder chosen, connected: `settings.json` has the mark, `pensum_history.json` has no `own`. **Started again: step `Work`, still no `own`**, with and without a new folder in between, and from a second computer that chooses this folder.
  - Finished: no mark, `own` with the entered pensum, no step at the next start.
  - The v1.13.0 folder (`old_folder`): no step, page Day, tabs shown, files as today. Without a token: `Connect`, then the day page.
  - `settings.json` unreadable (blocked): no setup, today's banner. Corrupt: the setup, and an existing pensum history is shown and kept.
  - Folder with `work_days` and no settings: the OneDrive text on page 1. Data folder of `bootstrap.json` missing: page 1 with the text of `prepare_folder`; "Continue" with the same path creates nothing.
- [ ] **Step 3: Tests of the tabs.** While `is_setup_open`: `PageChanged(Stats)` and the shortcuts change nothing, `drawn::shown` has no tab. After log out and for a user without a token the tabs are as today.
- [ ] **Step 4: Tests of page 3.**
  - Assignments with one `Vacation`: the four sentences and the button `Yes, 100 % and 41 h a week`; `FitsMe` stores 41.0, 100 %, 25 and the task. `Public holiday` beside it does not count; `Ferien` and `Vacation` together, and none: `Open`, `FitsMe` does nothing, list with the fitting ones first. `NotInTheList` stores no task and goes on.
  - `Change`, `42`, `60`: live line `You work 25.2 h a week: 60 % of 42 h.`, button `Yes, 60 % and 25.2 h a week`; stored 42.0 and 60 %.
  - Errors of the spec for `0`, `61`, `x` (week), `0`, `101` (pensum), `61`, `2.5` (days). `33,3` works.
  - Own history with 80 %: the sentence says 80 %, "Change" has no pensum field.
  - Loading, failed (503) with `LoadTasks` and `NotInTheList`, and no projects: texts of the spec.
  - Enter in a field of "Change" saves like Yes; without fields Enter does nothing.
  - `NotMe`: step `Connect`, the stored token stays until another one is connected.
- [ ] **Step 5: The pages** in `setup_view.rs`; look at each at 480×480 and 520×720, also with a long company name.
- [ ] **Step 6:** the full check is green; `src/app/settings.rs` and `settings_view.rs` lower in the budget; commit `feat: the setup confirms the usual values and goes on after an interruption`.

### Task 5: Pages 4 and 5: since when, and the check

**Interfaces — consumes:** `BroughtAlong`, `parse_overtime`, `parse_vacation_days` (Task 3); `SetupState`, `SetupReason` (Task 4). **Produces:**

```rust
// setup/start.rs; SetupState gets start: StartForm, preview: Preview, preview_gen: u64
pub(crate) enum Since { Open, Before, ThisYear }
pub(crate) struct StartForm { pub year: i32, pub since: Since, pub overtime_input: String, pub vacation_input: String, pub day_input: String, pub error: Option<String> }
fn validate(&self, today: Date) -> Result<(Date, Option<BroughtAlong>), StartError>;     // Display = the spec's texts
// setup/preview.rs
pub(crate) enum Preview { Loading, Failed(String), Known(Balance) }
pub(crate) struct Balance { pub overtime: f64, pub booked_days: f64, pub days_left: f64, pub until_now: Option<f64> }
pub(crate) fn is_unusual(&self, brought_overtime: f64) -> bool;   // more than 100 h away from it, or days_left < 0
fn years_of(&self, profile: &ValidatedProfile) -> Vec<(YearInputs, CalculatedWith)>;     // start year to this year
SetupMsg gets: Since(Since), OvertimeChanged(String), VacationChanged(String), StartDayChanged(String), Previewed(u64, Result<Balance, String>), TryPreview, Finish
// ValidatedProfile gets: pub brought_along: Option<BroughtAlong>; store_profile saves it in its one history and one settings save
```

`year` is set when page 4 opens. The preview runs `compute_years` for the years before this one and `load_year` for this one, with **yesterday** as today, so a day not booked yet does not count. Every change and "Back" raises `preview_gen`.

- [ ] **Step 1: Test `validate`** (today 23.12.2026, year 2026). `Open` → "Next" does nothing. `Before`: blanks → the two "or 0" texts; `12,5` and `3` → 1.1.2026, 12.5 h, 3 days; `0`, `0` → a typed carryover of 0; `-4.5` works. `ThisYear`: `01.07.2026` → no carryover; `31.12.2025` → the "before 2026" text; `23.12.2027` fine, `24.12.2027` too far; `1.7.26` → year with four digits.
- [ ] **Step 2: Tests of the preview** with `worked`-like entries (Chell, 41 h, 100 %): booked exactly until 22.12.2026 → `+0.00 h`. Hired and booked from 1.7.2026, but "Before" and 0/0 → -1004.5 h, unusual. 150 h brought along and booked exactly → 150.0, not unusual. Changed value, then the late old answer → still `Loading`. 503 → `Failed` with the spec's text, `Finish` works. Nothing is written before `Finish`: `state_of(dir)` is the same as after page 2.
- [ ] **Step 3: Test the end.** `Finish` saves once: mark gone, start, typed carryover, task; page Day, loaded. `pensum_history.json` or `settings.json` blocked: page 5 with `Save failed: …`, mark still there. The line about the window is there only when closing hides it (same condition as `WindowCloseRequested`).
- [ ] **Step 4: One walk per person** in `setup/tests/people.rs`, through messages only, with the stub; each checks the shown texts, both files and the balance the overtime page shows after the first load, and again on 4.1.2027.
  - **New this year:** token; Yes; `01.07.2026`, booked exactly → +0.00 h, 12.60 days left (25 × 184 ÷ 365).
  - **60 %, changed on 1.7.2026:** 42 h, 60 %, Before, 12.5 h, 3 days; then in Settings → Pensum 100 % until 30.6. and 60 % from 1.7. Booked accordingly → +12.5 h, 28.0 days.
  - **Long-time employee** (since 2012, entries since 2024, 5 days off in 2026, booked exactly to the end of the year): Before, 17.6 h, 10 days → +17.6 h, 30.0 days left; on 4.1.2027 both are carried; no request for a year before 2026.
  - **Set up on 4.1.2027:** the page asks for 2027 and 31 December 2026; 2026 is not requested.
  - **Second computer:** folder of the long-time employee, token → page 5 with `This folder is set up already.`, same balance, files byte-identical.
  - **Mistakes:** account ID as token; token without Harvest; 60 typed as the week and 42 as the pensum (`You work 25.2 h a week: 42 % of 60 h.` is shown); "Before" chosen by a new employee → red line, Back, right answer, +0.00 h; app ended on page 4 and started again.
- [ ] **Step 5:** Look at both pages at 480×480. the full check is green; commit `feat: the setup asks since when to count and shows the balance before it saves`.

### Task 6: People who use the app already, team members, documents

**Interfaces — consumes:** `StartForm`, `Balance.until_now`, `SetupReason::StartDay` (Task 5). **Produces:**

```rust
// start_question.rs
pub(crate) fn asks_for_start(&self) -> bool;    // known settings, no first_work_day, usable history, own data shown, no setup, not closed
fn start_year_to_ask(&self) -> i32;             // this year if something is carried into it, else the year of midnight_split_since
pub enum StartQuestionMsg { Answer, Close, CountFrom(i32) }      // Answer and CountFrom open SetupStep::Start, SetupReason::StartDay
// empty_years.rs
const EMPTY_BELOW: f64 = 0.05;
pub(super) fn empty_years(person: &PersonPensum, typed: &BTreeSet<i32>, first_work_day: Date, hours: &WorkHours) -> Option<RangeInclusive<i32>>;
pub(crate) fn empty_years_text(&self, who: Person) -> Option<String>;
```

`empty_years`: booked = overtime(year + 1) - overtime(year) - adjustments + `expected`; counted from the first year on while booked < 5 % of the expected hours. It ends at the first other, typed, marked or missing year, so a year off later is not reported.

- [ ] **Step 1: Tests of the yellow bar.** `old_folder` without `first_work_day`, 23.12.2026: on every page, not in the setup, not while a member is viewed, not with a damaged history. `Close`: away until the next start. **All files byte-identical** after start, pages, `Close`.
- [ ] **Step 2: Walk "from v1.13.0"**: `old_folder` without a start day, 80 %, a computed carryover of 17.6 h and 65.6 h of vacation (10 days) into 2026: `Answer`, Before → fields `17.6` and `10`, `The app has used these values until now.`; page 5 `…, as until now.`; `Finish` → the same `to_bits` of balance and entitlement as before; on 4.1.2027 the days and hours of 2026 are carried. With `5` in place of `17.6`: `Until now it was …`. "Back" and closing change nothing. Nothing carried, first run of this version in 2026, answered on 4.1.2027: the page asks for 2026.
- [ ] **Step 3: Tests of `empty_years`** (41 h, 100 %, from 1.1.2022; expected 2058.2, 2045.9, 2045.9 h). Carried -2058.2, -4104.1, -4104.1 → 2022 to 2023. With 102 h booked in 2022: the same; with 103 h: `None`. An adjustment of +2058.2 h in 2022 → still empty. Only 2023 empty → `None`. Typed into 2023 → `None`. The text of the spec with these years on the overtime page and the carryover card; `CountFrom(2024)` opens page 4 with "31 December 2023" and empty fields. No request, no write.
- [ ] **Step 4: Tests for a member** (Wheatley, id 9): no start day → the spec's text on his card, gone after a day is saved; empty years → the text without a button.
- [ ] **Step 5: Documents.** README "First start" (five pages, what to have ready: overtime and vacation days left at the end of last year) and the sentence on company OneDrive under "Where things are"; the same sentence in SECURITY.md. Specs and plan to `docs/superpowers/`, `docs/README.md` index, roadmap, `building-blocks.md` (new modules), `runtime.md` (start, mark). `buenzli docs check --root .` green.
- [ ] **Step 6:** the full check is green; commit `feat: existing users are asked once since when to count`. For the owner, on Windows with a real account: lookup with a personal token, answer to a wrong ID, suggested OneDrive folder, line about the icon.
