//! Splitting an open work day at every midnight that passed (midnight-split
//! spec, "When the split runs").
//!
//! Pure: the caller passes the zone, the instant and the dates that already
//! hold a record, and writes the result.

use std::collections::BTreeSet;

use crate::state::work_day::{DayEnd, WorkDay, WorkPhase};
use crate::time::{Date, Time, Timestamp, UtcOffset, Zone};

/// What [`split_open_day`] found.
#[derive(Debug, Clone)]
pub enum SplitOutcome {
    /// The record is not open on a day before today: nothing to split.
    NothingOpen,
    /// The record is open but dated before splitting began; it is left as is
    /// for the user to correct.
    NeedsCorrection { date: Date },
    /// `days[0]` is the open record ended at 24:00, followed by one record per
    /// later date: 00:00–24:00 for a day before today, open from 00:00 for
    /// today. `stopped_before` is the first later date that already holds a
    /// record with a start time; the continuation stops before it.
    Split {
        days: Vec<WorkDay>,
        stopped_before: Option<Date>,
    },
}

/// The latest record with a start and no end dated before `today`.
pub fn latest_open_before<'a>(
    days: impl IntoIterator<Item = &'a WorkDay>,
    today: Date,
) -> Option<&'a WorkDay> {
    days.into_iter()
        .filter(|day| day.is_open() && day.date < today)
        .max_by_key(|day| day.date)
}

/// Split `open` at every midnight between its date and `now`'s date in
/// `zone`.
///
/// The open record ends at 24:00 (an open break with it); each following
/// date up to today starts at its first instant in the same phase, working or
/// on break, and ends at 24:00 unless it is today. A date in `occupied` (a
/// later date that already holds a record with a start time) stops the
/// continuation before it.
/// A record dated before `split_since` is not split.
#[must_use]
pub fn split_open_day(
    open: &WorkDay,
    now: Timestamp,
    zone: &Zone,
    split_since: Date,
    occupied: &BTreeSet<Date>,
) -> SplitOutcome {
    let today = zone.local(now).date();
    if !open.is_open() || open.date >= today {
        return SplitOutcome::NothingOpen;
    }
    if open.date < split_since {
        return SplitOutcome::NeedsCorrection { date: open.date };
    }
    let Some(offset) = midnight_offset(zone, open.date) else {
        // Only out of the representable range.
        return SplitOutcome::NothingOpen;
    };
    let on_break = open.phase() == WorkPhase::OnBreak;
    let mut closed = open.clone();
    closed.end_at(DayEnd::Midnight, offset);
    let mut days = vec![closed];
    let mut stopped_before = None;
    let mut date = open.date.add_days(1);
    while let Some(current) = date.filter(|&d| d <= today) {
        if occupied.contains(&current) {
            stopped_before = Some(current);
            break;
        }
        let Some(start) = zone.start_of_day(current) else {
            break;
        };
        let mut day = WorkDay::new(current);
        let (time, offset) = (zone.local(start).time(), zone.offset_at(start));
        day.start(time, offset);
        if on_break {
            day.start_break(time, offset);
        }
        if current < today {
            let Some(offset) = midnight_offset(zone, current) else {
                break;
            };
            day.end_at(DayEnd::Midnight, offset);
        }
        days.push(day);
        date = current.add_days(1);
    }
    SplitOutcome::Split {
        days,
        stopped_before,
    }
}

/// The offset to store beside a 24:00 end of `date` in `zone`.
///
/// At this offset 00:00 of the next day is that day's first instant, so the
/// end resolves there. It is the offset in force at that instant, except
/// where a switch skips local midnight: then it is the offset before the
/// switch.
#[must_use]
pub fn midnight_offset(zone: &Zone, date: Date) -> Option<UtcOffset> {
    let next = date.add_days(1)?;
    let start = zone.start_of_day(next)?;
    let wall_as_utc = zone.instant(next, Time::new(0, 0, 0)?, UtcOffset::from_seconds(0))?;
    UtcOffset::from_seconds(i32::try_from(wall_as_utc.seconds_since(start)).ok()?)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::work_day::Stamp;
    use crate::time::Duration;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    fn t(h: u32, m: u32) -> Time {
        Time::new(h, m, 0).unwrap()
    }

    fn off(h: i32) -> UtcOffset {
        UtcOffset::from_seconds(h * 3600).unwrap()
    }

    fn utc() -> Zone {
        Zone::utc()
    }

    fn zurich() -> Zone {
        Zone::named("Europe/Zurich").unwrap()
    }

    /// The instant of a wall time in `zone`; a repeated wall time reads at the
    /// earlier offset.
    fn at(zone: &Zone, date: Date, h: u32, m: u32) -> Timestamp {
        zone.instant(date, t(h, m), None).unwrap()
    }

    fn open_at(date: Date, h: u32, m: u32, offset: UtcOffset) -> WorkDay {
        let mut day = WorkDay::new(date);
        day.start(t(h, m), offset);
        day
    }

    fn since() -> Date {
        d(2025, 1, 1)
    }

    fn none() -> BTreeSet<Date> {
        BTreeSet::new()
    }

    fn split_with(
        open: &WorkDay,
        now: Timestamp,
        zone: &Zone,
        occupied: &BTreeSet<Date>,
    ) -> (Vec<WorkDay>, Option<Date>) {
        match split_open_day(open, now, zone, since(), occupied) {
            SplitOutcome::Split {
                days,
                stopped_before,
            } => (days, stopped_before),
            other => panic!("expected a split, got {other:?}"),
        }
    }

    fn split(open: &WorkDay, now: Timestamp, zone: &Zone) -> (Vec<WorkDay>, Option<Date>) {
        split_with(open, now, zone, &none())
    }

    fn hours(h: i64, m: i64) -> Duration {
        Duration::from_seconds((h * 60 + m) * 60)
    }

    #[test]
    fn one_midnight() {
        // 21:00 start → tick at 01:30 next day
        let now = at(&utc(), d(2025, 1, 15), 1, 30);
        let (days, stopped) = split(&open_at(d(2025, 1, 14), 21, 0, off(0)), now, &utc());
        assert_eq!(stopped, None);
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].date, d(2025, 1, 14));
        assert_eq!(days[0].day_end(), Some(DayEnd::Midnight));
        assert_eq!(days[0].worked_hours(now, &utc()), 3.0);
        assert_eq!(
            (
                days[1].date,
                days[1].start_time.unwrap().hh_mm(),
                days[1].phase()
            ),
            (d(2025, 1, 15), "00:00".into(), WorkPhase::Working)
        );
        let mut today = days[1].clone();
        today.end(t(1, 30), off(0));
        assert_eq!(today.worked_hours(now, &utc()), 1.5);
    }

    #[test]
    fn every_missed_midnight() {
        // Friday 22:00 → Monday 08:00
        let (days, stopped) = split(
            &open_at(d(2025, 1, 10), 22, 0, off(0)),
            at(&utc(), d(2025, 1, 13), 8, 0),
            &utc(),
        );
        assert_eq!(stopped, None);
        let dates: Vec<_> = days.iter().map(|day| day.date).collect();
        assert_eq!(
            dates,
            [
                d(2025, 1, 10),
                d(2025, 1, 11),
                d(2025, 1, 12),
                d(2025, 1, 13)
            ]
        );
        assert_eq!(days[0].day_end(), Some(DayEnd::Midnight));
        for full in &days[1..3] {
            assert_eq!(
                (full.start_time.unwrap().hh_mm(), full.day_end()),
                ("00:00".into(), Some(DayEnd::Midnight))
            );
            assert_eq!(
                full.worked_duration(at(&utc(), d(2025, 1, 13), 8, 0), &utc()),
                hours(24, 0)
            );
        }
        assert_eq!(days[3].phase(), WorkPhase::Working);
        assert_eq!(days[3].day_end(), None);
    }

    #[test]
    fn open_break_at_midnight() {
        // Break open since 23:30: the closed day's break ends at 24:00; the
        // next day starts at 00:00 on an open break from 00:00.
        let mut open = open_at(d(2025, 1, 14), 21, 0, off(0));
        open.start_break(t(23, 30), off(0));
        let now = at(&utc(), d(2025, 1, 15), 1, 0);
        let (days, _) = split(&open, now, &utc());
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].phase(), WorkPhase::Ended);
        assert_eq!(
            days[0].breaks[0].end_stamp().map(|end| end.value),
            Some(DayEnd::Midnight)
        );
        assert_eq!(days[0].break_duration(&utc()), hours(0, 30));
        assert_eq!(days[0].worked_hours(now, &utc()), 2.5);
        assert_eq!(days[1].phase(), WorkPhase::OnBreak);
        assert_eq!(days[1].start_time, Some(t(0, 0)));
        assert_eq!(days[1].breaks.len(), 1);
        assert_eq!(days[1].breaks[0].start, t(0, 0));
        assert_eq!(days[1].worked_hours(now, &utc()), 0.0);
    }

    #[test]
    fn open_break_through_a_full_day_stays_a_break() {
        let mut open = open_at(d(2025, 1, 14), 21, 0, off(0));
        open.start_break(t(23, 0), off(0));
        let now = at(&utc(), d(2025, 1, 16), 9, 0);
        let (days, _) = split(&open, now, &utc());
        assert_eq!(days.len(), 3);
        assert_eq!(days[1].break_duration(&utc()), hours(24, 0));
        assert_eq!(days[1].worked_duration(now, &utc()), Duration::ZERO);
        assert_eq!(days[2].phase(), WorkPhase::OnBreak);
    }

    #[test]
    fn month_and_year_boundaries() {
        let (days, _) = split(
            &open_at(d(2026, 11, 30), 22, 0, off(0)),
            at(&utc(), d(2026, 12, 1), 1, 0),
            &utc(),
        );
        assert_eq!(
            (days[0].date, days[1].date),
            (d(2026, 11, 30), d(2026, 12, 1))
        );
        let (days, _) = split(
            &open_at(d(2026, 12, 31), 22, 0, off(0)),
            at(&utc(), d(2027, 1, 1), 1, 0),
            &utc(),
        );
        assert_eq!(
            (days[0].date, days[1].date),
            (d(2026, 12, 31), d(2027, 1, 1))
        );
        assert_eq!(days.len(), 2);
    }

    #[test]
    fn an_existing_later_record_stops_the_continuation() {
        let occupied = BTreeSet::from([d(2025, 1, 14)]);
        let (days, stopped) = split_with(
            &open_at(d(2025, 1, 12), 21, 0, off(0)),
            at(&utc(), d(2025, 1, 15), 10, 0),
            &utc(),
            &occupied,
        );
        assert_eq!(stopped, Some(d(2025, 1, 14)));
        let dates: Vec<_> = days.iter().map(|day| day.date).collect();
        assert_eq!(dates, [d(2025, 1, 12), d(2025, 1, 13)]);
        assert_eq!(days[0].day_end(), Some(DayEnd::Midnight));
        assert_eq!(
            (days[1].start_time, days[1].day_end()),
            (Some(t(0, 0)), Some(DayEnd::Midnight))
        );
    }

    #[test]
    fn a_record_on_the_next_day_leaves_only_the_closed_day() {
        let occupied = BTreeSet::from([d(2025, 1, 13)]);
        let (days, stopped) = split_with(
            &open_at(d(2025, 1, 12), 21, 0, off(0)),
            at(&utc(), d(2025, 1, 13), 10, 0),
            &utc(),
            &occupied,
        );
        assert_eq!(stopped, Some(d(2025, 1, 13)));
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].day_end(), Some(DayEnd::Midnight));
    }

    #[test]
    fn split_days_round_trip_the_flag() {
        let (days, _) = split(
            &open_at(d(2025, 1, 14), 21, 0, off(0)),
            at(&utc(), d(2025, 1, 15), 1, 0),
            &utc(),
        );
        let json = serde_json::to_string(&days[0]).unwrap();
        let back: WorkDay = serde_json::from_str(&json).unwrap();
        assert_eq!(back.day_end(), Some(DayEnd::Midnight));
        assert_eq!(back.end_stamp(), days[0].end_stamp());
    }

    #[test]
    fn last_second_without_flag_is_not_open() {
        let mut day = open_at(d(2025, 1, 14), 21, 0, off(0));
        day.end(Time::LAST_SECOND, off(0));
        assert!(matches!(
            split_open_day(
                &day,
                at(&utc(), d(2025, 1, 15), 1, 0),
                &utc(),
                since(),
                &none()
            ),
            SplitOutcome::NothingOpen
        ));
    }

    #[test]
    fn flag_with_a_null_end_is_split_as_open() {
        let mut value = serde_json::to_value(open_at(d(2025, 1, 14), 21, 0, off(0))).unwrap();
        value["ends_at_midnight"] = true.into();
        assert!(value["end_time"].is_null());
        let day: WorkDay = serde_json::from_value(value).unwrap();
        let (days, _) = split(&day, at(&utc(), d(2025, 1, 15), 1, 0), &utc());
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].day_end(), Some(DayEnd::Midnight));
    }

    #[test]
    fn nothing_open_without_a_start_or_from_today() {
        let now = at(&utc(), d(2025, 1, 15), 1, 0);
        let unstarted = WorkDay::new(d(2025, 1, 14));
        assert!(matches!(
            split_open_day(&unstarted, now, &utc(), since(), &none()),
            SplitOutcome::NothingOpen
        ));
        let today = open_at(d(2025, 1, 15), 0, 30, off(0));
        assert!(matches!(
            split_open_day(&today, now, &utc(), since(), &none()),
            SplitOutcome::NothingOpen
        ));
    }

    #[test]
    fn today_follows_the_zone_not_utc() {
        // 23:30 UTC on 14 Jan is already 15 Jan 00:30 in Zurich.
        let now = Zone::utc()
            .instant(d(2025, 1, 14), t(23, 30), None)
            .unwrap();
        let open = open_at(d(2025, 1, 14), 21, 0, off(1));
        let (days, _) = split(&open, now, &zurich());
        assert_eq!(days.len(), 2);
        assert!(matches!(
            split_open_day(&open, now, &utc(), since(), &none()),
            SplitOutcome::NothingOpen
        ));
    }

    #[test]
    fn open_record_before_split_since_needs_correction() {
        assert!(matches!(
            split_open_day(
                &open_at(d(2024, 12, 30), 9, 0, off(0)),
                at(&utc(), d(2025, 1, 15), 8, 0),
                &utc(),
                since(),
                &none()
            ),
            SplitOutcome::NeedsCorrection { date } if date == d(2024, 12, 30)
        ));
        // A record from the first day of splitting is split.
        let (days, _) = split(
            &open_at(since(), 9, 0, off(0)),
            at(&utc(), d(2025, 1, 2), 8, 0),
            &utc(),
        );
        assert_eq!(days.len(), 2);
    }

    #[test]
    fn march_night_counts_five_hours() {
        // Europe/Zurich, last Sunday night of March: 22:00–04:00.
        let z = zurich();
        let now = at(&z, d(2026, 3, 29), 4, 0);
        let (days, _) = split(&open_at(d(2026, 3, 28), 22, 0, off(1)), now, &z);
        let mut today = days[1].clone();
        today.end(t(4, 0), off(2));
        assert_eq!(days[0].worked_duration(now, &z), hours(2, 0));
        assert_eq!(today.worked_duration(now, &z), hours(3, 0));
        assert_eq!(
            days[0].worked_duration(now, &z) + today.worked_duration(now, &z),
            hours(5, 0)
        );
    }

    #[test]
    fn october_night_counts_seven_hours() {
        // Europe/Zurich, last Sunday night of October: 22:00–04:00.
        let z = zurich();
        let now = at(&z, d(2026, 10, 25), 4, 0);
        let (days, _) = split(&open_at(d(2026, 10, 24), 22, 0, off(2)), now, &z);
        let mut today = days[1].clone();
        today.end(t(4, 0), off(1));
        assert_eq!(days[0].worked_duration(now, &z), hours(2, 0));
        assert_eq!(today.worked_duration(now, &z), hours(5, 0));
        assert_eq!(
            days[0].worked_duration(now, &z) + today.worked_duration(now, &z),
            hours(7, 0)
        );
    }

    #[test]
    fn october_end_in_the_repeated_hour_keeps_its_offset() {
        let z = zurich();
        let now = at(&z, d(2026, 10, 25), 4, 0);
        let (days, _) = split(&open_at(d(2026, 10, 24), 22, 0, off(2)), now, &z);
        let mut later = days[1].clone();
        later.end(t(2, 30), off(1));
        assert_eq!(
            later.end_stamp(),
            Some(Stamp::new(DayEnd::At(t(2, 30)), Some(off(1))))
        );
        assert_eq!(later.worked_duration(now, &z), hours(3, 30));
        let mut earlier = days[1].clone();
        earlier.end(t(2, 30), off(2));
        assert_eq!(earlier.worked_duration(now, &z), hours(2, 30));
    }

    #[test]
    fn break_across_the_dst_switch() {
        // October: break 01:30 +02:00 → 02:30 +01:00 is 2 h; worked
        // 00:00–04:00 is 5 h − 2 h = 3 h.
        let z = zurich();
        let now = at(&z, d(2026, 10, 25), 4, 0);
        let (days, _) = split(&open_at(d(2026, 10, 24), 22, 0, off(2)), now, &z);
        let mut today = days[1].clone();
        today.start_break(t(1, 30), off(2));
        today.end_break(t(2, 30), off(1));
        today.end(t(4, 0), off(1));
        assert_eq!(today.break_duration(&z), hours(2, 0));
        assert_eq!(today.worked_duration(now, &z), hours(3, 0));
    }

    #[test]
    fn zone_whose_switch_skips_midnight_splits_at_start_of_day() {
        // Cuba moves its clocks from 00:00 to 01:00 on 9 March 2025.
        let z = Zone::named("America/Havana").unwrap();
        let next = d(2025, 3, 9);
        let start = z.start_of_day(next).unwrap();
        assert_eq!(z.local(start).time(), t(1, 0));
        let now = at(&z, next, 10, 0);
        let (days, _) = split(&open_at(d(2025, 3, 8), 21, 0, off(-5)), now, &z);
        assert_eq!(days[1].start_time, Some(t(1, 0)));
        assert_eq!(
            days[1].start_stamp().unwrap().instant(next, &z),
            Some(start)
        );
        let end = days[0].end_stamp().unwrap();
        assert!(end.offset.is_some());
        assert_eq!(end.instant(days[0].date, &z), Some(start));
        assert_eq!(days[0].worked_duration(now, &z), hours(3, 0));
    }

    #[test]
    fn latest_open_before_takes_the_latest_open_record() {
        let today = d(2025, 1, 15);
        let mut ended = open_at(d(2025, 1, 13), 9, 0, off(0));
        ended.end(t(17, 0), off(0));
        let days = [
            open_at(d(2025, 1, 12), 9, 0, off(0)),
            open_at(d(2025, 1, 10), 9, 0, off(0)),
            open_at(today, 9, 0, off(0)),
            ended,
            WorkDay::new(d(2025, 1, 14)),
        ];
        assert_eq!(
            latest_open_before(&days, today).map(|day| day.date),
            Some(d(2025, 1, 12))
        );
        assert!(latest_open_before(&days, d(2025, 1, 10)).is_none());
    }
}
