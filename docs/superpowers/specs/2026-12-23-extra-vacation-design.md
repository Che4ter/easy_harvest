> **Status (2026-12-29):** history — shipped in 2f7ec76; design of the list of extra vacation days (ADR-0007, amendment 1)

# Extra vacation days: design

**Date:** 2026-12-23 · **Status:** built, waits for the next release · **Size:** small feature

## Why

Days given once, such as 5 days for ten years of service, can only be entered by raising the vacation days per year and
setting them back in January. "Recalculate All" then loses them, because it uses today's number for every year.

## What

- A list per person: year, number of days, note. The days count once, in their year. What is left is carried over like any
  other vacation day. A negative number is a cut; bought days are a normal entry.
- The same list for each team member. "Recalculate All" keeps the entries and counts them.

Not part of it: editing an entry (delete and add, as with overtime adjustments), a date per entry, days that expire, exports.

## Approaches

1. **A field in `settings.json` and `team_settings.json`.** Looks closest to the overtime adjustments. v1.13.0 writes both
   files whole from the fields it knows, so its next save deletes the list. `overtime_adjustments.json` has the same fault.
2. **A new file `extra_vacation.json`.** v1.13.0 never touches it. But an entry of a past year also needs the mark
   `recalculate_from` in `pensum_history.json`: two files, two saves, synced one after the other. Damage, folder change, a
   leaving member and changes from another computer would have to be built a second time.
3. **A field of each person in `pensum_history.json`.** v1.13.0 does not know this file either. Entry and mark are one save,
   and everything named under 2 exists there already. The file holds the carried vacation days today. **Chosen.**
   Price: when the file is damaged and the user presses "Start a new history", the list is gone too (a backup stays).

## Data

    "own": { ..., "extra_vacation": { "next_id": 1, "years": { "2027": [ {"id": 0, "days": 5.0, "note": "service anniversary"} ] } } }

- The shape is that of the overtime adjustments, so the three-way merge works as it is: entries of two computers are both
  kept, and equal ids get a new number. The field is left out while it was never used; existing files stay byte-identical.
- An emptied year stays as an empty list. Removing the key would, in the merge, also remove what another computer added.
- One addition in `merge.rs`: a changed `extra_vacation` keeps the mark that another computer cleared, as `initial` and
  `changes` do.
- Each computed carryover notes what its year was calculated with (`calculated_with`: the pensum of the year, the extra days,
  the sum of the adjustments, the vacation tasks). When something else applies to that year now, the year is marked, however
  the change came in. A result without the note counts as calculated with what applies when it is first read.

## Calculation

- Entitlement = days per year (reduced in the first work year) + carried days + extra days. **Extra days are not reduced**
  by the first work day; the gift is a fixed number. At 80 % each has 6.56 h, like every other vacation day. In years before
  the first work year they count 0; the form refuses them.
- **Past year:** the mark is set in the same save and the carryover job calculates the years after it. A year keeps the
  days per year it was calculated with. A result taken over from an older version is calculated anew.
- **Typed carryover:** it wins. Extra days of 2025 change nothing after a typed carryover into 2026, until that is deleted.
- **This year:** counts at once, no job. **Future year:** shown on that year's page; it counts when the year begins.
- Another computer changes the list while a job runs: the job runs once more, as for the pensum (`Basis`, `mark_superseded`).

## Screen

- **Vacation page**, below the entries: section "Extra vacation days 2026" for the year on display, with "+ Add days", days, note
  and "Delete", like "Adjustments" on the overtime page. While another person is viewed: their entries, no buttons. The page
  also gets the overtime page's note "Carryover is being updated".
  Section and form name the year of the page, because the bookings push its header out of sight: field "Days in 2026 (negative
  to take away)", empty list "No extra vacation days for 2026."
- **New year:** the vacation, overtime, billable and projects pages go on to it when they showed the year that ended. With an open
  form or question they stay on the year the user saw when they began to type, also after the form is closed; what was typed stays and
  counts there.
- **"Delete" and "×"** ask once in the row ("Delete? Confirm Cancel"). This holds for the pensum, extra days, overtime adjustments and
  carryovers, of the user and of a member, for a booking on the day page and for a planned vacation, whose booking in Harvest is
  deleted. "Cancel" stands where the button was, so a double click deletes nothing; the question lies over the end of the row, so no
  text moves. It closes no open form. When the pensum change that is being edited is deleted, its form closes. When the entry is
  gone or its day has come, the question closes. Until Harvest has answered, a booking cannot be deleted a second time.
- **"×" beside the name of a member** asks too: "Remove Wheatley and everything entered for them?"
- **"Cancel"** of an open form is beside the button that saves, not in the place of the button that opens the form.
- **Member card in the settings**, below the overtime adjustments: the list with **all years**, the newest first, and a form with a
  field "Year", preset to this year. The adjustments there know only this year; for a gift in 2027 or a late entry that is too little.
- **Caption:** `25.00d base + 5.00d extra + 3.00d (24.60h) carried over from 2026 = 33.00 days  (270.60h)`; a cut shows
  `- 3.00d extra`. Without extra days it stays as it is.

Every place that uses the entitlement goes through `YearInputs::total_holiday_days`, so one line reaches them all:

| Place | Effect |
|---|---|
| Vacation page: "Remaining" (red from 5 days down), caption | counts them; the caption names them |
| Settings → Profile: "… holiday days" | counts them, without a name |
| Team page: "Vacation remaining" | counts them; "Vacation booked" does not change |
| Carryover job, carryover lists in the settings and on the member card, copy in hours for older versions | through the result |
| Overtime page | no change: it shows no vacation |
| Booking form, half days, list after a pensum change | no change: none of them looks at the entitlement |
| Warning about too many booked days, exports | do not exist |

The Team page called all bookings of the year "Vacation taken", also those still to come. It is now "Vacation booked": what
remains is the entitlement minus all bookings, so the two figures add up.

## Vacation tasks of a member

A member gets a copy of the lead's vacation tasks when they are added. Someone added before the lead had chosen a task had none, so
their vacation never counted. **A member without own tasks now uses those of the lead**, also when the lead changes them later; a
member with own tasks keeps them. This year counts at once. Past years that an older version calculated keep their figures;
"Recalculate All" on the card corrects them.

## Input

- Days: from -100 to 100, not 0, at most two decimals, comma or point. Finer than half a day: a cut of a
  twelfth of 25 days is 2.08, and the page shows two decimals anyway. 100 stops typing errors.
- Note: required, as the reason of an adjustment. Year (member card): 1950 to 2100, as for the first work day.

| Wrong | Text |
|---|---|
| no number, 0, more than two decimals | `Enter a number of days other than 0 with at most two decimals, for example 5 or -2.5.` |
| above 100 or below -100 | `Enter between -100 and 100 days.` |
| no note | `Enter a note, for example service anniversary.` |
| year | `Enter the year with four digits, for example 2027.` |
| year before the first work year | `2023 is before the year of the first work day, so the days would not count.` |
| past year, no first work day | `Enter the day under “Counts from” in the settings first. Without it nothing is carried over from a past year.` · for a member `Enter this person's first work day first. Without it nothing is carried over from a past year.` |
| not saved | `Save failed: …` · without a profile `Save your work profile first.` |

## When something goes wrong

As the pensum history does it, because it is the same file:

- **Damaged, unreadable or missing file:** no balance, no vacation, no change to the list, until "Try again" or "Start a new
  history". The text there gets "Changes and extra vacation days entered before are lost."
- **Failed save:** nothing changes, in memory too; the form stays open with the reason. For a deletion the banner says it.
- **Log out:** the form closes, the list stays. **Another account in the same folder** sees it, as it sees the adjustments and
  the pensum: a folder belongs to one person.
- **Other data folder:** the file is copied with the rest; a folder that has a history brings its own list.
- **Leaving member:** the list goes with the entry. A member removed on another computer: nothing is changed, the banner says so.

## With v1.13.0 on the same folder

It leaves the list alone but does not count it: its vacation of that year is lower by the extra days. The year after is right
there once this version has calculated the carryover. A carryover that v1.13.0 calculates itself is ignored here, as today.

## Known limit

Whoever used the old way must not count twice: first set the days per year back, then add the entry; for a past year press
"Recalculate All" afterwards, because that year still holds the raised number. The README says so.
