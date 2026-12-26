---
status: accepted; partly superseded by ADR-0008 (the computed carryover in the file, amendments 2 and 3)
date: 2026-12-23
decision-makers: owner
category: data
accepted-risk: false
---

# The pensum is a history by date in a file of its own

## Context and Problem Statement

`settings.json` and `team_settings.json` hold one work percentage per person. Every past day is calculated
with it, so going from 100 % to 80 % on 1 July shows about 200 hours of overtime that nobody worked. People
who change their pensum must be able to trust their balance.

v1.12.0 and v1.13.0 stay in use for a while and may share the data folder with this version. They drop
fields they do not know when they save one of these two files. The
[design](../superpowers/specs/2026-12-22-pensum-history-design.md) has the details.

## Decision Drivers

* A pensum change counts from its date on; earlier days keep their target.
* A wrong or late entry can be corrected afterwards.
* An older version in the same folder neither deletes the history nor stops working.
* Without a pensum change every balance stays what v1.13.0 shows.
* Two computers can change the history at the same time.

## Considered Options

* (A) A list in `settings.json` and `team_settings.json`.
* (B) A file of its own, `pensum_history.json`; the old fields keep today's value. (chosen)
* (C) Close the balance at each change and start a new period.

(A) is one file less, but any save by an older version deletes the list. (C) needs little code, but a wrong
date cannot be corrected, and time booked late for a day before the change is lost.

## Decision Outcome

Chosen: (B). The owner approved the design on 2026-12-22.

* **History by date.** Each person has a percentage since the start and a map from date to percentage. It is
  a map so that changes made on two computers merge by date.
* **The old fields stay.** `work_percentage` gets the pensum of today on save, at start and at midnight, so
  older versions go on working. When something else changed that field, the app keeps its history and says so.
* **The computed carryover moves into the new file, with vacation in days.** Vacation days that were not
  taken stay days when the pensum changes. The old files get a copy in hours. Values the user typed stay in
  the old files.
* **A past year keeps its number of vacation days.** Each computed carryover holds the number it was
  calculated with, so a raise from this year on credits nothing for past years. One taken over from the
  old files holds the number set at that moment, because no file says later which one it was.
  "Recalculate All" uses today's number for all years. This point was added after the approval; the owner confirmed it on 23 December 2026.
* **An entry without a member stays.** The history of a new member may be synced before the team file. An
  entry is removed only when the member is removed in this app, or was in the team this session knew and is
  gone from a team file that was really read.
* **A file that cannot be read is not an empty one.** The app then shows no balance and writes nothing, until
  the file can be read or the user chooses "Start a new history". It tries again whenever a page is opened.

### Consequences

* Good, because a change can be entered late or ahead, corrected and deleted, and the balance follows.
* Good, because an older version cannot delete the history.
* Bad, because there are two places to keep in step, and a rule for the case that an older version changes the old field.
* Bad, because someone who goes back to v1.13.0 sees its balance with one pensum for all days again.
* Bad, because someone who corrects a wrong number of vacation days must press "Recalculate All" for past
  years, also when the number was changed before the first start of this version.

### Confirmation

`crates/easy_harvest_store/tests/persisted_format.rs` holds the old files byte for byte. The tests of
`easy_harvest_store::pensum_history` cover two computers and unusable files, those in `src/app/pensum/tests`
cover a folder that an older version used.

Revisit when no v1.13.0 is in use any more: the old fields and their copy can then go.

## Amendment 1 (2026-12-23): extra vacation days

Days given once, such as 5 days for ten years of service, are a list per person: year, days, note
([design](../superpowers/specs/2026-12-23-extra-vacation-design.md)). Considered:

* (A) A field in `settings.json` and `team_settings.json`.
* (B) A file of its own, `extra_vacation.json`.
* (C) A field of each person in `pensum_history.json`. (chosen)

With (A) the next save of v1.13.0 deletes the list. With (B) an entry of a past year and the results
that depend on it are two files that are saved and synced one after the other, and damage, a folder change, a
leaving member and the changes of another computer have to be handled a second time. With (C) they are one save, and the
rest exists already.

* Bad, because the list is lost too when the file is damaged and the user chooses "Start a new history". A
  backup of the file stays.
* Bad, because v1.13.0 does not count the days.

## Amendment 2 (2026-12-23): typed vacation in days

A carryover the user types stays an entry of `settings.json` with `is_user_defined`, so older versions read
it. That entry holds vacation in hours: 3 days typed at 60 % would be 1.8 days once the pensum is corrected
to 100 %. Considered:

* (A) The days as a new field in `settings.json`.
* (B) The days beside the pensum in `pensum_history.json`, with the hours that were written for them. (chosen)

With (A) the next save of v1.13.0 deletes the days. With (B) each person has
`"typed_vacation": {"2026": {"vacation_days": 3.0, "holiday_hours": 15.12}}`, left out while there is none.
The days count while the entry in `settings.json` is typed and holds the same hours. When v1.13.0 types
other hours, those count, with the pensum of 1 January as before. When it saves without a change, the days
stay. The history is saved first; the days alone count nowhere, so half a save changes no figure. For the
same reason a deletion removes them last, and only when no typed entry of another computer has come in.
Saving what was typed before changes no result, so figures taken over from an older version stay.

A year notes in days what it started with. Hours that mean the same days are therefore no change, a corrected
pensum outdates no year because of typed days, and other days outdate the years after them once. v1.13.0 writes
neither the days nor the notes, so it cannot start the calculation again by saving.

* Good, because the days stay as typed and no old file gets a new field.
* Bad, because v1.13.0 still turns the hours into days with the pensum of today.
* Bad, because the days are lost when the user chooses "Start a new history". Then the hours count.
* Only the user's own carryover is typed in days. A member's stays as it was; the app has no form for it.

## Amendment 3 (2026-12-24): the note decides, not a mark

Each computed carryover notes what its year was calculated with. Beside that, each person had a mark
`recalculate_from`, the first year to calculate again. Every change had to set it, a job cleared it, and two
computers could clear or overwrite the mark of the other. Considered:

* (A) Keep the mark and compare the notes to repair it.
* (B) Compare the notes whenever somebody asks, and keep no mark. (chosen)

With (B) a year is due when its note is not what applies now, or when its result is `stale`. `stale` is part of
the result and stands for what no note can tell: a late booking, corrected bookings, "Recalculate All", an
adjustment changed in the app, other typed days, a changed pensum. No released version wrote the mark, so an old
one in a file is ignored. The first work day and the full-time week moved into the same note.

* Good, because a change that comes in on any way is found, and one that is taken back before the calculation
  replaces nothing, except one of the pensum.
* Good, because two computers merge one thing, the result with its note and `stale`.
* Bad, because a file that could not be read cannot be compared; the app has to know which ones the last look
  has read.

**A deliberate change without a first work day.** The calculation then begins with the first known carryover.
Before, another full-time week or first work day never changed that one, but other vacation tasks did. Now one
that was taken over from an older version stays with all three, because nobody knows what it began with; for
the first work day this holds only while there is none, and one that is entered has it calculated again. One
that was calculated here follows, and a typed carryover before it counts again.

**A start day that is lost** (the lead empties the field, or an older version writes its settings back). A year
that began with it would now be calculated from 1 January, and the months before the person came would count as
missed work. So nothing calculates it, not even "Recalculate All", which did before. It stays as it is until a
start day is known again; the years after it build on it. A figure typed for that year stays the same way.
The loss itself is no reason to calculate any year: notes are compared with the start day only while there is one,
so figures taken over stay, also when the same day is entered again.
The result of the start year notes a new start day as soon as it is known, before a job has used it. What a
computer that never saw the day calculated into the start year or an earlier one is removed, and its result
of the start year does not replace the right one when both are saved.

**An adjustments file that is gone.** It counts as gone when it is still missing a week after the first start with
a history while the data folder is there. Then no adjustment counts, also none that a computer still has in
memory: otherwise two computers would replace each other's results again and again. Results that noted other
adjustments are calculated again, and once more should the file come back. A year that leads to a figure taken
over from an older version is left as it is, because nothing would bring that figure back. This does not hold
when the file was missing from the first start on: after the week the notes say "no adjustments", and a file that
comes later with some has those years calculated, which also replaces figures taken over. Within the week this
happens too when a year without a figure was calculated before the file came.
