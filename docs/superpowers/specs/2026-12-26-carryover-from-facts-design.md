> **Status (2026-12-26):** current — draft | design of `employment.json` and of carryovers that every computer calculates itself (changes ADR-0007)
Spec review: ready for the owner (2026-12-26, two independent rounds against the code)

# Carryover from facts: design

**Date:** 2026-12-26 · **Status:** draft, nothing is built · **Size:** project
Decision record: a new ADR-0008 replaces from [ADR-0007](../../decisions/0007-pensum-history.md) the point "The computed
carryover moves into the new file" and amendments 2 and 3. The pensum by date, the file of its own and extra vacation stay.

## Why

What a year leaves is a result: it follows from bookings, pensum, start day, corrections and the year before. Today this
result is stored in a shared file. So the app has to know for each stored result whether it is still right, two
computers have to agree on whose result counts, and a result has to survive the loss of what it was calculated from. Every
new way to change something needs an answer to all three questions.

If only facts are shared, none of these questions exists. The same facts and the same bookings give the same figure on every
computer, and a figure cannot be out of date because nobody keeps it.

## Goals

- `employment.json` holds what a person entered or a company decided. It holds nothing that was calculated, with one
  exception while older versions are in use: what was written for them.
- One function in `easy_harvest_core` calculates what each year starts with. Pages, team cards, settings and setup use it.
- A changed fact shows its effect at once, without a request to Harvest.
- All past years are read from Harvest at each start and once a day, so a change made in Harvest itself counts in any year.
- Without a change by the user every balance stays what v1.13.0 shows.

## Non-goals

- New functions. Lists, forms and buttons stay as they are.
- A history of the full-time week. It stays one number that counts for all years.
- A result that is kept on the disk, see [Approaches](#approaches).
- A warning about the conflict copies a sync program leaves, and splitting `EasyHarvest`. Both are separate work.

## Approaches

1. **Keep stored results and tidy the rules.** Smallest change, but the three questions above stay.
2. **Share facts, keep the bookings of past years in memory.** Everything else is calculated when it is asked for. After each
   start the balance waits for the past years. **Chosen.**
3. **As 2, and keep the bookings on the disk of each computer.** The balance is there at once, but there is one more file with
   personal data that has to be deleted at log out and compared with Harvest. Not now: the overtime page needs an answer
   from Harvest anyway, and past years need few requests (below). To be decided again if the wait is too long in practice.

## Data

### `employment.json` in the data folder

It takes the place of `pensum_history.json`, which no released version wrote.

    { "version": 1,
      "own": {
        "first_work_day": "2024-03-01",
        "pensum": { "initial": 1.0, "changes": { "2026-07-01": {"percentage": 0.8} } },
        "vacation_days_per_year": { "initial": 25, "changes": { "2026": 27 } },
        "extra_vacation": { "next_id": 1, "years": { "2025": [ {"id": 0, "days": 5.0, "note": "Test Chamber 17"} ] } },
        "figures": { "2025": {"origin": "typed", "vacation_days": 3.0, "overtime_hours": 12.5} },
        "written": { "percentage": [1.0, 0.8], "first_work_day": ["2024-03-01"], "vacation_days_per_year": [25, 27],
                     "typed": { "2025": [ {"holiday_hours": 24.6, "overtime_hours": 12.5} ] } } },
      "members": { "4242": { … } } }

- The user and each member have the same type, `Employment`.
- `figures` are the fixed figures a year starts with. `typed`: entered by the user. `imported`: calculated by an older
  version and taken over. A figure is one value: of two computers that change the same one, the last save wins as a whole (the
  merge knows it by its `origin`). A figure typed in v1.13.0 has `holiday_hours` in place of `vacation_days`: the hours count with the pensum
  of 1 January, as today, until the user types it in this version.
- `vacation_days_per_year` has a number since the start and changes by year. Another number entered in the settings
  counts from the current year on, so a past year keeps its own (owner, 23 December). In the first year it replaces `initial`.
- `written` holds every value this version wrote into the fields of older versions, or was told to ignore there, see
  [Older versions](#older-versions). Lists of two computers are joined. It goes with those versions.
- `own` is left out while there is none: a `null` would let the first entry of one computer replace that of the other as a whole.

What stays where it is, because older versions write it too and cannot lose it: the full-time week and the vacation tasks
(`settings.json`, `team_settings.json`), the user's corrections (`overtime_adjustments.json`), those of members
(`team_settings.json`).

### Rules for the file

| Case | What the app does |
|---|---|
| Two computers change it | three-way merge by field, as for all data files (`Tracked`); the merge has no rule for results |
| Field a newer version added | stays in the file |
| `version` above 1, checked while the file is parsed, so also by the read before each save | not used and not written: `a newer version of Easy Harvest wrote it. Update the app` |
| Damaged or unreadable | no balance and no save, with "Try again" and "Start a new history" as today |
| Missing although the settings say it exists | the same (`pensum_history_since` in `settings.json` gets the name `employment_since`) |
| Missing, never written | first start of this version: everybody is imported |

`settings.json`, `team_settings.json` or `overtime_adjustments.json` that is there but cannot be read gives no balance either, with
the reason. A missing `overtime_adjustments.json` means no corrections: most people have none.

Each value has one home, and nothing in one file depends on what was saved in another. A form with values of two files saves
`employment.json` first. When the second file cannot be saved, the form says so and stays open; what is shown follows what
is saved, and pressing Save again saves the rest. A value counts in memory only once it is saved. So nothing has to be rolled back.

A setup in a folder without an entry for the user saves the settings first: with them alone the next start imports the same
person. `employment_since` is written only after `employment.json` was.

### Import from an older version

Once per person without an entry, from `settings.json` or `team_settings.json`:

- pensum, start day and vacation days per year as they are;
- carryovers entered by the user become `typed` and keep their hours, calculated ones become `imported` in days, with the pensum of
  this moment as in v1.13.0;
- the zero of the first work year, and other zeros when a start day is known, are left out: v1.13.0 also wrote a zero after a
  failed request.

The import never replaces an entry: the file is read again right before.

## Calculation

    start(first year)  = the figure of that year, else 0
    start(year + 1)    = the figure of year + 1, else what is left of (year, start(year), facts, bookings of year)

- The first year is that of the start day. Without a start day nothing is calculated: only the figures count, and a year without
  one starts with 0, as in v1.13.0. That 0 is known and nothing is loaded for it. The yellow bar and the card of a member ask for the day.
- What is left of a year: `start + booked − expected + corrections` in hours, and
  `entitlement + extra days + start − taken` in days, with the functions that are there (`year_overview`, `holiday_stats`). They take
  `BookedHours` in place of `TimeEntry` lists.
- Figures before the first year stay in the file and count nowhere.
- A year whose bookings are not loaded gives no result, and neither do the years after it, up to the next figure. "Not
  loaded" is never an empty year.
- For a year before the first one or after this one only a figure counts, else 0, as today.

```rust
/// easy_harvest_core::booked: what a person booked, by day and task. No notes, no names.
pub struct BookedHours { /* Date -> task id -> hours */ }
/// easy_harvest_core::carryover
pub struct Facts<'a> { pub employment: &'a Employment, pub weekly_hours: f64,
                       pub vacation_tasks: &'a [i64], pub adjustments: &'a BTreeMap<i32, f64> }
pub struct YearStart { pub vacation_days: f64, pub overtime_hours: f64, pub origin: Origin }  // of a known year
pub enum Origin { Nothing, Typed, Imported, Calculated }
pub struct YearStarts { /* by year */ }
impl YearStarts { pub fn into(&self, year: i32) -> Option<YearStart>; }   // None means only: not loaded
pub fn year_starts(facts: &Facts<'_>, booked: &BTreeMap<i32, BookedHours>, this_year: i32) -> YearStarts;
```

The app keeps no result, also not in memory: `year_starts` runs when a page is drawn. The plan measures it. The limit is
5 ms for a team page of 20 members with ten years each, in a release build; above that the result is kept until a message changes something.

### When an imported figure goes

An imported figure is what v1.13.0 showed, so nothing removes it by itself. With a start day it goes when the user

- presses "Recalculate All": all but that of the first year. The button also gives all past years today's vacation days per year, as today;
- changes a fact of a past year in `employment.json`: pensum, extra days, a typed figure, or deletes a figure. Then every imported figure
  after the first year that differs goes, up to the next typed one;
- enters a start day or another one: all of them. One carried into a 1 January that is entered for the first time becomes typed, as today, but
  not when the figures are those of another person (`FiguresOf::Another`).

One function finds the first year that differs by comparing the facts of each year before and after a change. So a change that
has no effect, such as a pensum before the start day, removes nothing. A typed figure whose fields are saved untouched stays as it is, also one
in hours.

Everything else leaves it: a booking, a correction, another full-time week, other vacation tasks. When this is changed in the app for a year
before an imported figure, the banner says that it does not count and names "Recalculate All", as for bookings today; for the full-time week and the
lead's vacation tasks it names the members too. v1.13.0 also leaves the user's figures; those of members it calculates again after another
full-time week.

Without a start day nothing removes an imported figure except its delete button. The banner then asks for the right figure, as today, because
"Recalculate All" would change nothing.

### Loading the past years

One request per person for the whole time from the first year to 31 December of last year. Harvest sends 2000 entries per page:
at three entries a day this is about three years. Five past years are two requests, ten members twenty. Harvest allows
100 in 15 seconds. An entry that comes twice, because something was booked between two pages, counts once (by its id).

There is one condition, checked after each message: **a past year is needed, is not loaded or due to be read again, and no request runs for it.** So it does not
matter why it is missing: start, log in, another folder, a new member, an earlier start day, a file from another computer. Members are needed
in team lead mode. After an error the next try waits five minutes, then an hour each.

What is loaded is due to be read again on the first tick of a new day, after "Refresh" by the user or "Recalculate All", after an own booking of a past
year was made, changed or deleted, and at the end of a correction of bookings. Until the answer comes the
bookings before count, and only an answer ends it: after an error the tries go on as above. What a page loads for its own year counts for a past
year only when it was asked for in a later year, so an unfinished December is not taken for a whole one.
Members are read one after the other, as today. A newer request replaces the one that runs; its answer is dropped.

| Place | While a needed year is not loaded | After an error |
|---|---|---|
| Overtime, Vacation | `Loading earlier years…` in place of the balance | the reason in the banner, `Earlier years are missing` and "Refresh" in place of the balance |
| Team page | each card as above, on top `Loading earlier years… 3 of 10` | as above, per card |
| Carryover cards in the settings | the figures; for the other years `…` | the figures; the other years with `not loaded` |
| Last page of the setup | as today: `Preview::Slow` after ten seconds | as today: the reason, saving is possible |

A year that starts with a figure needs nothing before it and is shown at once.

Years without bookings (`empty_years`) are found as today, but from the bookings themselves: the years from the start day to the first one with
bookings, each with less than 5 % of its expected hours, together at least four missing weeks, and none when a typed figure follows. The guesses
for figures of older versions go.

## Older versions

v1.12.0 and v1.13.0 share the folder for a while. They never touch `employment.json`. One module, `old_versions`, is
the only one that names the old fields; `tests/structure` checks it. The other modules read `Employment`.

**From here to there.** The old fields get the percentage and the vacation days of today, the start day, the typed figures and the start of each
known year, both in hours. The first four are written whenever the file holds an outdated value: all computers write the same there. The starts of
calculated years are written only when the own result changed since the last copy of this session and the file says something else. So two
computers with different bookings write at most once per load each, and never answer each other. A field with an open question (below) is not
written.

**From there to here.** A field was changed by an older version when it is neither what the facts say now nor in `written`. Older versions write
what they have in memory, so an outdated value is the normal case and is no change. An empty or missing field says nothing. The app goes on with
its facts and asks, as for the pensum today:

| Changed there | Text | "Use" |
|---|---|---|
| pensum | as today | as today, with a date |
| start day | `"Counts from" was changed to 01.03.2024 in an older version.` | is the start day |
| vacation days per year | `The vacation days per year were changed to 27 in an older version.` | count from this year on |
| typed carryover | `The carryover into 2026 was changed to 3 days and 12.5 h in an older version.` | is a typed figure, with its hours |

"Ignore" adds the value to `written` and writes the copy again. The question follows from the two files, so it goes by itself when the other file arrives. The merge keeps
its rule that an automatic copy never replaces a carryover typed meanwhile (`keeps_users_carryover`).

The copy goes with the first stable version after 1.14; the import stays longer.

## Screens, actors and data flow

There is one actor, the person at the computer. A team lead sees members on the same pages, read-only.

| Flow | Screen (new/existing) | Route, access scope | Actor, where checked | Reads from | Writes through, dedupe key | Updated by (topic, message) | Reference module, difference |
|---|---|---|---|---|---|---|---|
| See the balance | `stats_view` (existing) | Overtime page | user, `shown_person` | `year_starts` (new) | nothing | bookings loaded | `stats`, figures are calculated when drawn |
| See the vacation left | `vacation_view` (existing) | Vacation page | user, `shown_person` | `year_starts` (new) | nothing | bookings loaded | `vacation`, as above |
| See the team | `team_view` (existing) | Team page | team lead, `team_lead_mode` | `year_starts` (new) | nothing | bookings loaded | `team`, as above |
| Enter a fact | `settings_view` (existing) | Settings, card of a member | user | `Employment` (new) | `Tracked`, one entry per person and date or year | the file at each look | `form`, without stale marks |
| Answer a change of an older version | `settings_view` (existing) | Settings | user | `written` (new) | `Tracked` | both files | `old_fields`, three more fields |
| Check before saving | `setup_view` (existing) | last page of the setup | user | `year_starts` (new) with the draft | nothing | bookings loaded | `preview`, other numbers need no new request |

## What users notice

- A change in Harvest for any past year counts from the next day on, except before a typed or imported figure.
- After each start the balance waits for the past years, a second or two for the user (estimated, two or three requests). The first time with a
  whole team takes longer. Another computer sees a late booking at its next start, on the next day or after "Refresh".
- "Carryover is not up to date" and "Carryover is being updated" are gone. A lost start day changes nothing.
- The start day of a member can be changed but no longer emptied, as for the user today.
- What is changed in v1.13.0 after the update (start day, vacation days, typed carryover) counts here once the user presses "Use". A typed carryover
  deleted there comes back, and a value set back there to one of before is taken for an outdated one.
- A correction, another full-time week or other vacation tasks no longer replace an imported figure. The banner names "Recalculate All".
- Only figures have a delete button. A calculated year had one too; it calculated the year with today's vacation days, which "Recalculate All" does.

## Structure and what goes

| Crate | New | Goes |
|---|---|---|
| `easy_harvest_core` | `booked`, `carryover`, `state::employment` with all changes to it as methods | `state::pensum_history` (`ComputedCarryover`, `CalculatedWith`, `TypedVacation`) |
| `easy_harvest_store` | `employment` with the version check | `pensum_history`, `take_back`, the rules for results in `merge` (`keeps_users_carryover` stays with the copy) |
| app | `past_years` (loading), `old_versions` | `pensum/due`, `pensum/take_back`, `pensum/adopt`, `pensum/old_fields`, the jobs in `carryover`, `late_booking` except for its line, `try_out` |

`easy_harvest_core` stays free of I/O and clock. No new dependency, no `unsafe`, no new target, lints unchanged. Errors: the store keeps
`StoreError` and gets one variant for a newer version. Requests use the runtime, the timeouts and the limits of the client; each belongs
to its person and stops when it is replaced. Time and Harvest are given to the tests as today (`now`, stub server).

## Testing

- `year_starts` as a table: start in mid-year, typed and imported figures at each place of the chain, a year not loaded, a pensum
  change in mid-year, extra days, corrections, days owed, no start day, hours typed in v1.13.0 before the pensum is corrected.
- When an imported figure goes: each change of the list above, with and without a start day, and each that leaves it.
- Against v1.13.0: without a change of pensum and with the same figures every balance is the same.
- Two computers in random order (`any_order`): whatever is done, both show what `year_starts` gives for the facts in the files, and
  after the last look neither writes any more.
- Files: one fixture for version 1, version 2 refused at the start and before a save, a field added by a newer version stays, v1.13.0 saves
  what it had in memory: no question and no other figure. The two files arrive in either order: no question stays.
- Each second save that fails: what is shown is what the files say.
- Existing tests keep their expected figures. Tests that check notes, marks or rollbacks go together with what they check; each
  removed one is listed in its commit with the rule that makes it unnecessary.

## Known limits (release notes)

- As in ADR-0007, somebody who goes back to v1.13.0 sees its balance with one pensum.
- Two computers that import at the same moment while the folder is not synced can bring imported figures back that one of them
  has just removed. "Recalculate All" removes them.
- Without `overtime_adjustments.json` the app counts no corrections. If the file arrives later, the figures follow.

## Open decisions

1. Imported figures: as in [When an imported figure goes](#when-an-imported-figure-goes). Recommended.
2. The copy for older versions goes with the first stable version after 1.14. Recommended.

Decided by the owner on 26 December: past years are read at each start and once a day; the first start may take longer and shows its progress.
