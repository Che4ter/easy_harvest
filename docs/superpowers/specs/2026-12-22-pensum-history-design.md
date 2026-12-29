> **Status (2026-12-29):** history — shipped in d301d4b; design of the pensum history and of half vacation days (ADR-0007); what it says about the carryover and its file is replaced by [2026-12-26-carryover-from-facts-design.md](2026-12-26-carryover-from-facts-design.md)

# Pensum history and half vacation days: design

**Date:** 2026-12-22
**Status:** built (2026-12-23), not released. Approved by the owner (2026-12-22) and amended while planning and building; the text says what is built.
Decision record: [ADR-0007](../../decisions/0007-pensum-history.md)
**Size:** project

## Why

The app knows one work percentage. Changing it re-rates every past day: going from 100 % to 80 % on 1 July shows
about 200 h of overtime that nobody worked (202.5 h in 2024 at 41 h a week). The owner prepares a company-wide rollout, where people change their pensum
and must be able to trust the balance. The owner asked for a field to enter a change, so that a history builds up.

Related, decided by the owner the same day: vacation on a half working day (24 and 31 December, 1 May if listed as half) books
half a day. Today the booking skips these days although half a day is still expected, which leaves undertime.

## Goals

- A pensum change is entered with a date. Days before it keep the old target, days from it on get the new one.
- Past changes can be added later, future ones in advance; a wrong one can be corrected or deleted.
- Overtime, vacation, carryover, day target and vacation booking use the pensum of the day they are about.
- The same for each team member.
- Vacation booked on a half holiday is half a day.

## Non-goals

- A history of the full-time weekly hours or of the vacation days per year. Changing the weekly hours stays retroactive; the screen says so.
  Another number of vacation days counts for the current year and every year without a computed carryover. A past year that was already
  calculated keeps the number it was calculated with, until "Recalculate All" or until its carryover is deleted.
  A row can get its own weekly hours later without breaking the file.
- Sharing the history between a member's app and the lead's app. Each keeps its own; the member card says so.
- A pensum spread unevenly over the week (for example Fridays off). As today, the daily target is weekly hours × pensum ÷ 5.
- Reading the pensum from Harvest.
- Unpaid leave (owner decision 2). A pensum is 1 to 100 %, as today; there is no 0 %.

## Anti-goals

- A balance that changes without the user having changed anything.
- A history that disappears because an older version or a second machine saved its files.

## Constraints

- v1.12.0 and v1.13.0 drop fields they do not know when they save `settings.json` or `team.json`, and may share the data folder.
- Core stays free of I/O and clock access; new files stay under the size limit.

## Approaches

1. **List in `settings.json` / `team.json`.** One file, but any save by an older version deletes the list. Ruled out by the anti-goal.
2. **Own file `pensum_history.json`; the old fields keep today's value.** Older versions never touch it and keep working with today's
   pensum. Costs a second file and a rule for the case that an older version changes the old field. **Chosen.**
3. **Close the balance at the change** (store the balance at the date, start a new period). Little code, but a wrong date cannot be
   corrected and late bookings before the date are lost, as with carryover today.

The owner chose the visible design (list with dates) on 2026-12-22; approach 2 is the author's call.

## Data

`pensum_history.json` in the data folder, one entry for the user, one per team member:

    { "own": { "initial": 1.0, "changes": { "2026-07-01": {"percentage": 0.8} }, "mirrored": 0.8,
               "carryover": { "2026": {"vacation_days": 3.0, "overtime_hours": 12.5, "adopted": false} }, "recalculate_from": null },
      "members": { "4242": { ... } } }

- `initial` applies before the first change. `changes` has one entry per date, 1 to 100 %. (A map, so that
  changes made on two computers merge by date.)
- **Computed carryover lives here, vacation in days.** v1.13.0 fills a missing year with today's pensum, so an unmarked value in the old
  files cannot be trusted once a change exists. The first start takes the existing values over (hours ÷ daily hours); after that only
  values typed by the user (`is_user_defined`) are read from the old files. The old files get a copy in hours (days × daily hours on 1 January).
- **`mirrored`** is the pensum this app last wrote into the old field `work_percentage`; it writes today's pensum there on save, at start and at
  midnight. If the old field matches neither `mirrored` nor the pensum before or after the latest change, something else changed it: the app
  keeps its history, leaves the old field alone and shows "Your pensum was changed to 60 % outside this version. Add it with its date under
  Settings → Pensum." with "Ignore".
- **A computed carryover remembers the vacation days per year** it was calculated with (`vacation_days_per_year`; an adopted one gets the number
  set when it is taken over, because nobody knows it later). Someone who gets 27 days from this year on must not find extra days from past years.
- **`computed_for`** (`first_work_day`, `weekly_hours`) says what the computed carryover was calculated with. If the settings differ at start,
  someone corrected them in v1.13.0 or on another computer: the years are calculated again instead of the old values coming back.
- **Unreadable is not empty.** With an unreadable or corrupt file the app shows no balance and writes no carryover; the Pensum section
  then offers "Try again" and "Start a new history". `settings.json` gets
  `pensum_history_since`, so that a file not yet synced is noticed as well (v1.13.0 drops the marker; then this one check is missing).
- Common rules for data files apply: never saved over an unreadable file, re-read before saving. The file is added to the list that is copied when
  the data folder changes (`migrate.rs`) and to `reload_stores_from`. Deleting a team member deletes the entry,
  also when another computer deleted them: they were in the team this session knew and are missing in a team file that was really read.
- **An entry of someone who is not in the team stays**, in the file and in memory, and is used when the member appears in the team file:
  the history may be synced before the team file. Adding a member by hand starts a new entry.

## Calculation

Two functions replace the single `expected_hours_per_day`, and are not mixed:

- `daily_hours(date)` = weekly hours × pensum on that date ÷ 5. Converts between hours and days.
- `target(date)` = `daily_hours(date)`, minus public holiday credit, 0 on weekends. What is expected that day.

| Place | Rule |
|---|---|
| Expected hours of a range (month, year) | sum by part between two changes; public holidays credited with `daily_hours` of their date |
| Day view (`recompute_expected_hours`) | `target` of the shown date, of the member when viewing a member |
| Vacation taken and booked (statistics, vacation page, team) | each entry's hours ÷ `daily_hours` of its date; weekend entries count as today |
| Vacation booking | full day: `target(date)`; half day: half of `daily_hours`; on a half holiday both are half of `daily_hours` |
| Vacation entitlement | a number of days; days not taken stay days when the pensum changes (owner decision 1). `first_work_day` prorates as today |
| Carryover into year N | vacation days and overtime hours at the end of N-1 |
| Hours shown next to a choice, profile summary, holiday list | `daily_hours` of the date shown, or of today |
| Hours behind the vacation days (vacation page, Carryover card, member card, list after a change) | used and planned: the entries as booked; remaining and carried: the days × `daily_hours` of today |

**Recalculation.** Adding, editing or deleting a change sets `recalculate_from` to the year of the earliest affected date. The app loads each year
from there to last year, starting with that year's existing carryover (no first work day needed), and replaces all years together at the end.
Until then the old values stay, with the note "Carryover is being updated". After a failure or restart the mark is still there and it runs
again. Results of requests started before the change are dropped, including the statistics page, which also writes carryover today.
Last year is also computed again at each start, so that late bookings count. **Not for a value taken over from the old files** (`adopted`):
someone who changed the old field in the past would get last year re-rated with today's pensum, a balance that moves although nobody
changed anything. Such a value is replaced only by a recalculation the user starts, or by a pensum change that affects it.

**What the user is told after saving a change**, because the app cannot know which is right:

- vacation already booked on or after the date with the old hours ("03.08.2026 to 07.08.2026: 8.20 h per day, now 6.56 h"), with "Correct 5 bookings in Harvest";
  a booking that may be right already has its own button; locked entries are only listed;
- manual overtime adjustments and typed carryovers in the affected years, which may have been workarounds for the missing history.

## Screen

Settings → Profile. The label is "Pensum" everywhere (today also "Work percentage").

    Pensum
      since start          100 %    8.2 h/day      Edit
      from 01.07.2026       80 %    6.6 h/day      Edit   Delete
      [ + Pensum change ]

    Valid from  [ 01.07.2026 ]    New pensum  [ 80 ] %
    From 1 July 2026 you work 6.6 h per day instead of 8.2 h. All other days stay as they are.
                                                       [ Cancel ]  [ Save ]

- Proposed date: the first of next month. A date needs four year digits, must be after the first work day if one is set, and can exist once.
- The row in force today is marked; a future one says "planned".
- Changes before the first work day stay in the list when that date moves later. The last one before it is in force from the first work day
  on; only one that is followed by another on or before that day is marked inactive.
- The text under the form compares the pensum before and after the save, day by day from the first work day on, and names every period that
  changes with its old and new hours. It is a warning when past days change, and says so when no work day changes. For a new change with the
  pensum that already holds it adds the order: save this change first, then edit the row before it ("since start").
- The setup wizard keeps its one field; it sets `initial` only when no history exists. After reconnecting it shows the pensum read-only.
- The profile form no longer writes the pensum; the list does. The team member card gets the same list.

## Testing

- Worked numbers at 41 h: two changes in July 2026 (80 % on the 1st, 60 % on the 15th) expect 129.56 h; 100 % to 80 % on 1 July gives 0, not 200 h.
- Change in mid-week, on 1 January with 10 days carried (stay 10), on a holiday, in the future, across midnight.
- The months add up to the year. With no change and the same carryover every balance equals v1.13.0 (differential test).
- Recalculation: failure half way, restart, no first work day, a typed carryover in the chain, a stale answer.
- Files: a save by the v1.13.0 format in between, corrupt file, missing file with the marker, moved data folder, two copies of the app.

## Known limits (release notes)

- Someone who goes back to v1.13.0 keeps the file, but sees the old, wrong balance there.
- The list of bookings to correct is not kept over a restart. After a restart a half day left open at a change from 100 to 50 % counts as a
  full day.
- A full day booked by hand on a half holiday, such as 8.2 h on 24 December, is not listed.
- A carryover typed in v1.13.0 while this version is closed reaches the years after it only with "Recalculate All".

## Decisions of the owner

1. Vacation days not taken stay days when the pensum changes: **decided 2026-12-22, yes.**
2. Unpaid leave: **decided 2026-12-22, left out for now.** The app has no tracking for it today.

## Left to the builder

Module split, exact widget layout, message names.
