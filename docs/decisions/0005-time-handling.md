---
status: accepted
date: 2026-12-16
decision-makers: owner
category: architecture
accepted-risk: false
---

# Time handling: jiff behind a facade, injected clock

## Context and Problem Statement

easy_harvest uses `chrono` for dates, times and the local clock. Its
unmaintained advisory `RUSTSEC-2026-0543` is public and is the one ignored
advisory in `deny.toml` ([ADR-0002](0002-lint-profile.md), rebuild theme
`clock`). The system clock is also read directly in many places, so domain and
state code is hard to test on a fixed day. The theme needs four decisions:
which time library, how the rest of the code is kept independent of it, how
the current time reaches the code, and what happens at midnight.

## Decision Drivers

* No dependency with an open unmaintained advisory.
* One module knows the time library, so a later swap touches one module.
* Persisted files stay readable; the format does not change.
* Domain and state functions are testable on a fixed day without patching a global clock.
* Behaviour unchanged except where this record names the change.
* The same local date on Linux and Windows.

## Considered Options

* Keep `chrono`: no migration, but the advisory stays open and has no safe upgrade.
* The `time` crate: maintained, but its local-offset lookup is restricted on
  Linux for soundness, and it has no time-zone database, so a local date needs
  extra care.
* `jiff`: maintained, one model for civil dates, instants and time zones, a
  system time-zone lookup on Linux and Windows. (chosen)

## Decision Outcome

Chosen: replace `chrono` with `jiff` (owner, 2026-12-16), behind a facade
module, with the current time passed in. Accepted by the owner on 2026-12-16.

### Facade `easy_harvest_core::time`

* `easy_harvest_core::time` owns the newtypes `Date`, `Time`, `Timestamp`, `LocalDateTime`
  and `Weekday`. No other production module names `jiff` or `chrono`, so a
  swap changes one module; `tests/` and `src/app/tests.rs` use the facade by
  Task 24.
* The serde output of the facade is the persisted format of the existing
  files: the fixture format of `crates/easy_harvest_store/tests/persisted_format.rs`
  (plan 2, Task 17).
  The tests pass unchanged before and after the swap.
* Persisted maps keyed by year (`carryover`, `years`) become `BTreeMap`, so a
  save writes the keys in a fixed order. The JSON stays compatible.

### Clock injection

* Domain and `state` functions take `today: Date` or `now: LocalDateTime` as a
  parameter; none reads the clock.
* `EasyHarvest` holds `clock: Clock` and `now: LocalDateTime`. `Clock` is a
  plain `enum Clock { System, Fixed(Timestamp) }`: no trait object, because
  there are two variants and tests need only a fixed value.
* `now` is derived in the facade from a `Timestamp` with the system zone
  (`Timestamp::to_local`); tests use a fixed offset
  (`Timestamp::to_local_at_offset`). A fixed clock reads at UTC+0 so tests do
  not depend on the machine's zone.
* `EasyHarvest.current_date` stays the selected date; the reads that set it
  take `self.now`.
* `now` is refreshed at the top of `EasyHarvest::update` and on the existing
  30 s tick. Views read `state.now`.
* The only system-clock read is `app::system_now()`, which returns a
  `Timestamp`, with one `#[expect(clippy::disallowed_methods)]`. It reads
  `SystemTime::now()` and converts it with the facade's pure
  `Timestamp::from_system_time` (Amendment 2). The cache `fetched_at` stamp and
  its TTL check use the same read.
* `Instant::now` stays allowed: it measures elapsed time and is monotonic.

### Midnight semantics

Accepted by the owner. After the change the first message after midnight (at
the latest the 30 s tick) moves the day. Before, a render read the clock and
could show the new day at once. The reason is that no clock is read during
rendering, so one frame cannot mix two dates. Elapsed timer time uses
`Instant` and is not affected.

### Windows

The local date on Windows must equal the one `chrono::Local` gives. jiff's
default features (version 1.0.x) include `tz-system`, which reads the system
zone through the Windows API, and `tzdb-bundle-platform`, which bundles a zone
database on Windows only. Task 24 pins the feature set and keeps these two.
The facade has its own Serialize/Deserialize impls that write today's bytes,
so jiff's `serde` feature is not enabled. The owner's manual test on Windows (Task 45) verifies the local
date. As built (Task 24): jiff 1.1.1 with `std`, `tz-system`, `tz-fat`,
`tzdb-bundle-platform`, `tzdb-zoneinfo` and `perf-inline` (the defaults
without `tzdb-concatenated`, which serves Android only); no `serde` feature,
because the facade writes and reads the persisted text itself. jiff reads `TZ`
first on every platform, including Windows. An unknown `TZ`, or a Windows zone
with no IANA mapping, falls back to UTC, where chrono used the Windows API or
/etc/localtime. Accepted, and checked in the owner's manual test.

### Consequences

* Good, because the unmaintained advisory and its `deny.toml` ignore go away.
* Good, because tests run on a fixed day and time with no global state.
* Good, because a future library swap is one module.
* Bad, because the migration touches every module that uses dates.
* Bad, because a screen left open over midnight changes day with the next
  message or tick, not at the render.

### Confirmation

Tasks 19 to 24 of plan 2 implement this record: the facade, the clock and
`now`, the swap, `BTreeMap` for the year-keyed maps, `clippy::disallowed_methods`
on the system clock, and removal of `chrono` and the advisory ignore. The
format test of Task 17 passes before and after.

Revisit if the facade serde output cannot match the persisted files, or if the
Windows local date differs from before.

## Amendment 1 (2026-12-16, plan 2 Task 19)

Clarifications within the accepted decision (controller, 2026-12-16); the
owner reviews them at merge. The sections above are updated: the system read
returns a `Timestamp` and `Clock::Fixed` holds one; `LocalDateTime` comes from
`Timestamp::to_local`; `current_date` stays the selected date; the facade has its own
Serialize/Deserialize impls that write today's bytes, so jiff's `serde` feature
is not enabled; the "no other module" rule covers production code,
with the tests on the facade by Task 24. The facade also has a `Duration`
newtype (whole seconds) for work-day spans.

## Amendment 2 (2026-12-17, plan 2 Task 38)

At the crate split the clock read moves from the facade (`time::system_now`)
to the app (`app::system_now`, beside `Clock`), as decided above and in
[ADR-0006](0006-crate-structure.md). The facade, now in `easy_harvest_core`,
gets the pure `Timestamp::from_system_time(SystemTime)`, so the app names no
jiff. Intended behaviour change: a `SystemTime` outside jiff's range (before
the year -9999 or after 9999) saturates to `jiff::Timestamp::MIN` or `MAX`,
where the former `jiff::Timestamp::now` panicked. Unreachable in practice; unit
tests cover both ends.

## Amendment 3 (2026-12-17, midnight split)

The facade gains `Zone` and `UtcOffset` (`time/zone.rs`). A `Zone` converts an
instant to wall-clock fields and back, with explicit rules for a repeated or a
skipped wall time; a `UtcOffset` is a fixed offset below one day that
serialises as `±HH:MM` (`±HH:MM:SS` for the rare historic offset with
seconds). Stored work-day times carry an optional offset, which fixes the
instant of a wall time that a daylight-saving switch makes ambiguous.
`Zone::system` is the second (and only other) core read of the system zone,
beside `Timestamp::to_local`; only the app calls it. Core tests use
`Zone::named` or `Zone::utc`, never the system zone. `Clock` (now in `app/clock.rs`) gains `FixedIn(Timestamp, Zone)`, a fixed instant in a named zone, and `Clock::zone`; `Clock::Fixed` stays UTC.

## Amendment 4 (2026-12-24): one way to local time

`Timestamp::to_local` and `Timestamp::to_local_at_offset` had no caller left but tests and are gone.
An instant becomes local through a `Zone` only, so `Zone::system` is core's one read of the system
zone. The fixed variants of `Clock` exist in tests only.

## More Information

Related: [ADR-0002](0002-lint-profile.md) (theme `clock`),
[ADR-0004](0004-error-handling.md). Sources: `jiff` documentation, RustSec
advisory database.
