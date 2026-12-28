> **Status (2026-12-28):** current — implementation plan for faults around bookings, budgets and limits (done, waits for the merge)

# Faults around Bookings Implementation Plan

**Goal:** The day page, the budgets and the forms say only what is known, and a rule that several places share has one home.

**Spec:** none: repairs of existing behaviour, no new screen, route or access.

**Architecture:** Rules go to `easy_harvest_core` (may an entry be changed, minutes left to book, over a budget). The app asks them instead of comparing on its own. No new dependency, no new file format.

All tasks are done in one session without agents, one commit each, tests first and seen to fail. The whole check runs once at the end. Nothing is merged or pushed without a yes of the owner.

| Task | Fault | Repair | Test |
|---|---|---|---|
| 1 | A day that is not loaded shows all worked time as "to book" and offers Fill; after a lost answer the old list looks current | `day_note` also guards the summary, Fill and the list to check | view: not loaded, reload failed |
| 2 | × on the Vacation page and the correction after a pensum change touch submitted or locked entries | `TimeEntry::can_be_changed` in core, asked by every place | core rule, view of the Vacation page, correction |
| 3 | A day saved with an end or breaks but without a start keeps them hidden | the form asks for the start; `WorkDay::start` begins with an empty day | edit error, start after old data |
| 4 | The budget preview uses the year of the Projects page, ignores the month and timers, and counts planned entries only until the next load | the preview gets the date of the entry; one function takes over every own change; an unknown earlier state loads again; planned entries of this year count | preview by date, timer stop, entry of a day that was left |
| 5 | "0:01 to book", "0:00 over budget" and a warning for an entry nobody changed | compare whole minutes, as they are shown | arithmetic and view |
| 6 | An entry of a project that is no longer in the list cannot be changed | an unchanged project stays out of the request and needs no list | request body |
| 7 | Limits differ between setup and settings, adjustments and templates have none | shared limits, a known value stays valid | forms |
| 8 | Vacation can go to an inactive task | only active assignments are chosen | choice |
| 9 | "▶ Start" on an entry of another day | only on entries of today, as for new ones | view |
| 10 | Vacation before the start day is deducted, although the setup says it counts from that day | the setup and the usage page say that it is deducted (owner, 2026-12-28); counting it from the start day would change balances after the update without a change by the user, which ADR-0008 rules out | core, Vacation page |

Tasks 9 and 10 change what the app does on purpose. They come last and each in a commit of its own, so that the owner can leave them out.

The design of the unsubmitted-weeks warning is brought in line with the code (the end of a month counts, commit 5969aef). The first year that can be entered (1950 and 2000) stays as it is.
