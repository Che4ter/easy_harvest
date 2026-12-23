---
status: accepted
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
  "Recalculate All" uses today's number for all years. This point was added after the approval and is to be confirmed by the owner.
* **An entry without a member stays.** The history of a new member may be synced before the team file. An
  entry is removed only when the member is removed in this app, or was in the team this session knew and is
  gone from a team file that was really read.
* **A file that cannot be read is not an empty one.** The app then shows no balance and writes nothing, until
  the user chooses "Try again" or "Start a new history".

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
