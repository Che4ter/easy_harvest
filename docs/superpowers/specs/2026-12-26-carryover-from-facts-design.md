> **Status (2026-12-29):** history — shipped in 000b45f; design of `employment.json` and of carryovers that every computer calculates itself (changes ADR-0007)
Spec review: ready for the owner (2026-12-26, three independent rounds against the code)

# Carryover from facts: design

**Date:** 2026-12-26 · **Status:** built, not released · **Size:** project
Decision record: a new ADR-0008 replaces from [ADR-0007](../../decisions/0007-pensum-history.md) the point "The computed
carryover moves into the new file" and amendments 2 and 3. The pensum by date, the file of its own and extra vacation stay.

## Why

What a year leaves is a result: it follows from bookings, pensum, start day, corrections and the year before. Today this
result is stored in a shared file. So the app has to know for each stored result whether it is still right, two
computers have to agree on whose result counts, and a result has to survive the loss of what it was calculated from. Every
new way to change something needs an answer to all three questions.

Four causes lie behind this. The design removes each of them and does not add rules for their effects:

| Cause | Removed by | Shown by |
|---|---|---|
| A result is stored and shared | no new result is stored; `YearStart` cannot be written to a file | a doc test that must not compile (`YearStart` as JSON) |
| The same fact is in two places: the fields of older versions, typed days beside their hours | each fact has one home; the old fields are read once, at the import | `tests/structure`, measure `old-fields`: 0 |
| Pages and jobs collect their inputs in two ways | one function calculates, for pages, cards, settings and setup | the old functions are gone |
| Two files have to be saved together | no figure depends on two saves | a test for each second save that fails |

One stored result stays on purpose: the carryovers that v1.13.0 calculated. Nobody knows with which pensum it did that, so they are kept as fixed figures
until somebody has all years calculated again, and the banner has to say what does not count in them. They become fewer and no new ones come.

## Goals

- `employment.json` holds what a person entered or a company decided. It holds nothing that was calculated here.
- One function in `easy_harvest_core` calculates what each year starts with. Pages, team cards, settings and setup use it.
- A changed fact shows its effect at once, without a request to Harvest.
- The data folder has a schema version. An app that is too old for a folder says so and changes nothing in it.
- All past years are read from Harvest at each start and once a day, so a change made in Harvest itself counts in any year.
- Without a change by the user every balance stays what v1.13.0 shows, with one exception: a year for which v1.13.0 stored a zero after a failed
  request is calculated.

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

    { "own": {
        "first_work_day": "2024-03-01",
        "pensum": { "initial": 1.0, "changes": { "2026-07-01": {"percentage": 0.8} } },
        "vacation_days_per_year": { "initial": 25, "changes": { "2026": {"days": 27} } },
        "extra_vacation": { "next_id": 1, "years": { "2025": [ {"id": 0, "days": 5.0, "note": "Test Chamber 17"} ] } },
        "figures": { "2025": {"origin": "typed", "vacation_days": 3.0, "overtime_hours": 12.5} } },
      "members": { "4242": { … } } }

- The user and each member have the same type, `Employment`.
- `figures` are the fixed figures a year starts with. `typed`: entered by the user. `imported`: calculated by an older
  version and taken over. A figure is one value: of two computers that change the same one, the last save wins as a whole (the
  merge knows it by its `origin`). A figure typed in v1.13.0 has `vacation_hours` in place of `vacation_days`: the hours count with the pensum
  of 1 January, as today, until the user types it in this version.
- `vacation_days_per_year` has a whole number since the start and changes by year. A change is an object like that of the pensum, so that it can
  get another field later. Another number entered in the settings
  counts from the current year on, so a past year keeps its own (owner, 23 December). In the first year it replaces `initial`.
- `own` is left out while there is none: a `null` would let the first entry of one computer replace that of the other as a whole.

What stays where it is: the full-time week and the vacation tasks
(`settings.json`, `team_settings.json`), the user's corrections (`overtime_adjustments.json`), those of members
(`team_settings.json`).

### Rules for the file

| Case | What the app does |
|---|---|
| Two computers change it | three-way merge by field, as for all data files (`Tracked`); the merge has no rule for results |
| Field a newer version added | stays in the file |
| Damaged (also without a key this version always writes: `members`, `figures`, `changes`) or unreadable | no balance and no save, with "Try again" and "Start a new history" as today. The new one keeps a copy of the file, also of one that is whole JSON and lacks a key. A higher number in `schema.json` says that a newer version wrote it, see below |
| Missing although the settings say it exists | the same (`employment_since`), or `schema.json` is there |
| Missing, and neither of the two is there | first start of this version: everybody is imported |
| The user changes to a folder with data and without `settings.json` | the folder is not used and nothing is written there, as in the setup: the settings can be on their way |
| Missing or unreadable while the app runs | it goes on with what it has read and says so once. After a minute without the file a save writes it anew from memory, which is the best copy of the facts then |
| The user changes to an empty folder, and the folder in use cannot be reached, or a file with facts that the app has read there is missing | the folder is not used and nothing is written there: the copy would lack what the app still knows |
| `employment_since` or `schema.json` arrives in an app that has not seen the file yet | "missing" as above: before each import settings and team are read and it is asked again. Only a number that this run wrote itself, in a first save that failed, says nothing |
| The file arrives while the first one is being written | it is read, and the own changes are added to it |
| Entry of somebody who is not in the team | stays and counts nowhere; only "Remove" in this app deletes it, because v1.13.0 can save a team without a new member |
| Somebody has no entry although the file can be used | no figures; their pages say what helps: the pensum and the vacation days are not saved yet, or the entries of the member were removed |
| Member without an entry who had one since the start of the app | is not imported: another computer has removed them, and the team file follows |

`settings.json`, `team_settings.json` or `overtime_adjustments.json` that is there but cannot be read gives no balance either, with
the reason, until it has been read: when it goes missing meanwhile, nothing is known of what it held. The next start counts it as missing. A start without `overtime_adjustments.json` counts no corrections: most people have none. When the file of the team or of the corrections
goes missing or cannot be read while the app runs, it goes on with what it has read and says so once, until the file can be read again. After a minute
without the file a save writes it anew from memory, as for `employment.json`.

While the pensum is not known, the day page shows no target and no bar, and no page shows hours that depend on it. The old fields are those
of the import, so a target from them would look right and be wrong. Bookings, start and end of the day go on.

`employment_since` is in `settings.json` (it takes the place of the unreleased `pensum_history_since`) and in `team_settings.json`. It is only a mark: no
figure depends on it.

Each value has one home, and no figure depends on two saves. A form with values of two files saves
`employment.json` first. When the second file cannot be saved, the form says so and stays open; what is shown follows what
is saved, and pressing Save again saves the rest. A value counts in memory only once it is saved. So nothing has to be rolled back.

A setup in a folder without an entry for the user saves the settings first: with them alone the next start imports the same
person. So does a work profile that is saved in place of damaged settings: without them nobody is imported. A new member is saved in `employment.json` first, then in the team; "Add" again saves the rest. Somebody added again whose entry is still
there keeps it. When the typed pensum is another one than theirs today, the banner says `The earlier entries of Wheatley count again, with a pensum of
100 %. Change it on their card if that is wrong.` A removal whose entry could not be deleted is tried again at each look at the folder. The order is always `schema.json`, `employment.json`, `employment_since`.

### Schema version of the folder

`schema.json` in the data folder, for all files in it: `{ "version": 1 }`. The app knows the highest number it can read, from this version on 1.

| Number in the folder | What the app does |
|---|---|
| the same | goes on |
| lower | writes its number, then takes the files over to its own format, in steps that can be repeated after a crash |
| higher | writes nothing in the folder and shows one page in place of all others: `Update Easy Harvest first` · `A newer version on another computer has changed the files in this folder. Update the app on this computer, then go on.` with the button of the update, the link to all releases and `Choose another folder` |
| no file, and no `employment.json` | a folder of v1.13.0 or a new one: import, then 1 |
| no file, but `employment.json` | counts as 1 and is not written: a higher number may be on its way |
| there, but not readable or damaged | nothing is written, "Try again"; for a damaged one also "Use this folder anyway", which writes the number of this app after a question |

- It is checked at the start, when a folder is chosen, at each look at the folder, and right before each write into it. So an app that was open while the
  other computer was updated stops too. Bookings are in Harvest and are not concerned.
- The number goes up with everything that an older app cannot read or would damage: a new `origin`, a new kind of vacation in a figure, a decimal
  number of vacation days per year. Only a field that an older app can ignore does not raise it: it stays in the file.
- The file stays at 4 KiB or less, in every later version. Apps that are released read no more of it: a larger file looks damaged to them, and they
  offer "Use this folder anyway" in place of the page for a higher number.
- That page looks for a new version once an hour, also for test versions, whatever the setting says: a test version may have raised the number.
- v1.12.0 and v1.13.0 do not know the file, see [Older versions](#older-versions).

### Import from an older version

By itself at the first start of the new version, nobody has to do anything. Once per person without an entry, from `settings.json` or `team_settings.json`:

- pensum, start day and vacation days per year as they are; a start day outside the years 1950 to 2100 (v1.13.0 stores `01.02.25` as the year 25)
  counts as unknown, so the app asks for it;
- carryovers entered by the user become `typed` and keep their hours, calculated ones become `imported` in days, with the pensum of
  this moment as in v1.13.0;
- the zero of the first work year, and other zeros when a start day is known, are left out and calculated: v1.13.0 also wrote a zero after a failed
  request. A right zero comes out as zero again.

The import never replaces an entry: the file is read again right before.

## Calculation

    start(first year)  = the figure of that year, else 0
    start(year + 1)    = the figure of year + 1, else what is left of (year, start(year), facts, bookings of year)

- The first year is that of the start day. Without a start day nothing is calculated: only the figures count, and a year without
  one starts with 0, as in v1.13.0. That 0 is known and nothing is loaded for it. The yellow bar and the card of a member ask for the day.
- What is left of a year: `start + booked − expected + corrections` in hours, and
  `entitlement + extra days + start − taken` in days, with the functions that are there (`year_overview`, `holiday_stats`). They take
  `BookedHours` in place of `TimeEntry` lists.
- A figure before the first year stays in the file. It counts on the page of its own year only and is carried nowhere.
- A year whose bookings are not loaded gives no result, and neither do the years after it, up to the next figure. "Not
  loaded" is never an empty year.
- For a year before the first one or after this one only a figure counts, else 0, as today. Corrections of a year before the first one count
  in that year, its extra days do not, also as today.

```rust
/// easy_harvest_core::booked: what a person booked, by day and task. No notes, no names.
pub struct BookedHours { /* Date -> task id -> hours */ }
/// easy_harvest_core::carryover
pub struct Facts<'a> { pub employment: &'a Employment, pub weekly_hours: f64,
                       pub vacation_tasks: &'a [i64], pub adjustments: &'a BTreeMap<i32, f64> }
pub struct YearStart { pub vacation_days: f64, pub overtime_hours: f64, pub origin: Origin }  // of a known year
pub enum Origin { Nothing, Typed, Imported, Calculated }
pub struct YearStarts { /* by year */ }
impl YearStarts { pub fn start_of(&self, year: i32) -> Option<YearStart>; }   // None means only: not loaded
pub fn year_starts(facts: &Facts<'_>, booked: &BTreeMap<i32, BookedHours>, this_year: i32) -> YearStarts;
```

The app keeps no result, also not in memory: `year_starts` runs when a page is drawn. The plan measures it. The limit is
5 ms for a team page of 20 members with ten years each, in a release build; above that the result is kept until a message changes something.

### When an imported figure goes

An imported figure is what v1.13.0 showed. It is a fixed figure like a typed one: it counts until somebody removes it, and no change removes it by the
way. It goes with

- its delete button;
- "Recalculate All", with a start day: all imported figures but that of the first year. The button also gives all past years today's vacation days
  per year, as today. Without a start day the button changes nothing;
- a start day after 1 January: the figure imported into that year, because nothing is carried into it. One carried into a 1 January that is
  entered for the first time becomes typed, as today, but not when the figures are those of another person (`FiguresOf::Another`).

Whenever something is changed in the app for a year before an imported figure (pensum, extra days, a figure, a correction, a booking, the start day, the
full-time week, the vacation tasks), the banner says that it does not count in that figure and names "Recalculate All". This is the line that late bookings
have today. For the full-time week and the lead's vacation tasks it names the members too. Without a start day it asks for the right figure. So somebody
who enters several old changes of the pensum presses the button once at the end.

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

There is no operation side by side. Whoever uses several computers updates all of them.

- **From v1.13.0 to this version** everything is taken over by itself at the first start.
- **On the computer that is not updated yet** v1.12.0 and v1.13.0 say at their start that there is a new version, once it is a stable one. They are
  released, so no other text is possible there. This version leaves the old fields as they were at the import, so they go on working, but the two
  computers no longer show the same balance.
- **What an older version can still undo.** It writes files from its memory. The full-time week, the vacation tasks, the corrections and the team list are in files
  both use, so it can put values of before back there, as today. What is in `employment.json` it cannot reach.
- **On the updated computer** the app notices that an older version still saves here: it drops `employment_since` from the file it saves.
  Then the banner says `An older version of Easy Harvest is still used with this folder. Update it on your other computers. What is changed there in pensum,
  start day, vacation days or carryover does not count here, and it can undo changes of the full-time week, the vacation tasks, corrections and the
  team.` Closing it notes the field again, so the next save of an older version is told again.
- **From this version on** the older of two computers says so itself, by the [schema version](#schema-version-of-the-folder).

The old fields are named in one module, `import`. A new member and a new folder get them once with the values of that moment, because v1.13.0 takes a
file without them for a damaged one. Bookings, start and end times, corrections, the full-time week and the vacation tasks go on in the files both
versions use.

## Screens, actors and data flow

There is one actor, the person at the computer. A team lead sees members on the same pages, read-only.

| Flow | Screen (new/existing) | Route, access scope | Actor, where checked | Reads from | Writes through, dedupe key | Updated by (topic, message) | Reference module, difference |
|---|---|---|---|---|---|---|---|
| See the balance | `stats_view` (existing) | Overtime page | user, `shown_person` | `year_starts` (new) | nothing | bookings loaded | `stats`, figures are calculated when drawn |
| See the vacation left | `vacation_view` (existing) | Vacation page | user, `shown_person` | `year_starts` (new) | nothing | bookings loaded | `vacation`, as above |
| See the team | `team_view` (existing) | Team page | team lead, `team_lead_mode` | `year_starts` (new) | nothing | bookings loaded | `team`, as above |
| Enter a fact | `settings_view` (existing) | Settings, card of a member | user | `Employment` (new) | `Tracked`, one entry per person and date or year | the file at each look | `form`, without stale marks |
| Be told that this app is too old | `schema_view` (new) | in place of all pages | user | `schema` (new) | nothing | each look at the folder | `update_channel_view`, the button of the update |
| Check before saving | `setup_view` (existing) | last page of the setup | user | `year_starts` (new) with the draft | nothing | bookings loaded | `preview`, other numbers need no new request |

## What users notice

- A change in Harvest for any past year counts from the next day on, except before a typed or imported figure.
- A year for which v1.13.0 stored a zero gets its calculated figure at the first start.
- After each start the balance waits for the past years, a second or two for the user (estimated, two or three requests). The first time with a
  whole team takes longer. Another computer sees a late booking at its next start, on the next day or after "Refresh".
- "Carryover is not up to date" and "Carryover is being updated" are gone. A lost start day changes nothing.
- The start day of a member can be changed but no longer emptied, as for the user today.
- All computers have to be updated, one after the other: the sync of the folder has to be finished before the next one starts the new version. A pensum, start day, vacation days or carryover changed in an older version after the update has to be entered here
  again; the banner says so.
- A changed pensum before a figure taken over from v1.13.0 counts after "Recalculate All". The banner says so.
- Only figures have a delete button. A calculated year had one too; it calculated the year with today's vacation days, which "Recalculate All" does.

## Structure and what goes

| Crate | New | Goes |
|---|---|---|
| `easy_harvest_core` | `booked`, `carryover`, `state::employment` with all changes to it as methods | `state::pensum_history` (`ComputedCarryover`, `CalculatedWith`, `TypedVacation`) |
| `easy_harvest_store` | `employment`, `schema` | `pensum_history`, `take_back`, the rules for results in `merge` (`keeps_users_carryover` too) |
| app | `past_years` (loading) | `pensum/due`, `pensum/take_back`, `pensum/adopt`, `pensum/old_fields`, the jobs in `carryover`, `late_booking` except for its line, `try_out` |

`easy_harvest_core` stays free of I/O and clock. No new dependency, no `unsafe`, no new target, lints unchanged. Errors: the store keeps
`StoreError` and gets one variant for a folder of a newer version. Requests use the runtime, the timeouts and the limits of the client; each belongs
to its person and stops when it is replaced. Time and Harvest are given to the tests as today (`now`, stub server).

## Testing

- `year_starts` as a table: start in mid-year, typed and imported figures at each place of the chain, a year not loaded, a pensum
  change in mid-year, extra days, corrections, days owed, no start day, hours typed in v1.13.0 before the pensum is corrected.
- An imported figure: what removes it, with and without a start day, and one line in the banner for each other change.
- Against v1.13.0: without a change of pensum and with the same figures every balance is the same.
- Two computers in random order (`any_order`): whatever is done, both show what `year_starts` gives for the facts in the files, and
  after the last look neither writes any more.
- Schema version: each row of its table; with a 2 in the folder every way to write a file there writes nothing, also when the 2 arrives while the
  app is open.
- Files: one fixture for `employment.json`, a field added by a newer version stays, v1.13.0 saves
  what it had in memory: the line in the banner and no other figure. v1.13.0 still reads every file.
- Each second save that fails: what is shown is what the files say.
- Existing tests keep their expected figures. Tests that check notes, marks or rollbacks go together with what they check; each
  removed one is listed in its commit with the rule that makes it unnecessary.

## Known limits (release notes)

- A sync program can bring the files of a newer version before `schema.json`. Until that arrives, the older app does not know.
- Somebody who goes back to v1.13.0 finds the pensum, start day and carryovers of the day of the update.
- A computer that is updated while the folder is not synced imports a second time. The sync program then keeps one of two files, and the other, with what was
  entered there, is its conflict copy.
- A correction saved by an older version alone gives no line in the banner.
- A start without `overtime_adjustments.json` counts no corrections. If the file arrives later, the figures follow.
- Corrections deleted on another computer come back when the file goes missing before this one has seen that, and a correction is saved here after a
  minute without the file.
- If the app ends between the write of `schema.json` and that of `employment.json` at the first start, the next start says that the file is missing. Nothing is
  lost: "Start a new history" takes everything over.
- If it ends before both `employment_since` are written, or a sync program brings `employment.json` before `settings.json` or `team_settings.json`, the app
  says once that an older version is still used. The figures are right, and closing the line settles it.

## Open decisions

None. For the owner to confirm: imported figures stay until somebody removes them, and all computers are updated in place of an operation side by side.

Decided by the owner on 26 December: past years are read at each start and once a day; the first start may take longer and shows its progress.
