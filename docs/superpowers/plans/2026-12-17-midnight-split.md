> **Status (2026-12-23):** history — implementation plan for the midnight split (done, released with v1.13.0)

# Midnight Split Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A work day running at midnight ends at 24:00 on its date and continues at 00:00 on the next, retroactively for every missed midnight, with DST-correct durations, a day view that follows midnight, and a notice for a Harvest timer running since an earlier day.

**Architecture:** The time facade in `easy_harvest_core` gains a zone and a UTC-offset type; `WorkDay`/`Break` gain offsets and a 24:00 end flag, and compute durations from instants. A pure split function in core turns the open record into the closed record plus its continuations. The app runs it on every forward date change of its clock and at startup (synchronously in `update`, a named RSUI-08 exception), writes today's month for every transition, follows midnight in the day view, and asks Harvest for the running entry when today's entries load.

**Tech Stack:** Rust 2024 (rust-version 1.100), iced, jiff (bundled tzdb, inside `easy_harvest_core::time` only), serde, reqwest.

**Spec:** `docs/superpowers/specs/2026-12-16-midnight-split-design.md` (owner-approved; its paths predate the crate split — the anchor map below replaces them).

**Branch:** `feat/midnight` off `rebuild/rust-quality` at `5a4df79` (after the crate split). The spec's `feat/midnight-split` was named on a pre-split state; the spec's Branch line carries a dated amendment. The owner merges `feat/midnight` back into `rebuild/rust-quality`; the feature ships with the rebuild release.

## Anchor map (spec → today's tree)

| Spec says | Today |
|---|---|
| `src/state/work_day.rs` (`WorkDay`, `Break`, `worked_duration`) | `crates/easy_harvest_core/src/state/work_day.rs` |
| `src/state/persistence.rs` (`WorkDayStore`) | `crates/easy_harvest_store/src/persistence.rs` |
| `crate::time` | `crates/easy_harvest_core/src/time.rs` (+ `time/scan.rs`); new `time/zone.rs` |
| `Clock`, `refresh_now`, `EasyHarvest::new`, `load_startup_stores`, `test_instance` | `src/app.rs` (`Clock`/`system_now` move to `src/app/clock.rs` in Task 2) |
| `maybe_reload_work_day_store`, `sync_tray_phase` | `src/app/tasks.rs` (not edited by this plan) |
| `WorkDayEditState`, `WorkDayMsg` handlers | `src/app/work_day.rs` (edit state moves to `src/app/work_day_edit.rs` in Task 9) |
| `hours_summary`, "Fill" label | `src/ui/day_view.rs` (`hours_summary`, `hours_label`; also `timeline_summary`, `work_day_edit_panel`) |
| `EntryMsg::FillRemaining` | `src/app/entries.rs` (`on_fill_remaining`) |
| `settings.json` / `Settings` | `crates/easy_harvest_core/src/state/settings.rs` (`Settings::new`), `crates/easy_harvest_store/src/settings.rs` |
| `list_time_entries`, stub-server tests | `crates/easy_harvest_harvest/src/client.rs`, `crates/easy_harvest_harvest/tests/stub_server.rs` |
| `tests/persisted_format.rs`, `generate_persisted_fixtures`, `round_trip`, fixtures | `crates/easy_harvest_store/tests/persisted_format.rs`, `crates/easy_harvest_store/tests/fixtures/persisted/` (work-day fixture month `2026-03`) |
| `day_rolls_over_on_first_message_after_midnight`, `timer_running_across_midnight_keeps_its_start_day` | `src/app/tests.rs` |
| Tray actions | `src/app/subscription.rs` `action_message` maps them to `Message::WorkDay(WorkDayMsg::…)` |

## Builder's calls (the spec leaves these open)

- **Facade:** `Zone` (wraps `jiff::tz::TimeZone`, `Clone`, not `Copy`) and `UtcOffset` (serde text `"+01:00"`) live in the new `crates/easy_harvest_core/src/time/zone.rs`, re-exported from `time`. `time.rs` is ~711 non-test lines, so new code does not go there.
- **24:00:** `enum DayEnd { At(Time), Midnight }` (derived `Ord`: every `At` < `Midnight`) and `struct Stamp<T> { value: T, offset: Option<UtcOffset> }`. `WorkDay`/`Break` fields stay `pub` (plain persisted data); every app path writes ends through `set_end`, which keeps the invariant, and reads go through `end_stamp`/`day_end`, whose read rules make any field combination well defined.
- **Clock:** new variant `Clock::FixedIn(Timestamp, Zone)`; `Clock::zone()`. `Clock` loses `Copy`. The root keeps `zone: Zone` beside `now`, refreshed with it, so views get the zone without reading the environment.
- **Last-seen date:** `MidnightState { last_seen: Date, pending: bool }` in `src/app/midnight.rs`, root field `midnight`; not persisted.
- **Edit origin:** `EditField { input, shown, origin: Option<Stamp<DayEnd>> }`; the build of the saved day is the pure `apply_edit`. Edit validation compares resolved instants, not wall times (a typed time in the repeated hour against a recorded one compares correctly).
- **`midnight_split_since`:** written when `None` at startup and also at any later split check that finds it `None` (data-folder change to a folder without it); never moved once set. `None` itself never splits.
- **Unreadable month file:** the split is not retried on every tick (one banner), only at the next forward date change or restart.
- **Running entry:** fetched in `on_entries_loaded` when today's entries load; the task maps the entry to `RunningSince` with the `today` captured at dispatch; the "go to that day" button sends the existing `NavMsg::DatePickerSelect(date)`.
- **Split fixture month:** `work_days/2026-10.json` (the existing fixture holds `2026-03`; October carries the DST night).
- **Banner texts** (free per spec): given in the tasks.

## Spec premises voided against today's tree

- "A record open longer than [the previous month] … a banner tells the user to correct it": the app reads only today's and the previous month file, so such a record is never seen and no banner can name it. It is left as is (and counts to its own 24:00 when viewed). The "correct it" banner fires only for an open record before `midnight_split_since`. Recorded here and in Task 7's commit message.
- "`crate::time` stays the only module that touches jiff": now the core module `time` and its child `time/zone.rs`; the root app names no jiff (codemap invariant unchanged in substance).
- The codemap / RSDESIGN-04 / ADR-0005 say the only environment read in core is `Timestamp::to_local`; `Zone::system` becomes a second one. Task 1 updates all three texts.

## Global Constraints

- **Gate after every commit:** `scripts/quality-gate.sh` exits 0 (fmt, clippy host and `--target x86_64-pc-windows-gnu` with `-D warnings`, `cargo doc` with `-D warnings`, disallowed-path probes, core dependency boundary, `cargo test --workspace --locked`, `cargo deny check`). Zero warnings on Linux and Windows.
- **Test count never falls:** `cargo test --workspace --locked -- --list 2>/dev/null | grep -c ': test$'`, recorded before Task 1; a replaced test is replaced by at least one.
- **`#[expect]` budget** (`expect-budget.txt`, checked by `tests/expect_budget.rs`) only falls; no task adds an `#[expect]`. If one seems needed, stop and report (a rise needs the owner and a row in ADR-0002). Moving `system_now` (Task 2) keeps its one `clippy::disallowed_methods` site.
- **File size (RSDESIGN-15):** a non-test file stays under 800 lines (`tests/file_size.rs`); `file-size-budget.txt` is an exact ratchet: `src/ui/day_view.rs` (1381), `src/app/tasks.rs` (1068 at 79c9c1b; read `file-size-budget.txt` for current values), `src/app/settings.rs`, `src/app/team.rs`, `src/app/project_tracking.rs`, `src/ui/settings_view.rs` may not grow, and when a task shrinks one, the same commit lowers its line to the new count. New logic goes into new focused files (`time/zone.rs`, `state/midnight_split.rs`, `src/app/clock.rs`, `src/app/midnight.rs`, `src/app/work_day_edit.rs`, `src/app/running_timer.rs`, `src/ui/running_notice.rs`). `src/app.rs` is ~760 non-test lines: Task 2 moves `Clock` out before anything is added to it.
- **Persisted JSON byte-identical** for every existing fixture: `persisted_files_round_trip_byte_identical` stays green unchanged; `generate_persisted_fixtures` is never re-run; the settings fixture gets no `midnight_split_since`. New fields are `#[serde(default, skip_serializing_if = …)]`; no `deny_unknown_fields` (RSSEC-18, RSSEC-19).
- **No new dependency.** (Otherwise RSDEP-05 justification in the adding commit and ≥3 days' age.) jiff's existing features (`tzdb-bundle-platform`) give `Europe/Zurich` on every platform.
- **Layers:** core takes the zone and the instant as arguments (RSDESIGN-01) and reads no clock (`crates/easy_harvest_core/clippy.toml`); core tests never call `Zone::system` or `Timestamp::to_local` (use `Zone::named`/`Zone::utc`); only `crates/easy_harvest_core/src/time*` names jiff; the root app never does (ADR-0005).
- **Errors (ADR-0004):** user-facing validation errors are an enum with `Display` (RSUI-03); async errors cross as the string from `app::report`; no `Result<_, String>` in new signatures except the existing `Message` convention.
- **RSUI-08 exception:** the split and the today's-month transition I/O run synchronously in `update`; each such function's doc comment says "Synchronous in `update`: named exception to RSUI-08 (midnight-split spec), precedent `sync_tray_phase`."
- **Tests:** a test that passes with its change reverted is a defect; disk tests use `tempfile::tempdir()`; a new integration test file under `crates/<member>/tests/` starts with `#![cfg(test)]` (see the comment in `persisted_format.rs`).
- **Public repo:** no private paths, branch names of other machines, bug-register ids or descriptions of unfixed weaknesses in files or commit messages.
- **Commits:** no `Co-Authored-By` trailer; never pass `-S` or `--no-gpg-sign` (signing follows the worktree config; if a commit fails on signing, stop and ask the owner).
- **Plan rules:** anchors are module/function/string names, not line numbers; a task whose `git diff --stat -M` exceeds ~600 changed lines stops and reports instead of committing.
- **macOS:** `sync_tray_phase` and `tray_phase` exist only `#[cfg(not(target_os = "macos"))]`; every new call is gated the same way.

## Review Focus

1. **The split runs twice** (a second forward date change, or another machine already split and synced): the fresh read finds no open record; nothing is duplicated or overwritten. Test in Task 7 (`split_reads_month_files_fresh_and_is_idempotent`).
2. **The user ends yesterday's open record in edit mode while the split is pending:** after the save the record is no longer open, so no continuation appears on today. Test in Task 7 (`ending_yesterday_in_edit_leaves_nothing_to_split`).
3. **The view shows the previous month when the split writes it:** the in-memory store shows `24:00` at once, without navigating. Test in Task 7 (`split_across_month_and_year_boundaries_writes_both_files`).
4. **The machine's zone differs from the zone the times were recorded in** (travel, a changed system zone): recorded offsets keep durations unchanged. Test in Task 3 (`recorded_offsets_survive_a_zone_change`).
5. **The entry form is open on yesterday at midnight:** the view stays (the spec's testing list names only the edit mode). Test in Task 8 (`view_stays_while_an_edit_or_entry_form_is_open`).

## Task sizes and order

| # | Task | Est. changed lines |
|---|---|---|
| 1 | Time facade: `Zone`, `UtcOffset` | ~280 |
| 2 | `Clock` moves to `clock.rs`, gains `FixedIn` and `zone()`; root `zone` | ~170 |
| 3 | Work-day model: stamps, 24:00, offsets, instant durations; callers | ~520 |
| 4 | Persisted format: split fixture, older-shape test, `midnight_split_since` | ~300 |
| 5 | Pure split function | ~450 |
| 6 | Transitions act on today's month | ~200 |
| 7 | The split runs: clock read, startup, pending edit, transitions | ~550 |
| 8 | Day view follows midnight; replace `day_rolls_over_…` | ~220 |
| 9 | Edit mode: field origin, 24:00, DST | ~560 |
| 10 | Harvest timer running since an earlier day | ~330 |

---

### Task 1: Time facade — `Zone` and `UtcOffset`

**Files:**
- Create: `crates/easy_harvest_core/src/time/zone.rs` (types, impls, inline `#[cfg(test)] mod tests`)
- Modify: `crates/easy_harvest_core/src/time.rs` (`mod zone; pub use zone::{UtcOffset, Zone};`, `Time::LAST_SECOND`, module doc names `Zone`/`UtcOffset`)
- Modify: `docs/decisions/0005-time-handling.md` (new `## Amendment 3 (2026-12-17, midnight split)`), `docs/architecture/building-blocks.md` (`time` row; the core-I/O invariant row), `.claude/rules/rust-design.md` (RSDESIGN-04 text)

**Interfaces:**
- Produces (all in `easy_harvest_core::time`):
  - `#[derive(Clone, Debug)] pub struct Zone(TimeZone)`
  - `Zone::system() -> Zone` — the system zone (jiff reads `TZ`/the zone database); called by the app only.
  - `Zone::utc() -> Zone`
  - `Zone::named(name: &str) -> Option<Zone>` — IANA name from the bundled database; `None` when unknown.
  - `Zone::local(&self, instant: Timestamp) -> LocalDateTime`
  - `Zone::offset_at(&self, instant: Timestamp) -> UtcOffset`
  - `Zone::instant(&self, date: Date, time: Time, offset: Option<UtcOffset>) -> Option<Timestamp>` — with an offset: exactly that instant; without: jiff `compatible` disambiguation (repeated hour → earlier offset; skipped hour → later instant). `None` only out of range.
  - `Zone::offset_of_wall_time(&self, date: Date, time: Time) -> Option<UtcOffset>` — `None` when the wall time is skipped; the earlier offset when repeated. For typed edit times.
  - `Zone::start_of_day(&self, date: Date) -> Option<Timestamp>` — jiff `start_of_day` (local midnight, or the first instant of the day where a switch skips midnight).
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct UtcOffset(Offset)`; `UtcOffset::from_seconds(seconds: i32) -> Option<UtcOffset>` (`None` for |s| ≥ 1 day); `UtcOffset::seconds(self) -> i32`; `Display` and serde text `±HH:MM`; deserialisation accepts exactly `[+-]HH:MM` (HH ≤ 23, MM ≤ 59), else a serde error.
  - `pub const Time::LAST_SECOND: Time` (23:59:59, `civil::Time::constant`).

- [ ] **Step 1: Write the failing tests** in `zone.rs` (`zurich()` = `Zone::named("Europe/Zurich").unwrap()`, `d(y,m,d)`, `t(h,m)` helpers):

```rust
#[test] fn utc_offset_text_round_trips() {
    for s in ["+01:00", "+02:00", "-05:30", "+00:00"] {
        let o: UtcOffset = serde_json::from_str(&format!("\"{s}\"")).unwrap();
        assert_eq!(serde_json::to_string(&o).unwrap(), format!("\"{s}\""));
    }
    for bad in ["+1:00", "01:00", "+24:00", "+01:60", "+0100", ""] {
        assert!(serde_json::from_str::<UtcOffset>(&format!("\"{bad}\"")).is_err(), "{bad}");
    }
}
#[test] fn instant_with_offset_is_exact() {
    // 2026-10-25 02:30 exists twice in Europe/Zurich.
    let first = zurich().instant(d(2026,10,25), t(2,30), UtcOffset::from_seconds(7200)).unwrap();
    let second = zurich().instant(d(2026,10,25), t(2,30), UtcOffset::from_seconds(3600)).unwrap();
    assert_eq!(second.seconds_since(first), 3600);
}
#[test] fn instant_without_offset_is_compatible() {
    let z = zurich();
    let plus2 = UtcOffset::from_seconds(7200);
    assert_eq!(z.instant(d(2026,10,25), t(2,30), None), z.instant(d(2026,10,25), t(2,30), plus2));
    // Skipped March hour: 02:30 reads as 03:30 CEST.
    assert_eq!(z.instant(d(2026,3,29), t(2,30), None), z.instant(d(2026,3,29), t(3,30), plus2));
}
#[test] fn offsets_across_both_zurich_switches() {
    let z = zurich();
    let at = |dd, h, m| z.instant(dd, t(h, m), None).unwrap();
    assert_eq!(z.offset_at(at(d(2026,3,29), 0, 30)).seconds(), 3600);
    assert_eq!(z.offset_at(at(d(2026,3,29), 4, 0)).seconds(), 7200);
    assert_eq!(z.offset_at(at(d(2026,10,25), 0, 30)).seconds(), 7200);
    assert_eq!(z.offset_at(at(d(2026,10,25), 4, 0)).seconds(), 3600);
}
#[test] fn offset_of_wall_time_rejects_skipped_and_takes_earlier() {
    let z = zurich();
    assert_eq!(z.offset_of_wall_time(d(2026,3,29), t(2,30)), None);
    assert_eq!(z.offset_of_wall_time(d(2026,10,25), t(2,30)).unwrap().seconds(), 7200);
    assert_eq!(z.offset_of_wall_time(d(2026,7,1), t(9,0)).unwrap().seconds(), 7200);
}
#[test] fn start_of_day_where_a_switch_skips_midnight() {
    // America/Havana: 2025-03-09 00:00 → 01:00. If the bundled tzdb disagrees, use
    // America/Santiago 2025-09-07 and say so in the commit message.
    let z = Zone::named("America/Havana").unwrap();
    let start = z.start_of_day(d(2025,3,9)).unwrap();
    assert_eq!(z.local(start).time(), t(1,0));
    assert_eq!(z.local(z.start_of_day(d(2025,3,10)).unwrap()).time(), t(0,0));
}
#[test] fn named_rejects_an_unknown_zone() { assert!(Zone::named("Mars/Olympus").is_none()); }
#[test] fn utc_zone_has_offset_zero() { assert_eq!(Zone::utc().offset_at(Timestamp::from_unix_seconds(0).unwrap()).seconds(), 0); }
```

- [ ] **Step 2: Run** `cargo test -p easy_harvest_core time::zone` — Expected: FAIL to compile (`Zone` not found).
- [ ] **Step 3: Implement** the Interfaces in `zone.rs`; parse `±HH:MM` with the existing `Scan` helper of `time/scan.rs` where it fits. `instant` with an offset: `offset.to_timestamp(date.to_datetime(time))`; without: `tz.to_ambiguous_zoned(dt).compatible()`. `offset_of_wall_time`: `tz.to_ambiguous_timestamp(dt)` — gap → `None`, fold → the earlier offset, unambiguous → its offset.
- [ ] **Step 4: Run** `cargo test -p easy_harvest_core time::` — Expected: PASS.
- [ ] **Step 5: Docs.** ADR-0005 Amendment 3: the facade gains `Zone` and `UtcOffset`; stored work-day times carry an optional offset; `Zone::system` is the second (and only other) core read of the system zone, app-only, core tests use `Zone::named`/`Zone::utc`. Same sentence change in the building-blocks invariant row ("…except the system time-zone lookup in `Timestamp::to_local` and `Zone::system`…") and in RSDESIGN-04. `time` row: add `time/zone.rs` and the two key types.
- [ ] **Step 6: Gate and commit** — `scripts/quality-gate.sh` exits 0.

```bash
git add crates/easy_harvest_core/src/time.rs crates/easy_harvest_core/src/time/zone.rs docs/decisions/0005-time-handling.md docs/architecture/building-blocks.md .claude/rules/rust-design.md
git commit -m "feat(core): time zone and UTC offset in the time facade"
```

---

### Task 2: `Clock` in its own file, with a zone

**Files:**
- Create: `src/app/clock.rs` (move `Clock`, its `impl`, `system_now` from `src/app.rs` unchanged except below)
- Modify: `src/app.rs` (`mod clock; pub use clock::{Clock, system_now};`; field `pub zone: Zone` after `now_stamp`, doc "The clock's time zone as of the current message; durations and offsets use it."; `refresh_now` sets it; `new` and `test_instance` initialise it), `src/app/tests.rs`, `docs/architecture/building-blocks.md` (`app` row: `clock.rs`), ADR-0005 Amendment 3 (one sentence on `FixedIn`)

**Interfaces:**
- Consumes: `Zone::{system, utc, local}` (Task 1).
- Produces:
  - `#[derive(Debug, Clone)] pub enum Clock { System, Fixed(Timestamp), FixedIn(Timestamp, Zone) }` (no longer `Copy`)
  - `Clock::now(&self) -> Timestamp` (unchanged meaning; `FixedIn` returns its instant)
  - `Clock::zone(&self) -> Zone` — `System` → `Zone::system()`, `Fixed` → `Zone::utc()`, `FixedIn` → its zone.
  - `Clock::local_at(&self, instant: Timestamp) -> LocalDateTime` = `self.zone().local(instant)`.
  - `EasyHarvest.zone: Zone`; `refresh_now` sets `now_stamp`, `zone`, `now` in that order.

- [ ] **Step 1: Write the failing tests** in `src/app/tests.rs` beside `clock_at`, plus a helper used by later tasks:

```rust
/// A fixed clock at `date` `time` (wall clock) in Europe/Zurich.
fn zurich_clock(date: Date, h: u32, m: u32) -> super::Clock {
    let zone = Zone::named("Europe/Zurich").unwrap();
    let at = zone.instant(date, Time::new(h, m, 0).unwrap(), None).unwrap();
    super::Clock::FixedIn(at, zone)
}
#[test] fn fixed_in_clock_reads_its_zone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.clock = zurich_clock(Date::new(2026, 7, 1).unwrap(), 9, 0);
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    assert_eq!(app.now.time(), Time::new(9, 0, 0).unwrap());
    assert_eq!(app.zone.offset_at(app.now_stamp).seconds(), 7200);
}
#[test] fn fixed_clock_zone_is_utc() {
    assert_eq!(clock_at(BEFORE_MIDNIGHT).zone().offset_at(Timestamp::from_unix_seconds(0).unwrap()).seconds(), 0);
}
```

- [ ] **Step 2: Run** `cargo test --lib fixed_in_clock` — Expected: FAIL to compile.
- [ ] **Step 3: Implement** the move and the Interfaces; in `test_instance`, build `now`/`zone` from `clock` before moving it into the struct (it is no longer `Copy`).
- [ ] **Step 4: Run** `cargo test --lib clock` and `cargo test --test file_size` — Expected: PASS; `src/app.rs` non-test lines lower than before.
- [ ] **Step 5: Gate and commit** — `git commit -m "refactor(app): clock in its own module, with a time zone"` (add `src/app.rs src/app/clock.rs src/app/tests.rs docs/…`).

---

### Task 3: Work-day model — stamps, 24:00, offsets, durations from instants

**Files:**
- Modify: `crates/easy_harvest_core/src/state/work_day.rs` (types, fields, methods, tests; existing tests take the new arguments)
- Modify callers so behaviour is unchanged except durations: `src/app/work_day.rs` (transitions pass offsets; `on_resume` and `on_edit_save` use `set_start`/`set_end`/`Break::new`), `src/app/entries.rs` (`on_fill_remaining`), `src/ui/day_view.rs` (`hours_summary`, `hours_label`, `timeline_summary` shows `day_end().hh_mm()`), `crates/easy_harvest_store/src/persistence.rs` tests, `src/app/tests.rs`

**Interfaces:**
- Consumes: `Zone`, `UtcOffset`, `Time::LAST_SECOND` (Task 1); `EasyHarvest.zone` (Task 2).
- Produces (in `easy_harvest_core::state::work_day`):
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)] pub enum DayEnd { At(Time), Midnight }`; `DayEnd::hh_mm(self) -> String` (`"24:00"` for `Midnight`).
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct Stamp<T> { pub value: T, pub offset: Option<UtcOffset> }`; `Stamp::new(value: T, offset: Option<UtcOffset>) -> Stamp<T>`.
  - `Stamp<Time>::instant(self, date: Date, zone: &Zone) -> Option<Timestamp>`; `Stamp<DayEnd>::instant(self, date: Date, zone: &Zone) -> Option<Timestamp>` (`Midnight` → `zone.start_of_day(date + 1)`; `At(t)` → `zone.instant(date, t, offset)`).
  - New persisted fields, in this order: `WorkDay { date, start_time, start_offset: Option<UtcOffset>, breaks, end_time, end_offset: Option<UtcOffset>, ends_at_midnight: bool }`, `Break { start, start_offset: Option<UtcOffset>, end, end_offset: Option<UtcOffset>, ends_at_midnight: bool }`. Offsets `#[serde(default, skip_serializing_if = "Option::is_none")]`, flags `#[serde(default, skip_serializing_if = "is_false")]` with a private `fn is_false(b: &bool) -> bool`.
  - Reads: `WorkDay::start_stamp(&self) -> Option<Stamp<Time>>`, `WorkDay::end_stamp(&self) -> Option<Stamp<DayEnd>>`, `WorkDay::day_end(&self) -> Option<DayEnd>`; `Break::start_stamp(&self) -> Stamp<Time>`, `Break::end_stamp(&self) -> Option<Stamp<DayEnd>>`. Read rule: end `None` → `None` (flag ignored); end `Some` and flag → `Midnight`; else `At(end)`.
  - Writes: `WorkDay::set_start(&mut self, start: Option<Stamp<Time>>)`, `WorkDay::set_end(&mut self, end: Option<Stamp<DayEnd>>)`, `Break::new(start: Stamp<Time>, end: Option<Stamp<DayEnd>>) -> Break`, `Break::set_end(&mut self, end: Option<Stamp<DayEnd>>)`. `set_end(Midnight)` stores `Time::LAST_SECOND` + flag; any other value clears the flag; `None` clears end, offset and flag.
  - Transitions: `start(&mut self, time: Time, offset: UtcOffset)`, `start_break(&mut self, time: Time, offset: UtcOffset)`, `end_break(&mut self, time: Time, offset: UtcOffset)`, `end(&mut self, time: Time, offset: UtcOffset)`, `end_at(&mut self, end: DayEnd, offset: UtcOffset)` (closes an open break with the same end, then the day; `end` delegates to it).
  - Durations: `break_duration(&self, zone: &Zone) -> Duration`, `worked_duration(&self, now: Timestamp, zone: &Zone) -> Duration`, `worked_hours(&self, now: Timestamp, zone: &Zone) -> f64`, `unbooked_hours(&self, booked_hours: f64, now: Timestamp, zone: &Zone) -> f64`. Upper bound: the end instant; else the open break's start instant; else, when `self.date < zone.local(now).date()`, `zone.start_of_day(date + 1)` (the record's own 24:00); else `now`. Spans that resolve to `None` or run backwards count zero, as today. `worked_hours`' comment: "at most 90 000 s (a 25 h day)".

- [ ] **Step 1: Write the failing tests** in `work_day.rs` (helpers: `utc()`, `zurich()`, `ts(zone, date, h, m) -> Timestamp`, `off(h) -> UtcOffset`). Existing tests keep their assertions, now calling `day.start(t(9, 0), off(0))` and `worked_hours(ts(&utc(), date(), 11, 0), &utc())`.

```rust
#[test] fn open_record_before_today_counts_to_its_own_midnight() {
    let mut day = WorkDay::new(d(2025, 1, 14));
    day.start(t(21, 0), off(0));
    let three_days_later = ts(&utc(), d(2025, 1, 17), 10, 0);
    assert_eq!(day.worked_hours(three_days_later, &utc()), 3.0);
}
#[test] fn open_record_dated_today_counts_to_now() { /* start 09:00, now 11:00 same date → 2.0 */ }
#[test] fn october_day_lasts_25_hours() {
    let mut day = WorkDay::new(d(2026, 10, 25));
    day.start(t(0, 0), off(2));
    day.end_at(DayEnd::Midnight, off(1));
    assert_eq!(day.worked_duration(ts(&zurich(), d(2026, 10, 26), 12, 0), &zurich()).seconds(), 90_000);
}
#[test] fn march_day_lasts_23_hours() { /* 2026-03-29 00:00 +01:00 → Midnight → 82_800 s */ }
#[test] fn offsetless_legacy_record_on_the_october_night() {
    // Older version: 00:00–04:00 with no offsets → 00:00 +02:00 to 04:00 +01:00 = 5 h.
    let day: WorkDay = serde_json::from_str(r#"{"date":"2026-10-25","start_time":"00:00:00","breaks":[],"end_time":"04:00:00"}"#).unwrap();
    assert_eq!(day.worked_hours(ts(&zurich(), d(2026, 10, 25), 12, 0), &zurich()), 5.0);
}
#[test] fn offsetless_legacy_time_in_the_skipped_march_hour() {
    // 02:30 reads as 03:30 CEST: 00:00 +01:00 → 03:30 +02:00 = 2 h 30.
    let day: WorkDay = serde_json::from_str(r#"{"date":"2026-03-29","start_time":"00:00:00","breaks":[],"end_time":"02:30:00"}"#).unwrap();
    assert_eq!(day.worked_hours(ts(&zurich(), d(2026, 3, 29), 12, 0), &zurich()), 2.5);
}
#[test] fn recorded_offsets_survive_a_zone_change() {
    // Recorded in Zurich in October; read on a machine in UTC: same 7 h 30.
    let mut day = WorkDay::new(d(2026, 10, 26));
    day.start(t(9, 0), off(1));
    day.end(t(16, 30), off(1));
    assert_eq!(day.worked_hours(ts(&utc(), d(2026, 10, 27), 0, 0), &utc()), 7.5);
}
#[test] fn flag_wins_over_the_stored_end() {
    let day: WorkDay = serde_json::from_str(r#"{"date":"2026-04-10","start_time":"21:00:00","breaks":[],"end_time":"23:00:00","ends_at_midnight":true}"#).unwrap();
    assert_eq!(day.day_end(), Some(DayEnd::Midnight));
}
#[test] fn last_second_without_flag_stays_a_time() { /* end "23:59:59", no flag → Some(At(23:59:59)) */ }
#[test] fn flag_with_null_end_is_ignored() { /* end_time null + flag → day_end() None, phase() Working */ }
#[test] fn set_end_keeps_the_invariant() {
    let mut day = WorkDay::new(date());
    day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
    assert_eq!((day.end_time, day.ends_at_midnight), (Some(Time::LAST_SECOND), true));
    day.set_end(Some(Stamp::new(DayEnd::At(t(17, 0)), None)));
    assert!(!day.ends_at_midnight);
    day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
    day.set_end(None);
    assert_eq!((day.end_time, day.end_offset, day.ends_at_midnight), (None, None, false));
}
#[test] fn end_at_midnight_closes_the_open_break() { /* break open → break end_stamp == Midnight with same offset */ }
#[test] fn midnight_sorts_after_every_time_and_shows_24_00() {
    assert!(DayEnd::At(Time::LAST_SECOND) < DayEnd::Midnight);
    assert_eq!(DayEnd::Midnight.hh_mm(), "24:00");
}
#[test] fn unsplit_record_serialises_without_new_fields() {
    let mut day = WorkDay::new(date());
    day.start_time = Some(t(9, 0));
    day.end_time = Some(t(17, 0));
    let json = serde_json::to_string(&day).unwrap();
    assert!(!json.contains("offset") && !json.contains("ends_at_midnight"), "{json}");
}
```

- [ ] **Step 2: Run** `cargo test -p easy_harvest_core state::work_day` — Expected: FAIL to compile.
- [ ] **Step 3: Implement** the Interfaces in `work_day.rs`.
- [ ] **Step 4: Update callers.** App transitions pass `self.zone.offset_at(self.now_stamp)`. `on_resume`: the gap break is `Break::new(end_stamp-as-start, Some(now stamp))` only when the end is `At(t)` with `t < now.time()`; then `day.set_end(None)`. `on_edit_save` (until Task 9): writes through `set_start(Some(Stamp::new(t, None)))`, `set_end(…At(t)…, None)` and `Break::new(…, None)`, so an edited time drops its stale offset and flag. `hours_summary`/`hours_label`/`on_fill_remaining` pass `now_stamp` and `&zone`; `timeline_summary(work_day: &WorkDay, zone: &Zone)` shows `day_end().map_or("…".into(), DayEnd::hh_mm)` and `break_duration(zone)`. Import `Zone` on the existing `use easy_harvest_core::time::{Date, Weekday};` line. `src/ui/day_view.rs` must not grow: pull a wrapped expression into a `let`, or drop the now-unused `let now = state.now;`; if it shrank, lower its budget line.
- [ ] **Step 5: Run** `cargo test --workspace --locked` — Expected: PASS, test count not lower; `cargo test --test file_size` PASS.
- [ ] **Step 6: Gate and commit** — `git commit -m "feat(core): work days carry UTC offsets and a 24:00 end; durations from instants"`. Message names the intended behaviour change: DST nights now count real elapsed time; an open record dated before today counts to its own 24:00.

---

### Task 4: Persisted format — split fixture, older-shape proof, `midnight_split_since`

**Files:**
- Create: `crates/easy_harvest_store/tests/fixtures/persisted/work_days/2026-10.json` (generated, Step 3)
- Modify: `crates/easy_harvest_store/tests/persisted_format.rs` (const `WORK_DAYS_2026_10`, `#[ignore]` `generate_split_fixture`, two tests, header note; `sample_settings` gets `midnight_split_since: None`)
- Modify: `crates/easy_harvest_core/src/state/settings.rs` (field, `Settings::new`, `mark_split_since`, test)

**Interfaces:**
- Consumes: Task 3's fields and reads.
- Produces: `Settings.midnight_split_since: Option<Date>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`, placed last among the persisted fields); `Settings::mark_split_since(&mut self, today: Date) -> bool` — sets `today` only when `None`, returns whether it changed.

- [ ] **Step 1: Write the failing tests.**

```rust
// persisted_format.rs
const WORK_DAYS_2026_10: &str = r#"{
  "2026-10-24": {"date":"2026-10-24","start_time":"22:00:00","start_offset":"+02:00",
    "breaks":[{"start":"23:30:00","start_offset":"+02:00","end":"23:59:59","end_offset":"+02:00","ends_at_midnight":true}],
    "end_time":"23:59:59","end_offset":"+02:00","ends_at_midnight":true},
  "2026-10-25": {"date":"2026-10-25","start_time":"00:00:00","start_offset":"+02:00",
    "breaks":[{"start":"00:00:00","start_offset":"+02:00","end":"00:15:00","end_offset":"+02:00"}],
    "end_time":"04:00:00","end_offset":"+01:00"},
  "2026-10-26": {"date":"2026-10-26","start_time":"09:00:00","start_offset":"+01:00","breaks":[],
    "end_time":"17:00:00","end_offset":"+01:00"}
}"#;

#[test] fn split_fixture_reads_flags_and_offsets() {
    let (store, backup) = WorkDayStore::load(&fixture_dir(), 2026, 10);
    assert!(backup.is_none());
    let zurich = Zone::named("Europe/Zurich").unwrap();
    let later = zurich.instant(Date::new(2026, 11, 1).unwrap(), Time::new(12, 0, 0).unwrap(), None).unwrap();
    let day = |d| store.get(Date::new(2026, 10, d).unwrap()).unwrap();
    assert_eq!(day(24).day_end(), Some(DayEnd::Midnight));
    assert_eq!(day(24).breaks[0].end_stamp().unwrap().value, DayEnd::Midnight);
    assert_eq!(day(24).worked_hours(later, &zurich), 1.5);
    assert_eq!(day(25).worked_hours(later, &zurich), 4.75); // 00:00+02 → 04:00+01 = 5 h − 15 min
    assert_eq!(day(26).worked_hours(later, &zurich), 8.0);
}

#[test] fn older_version_reads_split_fixture_as_ended_days() {
    #[derive(serde::Deserialize, serde::Serialize)]
    struct OldBreak { start: Time, end: Option<Time> }
    #[derive(serde::Deserialize, serde::Serialize)]
    struct OldWorkDay { date: Date, start_time: Option<Time>, breaks: Vec<OldBreak>, end_time: Option<Time> }
    let text = fs::read_to_string(fixture_dir().join("work_days/2026-10.json")).unwrap();
    let old: std::collections::BTreeMap<Date, OldWorkDay> = serde_json::from_str(&text).unwrap();
    assert!(old.values().all(|d| d.end_time.is_some() && d.breaks.iter().all(|b| b.end.is_some())));
    assert_eq!(old[&Date::new(2026, 10, 24).unwrap()].end_time.unwrap().to_string(), "23:59:59");
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("work_days")).unwrap();
    fs::write(dir.path().join("work_days/2026-10.json"), serde_json::to_string_pretty(&old).unwrap()).unwrap();
    let (store, backup) = WorkDayStore::load(dir.path(), 2026, 10);
    assert!(backup.is_none());
    let d24 = store.get(Date::new(2026, 10, 24).unwrap()).unwrap();
    assert_eq!(d24.day_end(), Some(DayEnd::At(Time::LAST_SECOND)));
    assert!(store.all_days().all(|d| d.start_offset.is_none() && d.end_offset.is_none() && !d.ends_at_midnight));
}

#[test] fn midnight_split_since_round_trips_and_is_absent_when_unset() {
    // save with Some(2026-12-17): file text contains `"midnight_split_since": "2026-12-17"`, load returns it;
    // save with None: the text has no `midnight_split_since`.
}
```

```rust
// settings.rs tests
#[test] fn mark_split_since_writes_once() {
    let mut s = Settings::default();
    assert!(s.mark_split_since(Date::new(2026, 12, 17).unwrap()));
    assert!(!s.mark_split_since(Date::new(2026, 12, 18).unwrap()));
    assert_eq!(s.midnight_split_since, Date::new(2026, 12, 17));
}
```

- [ ] **Step 2: Run** `cargo test -p easy_harvest_store --test persisted_format` and `cargo test -p easy_harvest_core mark_split_since` — Expected: FAIL (field missing; fixture missing).
- [ ] **Step 3: Implement** the settings field and `mark_split_since`; add `#[ignore = "writes the split fixture; run once, never again (its bytes are the contract)"] fn generate_split_fixture()` that loads `WORK_DAYS_2026_10` with `from_json`, `set`s each day into `WorkDayStore::load(&fixture_dir(), 2026, 10).0` and saves. Run it once: `cargo test -p easy_harvest_store --test persisted_format generate_split_fixture -- --ignored`. Check the written file holds exactly the three days with the fields in the order of Task 3. Add to the file header: "`work_days/2026-10.json` (a split day, a split break, offsets across the October DST night) was written once by `generate_split_fixture` in the commit that added it."
- [ ] **Step 4: Run** `cargo test -p easy_harvest_store --test persisted_format` — Expected: PASS, including `persisted_files_round_trip_byte_identical` (which now also sweeps `2026-10.json`) and `settings_written_by_this_version_loads_in_fixture_form` unchanged; `git status` shows no change to any existing fixture.
- [ ] **Step 5: Gate and commit** — `git commit -m "test(store): golden fixture for split days; settings remember when splitting began"`.

---

### Task 5: The pure split function

**Files:**
- Create: `crates/easy_harvest_core/src/state/midnight_split.rs` (+ inline tests)
- Modify: `crates/easy_harvest_core/src/state.rs` (`pub mod midnight_split;`), `docs/architecture/building-blocks.md` (`state` row)

**Interfaces:**
- Consumes: Task 1 (`Zone`), Task 3 (`WorkDay`, `DayEnd`, `end_at`, transitions, `day_end`).
- Produces (in `easy_harvest_core::state::midnight_split`):
  - `pub fn latest_open_before<'a>(days: impl IntoIterator<Item = &'a WorkDay>, today: Date) -> Option<&'a WorkDay>` — the latest record with a start, no end (`day_end() == None`), dated before `today`.
  - `#[derive(Debug, Clone)] pub enum SplitOutcome { NothingOpen, NeedsCorrection { date: Date }, Split { days: Vec<WorkDay>, stopped_before: Option<Date> } }`
  - `pub fn split_open_day(open: &WorkDay, now: Timestamp, zone: &Zone, split_since: Date, occupied: &BTreeSet<Date>) -> SplitOutcome`

Algorithm (`today = zone.local(now).date()`):
1. `open` has no start, has an end, or `open.date >= today` → `NothingOpen`.
2. `open.date < split_since` → `NeedsCorrection { date: open.date }`.
3. `on_break = open.phase() == WorkPhase::OnBreak`. `closed = open.clone()`; `closed.end_at(DayEnd::Midnight, zone.offset_at(next))` with `next = zone.start_of_day(open.date + 1)`. `days = vec![closed]`.
4. For each `date` from `open.date + 1` through `today`: if `occupied.contains(&date)` → `stopped_before = Some(date)`, stop. Else `start = zone.start_of_day(date)`; `day = WorkDay::new(date)`; `day.start(zone.local(start).time(), zone.offset_at(start))`; if `on_break`, `day.start_break(` same `)`; if `date < today`, `day.end_at(DayEnd::Midnight, zone.offset_at(zone.start_of_day(date + 1)))`; push.
5. A `None` from date arithmetic or `start_of_day` ends the loop. Return `Split { days, stopped_before }`.

- [ ] **Step 1: Write the failing tests** (helpers `utc()`, `zurich()`, `at(zone, date, h, m) -> Timestamp`, `open_at(date, h, m, offset) -> WorkDay`, `since()` = `d(2025, 1, 1)`, `none()` = empty set; `split(…)` unwraps `SplitOutcome::Split`):

```rust
#[test] fn one_midnight() { // 21:00 start → tick at 01:30 next day
    let (days, stopped) = split(&open_at(d(2025,1,14), 21, 0, off(0)), at(&utc(), d(2025,1,15), 1, 30), &utc());
    assert_eq!(stopped, None);
    assert_eq!(days.len(), 2);
    assert_eq!(days[0].day_end(), Some(DayEnd::Midnight));
    assert_eq!(days[0].worked_hours(at(&utc(), d(2025,1,15), 1, 30), &utc()), 3.0);
    assert_eq!((days[1].date, days[1].start_time.unwrap().hh_mm(), days[1].phase()), (d(2025,1,15), "00:00".into(), WorkPhase::Working));
    let mut today = days[1].clone();
    today.end(t(1, 30), off(0));
    assert_eq!(today.worked_hours(at(&utc(), d(2025,1,15), 1, 30), &utc()), 1.5);
}
#[test] fn every_missed_midnight() { // Friday 22:00 → Monday 08:00
    let (days, _) = split(&open_at(d(2025,1,10), 22, 0, off(0)), at(&utc(), d(2025,1,13), 8, 0), &utc());
    let dates: Vec<_> = days.iter().map(|d| d.date).collect();
    assert_eq!(dates, [d(2025,1,10), d(2025,1,11), d(2025,1,12), d(2025,1,13)]);
    for full in &days[1..3] { assert_eq!((full.start_time.unwrap().hh_mm(), full.day_end()), ("00:00".into(), Some(DayEnd::Midnight))); }
    assert_eq!(days[3].phase(), WorkPhase::Working);
}
#[test] fn open_break_at_midnight() { // break open since 23:30: closed day's break ends 24:00; next day starts 00:00 on an open break from 00:00
}
#[test] fn month_and_year_boundaries() { // 30 Nov 2026 → 1 Dec; 31 Dec 2026 → 1 Jan 2027: dates of days[0], days[1]
}
#[test] fn an_existing_later_record_stops_the_continuation() {
    // open 12 Jan 21:00, occupied {14 Jan}, now 15 Jan 10:00
    // → days 12 (ends 24:00) and 13 (00:00–24:00); stopped_before Some(14 Jan); no day for 14 or 15
}
#[test] fn split_days_round_trip_the_flag() { // serde_json round trip of days[0] keeps day_end() == Midnight
}
#[test] fn last_second_without_flag_is_not_open() { // end "23:59:59", no flag → NothingOpen
}
#[test] fn flag_with_a_null_end_is_split_as_open() { // JSON with ends_at_midnight true, end_time null → Split
}
#[test] fn open_record_before_split_since_needs_correction() {
    assert!(matches!(split_open_day(&open_at(d(2024,12,30), 9, 0, off(0)), at(&utc(), d(2025,1,15), 8, 0), &utc(), since(), &none()),
        SplitOutcome::NeedsCorrection { date } if date == d(2024,12,30)));
}
#[test] fn march_night_counts_five_hours() {
    // Europe/Zurich: open 2026-03-28 22:00 +01:00; now 2026-03-29 04:00; end today's record at 04:00 +02:00
    // → 2 h before midnight + 3 h after = 5 h
}
#[test] fn october_night_counts_seven_hours() {
    // open 2026-10-24 22:00 +02:00; end 2026-10-25 04:00 +01:00 → 2 h + 5 h = 7 h
}
#[test] fn october_end_in_the_repeated_hour_keeps_its_offset() {
    // after the split, end at 02:30 +01:00 → 3.5 h after midnight; the same 02:30 at +02:00 → 2.5 h
}
#[test] fn break_across_the_dst_switch() {
    // October: break 01:30 +02:00 → 02:30 +01:00 counts 2 h of break; worked 00:00–04:00 = 5 h − 2 h = 3 h
}
#[test] fn zone_whose_switch_skips_midnight_splits_at_start_of_day() {
    // America/Havana (or the zone Task 1 chose): open 2025-03-08 21:00; now 2025-03-09 10:00
    // → days[1].start_time == 01:00; days[0] end instant == zone.start_of_day(2025-03-09)
}
#[test] fn latest_open_before_takes_the_latest_open_record() { // two open records before today + one today → the later one before today
}
```

- [ ] **Step 2: Run** `cargo test -p easy_harvest_core state::midnight_split` — Expected: FAIL to compile.
- [ ] **Step 3: Implement** the Interfaces per the algorithm.
- [ ] **Step 4: Run** `cargo test -p easy_harvest_core` — Expected: PASS.
- [ ] **Step 5: Gate and commit** — `git commit -m "feat(core): split an open work day at every missed midnight"`.

---

### Task 6: Work-day transitions act on today's month

**Files:**
- Modify: `src/app/work_day.rs` (`Start`, `StartBreak`, `EndBreak`, `End`, `on_resume` go through one helper), `src/app/tests.rs`

**Interfaces:**
- Consumes: Task 3 transitions; `EasyHarvest.zone`, `now_stamp`.
- Produces: `fn change_today(&mut self, change: impl FnOnce(&mut WorkDay, Time, UtcOffset))` on `EasyHarvest` in `src/app/work_day.rs` — reads today's record from `work_day_store` when it holds today's month, otherwise from `WorkDayStore::load(data_dir, today.year(), today.month())`; applies `change(day, now.time(), zone.offset_at(now_stamp))`; saves that store (error → the existing "Failed to save work day: {e}" banner); `work_day_store` changes only when it holds today's month; then `sync_tray_phase` (cfg-gated). Doc comment carries the RSUI-08 exception sentence (Global Constraints).

- [ ] **Step 1: Write the failing tests** in `src/app/tests.rs`:

```rust
#[test] fn tray_end_on_1_dec_writes_the_december_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let (nov30, dec1) = (Date::new(2026, 11, 30).unwrap(), Date::new(2026, 12, 1).unwrap());
    app.clock = zurich_clock(dec1, 8, 0);
    app.current_date = nov30;
    app.maybe_reload_work_day_store();
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    let nov_file = dir.path().join("work_days/2026-11.json");
    let before = fs::read(&nov_file).ok();
    app.clock = zurich_clock(dec1, 17, 0);
    drop(app.update(Message::WorkDay(WorkDayMsg::End)));
    let dec = WorkDayStore::load(dir.path(), 2026, 12).0;
    assert_eq!(dec.get(dec1).unwrap().day_end(), Some(DayEnd::At(Time::new(17, 0, 0).unwrap())));
    assert_eq!(fs::read(&nov_file).ok(), before);
    assert!(app.work_day_store.get(dec1).is_none()); // the view's November store is not touched
}
#[test] fn transitions_record_the_clock_offset() {
    // zurich_clock(2026-07-01, 9, 0); Start → start_offset == Some(+02:00) (7200 s)
}
#[test] fn resume_clears_the_midnight_flag() {
    // today's record ended 24:00 (set_end Midnight, saved); Resume → end_time None, end_offset None, !ends_at_midnight
}
```

- [ ] **Step 2: Run** `cargo test --lib tray_end_on_1_dec` — Expected: FAIL (the end lands in the November store).
- [ ] **Step 3: Implement** `change_today` and route the five transitions through it.
- [ ] **Step 4: Run** `cargo test --lib` — Expected: PASS.
- [ ] **Step 5: Gate and commit** — `git commit -m "fix(app): work-day transitions write today's month file"`; message names the intended behaviour change (a transition while the view shows another month no longer writes into that month's file).

---

### Task 7: The split runs — clock read, startup, pending edit, transitions

**Files:**
- Create: `src/app/midnight.rs`, `src/app/midnight/tests.rs` (`#[cfg(test)] mod tests;` in `midnight.rs`)
- Modify: `crates/easy_harvest_store/src/persistence.rs` (`is_loaded`), `src/app.rs` (`mod midnight;`, field `pub midnight: MidnightState`, `refresh_now` calls `on_clock_read`, `new` calls `split_at_startup` before `initial_tray_phase`; `test_instance` sets `midnight_split_since: Date::new(2025, 1, 1)` and `MidnightState::new(today)`), `src/app/work_day.rs` (the five transitions call `split_before_transition` first), `src/app/tests.rs` (replace `timer_running_across_midnight_keeps_its_start_day`), `docs/architecture/building-blocks.md` (`app` row)

**Interfaces:**
- Consumes: Task 4 (`Settings::mark_split_since`, `midnight_split_since`), Task 5 (`latest_open_before`, `split_open_day`, `SplitOutcome`), Task 6 (`change_today`).
- Produces:
  - `WorkDayStore::is_loaded(&self) -> bool` (`!load_failed`).
  - `#[derive(Debug, Clone, Copy)] pub struct MidnightState { last_seen: Date, pending: bool }`, re-exported from `app` like `WorkDayEditState` (a root field's type must not be private: `private_interfaces`); `MidnightState::new(today: Date) -> MidnightState` (`pending: false`).
  - `pub(super) enum SplitRun { Blocked, Ran(Option<String>) }` (the `String` is a banner).
  - `pub(super) fn split_open_days(settings: &mut Settings, in_memory: &mut WorkDayStore, now: Timestamp, zone: &Zone, edit_date: Option<Date>) -> SplitRun`
  - `pub(super) fn split_at_startup(settings: &mut Settings, work_day_store: &mut WorkDayStore, now: Timestamp, zone: &Zone) -> Option<String>` — `split_open_days(…, None)`, returns the banner.
  - `EasyHarvest::on_clock_read(&mut self)` (Task 8 changes it to return `Task<Message>`), `EasyHarvest::split_before_transition(&mut self)`.

`split_open_days` steps (doc comment carries the RSUI-08 exception sentence):
1. `today = zone.local(now).date()`. If `settings.mark_split_since(today)`, save settings (`easy_harvest_store::settings::save`); an error becomes the banner "Failed to save settings: {e}".
2. Fresh read from disk: `cur = WorkDayStore::load(data_dir, today)`, `prev = WorkDayStore::load(data_dir, today.shift_month(-1))`; corrupt reports join the banner via `easy_harvest_store::io::corrupt_banner`.
3. `open = latest_open_before(prev.all_days().chain(cur.all_days()), today)`; none → `Ran(banner)`.
4. `edit_date` within `open.date..=today` → `Blocked` (nothing written).
5. `split_since = settings.midnight_split_since` (`None` → `Ran(banner)`); `occupied` = dates of records with a start in both stores; `split_open_day(…)`.
6. `NeedsCorrection { date }` → banner "The work day of {date.swiss()} was never ended. Correct it in edit mode." `Split { days, stopped_before }`: if a store that would receive a day is not `is_loaded()`, write nothing and set the banner "Failed to save work day: {StoreError::NotLoaded}" text; else `set` each day into the store of its month, save each changed store (error → "Failed to save work day: {e}"), and move a saved store into `*in_memory` when it holds the same month. `stopped_before = Some(_)` → banner "The running work day of {open.date.swiss()} was ended at midnight: a later day already has a record." Return `Ran(banner)`.

`on_clock_read`: `today = self.now.date()`; `previous = last_seen`; `last_seen = today`; `today > previous` → `pending = true`. If `pending`: `split_open_days(…, self.work_day_edit.edit_mode.then_some(self.current_date))`; `Ran(b)` → `pending = false`, append `b`, `sync_tray_phase` (cfg); `Blocked` → stay pending. A backward change only updates `last_seen`.

`split_before_transition`: if `pending`, reset `work_day_edit` to default (as `EditCancel`), append "Your unsaved work-day edit was discarded: the day was split at midnight.", run `split_open_days(…, None)`, clear `pending`, append its banner.

- [ ] **Step 1: Write the failing tests** in `src/app/midnight/tests.rs` (UTC test instance; constants `JAN14_2100 = 1_736_888_400`, `JAN15_0030 = 1_736_901_000`, `JAN15_0130 = 1_736_904_600`; helper `at_utc(date, h, m) -> Clock`; `app.current_date` set explicitly where a test needs the pre-midnight date, since moving `test_instance`'s clock to the evening before is a backward change):

```rust
#[test] fn tick_after_midnight_splits_the_running_day() {
    // clock JAN14_2100; current_date 2025-01-14; Start; clock JAN15_0030; Tick; clock JAN15_0130; End.
    // Jan 14: start "21:00", day_end().unwrap().hh_mm() == "24:00", worked 3.0 h.
    // Jan 15: start "00:00", end "01:30", worked 1.5 h. Both on disk in 2025-01.json.
}
#[test] fn startup_split_fills_every_missed_midnight() {
    // Friday 2025-01-10 22:00 Start saved to disk; split_at_startup(settings, store, Monday 2025-01-13 08:00, utc)
    // → Fri 22:00–24:00; Sat, Sun 00:00–24:00; Mon 00:00 Working; banner None.
}
#[test] fn backward_date_change_neither_splits_nor_records_a_change() {
    // test_instance (15 Jan 12:00); Start; clock 2025-01-14 23:00; Tick → 15 Jan record unchanged, no 14 Jan record.
}
#[test] fn split_waits_for_an_edit_of_an_affected_date() {
    // open 14 Jan 21:00; edit_mode on 14 Jan; tick 15 Jan 00:30 → 14 Jan still open, no 15 Jan record;
    // EditCancel; next Tick → split done.
}
#[test] fn edit_of_an_unaffected_date_does_not_delay_the_split() { // edit on 10 Jan; split runs on the tick
}
#[test] fn ending_yesterday_in_edit_leaves_nothing_to_split() {
    // open 14 Jan 21:00, edit on 14 Jan pending past midnight; EditSave with end "23:00"; Tick
    // → 14 Jan ends 23:00 (no flag), 15 Jan has no record.
}
#[test] fn tray_transition_while_pending_discards_the_edit_then_ends_today() {
    // open 14 Jan 21:00, edit on 14 Jan with a changed start input; tick 00:30 (pending); clock 01:30; WorkDayMsg::End
    // → edit_mode false, banner contains "discarded"; 14 Jan ends 24:00 with the stored start 21:00;
    // 15 Jan 00:00–01:30.
}
#[test] #[cfg(not(target_os = "macos"))] fn tray_phase_follows_the_split() {
    // open 14 Jan 21:00 with a break started 23:30; tick 00:30 → *app.tray_phase.lock() == WorkPhase::OnBreak
}
#[test] fn an_existing_later_record_stops_the_continuation() {
    // open 12 Jan 21:00; 14 Jan record 08:00–17:00 on disk; tick 15 Jan 10:00
    // → 13 Jan 00:00–24:00; 14 Jan untouched; no 15 Jan record; banner contains "12.01.2025"
}
#[test] fn open_day_before_split_since_gets_the_correction_banner() {
    // midnight_split_since 2025-01-14; open 13 Jan; tick → 13 Jan still open; banner contains "13.01.2025" and "never ended"
}
#[test] fn split_reads_month_files_fresh_and_is_idempotent() {
    // in-memory store: 14 Jan open; disk: 14 Jan ended 23:00 (another machine). Tick 15 Jan → no 15 Jan record,
    // 14 Jan ends 23:00. Then a second forward change (clock 16 Jan) → files byte-identical to before.
}
#[test] fn unreadable_month_file_blocks_the_split() {
    // open 14 Jan on disk; replace work_days/2025-01.json by a directory after loading; tick 15 Jan
    // → banner contains "Failed to save work day"; no file written.
}
#[test] fn split_across_month_and_year_boundaries_writes_both_files() {
    // for (open, today) in [(2026-11-30, 2026-12-01), (2026-12-31, 2027-01-01)]: current_date set to the 15th of
    // the open month, store reloaded; open 21:00; tick today 00:30
    // → app.work_day_store.get(open).day_end() == Midnight without reload; today's month file holds today 00:00 Working.
}
```

In `src/app/tests.rs`, replace `timer_running_across_midnight_keeps_its_start_day` with `timer_running_across_midnight_continues_on_the_new_day` (set `current_date` to 2025-01-14; Start at `BEFORE_MIDNIGHT`; Tick at `BEFORE_MIDNIGHT + 2` → 14 Jan `day_end() == Some(DayEnd::Midnight)`, 15 Jan `phase() == WorkPhase::Working`).

- [ ] **Step 2: Run** `cargo test --lib midnight` — Expected: FAIL to compile.
- [ ] **Step 3: Implement** the Interfaces and the steps above.
- [ ] **Step 4: Run** `cargo test --workspace --locked` and `cargo test --test file_size` — Expected: PASS; `src/app.rs` under 800 non-test lines.
- [ ] **Step 5: Gate and commit** — `git commit -m "feat(app): split the running work day at every missed midnight"`. Message names: the startup split in `EasyHarvest::new`, the RSUI-08 exception, and the voided look-back-banner premise (records older than the previous month are not read, so no banner names them).

---

### Task 8: The day view follows midnight

**Files:**
- Modify: `src/app/midnight.rs` (`on_clock_read` returns `Task<Message>`; private `follow_midnight`), `src/app.rs` (`refresh_now(&mut self) -> Task<Message>`), `src/app/update.rs` (`update` binds `let midnight = self.refresh_now();`, the existing `match` becomes `let task = match message { … };`, returns `Task::batch([midnight, task])`; `update_navigation` becomes `pub(super)`), `src/app/tests.rs` (replace `day_rolls_over_on_first_message_after_midnight`), `src/app/midnight/tests.rs`

**Interfaces:**
- Consumes: Task 7 (`on_clock_read`, `MidnightState`).
- Produces: `EasyHarvest::refresh_now(&mut self) -> Task<Message>`; `EasyHarvest::on_clock_read(&mut self) -> Task<Message>`. After the split, when `today > previous` and `current_date == previous` and `!work_day_edit.edit_mode` and `entry_form.is_none()`, it returns `self.update_navigation(NavMsg::DateToday)` (moves the date, reloads the month store, fetches entries); otherwise `Task::none()`. No catch-up on a later change.

- [ ] **Step 1: Write the failing tests.** In `src/app/tests.rs`, replace `day_rolls_over_on_first_message_after_midnight` with:

```rust
#[test] fn view_follows_midnight_when_showing_today() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let jan14 = Date::new(2025, 1, 14).unwrap();
    app.clock = clock_at(BEFORE_MIDNIGHT);
    app.current_date = jan14;
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    let generation = app.entries_gen;
    app.clock = clock_at(BEFORE_MIDNIGHT + 2);
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    assert_eq!(app.current_date, jan14.add_days(1).unwrap());
    assert_eq!(app.entries_gen, generation + 1);
}
```

In `src/app/midnight/tests.rs`:

```rust
#[test] fn view_follow_loads_the_new_month() { // current_date 2025-01-31, tick 2025-02-01 → work_day_store.month == 2
}
#[test] fn view_stays_when_showing_another_day() { // current_date 2025-01-10 → unchanged after the midnight tick
}
#[test] fn view_stays_while_an_edit_or_entry_form_is_open() {
    // case 1: edit_mode on 14 Jan; case 2: entry_form Some(EntryForm::new()) on 14 Jan; tick past midnight
    // → current_date stays 14 Jan; after closing, the next tick (same date) does not move it.
}
#[test] fn backward_date_change_does_not_move_the_view() { // current_date 15 Jan, clock to 14 Jan 23:00 → stays 15 Jan
}
```

- [ ] **Step 2: Run** `cargo test --lib view_follow` — Expected: FAIL (date unchanged).
- [ ] **Step 3: Implement** the Interfaces.
- [ ] **Step 4: Run** `cargo test --lib` — Expected: PASS (`hidden_window_shown_after_midnight_shows_new_day` stays green).
- [ ] **Step 5: Gate and commit** — `git commit -m "feat(app): the day view follows midnight when it shows today"`.

---

### Task 9: Edit mode — field origin, 24:00, DST

**Files:**
- Create: `src/app/work_day_edit.rs` (edit state, `EditField`, `EditError`, `apply_edit`, inline tests)
- Modify: `src/app/work_day.rs` (`EditStart` uses `WorkDayEditState::open`; input-change, `BreakDelete`, `BreakAdd` act on fields; `on_edit_save` = `apply_edit` + save + leave edit + tray), `src/app.rs` (`mod work_day_edit;` and `pub use work_day_edit::WorkDayEditState;` replacing the `work_day` re-export), `src/ui/day_view.rs` (`work_day_edit_panel` reads `start.input`, `end.input`, `breaks[i].start.input`/`.end.input`; no growth), `src/app/tests.rs` (the edit tests around `work_day_break_outside_envelope_rejected` and `page_changed_clears_work_day_edit` set fields via `EditField::typed`)

**Interfaces:**
- Consumes: Task 3 (`Stamp`, `DayEnd`, `set_start`, `set_end`, `Break::new`, `Stamp::instant`), Task 1 (`offset_of_wall_time`, `start_of_day`).
- Produces:
  - `#[derive(Debug, Clone, Default)] pub struct EditField { pub input: String, shown: String, origin: Option<Stamp<DayEnd>> }`; `EditField::opened(origin: Option<Stamp<DayEnd>>) -> EditField` (`input == shown == origin.value.hh_mm()` or empty); `EditField::typed(text: &str) -> EditField` (no origin; for new breaks and tests); `EditField::is_unchanged(&self) -> bool` (`input == shown`).
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum FieldKind { Start, End }`
  - `EditField::resolve(&self, kind: FieldKind, date: Date, zone: &Zone) -> Result<Option<Stamp<DayEnd>>, EditError>` — unchanged → `Ok(origin)`; empty → `Ok(None)`; `End` and `"24:00"` → `Midnight` with `zone.offset_at(zone.start_of_day(date + 1))`; otherwise `Time::parse_hh_mm` (fail → invalid), `zone.offset_of_wall_time(date, t)` (`None` → `EditError::SkippedByDst`).
  - `#[derive(Debug, Clone, Default)] pub struct BreakFields { pub start: EditField, pub end: EditField }`
  - `#[derive(Debug, Clone, Default)] pub struct WorkDayEditState { pub edit_mode: bool, pub start: EditField, pub end: EditField, pub breaks: Vec<BreakFields> }`; `WorkDayEditState::open(day: &WorkDay) -> WorkDayEditState`.
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum EditError { InvalidTimes(Vec<&'static str>), EndNotAfterStart, InvalidBreaks, BreakStartOutsideDay, BreakEndAfterDayEnd, SkippedByDst { date: Date, time: Time } }` with `Display` keeping today's texts: `"{joined} (use HH:MM)"` with `"Invalid start time"`/`"Invalid end time"`, `"End time must be after start time"`, `"Invalid break times (use HH:MM, start < end)"`, `"Each break must start within the work day (start..end)"`, `"Break end time must not exceed the work day end time"`, and `"{HH:MM} does not exist on {date.swiss()}: the clocks skip that hour (daylight saving time)"`.
  - `pub(crate) fn apply_edit(edit: &WorkDayEditState, day: &WorkDay, zone: &Zone) -> Result<WorkDay, EditError>` — the same checks in the same order as today's `on_edit_save` (a zero-length break is still dropped silently), but every comparison is between instants from `Stamp::instant` on `day.date`; a start field never yields `Midnight` (`"24:00"` in a start field is invalid).

- [ ] **Step 1: Write the failing tests** in `work_day_edit.rs` (`zurich()`, `utc()`, `d`, `t`, `off` helpers):

```rust
#[test] fn unchanged_fields_keep_seconds_offset_and_flag() {
    let mut day = WorkDay::new(d(2025, 1, 14));
    day.set_start(Some(Stamp::new(Time::new(21, 0, 17).unwrap(), Some(off(1)))));
    day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
    let saved = apply_edit(&WorkDayEditState::open(&day), &day, &zurich()).unwrap();
    assert_eq!(saved.start_stamp(), day.start_stamp());
    assert_eq!(saved.end_stamp(), day.end_stamp());
    assert!(saved.ends_at_midnight);
}
#[test] fn deleting_a_break_keeps_the_next_breaks_stored_values() {
    // two breaks, the second 12:00:42 +01:00 → 12:30:05 +01:00; remove breaks[0] from the edit state;
    // saved.breaks == [the second break, unchanged]
}
#[test] fn end_field_accepts_24_00_and_start_field_rejects_it() {
    // end typed "24:00" → day_end Midnight, ends_at_midnight; start typed "24:00" → Err(InvalidTimes(["Invalid start time"]))
}
#[test] fn changed_or_emptied_end_clears_the_midnight_flag() {
    // opened from a 24:00 end; end typed "23:00" → !ends_at_midnight, end 23:00; end typed "" → end None, !flag
}
#[test] fn typed_time_in_the_repeated_october_hour_takes_the_earlier_offset() {
    // 2026-10-25, start typed "02:30" → start_offset Some(+02:00)
}
#[test] fn typed_time_in_the_skipped_march_hour_is_rejected() {
    let err = /* 2026-03-29, start typed "02:30" */;
    assert_eq!(err, EditError::SkippedByDst { date: d(2026, 3, 29), time: t(2, 30) });
    assert!(err.to_string().contains("daylight saving"));
}
#[test] fn a_24_00_end_is_after_every_break() { // start 21:00, break 23:30–24:00, end 24:00 → Ok
}
#[test] fn validation_compares_instants_in_the_repeated_hour() {
    // 2026-10-25: start 00:00 (typed), recorded end 02:10 +01:00 unchanged, break typed 02:20–02:40 (→ +02:00)
    // → Ok: the break lies before the end by instant, though not by wall clock.
}
```

One app test in `src/app/midnight/tests.rs`: `edit_save_in_the_missing_hour_shows_the_dst_banner` (`zurich_clock(2026-03-29, 10, 0)`, `current_date` 2026-03-29, `EditStart`, `StartInputChanged("02:30")`, `EditSave` → `error_banner` contains "daylight saving", nothing saved).

- [ ] **Step 2: Run** `cargo test --lib work_day_edit` — Expected: FAIL to compile.
- [ ] **Step 3: Implement** the Interfaces; move the edit-state type out of `work_day.rs`; `on_edit_save` shows `EditError` through `to_string()` in one place (RSUI-03).
- [ ] **Step 4: Run** `cargo test --lib` and `cargo test --test file_size` — Expected: PASS; `src/ui/day_view.rs` not grown (lower its budget line if it shrank).
- [ ] **Step 5: Gate and commit** — `git commit -m "feat(app): edit mode keeps stored seconds, offsets and 24:00; rejects times DST skips"`.

---

### Task 10: Harvest timer running since an earlier day

**Files:**
- Modify: `crates/easy_harvest_harvest/src/client.rs` (`running_entry`), `crates/easy_harvest_harvest/tests/stub_server.rs` (one test; add `#![cfg(test)]` with the `persisted_format.rs` comment if clippy lints its helpers once the test is added)
- Create: `src/app/running_timer.rs` (+ inline tests), `src/ui/running_notice.rs`
- Modify: `src/app.rs` (`mod running_timer;`, field `pub running_since: Option<RunningSince>`, initialised `None`), `src/app/entries.rs` (variant `EntryMsg::RunningLoaded(u64, Result<Option<RunningSince>, String>)`; `on_entries_loaded` on `Ok` and `current_date == now.date()` returns `self.load_running_entry_task()`), `src/ui.rs` (`mod running_notice;`), `src/ui/day_view.rs` (`view` pushes `running_notice::view(state)` after the work-day block, outside the impersonation check; delete the stale comment line `// Time label removed — the hours_summary bar above already shows the worked time.` and its blank line so the file shrinks; lower `file-size-budget.txt` to the new count), `docs/superpowers/plans/2026-12-16-rust-quality-plan-2-rebuild.md` (Task 45 Step 1: add the midnight items below), `docs/architecture/building-blocks.md`

**Interfaces:**
- Produces:
  - `HarvestClient::running_entry(&self, user_id: i64) -> Result<Option<TimeEntry>, HarvestError>` — `GET /time_entries?is_running=true&user_id={id}` through `send_with_retry`; the first entry, if any. `# Errors` section as on `list_all_time_entries`.
  - `#[derive(Debug, Clone, PartialEq)] pub struct RunningSince { pub date: Date, pub project: String, pub task: String }`, re-exported from `app` (root field type)
  - `pub(crate) fn running_since(entry: &TimeEntry, today: Date) -> Option<RunningSince>` — `Some` only when `Date::parse_iso(&entry.spent_date)` is before `today`.
  - `EasyHarvest::load_running_entry_task(&self) -> Task<Message>` — `Task::none()` without client or `effective_user_id()` (the impersonated member's id while impersonating, as the other entry queries); captures `today` and `entries_gen`; maps the client error with `super::report` (logs it).
  - `EasyHarvest::on_running_loaded(&mut self, r#gen: u64, result: Result<Option<RunningSince>, String>) -> Task<Message>` — stale `gen` dropped (RSUI-06); `Ok(x)` → `running_since = x`; `Err(_)` → `running_since = None`, no banner.
  - `running_notice::view(state: &EasyHarvest) -> Element<'_, Message>` — nothing unless `current_date == now.date()` and `running_since` is `Some`; else text "Harvest timer running since {date.swiss()}: {project} / {task}" and a button "Go to that day" sending `Message::Nav(NavMsg::DatePickerSelect(date))`.

- [ ] **Step 1: Write the failing tests.**

```rust
// stub_server.rs
#[tokio::test]
async fn running_entry_request_asks_for_the_users_running_timer() {
    let (url, head) = one_shot_stub(r#"{"time_entries":[{"id":7,"spent_date":"2026-12-16","hours":3.0,"hours_without_timer":null,"rounded_hours":null,"notes":null,"is_locked":false,"is_running":true,"is_billed":false,"timer_started_at":null,"project":{"id":1,"name":"P","code":null},"task":{"id":1,"name":"T"},"client":{"id":1,"name":"C"},"user":{"id":42,"name":null},"created_at":"x","updated_at":"x"}],"total_pages":1}"#).unwrap();
    let client = HarvestClient::new(&ApiToken::new("tok-1"), "4242").unwrap().with_base_url(&url);
    let entry = client.running_entry(42).await.unwrap().unwrap();
    assert_eq!((entry.id, entry.is_running), (7, true));
    let first = head.recv().unwrap().lines().next().unwrap().to_lowercase();
    assert!(first.starts_with("get /time_entries?"), "{first}");
    assert!(first.contains("is_running=true") && first.contains("user_id=42"), "{first}");
}
```

```rust
// running_timer.rs
#[test] fn a_timer_from_an_earlier_day_is_flagged() { // spent_date 2026-12-16, today 2026-12-17 → Some { date, "P", "T" }
}
#[test] fn a_timer_from_today_is_not_flagged() { // spent_date == today → None
}
// src/app/midnight/tests.rs or running_timer.rs tests (app state):
#[test] fn stale_or_failed_running_results_show_no_notice() {
    // on_running_loaded(gen - 1, Ok(Some(..))) → running_since None; on_running_loaded(gen, Err("x")) → None, error_banner None
}
```

- [ ] **Step 2: Run** `cargo test -p easy_harvest_harvest --test stub_server running_entry` and `cargo test --lib running` — Expected: FAIL to compile.
- [ ] **Step 3: Implement** the Interfaces.
- [ ] **Step 4: Rebuild plan, Task 45 Step 1:** append "midnight split: leave the app running across a real midnight with the work day running (Windows and Linux): yesterday ends 24:00, today runs from 00:00, the view follows; close the app before midnight with the day running, open it the next morning: the split is there; a Harvest timer left running from yesterday shows the 'running since' notice."
- [ ] **Step 5: Run** `cargo test --workspace --locked` and `cargo test --test file_size` — Expected: PASS; `src/ui/day_view.rs` budget lowered to its new count.
- [ ] **Step 6: Gate and commit** — `git commit -m "feat: flag a Harvest timer running since an earlier day"`.

---

## After Task 10

Whole-branch review against the spec; then the owner merges `feat/midnight` into `rebuild/rust-quality` (the agent never merges).
