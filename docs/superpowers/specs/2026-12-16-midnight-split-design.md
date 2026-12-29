> **Status (2026-12-29):** history — shipped in 9878104; design of the midnight split (step 1)

# Midnight split — design

**Date:** 2026-12-16
**Status:** approved by the owner (2026-12-16)
**Branch:** `feat/midnight-split` off `rebuild/rust-quality`, merged
back into `rebuild/rust-quality`; ships with the rebuild release.
*Amended 2026-12-17:* the branch is `feat/midnight` off `rebuild/rust-quality` at
`5a4df79` (after the crate split); the paths below predate the split and are
mapped to today's tree in `docs/superpowers/plans/2026-12-17-midnight-split.md`.

## Why

The owner's team regularly works past midnight. Today Easy Harvest treats a
work day that crosses midnight as broken:

- After 00:00 every work-day button (`End`, `StartBreak`, …) acts on a **new,
  empty record for the new date** (`work_day_store.get_or_default(now.date())`),
  so the running day from yesterday is never ended.
- Yesterday's open record shows **0 h worked**: `worked_duration(now.time())`
  compares today's clock time (e.g. 00:30) with yesterday's start (21:00).
- The day view stays on yesterday's date.

A night-surcharge (Nachtzuschlag) feature follows later. It needs worked time
split per calendar day, which this design provides.

## Goals

1. **Split the work-day timer exactly at 00:00.** A work day running at
   midnight ends at 24:00 on its date; the next date starts at 00:00 in the same
   phase (working, or on break).
2. **Retroactive, every missed midnight.** If the app was closed or the machine
   asleep, the split happens on the next clock read for every midnight that
   passed: the open day ends at 24:00, each full day in between becomes
   00:00–24:00, and today starts at 00:00. This applies to work days opened
   since this version first ran; a day left open before the upgrade is not
   split forward but flagged for correction (see When the split runs).
3. **Breaks split too.** A break open at midnight ends at 24:00 with the day;
   the next day starts at 00:00 with an open break from 00:00.
4. **End of day is exactly 24:00** in all arithmetic and display.
5. **The day view follows midnight** — but only if it was showing today.
6. **A Harvest timer running since an earlier day is flagged** on today's day
   view ("running since …"). It is not split.
7. **Worked time is real elapsed time, also across DST changes.** The Swiss
   switch happens at 02:00/03:00, inside the team's night shifts; a 22:00–04:00
   shift counts 5 h on the March night and 7 h on the October night.

### Success criteria

- 21:00 start, 01:30 end (no breaks) → previous date 3 h 00 min, ended
  "24:00"; new date 1 h 30 min, start "00:00", end "01:30".
- App closed Friday 22:00 with the timer running, opened Monday 08:00 →
  Friday 22:00–24:00, Saturday and Sunday 00:00–24:00, Monday running since
  00:00. (Owner's rule: every missed midnight. Correcting a forgotten timer is
  the user's job via edit mode.)
- 22:00–04:00 on the last Sunday night of March (Europe/Zurich) → 5 h total
  (2 h before midnight, 3 h after); on the last Sunday night of October → 7 h
  (2 h + 5 h). An end at 02:30 in the repeated October hour keeps the offset
  it was recorded with.
- 31 Dec → 1 Jan and 30 Nov → 1 Dec split across the two month files.
- Files written by this version are read by older versions without data loss
  (see Persisted format).

## Non-goals

- **Splitting the Harvest timer** — step 2, together with the night surcharge.
- Night surcharge itself, hour bands, any rate logic.
- Merging split days back into one "shift" view.
- Concurrent use of two machines on the same data dir at the same midnight
  (already unsupported; last writer wins, as today).

## Anti-goals

- Any change that lets an older app version treat a new month file as corrupt
  (it would back the file up and later overwrite it with an empty month,
  and OneDrive syncs that to every machine).
- Changing the bytes of existing persisted files that contain no split
  (golden tests in `tests/persisted_format.rs` must stay green unchanged).
- Silently overwriting a work-day record the user already has on a later date.

## Constraints

- Work days are stored one file per month: `work_days/YYYY-MM.json`
  (`WorkDayStore`, `src/state/persistence.rs`). The in-memory store holds the
  month the day view shows, which may not be today's month.
- `crate::time::Time` wraps `jiff::civil::Time` and cannot hold 24:00.
- Clock reads use the injected `Clock` (ADR-0005) in two places:
  `EasyHarvest::refresh_now` at the top of every `update`, and once in
  `EasyHarvest::new` at startup (before the first message). `Clock::Fixed`
  makes midnight testable. The unit-test instance (`test_instance`) starts at
  2025-01-15 12:00 UTC, so a test that sets the clock to the evening before
  moves the clock *backwards*.
- The work-day transitions (`WorkDayMsg::Start`, `StartBreak`, `EndBreak`,
  `End`, `Resume`) act on `now.date()` but read and write `work_day_store`,
  which holds the month of `current_date`. The day view shows their buttons
  only on today, but the tray sends them whatever the view shows; only
  `sync_tray_phase` loads today's month itself when the store holds another.
- Work-day edit state (`WorkDayEditState`) holds only strings, shown as
  `HH:MM`; `EditSave` re-parses every field and so drops stored seconds, and
  `BreakDelete` shifts break indices.
- `Resume` sets `end_time = None`; `EditSave` sets it to `None` on an empty
  end field.
- RSUI-08: multi-file I/O runs in a `Task`, not in `update`.
  `sync_tray_phase` already loads a month file inside `update` (precedent).
- `list_time_entries` (`src/harvest/client.rs`) takes six positional
  `Option` parameters.
- The persisted-format generator (`generate_persisted_fixtures`) is
  run-once — its output bytes are the contract; `round_trip` sweeps every
  file under `tests/fixtures/persisted/work_days/`.
- A corrupt/unreadable month file: `load` returns an empty store; corrupt →
  backed up and banner; unreadable → `save` refuses (`StoreError::NotLoaded`).
- `WorkDay`/`Break` have no `deny_unknown_fields`; serde drops unknown fields
  on read, so older versions ignore new fields and lose them when they save.
- Times are stored as local wall-clock `HH:MM:SS` with the record's date;
  today's arithmetic subtracts wall-clock times, so DST nights are off by
  ±1 h and a time in the repeated October hour is ambiguous.
- jiff is built with a bundled tz database (`tzdb-bundle-platform`,
  ADR-0005), so tests can use `Europe/Zurich` on every platform.
- Domain calculations stay pure (`.claude/rules/rust-design.md`
  EHDESIGN-01): the time zone is an argument, never read inside them.
- Zero warnings, the crate's lint profile (ADR-0002), error handling per
  ADR-0004.

## Approaches considered — representation of 24:00

| | Stored | Older version reading it | Precision |
|---|---|---|---|
| A | `"end_time": "24:00:00"` (new type) | parse fails → month treated as corrupt → data loss | exact |
| B | no `end_time`, new `"ends_at_midnight": true` | day looks still running; flag lost on its save | exact |
| **C (chosen)** | `"end_time": "23:59:59"` + `"ends_at_midnight": true` | reads an ended day, 1 s short; flag lost on its save costs 1 s | exact in this version |

**Owner picked C** (2026-12-16): update order across the owner's synced
laptops does not matter, no data loss possible.

## Approaches considered — DST

| | What | Cost |
|---|---|---|
| a | keep wall-clock arithmetic, fix DST with the night surcharge | ±1 h wrong on two nights a year, as today |
| **b (chosen)** | real elapsed time now: each stored time carries its UTC offset | format grows (compatible, see below); arithmetic and edit mode resolve times in a zone |

**Owner picked b** (2026-12-16): the team works across the DST switch, so
correct durations are wanted now, not with step 2.

Within b, storing an offset per time was chosen over a full RFC 3339 instant
per time (designer's call): the wall-clock `HH:MM:SS` stays the single source
of truth that older versions read and the user edits; the offset only says
which instant it was. A full instant beside it could disagree with it.

## Design

### Persisted format

- `WorkDay` gains `ends_at_midnight: bool`, `Break` gains
  `ends_at_midnight: bool`. Both `#[serde(default, skip_serializing_if =
  "is_false")]`, so unsplit records serialise exactly as before.
- When set, the corresponding `end`/`end_time` is stored as `23:59:59`.
- Reading: the flag wins. A record with the flag but `end_time` ≠ 23:59:59 (hand
  edited) is read as ending at 24:00. A record with `23:59:59` and no flag is
  an ordinary 23:59:59 end (written by an older version or a user); no
  heuristic (such as "the next date starts at 00:00:00") turns it into 24:00.
  A flag whose `end`/`end_time` is null (hand edited) is ignored: the record
  or break is open.
- **Invariant:** `ends_at_midnight` is set only while the matching end is
  `Some`. Every path that clears or replaces an end clears the flag with it:
  `Resume`, `EditSave` with an empty or changed end field, and any later
  transition that sets a new end.
- **An older version saving a month strips the new fields from the whole
  month,** not only from the record it changed: it re-serialises the file.
  Split days then end at 23:59:59 (1 s short each) and every time loses its
  offset, so it is resolved in the zone (below). This is the accepted cost
  of approach C; nothing else is lost.
- **Split start date.** `settings.json` gains `midnight_split_since:
  Option<Date>` (`#[serde(default, skip_serializing_if =
  "Option::is_none")]`). It is written once, with today's date, on the first
  start of a version that has this feature, and never moved after that. If
  an older version saves `settings.json` and drops it, the next start writes
  it again with that day's date (the safe direction: fewer records are split).
  Startup writes it only when `settings.json` was read. When the file is
  missing (a fresh install), the date is kept in memory and the first-run
  wizard's save writes it. When the file is corrupt or cannot be read, the
  date is kept in memory and startup never writes the file. The split
  itself never writes `settings.json`.
- **UTC offsets.** Each stored time gains an optional offset beside it:
  `WorkDay.start_offset`, `WorkDay.end_offset`, `Break.start_offset`,
  `Break.end_offset`, as `"+01:00"` text, `#[serde(default,
  skip_serializing_if = "Option::is_none")]`. This version writes them for
  every time it records or edits. Older versions ignore them and drop them
  when they save, which leaves a consistent offset-less record.
- **Resolving a time to an instant** (date + wall time + offset): with an
  offset, exact. Without one (records from before this version, or saved by
  an older version), the time is resolved in the current time zone with
  jiff's `compatible` disambiguation: in the repeated October hour that takes
  the earlier offset; in the skipped March hour (02:00–02:59, which no clock
  read can produce but a legacy hand edit can) it takes the later instant,
  so 02:30 reads as 03:30 CEST. For a 24:00 end the date is the next day,
  time 00:00, and `end_offset` is the offset in force at that midnight. In a
  zone where a DST switch skips local midnight (not `Europe/Zurich`), "24:00"
  and "next local midnight" mean the start of the next day (jiff's
  `start_of_day`), and the split happens at that instant.
- New golden fixture for a split month (a split day, a split break, offsets
  across a DST night) as its own month file under
  `tests/fixtures/persisted/work_days/` (so `round_trip` covers it), written
  by its own `#[ignore]`d run-once generator; the existing generator is not
  re-run and existing fixture bytes do not change.
- A test proves the older-version claim: it deserialises the new fixture
  into a copy of today's `WorkDay`/`Break` shape (no new fields, defined in
  the test), checks every day reads as ended (split ends as 23:59:59), and
  re-serialises it; the result loads in this version as the same days
  without flags and offsets.

### Model (`src/state/work_day.rs`)

- `worked_duration`, `break_duration` and `unbooked_hours` compute with
  instants: every start/end is resolved (see Persisted format) and durations
  are differences of instants. `now` is passed as a `Timestamp`, not a `Time`;
  the zone for offset-less times is passed as an argument. `phase` is
  unchanged in meaning.
- **An open record dated before today counts up to its own 24:00,** not up
  to `now`. Such a record exists only when it was not split (older than the
  look-back or than `midnight_split_since`, an unreadable month, or a split
  still pending during an edit); counting it to `now` would show days of
  work. This covers every caller: the hours summary (`hours_summary` in
  `src/ui/day_view.rs`), the entry form's "Fill" label (same file) and
  `EntryMsg::FillRemaining` (`src/app/entries.rs`). An open record dated
  today counts to `now`, as today.
- A day can last 25 h (00:00–24:00 on the October night), so the bound in
  `worked_hours`' comment ("at most 86 400 s") becomes 90 000 s; the
  `i32` conversion still holds.
- The facade (`crate::time`) gains what this needs — a zone value
  (system zone in the app, a named zone in tests), an offset type with serde,
  "resolve date + time (+ offset) in a zone", "offset of an instant in a
  zone", "next local midnight after a date". How it is typed is the
  builder's call; `crate::time` stays the only module that touches jiff.
- A 24:00 end is represented in memory however the builder likes (flag
  accessor, a `DayEnd` value, …) as long as display and edit show `24:00`.
- A pure function performs the split, given the open record, the current
  instant and the zone, returning the closed record plus the records for the
  following dates up to today. It is unit-tested without the app.

### Clock

- `Clock::Fixed` reads at UTC+0 today. Tests for DST nights need a fixed
  instant read in a named zone (`Europe/Zurich`); the clock gains that
  (variant or field — builder's call). `Clock::System` uses the system zone.

### When the split runs

- On every clock read in `update` (`refresh_now`, i.e. every message
  including the 30 s tick) the app checks whether the local date moved
  **forward** since the last read. On startup it always checks, in
  `EasyHarvest::new` right after `load_startup_stores` and before the initial
  tray phase is computed, so the first frame and the tray already show the
  split. Only then does it look for an open record.
- **A backward date change** (clock set back, or a test moving the fixed
  clock to an earlier day) only updates the last-seen date: no split, and the
  day view does not move.
- **Finding the open record:** the latest record with a start and no end,
  dated before today. Search today's month file and the previous month's file
  (the store not currently in memory is loaded for this). A record open
  longer than that (laptop off for over a month) is out of scope: it is
  left as is. *(Amended 2026-12-17, owner: no banner for it — the app does
  not read older month files, so it cannot see such a record; it stays
  visible in its own month and counts only to its own 24:00.)* *(Builder's call:
  how far back to look is fixed by this rule; the banner text is free.)*
- **Only records from this version's time are split.** An open record dated
  before `midnight_split_since` (see Persisted format) — a day someone
  forgot to end before upgrading — is not split, whatever its age; it gets
  the same "correct it" banner as a record beyond the look-back. Without
  this, the first start would turn every day since a forgotten legacy record
  into a 24 h day.
- **Fresh read:** before splitting, the month files involved are re-read
  from disk (not taken from the in-memory store), so a split already made and
  synced by another machine is seen and not repeated. Beyond that, two
  machines writing the same file at once stay last-writer-wins, as today.
- **Synchronous, in `update`:** the split's reads and writes (at most two
  month files) run inside `update`, not in a `Task`. This is a deliberate
  exception to RSUI-08, with `sync_tray_phase` as precedent: the files are
  small and local, and the split must be complete before the message that
  triggered the clock read is handled — a work-day transition from the tray
  in the same message would otherwise act on the unsplit record and race the
  write. The plan names this exception where it implements it.
- **Not during an edit of an affected date:** while work-day edit mode is
  open on a date the split would write (the open record's date up to and
  including today), the split is pending; it runs on the first clock read
  after the edit is saved or cancelled (so a save that writes the edited,
  still-open record is split afterwards, not undone). Edit mode on any other
  date does not delay it.
- **A transition while the split is pending:** any work-day transition
  (`Start`, `StartBreak`, `EndBreak`, `End`, `Resume`, from the window or
  the tray) first closes the open edit without saving it (as `EditCancel`;
  a banner says the unsaved edit was discarded because the day was split at
  midnight), then runs the split, then applies the transition to the split
  result. So a tray "End" after midnight ends today's continued record and
  never lands on an empty record.
- **Writing:** each affected month file is saved; the in-memory store is
  updated if it holds that month. If a month file is unreadable
  (`load_failed`), nothing is split and the existing save error banner shows.
- **Existing later records:** if any date after the open record (up to and
  including today) already has a record with a start time (e.g. entered on
  another machine), the work was evidently not continuous: the open record
  still ends at 24:00, the continuation **stops** before the first such date,
  existing records are left untouched, and nothing runs into today. A banner
  says the running work day of `<date>` was ended at midnight. The same
  banner applies when the open record is older than the look-back or than
  `midnight_split_since` (then it is not split at all; the banner asks the
  user to correct it). Today's phase is then whatever today's own record
  says. *(Designer's call, see "Calls made".)*
- The tray phase is re-synced after a split (`sync_tray_phase`).

### Work-day transitions act on today's month

- `Start`, `StartBreak`, `EndBreak`, `End` and `Resume` read and write the
  record for `now.date()` in **today's** month file, as `sync_tray_phase`
  already reads it: if `work_day_store` holds another month, today's month
  is loaded, changed and saved on its own; `work_day_store` is changed only
  when it holds today's month. Without this, a tray action on 1 Dec while the
  view shows 30 Nov writes the 1 Dec record into `2026-11.json`, where the
  December view never finds it.
- The same synchronous-in-`update` exception to RSUI-08 applies (one month
  file).

### Day view follows midnight

- When the local date moves forward and `current_date` equals the previous
  date, `current_date` moves to the new date, the work-day store for the new
  month is loaded (`maybe_reload_work_day_store`) and today's entries are
  fetched, as when the user presses "Today".
- It does **not** move if `current_date` is any other date, or if the user
  is in work-day edit mode or has the entry form open on that date — moving
  under an open edit would apply it to the wrong day. In that case the view
  stays put; the next date change does not "catch up".
- The existing test `day_rolls_over_on_first_message_after_midnight` (asserts
  `current_date` unchanged) and `timer_running_across_midnight_keeps_its_start_day`
  (pins the old behaviour) are replaced by tests of the new behaviour. The
  replacements set `current_date` (and the store's month) explicitly to the
  pre-midnight date before crossing midnight, since `test_instance` starts on
  2025-01-15 and moving its clock to the evening before is a backward change.

### Edit mode

- A day or break ending at 24:00 shows `24:00` in its end field.
- **Each edit field carries its origin:** the edit state keeps, beside each
  input string, the stored value it was opened with (time with seconds,
  offset, midnight flag), attached to the field itself, not looked up by
  break index (so `BreakDelete` and `BreakAdd` cannot shift it). A field is
  **unchanged** when its input string equals the string initially shown; an
  unchanged field saves its stored value as it was — seconds, offset and
  flag included. A changed field is parsed as today (`HH:MM`, seconds 0).
- Saving an edit records the offset for each changed time, resolved in the
  current zone on the record's date. A typed time in the repeated October
  hour takes the earlier offset; a typed time that does not exist
  (02:00–02:59 on the March night) is rejected with an error banner naming
  the DST switch.
- The end fields accept `24:00` (and only end fields; start fields do not) and
  set the flag. Validation treats 24:00 as later than any time of the day, so
  "end after start" and "break within the day" keep working.
- Clearing or changing a `24:00` end clears the flag (see the invariant in
  Persisted format).

### Harvest timer running since an earlier day

- When the day view shows today, the app asks Harvest for the user's running
  entry (`GET /v2/time_entries?is_running=true&user_id=…`). This is a new
  dedicated client method `running_entry(user_id)` returning the running
  entry, if any — not a seventh positional `Option` on
  `list_time_entries`. The call is made when today's entries are loaded, not
  on every tick.
- If the running entry's `spent_date` is before today, the day view shows a
  notice: running since `<date>`, `<project> / <task>`, with a button that
  jumps the day view to that date. The timer itself is not touched.
- Impersonation (team view acting as another user) uses that user's id, as
  the other entry queries do.
- A failed request shows no notice and no error banner (it is a hint, not a
  required read); it is logged.

### Testing

- Unit tests on the split function: one midnight, several midnights, open
  break at midnight, month and year boundary, existing later records, flag
  round trip, 23:59:59 without flag, flag with a null end (ignored), open
  record before `midnight_split_since` (not split), zone whose DST switch
  skips midnight (start of day).
- Unit tests on durations: an open record dated before today counts to its
  own 24:00, not to `now`; a 25 h October day.
- App tests with `Clock::Fixed` across midnight: split on tick, split on
  startup in `new`'s path (retroactive), backward date change (no split, view
  stays), view follows only when on today, view stays during edit, tray
  phase after split, `Resume` and `EditSave` clear the flag.
- App tests for the transitions: a tray `End` on 1 Dec while the view shows
  30 Nov writes `2026-12.json` and leaves `2026-11.json` unchanged; a tray
  transition while a split is pending behind an edit discards the edit,
  splits, then applies the transition to today's continued record.
- Edit tests: unchanged fields keep seconds, offset and flag; deleting a
  break before an unchanged one keeps the unchanged one's stored values.
- DST nights in `Europe/Zurich`: March and October, split and unsplit,
  break across the switch, edit in the repeated hour, edit in the missing
  hour, offset-less legacy record on a DST night, offset-less legacy time in
  the skipped March hour.
- Golden fixture for the new fields as its own month file with its own
  run-once generator; the older-shape round-trip test (Persisted format);
  existing fixtures unchanged; `settings.json` fixture unchanged (no
  `midnight_split_since` in it).
- Client test for `running_entry` against the stub server (query carries
  `is_running=true` and the user id).
- Manual (Task 45 list): run across a real midnight on Windows and Linux.

## Calls made (designer, not owner)

- Split files are re-read from disk first; the split is pending while edit
  mode is open on a date it would write.
- A work-day transition while the split is pending discards the open edit
  (with a banner), splits, then applies the transition.
- Only open records dated on or after `midnight_split_since` (first start of
  this version, persisted in `settings.json`) are split; older ones get the
  "correct it" banner.
- Existing later records are never overwritten; the continuation stops at the
  first one and does not reach today (banner instead).
- Look-back limited to the previous month file; older open records are left
  as is, without a banner (owner, 2026-12-17).
- An unsplit open record dated before today counts to its own 24:00.
- Work-day transitions always write today's month file, whatever month the
  view shows.
- Split and transition I/O run synchronously in `update`, as a named
  exception to RSUI-08.
- Only forward date changes trigger the split and the view follow.
- The startup split runs in `EasyHarvest::new`.
- The view does not follow while an edit or entry form is open.
- The "running since" notice offers "go to that day", not a stop button;
  it uses a dedicated `running_entry(user_id)` client method.
- Offset per time rather than a full instant per time; `*_offset` field names.
- Repeated October hour without an offset → earlier offset; skipped March
  hour without an offset → later instant; missing March hour in edit mode →
  rejected; a zone without local midnight → start of day.
- `ends_at_midnight` as the field name for both `WorkDay` and `Break`.
- A `23:59:59` end without the flag (for example after an older version
  saved the month) stays 23:59:59; it is not guessed back to 24:00.
- Edit fields are "unchanged" when their text equals the text shown at open.

## Left to the builder

- Type shape for "end in seconds of day" (see Model).
- Where the in-memory last-seen date is kept for change detection (it is not
  persisted; `midnight_split_since` is).
- How the edit state carries each field's origin (see Edit mode).
- Notice and banner wording and placement within the day view.
- Task split for the plan (the rebuild plan's 600-line guideline applies).
