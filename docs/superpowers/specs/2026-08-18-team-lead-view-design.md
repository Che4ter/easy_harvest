> **Status (2026-12-29):** history — shipped in 7c0d568; design of the team lead view

# Team Lead View Design

**Date:** 2026-08-18

## Goal

Let a team lead (e.g. a manager who is Harvest "Project Manager" on his
team's projects, not a full Harvest Administrator) track his team's
overtime and vacation from inside Easy Harvest, and browse any one
teammate's booked hours/stats in a read-only "impersonation" mode — without
needing Harvest Administrator access.

## Feasibility findings (validated against the live account)

- A non-admin token with Harvest's "manager" `access_role` (visible on
  `GET /v2/users/me` as `permissions_claims` containing
  `timers:read:managed`) **can** read other users' time entries via
  `GET /v2/time_entries` — confirmed live: a manager-scoped token pulled
  entries for two other named users, not just itself.
- `GET /v2/users` (full company roster) returns `403 Not authorized!` for
  a manager-scoped token — that endpoint needs full Administrator. Since
  our team lead is a **team** lead, not a company admin, treat this 403 as
  the expected case, not a fallback branch.
- `GET /v2/projects/{id}/user_assignments` returns 200 for a manager-scoped
  token, listing active *and* inactive assignees — confirmed live with 6
  real users. Useful as an optional discovery/suggestion source, not a
  requirement.
- The `manager` access role is granted **per project** ("can manage this
  project's time"), not per person managed. A regular member who happens
  to be Project Manager on one small project gets the same
  `timers:read:managed` claim as an actual team lead. So this claim is not
  a reliable "is a team lead" signal — see "Team Lead Mode" below.
- `weekly_capacity` per user is available via `GET /v2/reports/time/team`,
  but that endpoint only lists users with logged hours in the queried
  range — not useful as a roster source (someone on vacation the whole
  period is invisible).
- Vacation "total allotted days" and "carryover" are **not** stored in
  Harvest at all today — `Settings.total_holiday_days_per_year` and
  `Settings.carryover` are local-only (see `src/state/settings.rs`). Any
  per-teammate equivalent must also be entered locally; there is no API
  shortcut.
- The Work Day tab (`src/ui/work_day_view.rs`, phase/break timer) is driven
  entirely by `WorkDayStore`, local per-machine JSON
  (`work_days/YYYY-MM.json`). This data does not exist anywhere reachable
  for another person's machine — impersonation cannot include it, ever.

## Current State

- `src/state/settings.rs::Settings` — `total_holiday_days_per_year: u32`,
  `carryover: HashMap<i32, YearCarryover>`, `holiday_task_ids: Vec<i64>`,
  `expected_hours_per_day()`, `first_work_day: Option<NaiveDate>`.
- `src/app/settings.rs::SettingsMsg::CarryoverSyncStart` /
  `CarryoverSyncLoaded` — auto-computes `carryover[year+1]` by re-running
  `year_to_date_balance` / `holiday_stats` for each year from
  `first_work_day` forward, chained one year at a time, **preserving any
  manually-entered value** for a year the user already set. This is the
  calculation to reuse per team member, not reimplement.
- `src/ui/settings_view.rs::carryover_section` — the existing per-year
  carryover table UI (add/delete row, auto-sync trigger). Pattern to
  replicate per team member.
- `src/stats.rs::year_to_date_balance`, `holiday_stats` — pure functions
  over `(entries, settings-derived inputs)`. Confirmed by reading the
  signatures: every input is a plain scalar/slice
  (`expected_hours_per_day: f64`, `public_holidays: &[PublicHoliday]`,
  `carryover_hours: f64`, `manual_adjustments_hours: f64`,
  `holiday_task_ids: &[i64]`, `total_days: f64`) — none take `&Settings`
  directly. Calling them with a teammate's entries + a teammate's config
  requires no changes to these functions themselves.
- `src/state/overtime_adjustments.rs::OvertimeAdjustmentStore` — the
  source of `year_to_date_balance`'s `manual_adjustments_hours` argument
  (one-off manual overtime corrections, keyed by year). Local-only, same
  as carryover. `OvertimeAdjustmentStore` and `OvertimeAdjustment` are
  already standalone types with their own `adjustments_total(year)` —
  reusable as-is for a `TeamMember`, not something to reimplement.
- `src/app/mod.rs::Page` enum — `Settings | Day | Stats | Vacation |
  Billable | ProjectTracking | Team` (the `Team` variant shipped with the
  roster feature since the original draft of this section). No `WorkDay`
  page variant; the Work Day widget renders as part of the Day page.
- `src/app/mod.rs::EasyHarvest`'s staleness-guard generation counters, by
  their real field names: `entries_gen`, `stats_gen`, `vacation_gen`,
  `billable_gen`, `project_tracking_gen` — plus `assignments_gen`, which
  is a different kind of counter (see the Impersonation section: it must
  **not** be bumped or re-fetched for impersonation, unlike the other
  five).
- `src/harvest/client.rs::HarvestClient::list_all_time_entries(user_id:
  Option<i64>, from, to)` — **already** supports fetching a specific
  user's entries; its doc comment already notes this is "required when
  the caller has a manager role." Fetching a teammate's bookings for the
  Team tab and for impersonation needs **no new client method** — just
  call this with `Some(member.harvest_user_id)`, same as any other
  manager-scoped read.

## Architecture

### Settings additions

```rust
// Settings (src/state/settings.rs)
pub team_lead_mode: bool,   // default false; gates Team tab + setup UI

// New: src/state/team.rs (as shipped — updated from an earlier draft
// that stored a one-time-copied expected_hours_per_day; see "work
// percentage" note below)
pub struct TeamMember {
    pub harvest_user_id: i64,
    pub display_name: String,
    pub work_percentage: f64,             // default 1.0 (100%); combined with the
                                           // lead's own Settings.total_weekly_hours
                                           // via TeamMember::expected_hours_per_day()
    pub total_holiday_days_per_year: u32,
    pub holiday_task_ids: Vec<i64>,       // defaults to own Settings' value, editable
    pub first_work_day: Option<NaiveDate>, // needed to seed carryover sync
    pub carryover: HashMap<i32, YearCarryover>, // same type as Settings.carryover
    pub overtime_adjustments: OvertimeAdjustmentStore, // reused type, embedded not file-backed
}

pub struct TeamSettings {
    pub members: Vec<TeamMember>,
}
```

Persisted as its own JSON file next to `settings.json` (same directory,
OneDrive-sync-compatible), loaded/saved the same way as `Settings`.

### Team Lead Mode (visibility gate)

`team_lead_mode` is a plain boolean toggle in the Settings page, off by
default. When on: the **Team** tab appears in the nav bar, and a **Team**
section appears in Settings for managing members. The toggle is manual,
not permission-driven — the "manager" claim found during feasibility
testing is too broad (any per-project PM gets it) to safely auto-gate a
whole tab. No auto-detect hint is in scope for v1; a user who has the
claim just flips the toggle himself if he wants the feature.

### Adding a team member (manual-first) — as shipped

Primary path: type a display name + the teammate's numeric Harvest user
ID (found in that person's profile URL in Harvest's web UI). This has no
dependency on any permission tier and always works.

Convenience layer on top, as actually built (simpler than an earlier
draft of this section that chained three fallback sources): `list_users()`
(`list_all_users()` client method) is the single suggestion source — the
full company directory, admin-only. Its result is cached to disk
(`src/state/cache.rs::UserDirectoryCache`, same directory as
`settings.json`) so the Team page doesn't re-fetch on every visit; a
"↺ Refresh directory" control forces a live re-fetch
(`TeamMsg::DirectoryRefresh`). A search box (`TeamMsg::DirectoryQueryChanged`)
filters the cached list into a clickable picker (`TeamMsg::DirectoryPick`)
that fills the manual name/ID fields. A 403 (non-admin token) degrades to
an empty directory — manual entry is still fully available, per the error
handling below. The `list_project_user_assignments` fallback and the
"reuse recent entries' embedded `UserRef`s" fallback described in the
original design were dropped as unnecessary once the single admin-directory
source proved sufficient in practice; `list_project_user_assignments` was
therefore never added to `HarvestClient`.

`first_work_day` auto-detect on add: right after a member is added,
`AddMember` also dispatches `detect_member_first_work_day_task(harvest_user_id)`
(`src/app/tasks.rs`), which fetches that user's full time-entry history
(`list_all_time_entries(Some(user_id), "2000-01-01", today)`, reusing the
existing paginated client call — no new endpoint) and takes the earliest
`spent_date`. On `TeamMsg::FirstWorkDayDetected(id, Ok(Some(date)))` it sets
`member.first_work_day`, seeds `carryover[date.year()]`, and re-runs
`CarryoverSyncStart` — the same side effects `FirstWorkDaySave` performs for
a manual edit. `Ok(None)` (a brand-new hire with no entries yet) is left
unset with no error. `Err` shows an error banner. This exists purely to
avoid new members starting out with a spuriously negative overtime balance
for days before they actually began working (e.g. contract starts 15
March, actual first booked day is 17 March due to personal absence) — see
`TeamMember::expected_hours_per_day`/`effective_holiday_days_for`, which
already treat `first_work_day` as the lower bound for both. There is no
dedicated "Detect" button and no separate manual-review step — the
existing first-work-day input/save on the member's card is still there
for correcting a bad guess (e.g. stray test entries pre-dating the real
start), but the initial value is filled in automatically.

Generalize `CarryoverSyncStart` / `CarryoverSyncLoaded` to operate over
`(entries_source, config)` instead of implicitly "me": for a team member,
`entries_source` is `time_entries?user_id={member.harvest_user_id}` and
`config` is the `TeamMember`'s own `expected_hours_per_day(lead_weekly_hours)`
(combining `work_percentage` with the team lead's own
`Settings.total_weekly_hours` — see "Settings additions" above) /
`holiday_task_ids` / `first_work_day` /
`overtime_adjustments.adjustments_total(year)`. Same chaining behavior
(one year at a time, preserve manual overrides), same UI pattern as
`carryover_section`, rendered once per member in the Team settings
section. Manual overtime-adjustment entries (the existing
`OvertimeAdjustment { date, hours, reason }` rows) get the same
per-member list editor, reusing `OvertimeAdjustmentStore`'s existing
`adjustments_for_mut`/`adjustments_total` methods against the embedded
store instead of a loaded-from-disk one.

### Team tab

One card per configured `TeamMember`, computed by fetching their time
entries for the current year and running the *unmodified*
`year_to_date_balance` (overtime) and `holiday_stats` (vacation
taken/planned/remaining) functions from `src/stats.rs`, parameterized with
that member's `TeamMember` config instead of `Settings`. Numbers therefore
match exactly what the teammate would see on their own Stats/Vacation
tabs, by construction — no separate formula to maintain.

Each card has an "Impersonate" button. If `member.carryover` has no entry
for the current year (not yet auto-synced or manually set), the card
still computes and shows stats — `overtime_carryover_for`/the equivalent
holiday getter already default a missing year to `0.0`, so this needs no
new fallback logic — but the card gets a small warning icon (with a
tooltip like "no carryover set for {year}; numbers may be incomplete")
next to the member's name, so the team lead knows the figure could be
understated rather than treating it as authoritative.

### Impersonation

New app state: `impersonating: Option<i64>` (a `TeamMember.harvest_user_id`).
While set:

- Day, Stats, and Vacation pages re-scope their Harvest queries to that
  `user_id` and read that member's `TeamMember` config instead of
  `Settings` for any calculation.
- Billable and Project Tracking are **not part of impersonation at all**:
  their nav tabs are disabled while `impersonating.is_some()`, the same
  way Settings/Team stay lead-only but in the opposite direction — instead
  of always showing the lead's own data, they show nothing and can't be
  navigated to. Neither page re-scopes its queries, bumps its generation
  counter, or needs a mutating-message guard; they simply aren't reachable
  until impersonation ends. This removes the earlier "disable Project
  Tracking budget CRUD" special case entirely — there's no view to disable
  controls on.
- Day tab shows only the Harvest-sourced booked-hours entry list — the
  Work Day phase/timer widget is omitted entirely (no local data exists
  for another user, ever).
- All mutating controls are disabled on the three reachable pages: no
  add/edit/delete entry, no start/stop timer, no vacation booking form, no
  overtime-adjustment add/delete on the Stats page. This is exhaustive —
  every `on_press`/`on_input` that writes state on Day, Stats, and
  Vacation is disabled while impersonating, not just the ones listed here
  as examples. Overtime adjustments for a teammate are still made the
  normal way, via that member's card in the Team tab (unaffected by
  impersonation state).
- Enforced at two layers, not one: the view layer uses `on_press_maybe`/
  conditional `on_input` to visually disable each mutating control while
  `impersonating.is_some()` (so the read-only state is obvious), and every
  mutating message's `update()` handler additionally starts with a guard
  that no-ops (returns `Task::none()` unchanged) whenever
  `impersonating.is_some()`. The second layer is what makes the
  "exhaustive" guarantee unit-testable without an Iced runtime — dispatch
  each mutating message while impersonating and assert state didn't
  change — rather than relying on view code inspection alone, the way the
  pre-impersonation vacation-view guard had to.
  - **Not covered by this guard, on purpose:** navigation messages —
    `NavMsg::{DateNext,DatePrev,DateToday,DatePickerToggle,DatePickerSelect,
    DatePickerMonthNext,DatePickerMonthPrev}`, and each page's
    `{Stats,Vacation}Msg::{YearNext,YearPrev}`. These select *what to
    display*, not what to write, and must stay live while impersonating —
    that's how the team lead browses. "Writes state" in this spec means
    writes to Harvest or to persisted local data, not the page's own
    current-date/current-year cursor. `Billable`/`ProjectTracking` year-nav
    is moot — those pages aren't reachable while impersonating at all.
  - **Not covered by this guard, on purpose:** `WorkDayMsg::*`. The Work
    Day widget is omitted entirely from the view while impersonating (see
    above), not merely disabled, so its messages are already unreachable
    through the UI — an update-level guard would be dead code. (`WorkDayMsg`
    also isn't about the impersonated member at all; it's always the team
    lead's own local machine's data.)
  - Per-page "start a mutating flow" triggers (`EntryMsg::ShowForm`,
    `StatsMsg::ShowAdjForm`, `VacationMsg::ShowForm`) are what get
    disabled/hidden — once a flow can't be started, the form-field-input
    messages inside it (`VacationMsg::TaskSelected`,
    `StatsMsg::AdjDateChanged`, etc.) are unreachable through the UI the
    same way `WorkDayMsg` is. They still get the same defensive
    `update()`-level guard as everything else, for consistency and because
    the enumerated per-message tests are cheap to write.
- Settings and Team stay fully interactive while impersonating — they
  always show/edit the team lead's own config, never the impersonated
  member's, so impersonation does not need to gate them.
- Starting or exiting impersonation must bump every affected page's
  existing staleness-guard generation counter — `entries_gen`, `stats_gen`,
  `vacation_gen` — exactly as a year-navigation event already does.
  Without this, a slow in-flight fetch for one identity (the team lead's
  own data, or a previously impersonated member's) could resolve after the
  switch and render under the wrong banner state. `billable_gen` and
  `project_tracking_gen` are deliberately excluded: those pages aren't
  reachable while impersonating, so nothing on them ever fetches under the
  wrong identity — bumping their counters would be a no-op. `assignments_gen`
  is excluded for a different reason: it guards `EntryMsg::AssignmentsLoaded`,
  which feeds only the (disabled, during impersonation) add-entry
  project/task picker, and it's sourced from `GET /users/me/project_assignments`
  — a "me"-scoped endpoint with no `user_id` parameter, so there is no
  impersonated-member version of this data to fetch even if it were needed.
- Clicking "Impersonate" on a Team tab card navigates to the Day page (in
  addition to setting `impersonating`) — the most natural first view for
  browsing a teammate's booked hours. Exit does not force a navigation;
  the team lead stays on whatever page they were viewing.
- A persistent banner "Viewing {name} — read-only [Exit]" stays visible
  across all pages; Exit clears `impersonating`, bumps the same
  generation counters, and returns to the team lead's own data.

### HarvestClient additions

Fetching a teammate's own bookings (Team tab stats, impersonation) needs
**zero new client code** — `list_all_time_entries(Some(member.harvest_user_id),
from, to)` already does this. The only new client method (already shipped)
is for the directory picker:

- `list_all_users()` — `GET /v2/users` (paginated), may return
  `HarvestError` on 403 for a non-admin token; caller treats that as "no
  suggestions."

`list_project_user_assignments` was scoped in an earlier draft of this
section but never implemented — see "Adding a team member" above.

No changes to `User` / `models.rs` are needed for v1 (no
`access_roles`/`permissions_claims` capture — see Out of scope).

## Error handling

- Suggestion-source failures (403, empty) degrade to "no suggestions,"
  never block manual add.
- A `TeamMember` with zero time entries in the queried period renders
  zero-value stats, not an error.
- A `TeamMember` with no carryover set for the current year still gets
  best-effort stats (missing carryover defaults to `0.0`, same as the
  existing own-account getters), flagged with a warning icon on the Team
  tab card rather than blocked or hidden.
- Impersonation exit is always available (banner button), even mid-error,
  so a failed fetch while impersonating can't strand the user off their
  own data.

## Testing

- Unit tests: per-member stats reuse with synthetic `TimeEntry` fixtures
  (confirms `year_to_date_balance`/`holiday_stats` produce identical
  results whether fed "my" entries+config or a `TeamMember`'s).
- Unit tests: directory picker cache/refresh/filter/pick behavior
  (`UserDirectoryCache` load/save round-trip, `DirectoryQueryChanged`
  filtering, `DirectoryPick` filling the manual fields) — already covered
  by existing tests from the roster-picker work; no new tests needed here
  for Impersonation itself.
- Unit tests (shipped, `src/app/tests.rs`): `FirstWorkDayDetected` sets
  `member.first_work_day` and seeds `carryover[year]` on `Ok(Some(date))`;
  leaves the member unset with no error banner on `Ok(None)`; sets the
  error banner (and leaves the member unset) on `Err`.
- Unit tests: for every mutating message on Day, Stats, and Vacation
  (add/edit/delete entry, start/stop timer, vacation booking, Stats
  overtime-adjustment add/delete), dispatch it with `impersonating:
  Some(id)` set and assert the relevant state is unchanged and no `Task`
  side effect is produced — this is the update-level guard from the
  Impersonation section above, enumerated one test per message so a future
  new mutating message that forgets the guard fails loudly instead of
  silently slipping through as an example nobody listed.
- Unit tests: Billable and Project Tracking nav tabs are disabled (or
  their nav messages no-op) while `impersonating.is_some()`, and neither
  page's generation counter is bumped by `ImpersonationStart`/
  `ImpersonationExit` — confirms the "not reachable at all" decision above
  rather than merely "reachable but inert."
- Unit tests: entering impersonation (`ImpersonationStart(id)`) and
  exiting it (`ImpersonationExit`) each bump `entries_gen`, `stats_gen`,
  and `vacation_gen` by exactly one; a stats/entries/vacation-loaded
  message carrying a pre-switch generation is ignored after the switch,
  mirroring the existing `member_stats_loaded_ignores_stale_generation`-
  style tests already in `src/app/tests.rs`.
- Unit tests: Settings and Team pages remain fully interactive (their
  mutating messages are unaffected by `impersonating` being set) —
  confirms the explicit non-gating decision above isn't accidentally
  broken by a shared guard applied too broadly.
- Integration tests (`#[ignore]`, gated on `HARVEST_TOKEN` +
  `HARVEST_ACCOUNT_ID`, following `tests/harvest_api.rs`'s existing
  pattern): `list_all_time_entries` called with `user_id: Some(...)` for a
  second real user (exercises the manager-scoped path this design relies
  on, including impersonation's re-scoped queries).
- `cargo build` must remain zero-warnings (existing project requirement).

## Out of scope (v1)

- Auto-detecting/suggesting Team Lead Mode from `permissions_claims`.
- An HR-style org chart; "team" is always whatever the lead manually adds.
- Editing a teammate's data while impersonating (read-only only).
- Any handling of the Work Day tab for teammates — permanently excluded,
  not deferred.
