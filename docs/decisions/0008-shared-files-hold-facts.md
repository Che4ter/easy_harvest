---
status: accepted
date: 2026-12-26
decision-makers: owner
category: data
accepted-risk: false
---

# Shared files hold facts, every computer calculates what a year starts with

## Context and Problem Statement

[ADR-0007](0007-pensum-history.md) stores what each year leaves for the next one in `pensum_history.json`, which all
computers of a user share. A stored result needs an answer to three questions: is it still right, whose result counts when
two computers calculated one, and what remains when the facts behind it are lost. Every new way to change something needs
all three answers again. No released version has written this file. The
[design](../superpowers/specs/2026-12-26-carryover-from-facts-design.md) has the details.

## Decision Drivers

* A changed fact shows its effect at once and on every computer.
* Two computers never have to agree on a result.
* Without a change by the user every balance stays what v1.13.0 shows.
* No figure depends on two files that were saved one after the other.

## Considered Options

* (A) Keep stored results and tidy the rules for them.
* (B) Share facts, keep the bookings of past years in memory, calculate everything else. (chosen)
* (C) As (B), with the bookings on the disk of each computer.

(A) is the smallest change, but the three questions stay. (C) shows the balance at once, but adds a file with personal
data that has to be deleted at log out and compared with Harvest.

## Decision Outcome

Chosen: (B).

* **`employment.json` holds what a person entered or a company decided**, for the user and each member: first work day, pensum by
  date, vacation days per year, extra vacation days and the fixed figures a year starts with. It takes the place of
  `pensum_history.json`.
* **One function calculates what each year starts with**, for pages, team cards, settings and setup. Its result cannot
  be written to a file.
* **Past years are read from Harvest at each start and once a day**, by every computer for itself, and kept in memory.
* **Carryovers that v1.13.0 calculated stay as fixed figures** until somebody removes them, because nobody knows with which
  pensum it did that. No new ones come.
* **The data folder has a schema version**, `schema.json`, one for all its files. An app that is too old for a folder
  says so and changes nothing in it. The number is looked at right before each write.
* **There is no operation beside v1.13.0.** The fields of older versions are read once, at the import. All computers are updated.
* **A folder with data and without `settings.json` is not used** from the settings page, as in the setup: the settings
  can be on their way.

Rules for `employment.json`:

* A change of two computers is merged by field. A figure is one value: the last save wins as a whole.
* Damaged or unreadable, or missing although `schema.json` or the mark `employment_since` says it was there: no
  balance and no save. The user can try again or start a new history.
* A file that goes missing while the app runs does not take away what was read; a save writes it anew after a minute.
* An import never replaces an entry. Only "Remove" in this app deletes one of a member.
* No figure depends on two saves: a form with two files saves `employment.json` first, and nothing is taken back.

This replaces from ADR-0007 the point "The computed carryover moves into the new file" and amendments 2 and 3. The
pensum by date, the file of its own and extra vacation days stay.

### Consequences

* Good, because no rule is needed for results that are out of date, for two computers that calculated differently or for
  results that outlive their facts.
* Good, because a change made in Harvest itself counts in any past year.
* Bad, because the balance waits for the past years after each start.
* Bad, because a change before a figure of v1.13.0 counts only after "Recalculate All". The app says so.
* Bad, because what is changed in an older version after the update has to be entered again. The app says so.

### Confirmation

A doc test shows that the result cannot be serialized. `src/app/carryover/tests/any_order.rs` lets two computers change facts in
random order; both have to show what the function gives for the files. `tests/structure` counts the uses of the old fields
outside the import and the writes that do not check the schema version.

Revisit if the wait after a start is too long in practice: then (C) is to be weighed again.
