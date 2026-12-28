use serde::{Deserialize, Serialize};

use super::later_fields::LaterFields;
use crate::time::{Date, Duration, Time, Timestamp, UtcOffset, Zone};

/// Convert decimal hours to whole minutes, rounding to the nearest minute
/// (halves away from zero).
///
/// Negative and NaN inputs give 0; inputs above `u32::MAX` minutes (including
/// infinity) saturate.
pub fn hours_to_minutes(hours: f64) -> u32 {
    // `Duration` is the std route from a non-negative `f64` to an integer
    // without an `as` cast; it rejects NaN, which maps to 0 here.
    let minutes = (hours * 60.0).round().clamp(0.0, f64::from(u32::MAX));
    std::time::Duration::try_from_secs_f64(minutes)
        .map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX))
}

/// The smallest difference between work time and bookings that says something: entries are typed in
/// whole minutes, the work time has seconds.
const ONE_MINUTE: f64 = 1.0 / 60.0;

/// `hours` of an entry as the whole minutes they stand for: Harvest keeps 0:20 as 0.33 h, and three
/// of them are an hour.
#[must_use]
pub fn in_whole_minutes(hours: f64) -> f64 {
    f64::from(hours_to_minutes(hours)) * ONE_MINUTE
}

/// The hours of `worked` that `booked` does not cover; below 0 when more is booked, and 0 while
/// they differ by less than a minute.
#[must_use]
pub fn hours_to_book(worked: f64, booked: f64) -> f64 {
    // Far below a second: sums of minutes are not exact.
    const TOLERANCE: f64 = 1e-9;
    let difference = worked - booked;
    if difference.abs() < ONE_MINUTE - TOLERANCE {
        0.0
    } else {
        difference
    }
}

/// Operational phase of a work day, derived from which time fields are set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WorkPhase {
    #[default]
    NotStarted,
    Working,
    /// At least one break is in progress (last break has no end time).
    OnBreak,
    Ended,
}

/// Where a work day or a break ends: at a wall time of its own date, or at
/// 24:00, the start of the next day.
///
/// `Midnight` sorts after every time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DayEnd {
    At(Time),
    Midnight,
}

impl DayEnd {
    /// `HH:MM`; `"24:00"` for [`DayEnd::Midnight`].
    #[must_use]
    pub fn hh_mm(self) -> String {
        match self {
            Self::At(time) => time.hh_mm(),
            Self::Midnight => "24:00".into(),
        }
    }
}

/// A recorded wall-clock value with the UTC offset it was recorded at;
/// `None` for a time from an older version or typed in edit mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp<T> {
    pub value: T,
    pub offset: Option<UtcOffset>,
}

impl<T> Stamp<T> {
    #[must_use]
    pub fn new(value: T, offset: Option<UtcOffset>) -> Self {
        Self { value, offset }
    }
}

impl Stamp<Time> {
    /// The instant of this time on `date`: exact with an offset, otherwise
    /// resolved in `zone`. `None` only out of range.
    #[must_use]
    pub fn instant(self, date: Date, zone: &Zone) -> Option<Timestamp> {
        zone.instant(date, self.value, self.offset)
    }
}

impl Stamp<DayEnd> {
    /// The instant of this end on `date`. A [`DayEnd::Midnight`] with a
    /// recorded offset is exactly 00:00 of the next day at that offset; without
    /// one it is the start of the next day in `zone`. [`DayEnd::At`] resolves
    /// like a [`Stamp<Time>`].
    #[must_use]
    pub fn instant(self, date: Date, zone: &Zone) -> Option<Timestamp> {
        match self.value {
            DayEnd::Midnight => {
                let next = date.add_days(1)?;
                match self.offset {
                    Some(_) => zone.instant(next, Time::new(0, 0, 0)?, self.offset),
                    None => zone.start_of_day(next),
                }
            }
            DayEnd::At(time) => zone.instant(date, time, self.offset),
        }
    }
}

/// The stored end and flag for an end stamp; the flag is set only for a
/// 24:00 end, which stores `23:59:59` beside it.
fn end_fields(end: Option<Stamp<DayEnd>>) -> (Option<Time>, Option<UtcOffset>, bool) {
    match end {
        None => (None, None, false),
        Some(Stamp {
            value: DayEnd::Midnight,
            offset,
        }) => (Some(Time::LAST_SECOND), offset, true),
        Some(Stamp {
            value: DayEnd::At(time),
            offset,
        }) => (Some(time), offset, false),
    }
}

/// The end stamp of stored fields: the flag wins over the stored time, and a
/// flag without an end is ignored.
fn end_stamp(
    end: Option<Time>,
    offset: Option<UtcOffset>,
    at_midnight: bool,
) -> Option<Stamp<DayEnd>> {
    end.map(|time| {
        let value = if at_midnight {
            DayEnd::Midnight
        } else {
            DayEnd::At(time)
        };
        Stamp::new(value, offset)
    })
}

/// The span between two instants; zero when either is unknown or the span
/// runs backwards.
fn span(from: Option<Timestamp>, to: Option<Timestamp>) -> Duration {
    match (from, to) {
        (Some(from), Some(to)) if to > from => Duration::from_seconds(to.seconds_since(from)),
        _ => Duration::ZERO,
    }
}

/// A single break period within a work day.
///
/// Write the end through [`Break::set_end`], which keeps `ends_at_midnight`
/// set only while `end` is `Some`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Break {
    pub start: Time,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_offset: Option<UtcOffset>,
    pub end: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_offset: Option<UtcOffset>,
    // `Not::not` on `&bool` skips an unset flag, so unsplit records keep
    // their old shape.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_at_midnight: bool,
    #[serde(flatten)]
    pub later: LaterFields,
}

impl Break {
    #[must_use]
    pub fn new(start: Stamp<Time>, end: Option<Stamp<DayEnd>>) -> Self {
        let mut this = Self {
            start: start.value,
            start_offset: start.offset,
            end: None,
            end_offset: None,
            ends_at_midnight: false,
            later: LaterFields::default(),
        };
        this.set_end(end);
        this
    }

    #[must_use]
    pub fn start_stamp(&self) -> Stamp<Time> {
        Stamp::new(self.start, self.start_offset)
    }

    /// `None` while the break is open.
    #[must_use]
    pub fn end_stamp(&self) -> Option<Stamp<DayEnd>> {
        end_stamp(self.end, self.end_offset, self.ends_at_midnight)
    }

    /// Set or clear the end with its offset and 24:00 flag.
    pub fn set_end(&mut self, end: Option<Stamp<DayEnd>>) {
        (self.end, self.end_offset, self.ends_at_midnight) = end_fields(end);
    }

    /// The break's length on `date`; zero while open or when it runs
    /// backwards.
    fn duration(&self, date: Date, zone: &Zone) -> Duration {
        self.end_stamp().map_or(Duration::ZERO, |end| {
            span(
                self.start_stamp().instant(date, zone),
                end.instant(date, zone),
            )
        })
    }
}

/// A single work day's time-tracking record.
///
/// Supports an arbitrary number of breaks.  Transition methods (`start`,
/// `start_break`, etc.) are pure state mutations — all I/O is handled by
/// `store::persistence::WorkDayStore`. Each time carries the UTC offset it
/// was recorded at when known; write times through the setters, which keep
/// `ends_at_midnight` set only while `end_time` is `Some`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDay {
    pub date: Date,
    pub start_time: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_offset: Option<UtcOffset>,
    pub breaks: Vec<Break>,
    pub end_time: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_offset: Option<UtcOffset>,
    // `Not::not` on `&bool` skips an unset flag, so unsplit records keep
    // their old shape.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends_at_midnight: bool,
    #[serde(flatten)]
    pub later: LaterFields,
}

impl WorkDay {
    pub fn new(date: Date) -> Self {
        Self {
            date,
            start_time: None,
            start_offset: None,
            breaks: Vec::new(),
            end_time: None,
            end_offset: None,
            ends_at_midnight: false,
            later: LaterFields::default(),
        }
    }

    /// Current operational phase, derived from the time fields.
    pub fn phase(&self) -> WorkPhase {
        if self.start_time.is_none() {
            return WorkPhase::NotStarted;
        }
        if self.end_time.is_some() {
            return WorkPhase::Ended;
        }
        if let Some(last) = self.breaks.last()
            && last.end.is_none()
        {
            return WorkPhase::OnBreak;
        }
        WorkPhase::Working
    }

    // -----------------------------------------------------------------------
    // Reads and writes of stamped times
    // -----------------------------------------------------------------------

    #[must_use]
    pub fn start_stamp(&self) -> Option<Stamp<Time>> {
        self.start_time
            .map(|time| Stamp::new(time, self.start_offset))
    }

    /// The end with its offset; `None` while the day is open.
    #[must_use]
    pub fn end_stamp(&self) -> Option<Stamp<DayEnd>> {
        end_stamp(self.end_time, self.end_offset, self.ends_at_midnight)
    }

    /// Where the day ends; `None` while it is open.
    #[must_use]
    pub fn day_end(&self) -> Option<DayEnd> {
        self.end_stamp().map(|end| end.value)
    }

    /// Started and not ended: the record the midnight split continues.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.start_time.is_some() && self.day_end().is_none()
    }

    /// Set or clear the start with its offset.
    pub fn set_start(&mut self, start: Option<Stamp<Time>>) {
        self.start_time = start.map(|s| s.value);
        self.start_offset = start.and_then(|s| s.offset);
    }

    /// Set or clear the end with its offset and 24:00 flag.
    pub fn set_end(&mut self, end: Option<Stamp<DayEnd>>) {
        (self.end_time, self.end_offset, self.ends_at_midnight) = end_fields(end);
    }

    // -----------------------------------------------------------------------
    // Transitions
    // -----------------------------------------------------------------------

    /// Begin the work day. An end and breaks without a start, which older versions could save and no
    /// page shows, do not belong to it.
    pub fn start(&mut self, time: Time, offset: UtcOffset) {
        self.set_end(None);
        self.breaks.clear();
        self.set_start(Some(Stamp::new(time, Some(offset))));
    }

    /// Begin a new break.  Multiple breaks are tracked independently.
    pub fn start_break(&mut self, time: Time, offset: UtcOffset) {
        self.breaks
            .push(Break::new(Stamp::new(time, Some(offset)), None));
    }

    /// End the current (last) open break.
    pub fn end_break(&mut self, time: Time, offset: UtcOffset) {
        if let Some(last) = self.breaks.last_mut()
            && last.end.is_none()
        {
            last.set_end(Some(Stamp::new(DayEnd::At(time), Some(offset))));
        }
    }

    /// End the work day.  Automatically closes an open break.
    pub fn end(&mut self, time: Time, offset: UtcOffset) {
        self.end_at(DayEnd::At(time), offset);
    }

    /// End the work day at `end`, closing an open break at the same end.
    pub fn end_at(&mut self, end: DayEnd, offset: UtcOffset) {
        let stamp = Some(Stamp::new(end, Some(offset)));
        if let Some(last) = self.breaks.last_mut()
            && last.end.is_none()
        {
            last.set_end(stamp);
        }
        self.set_end(stamp);
    }

    // -----------------------------------------------------------------------
    // Duration helpers
    // -----------------------------------------------------------------------

    /// Total duration of all completed breaks, as elapsed time between their
    /// instants; offset-less times resolve in `zone`.
    pub fn break_duration(&self, zone: &Zone) -> Duration {
        self.breaks
            .iter()
            .map(|b| b.duration(self.date, zone))
            .fold(Duration::ZERO, |acc, d| acc + d)
    }

    /// Net worked duration, excluding all breaks, as elapsed time between
    /// instants; offset-less times resolve in `zone`.
    ///
    /// Counts up to the end, else the start of an open break (so the break
    /// does not inflate the count), else `now` — except that an open record
    /// dated before `now`'s date in `zone` counts up to its own 24:00. Returns
    /// zero if the day has not started yet.
    pub(crate) fn worked_duration(&self, now: Timestamp, zone: &Zone) -> Duration {
        let Some(start) = self.start_stamp() else {
            return Duration::ZERO;
        };
        let upper = if let Some(end) = self.end_stamp() {
            end.instant(self.date, zone)
        } else if let Some(open) = self.breaks.last().filter(|b| b.end.is_none()) {
            open.start_stamp().instant(self.date, zone)
        } else if self.date < zone.local(now).date() {
            self.date
                .add_days(1)
                .and_then(|next| zone.start_of_day(next))
        } else {
            Some(now)
        };
        let gross = span(start.instant(self.date, zone), upper);
        (gross - self.break_duration(zone)).max(Duration::ZERO)
    }

    /// Worked hours as a decimal fraction.
    pub fn worked_hours(&self, now: Timestamp, zone: &Zone) -> f64 {
        // A work day lasts at most 90 000 s (a 25 h day), far inside `i32`;
        // the saturating fallback only exists to avoid a cast.
        let secs = i32::try_from(self.worked_duration(now, zone).seconds()).unwrap_or(i32::MAX);
        f64::from(secs) / 3600.0
    }

    /// Hours worked but not yet logged in Harvest (`worked − booked`).
    /// Returns 0.0 when the day is over-logged.
    pub fn unbooked_hours(&self, booked_hours: f64, now: Timestamp, zone: &Zone) -> f64 {
        hours_to_book(self.worked_hours(now, zone), booked_hours).max(0.0)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn date() -> Date {
        Date::new(2026, 4, 10).unwrap()
    }

    fn t(h: u32, m: u32) -> Time {
        Time::new(h, m, 0).unwrap()
    }

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    fn utc() -> Zone {
        Zone::utc()
    }

    fn zurich() -> Zone {
        Zone::named("Europe/Zurich").unwrap()
    }

    /// The instant of a wall time in `zone` (no time in these tests is skipped).
    fn ts(zone: &Zone, date: Date, h: u32, m: u32) -> Timestamp {
        zone.instant(date, t(h, m), None).unwrap()
    }

    fn off(h: i32) -> UtcOffset {
        UtcOffset::from_seconds(h * 3600).unwrap()
    }

    // --- hours_to_minutes ---

    /// A month file is shared by computers that are not updated at the same moment.
    #[test]
    fn fields_of_a_later_version_survive_a_load_and_a_save() {
        let json = r#"{"date":"2026-11-20","start_time":"08:00:00","breaks":[{"start":"12:00:00","end":"12:30:00","place":"Test Chamber 17"}],"end_time":"17:00:00","cake":{"is_a_lie":true,"portions":[1,-2,0.5,null]},"site":"Enrichment Center"}"#;
        let day: WorkDay = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&day).unwrap(), json);
    }

    #[test]
    fn hours_to_minutes_rounds_to_nearest_minute() {
        assert_eq!(hours_to_minutes(0.0), 0);
        assert_eq!(hours_to_minutes(1.0), 60);
        assert_eq!(hours_to_minutes(6.6), 396);
        // 30 s is half a minute: rounds away from zero.
        assert_eq!(hours_to_minutes(0.5 / 60.0), 1);
        assert_eq!(hours_to_minutes(0.49 / 60.0), 0);
    }

    #[test]
    fn hours_to_minutes_clamps_out_of_range_input() {
        assert_eq!(hours_to_minutes(-0.25), 0);
        assert_eq!(hours_to_minutes(f64::NAN), 0);
        assert_eq!(hours_to_minutes(f64::INFINITY), u32::MAX);
        assert_eq!(hours_to_minutes(1e30), u32::MAX);
        assert_eq!(hours_to_minutes(24.0), 1440);
    }

    // --- phase transitions ---

    #[test]
    fn test_phase_not_started() {
        let day = WorkDay::new(date());
        assert_eq!(day.phase(), WorkPhase::NotStarted);
    }

    #[test]
    fn test_phase_working_after_start() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        assert_eq!(day.phase(), WorkPhase::Working);
    }

    #[test]
    fn test_phase_on_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        assert_eq!(day.phase(), WorkPhase::OnBreak);
    }

    #[test]
    fn test_phase_working_after_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        day.end_break(t(13, 0), off(0));
        assert_eq!(day.phase(), WorkPhase::Working);
    }

    #[test]
    fn test_phase_ended() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        day.end_break(t(13, 0), off(0));
        day.end(t(17, 0), off(0));
        assert_eq!(day.phase(), WorkPhase::Ended);
    }

    // --- worked_duration ---

    #[test]
    fn test_worked_not_started() {
        let day = WorkDay::new(date());
        assert_eq!(
            day.worked_duration(ts(&utc(), date(), 10, 0), &utc()),
            Duration::ZERO
        );
    }

    #[test]
    fn test_worked_no_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        assert_eq!(day.worked_hours(ts(&utc(), date(), 11, 0), &utc()), 2.0);
    }

    #[test]
    fn test_worked_with_completed_break() {
        // Start 9, break 12–13, end 17 → 8h gross − 1h break = 7h
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        day.end_break(t(13, 0), off(0));
        day.end(t(17, 0), off(0));
        assert_eq!(day.worked_hours(ts(&utc(), date(), 17, 0), &utc()), 7.0);
    }

    #[test]
    fn test_worked_during_active_break() {
        // Start 9, break starts 12, now 13 (still on break) → should count only 3h
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        assert_eq!(day.worked_hours(ts(&utc(), date(), 13, 0), &utc()), 3.0);
    }

    #[test]
    fn test_worked_partial_day_no_end() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        assert!((day.worked_hours(ts(&utc(), date(), 14, 30), &utc()) - 5.5).abs() < 1e-9);
    }

    // --- multiple breaks ---

    #[test]
    fn test_multiple_breaks() {
        // Start 8, coffee 10:00-10:15, lunch 12:00-13:00, end 17:00
        // Gross = 9h, breaks = 0:15 + 1:00 = 1:15h → worked = 7:45 = 7.75h
        let mut day = WorkDay::new(date());
        day.start(t(8, 0), off(0));
        day.start_break(t(10, 0), off(0));
        day.end_break(t(10, 15), off(0));
        day.start_break(t(12, 0), off(0));
        day.end_break(t(13, 0), off(0));
        day.end(t(17, 0), off(0));
        assert_eq!(day.worked_hours(ts(&utc(), date(), 17, 0), &utc()), 7.75);
        assert_eq!(day.breaks.len(), 2);
    }

    #[test]
    fn test_three_breaks() {
        // Start 8, three 15-min breaks, end 17
        // Gross = 9h, breaks = 3×15m = 45m → worked = 8:15 = 8.25h
        let mut day = WorkDay::new(date());
        day.start(t(8, 0), off(0));
        day.start_break(t(10, 0), off(0));
        day.end_break(t(10, 15), off(0));
        day.start_break(t(12, 0), off(0));
        day.end_break(t(12, 15), off(0));
        day.start_break(t(15, 0), off(0));
        day.end_break(t(15, 15), off(0));
        day.end(t(17, 0), off(0));
        assert_eq!(day.worked_hours(ts(&utc(), date(), 17, 0), &utc()), 8.25);
    }

    #[test]
    fn test_end_auto_closes_open_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(16, 0), off(0));
        // Don't call end_break — end() should close it
        day.end(t(17, 0), off(0));
        assert_eq!(day.phase(), WorkPhase::Ended);
        assert_eq!(day.breaks[0].end, Some(t(17, 0)));
        // Gross 8h, break 1h → 7h worked
        assert_eq!(day.worked_hours(ts(&utc(), date(), 17, 0), &utc()), 7.0);
    }

    #[test]
    fn test_worked_during_second_break() {
        // Start 8, break1 10-10:15, break2 starts 12 (still open), now 13
        // Worked = (12:00 - 8:00) - 15min = 3:45 = 3.75h
        let mut day = WorkDay::new(date());
        day.start(t(8, 0), off(0));
        day.start_break(t(10, 0), off(0));
        day.end_break(t(10, 15), off(0));
        day.start_break(t(12, 0), off(0));
        assert_eq!(day.phase(), WorkPhase::OnBreak);
        assert_eq!(day.worked_hours(ts(&utc(), date(), 13, 0), &utc()), 3.75);
    }

    #[test]
    fn a_day_starts_without_the_end_and_breaks_of_a_record_without_a_start() {
        let offset = UtcOffset::from_seconds(0).unwrap();
        let mut day = WorkDay::new(date());
        day.start_break(t(10, 0), offset);
        day.end_break(t(11, 0), offset);
        day.end(t(12, 0), offset);
        assert_eq!(day.phase(), WorkPhase::NotStarted);
        day.start(t(14, 0), offset);
        assert_eq!(day.phase(), WorkPhase::Working);
        assert_eq!(day.worked_hours(ts(&utc(), date(), 16, 0), &utc()), 2.0);
    }

    #[test]
    fn less_than_a_minute_is_not_left_to_book() {
        // Three times 0:20, as Harvest keeps them.
        let thirds: f64 = [0.33; 3].map(in_whole_minutes).iter().sum();
        assert_eq!(hours_to_book(1.0, thirds), 0.0);
        // 8:00:25 worked, filled with 8:00; and 8:00:35, filled with 8:01.
        for (seconds, filled) in [(28_825.0, 8.0), (28_835.0, 8.02)] {
            let booked = in_whole_minutes(filled);
            assert_eq!(hours_to_book(seconds / 3600.0, booked), 0.0, "{seconds}");
        }
        for minutes in [1.0, -1.0] {
            let left = hours_to_book(8.0 + minutes / 60.0, 8.0);
            assert_eq!((left * 60.0).round(), minutes);
        }
    }

    // --- unbooked_hours ---

    #[test]
    fn test_unbooked_positive() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.end(t(17, 0), off(0));
        assert_eq!(
            day.unbooked_hours(6.0, ts(&utc(), date(), 17, 0), &utc()),
            2.0
        );
    }

    #[test]
    fn test_unbooked_zero_when_over_logged() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.end(t(17, 0), off(0));
        assert_eq!(
            day.unbooked_hours(9.0, ts(&utc(), date(), 17, 0), &utc()),
            0.0
        );
    }

    #[test]
    fn test_unbooked_not_started() {
        let day = WorkDay::new(date());
        assert_eq!(
            day.unbooked_hours(0.0, ts(&utc(), date(), 9, 0), &utc()),
            0.0
        );
    }

    // --- break_duration ---

    #[test]
    fn test_break_duration_incomplete() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        assert_eq!(day.break_duration(&utc()), Duration::ZERO);
    }

    #[test]
    fn test_break_duration_complete() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        day.end_break(t(13, 30), off(0));
        assert_eq!(day.break_duration(&utc()), Duration::from_seconds(90 * 60));
    }

    #[test]
    fn test_break_duration_multiple() {
        let mut day = WorkDay::new(date());
        day.start(t(8, 0), off(0));
        day.start_break(t(10, 0), off(0));
        day.end_break(t(10, 15), off(0)); // 15 min
        day.start_break(t(12, 0), off(0));
        day.end_break(t(13, 0), off(0)); // 60 min
        assert_eq!(day.break_duration(&utc()), Duration::from_seconds(75 * 60));
    }

    // --- instants, offsets and 24:00 ---

    #[test]
    fn open_record_before_today_counts_to_its_own_midnight() {
        let mut day = WorkDay::new(d(2025, 1, 14));
        day.start(t(21, 0), off(0));
        let three_days_later = ts(&utc(), d(2025, 1, 17), 10, 0);
        assert_eq!(day.worked_hours(three_days_later, &utc()), 3.0);
    }

    #[test]
    fn open_record_dated_today_counts_to_now() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(0));
        assert_eq!(day.worked_hours(ts(&utc(), date(), 11, 0), &utc()), 2.0);
    }

    #[test]
    fn open_break_before_today_still_caps_at_the_break_start() {
        let mut day = WorkDay::new(d(2025, 1, 14));
        day.start(t(9, 0), off(0));
        day.start_break(t(12, 0), off(0));
        let later = ts(&utc(), d(2025, 1, 17), 10, 0);
        assert_eq!(day.worked_hours(later, &utc()), 3.0);
    }

    #[test]
    fn october_day_lasts_25_hours() {
        let mut day = WorkDay::new(d(2026, 10, 25));
        day.start(t(0, 0), off(2));
        day.end_at(DayEnd::Midnight, off(1));
        assert_eq!(
            day.worked_duration(ts(&zurich(), d(2026, 10, 26), 12, 0), &zurich())
                .seconds(),
            90_000
        );
    }

    #[test]
    fn march_day_lasts_23_hours() {
        let mut day = WorkDay::new(d(2026, 3, 29));
        day.start(t(0, 0), off(1));
        day.end_at(DayEnd::Midnight, off(2));
        assert_eq!(
            day.worked_duration(ts(&zurich(), d(2026, 3, 30), 12, 0), &zurich())
                .seconds(),
            82_800
        );
    }

    #[test]
    fn break_across_the_october_switch_counts_real_time() {
        // 01:30 +02:00 to 02:30 +01:00 is two hours, not one.
        let mut day = WorkDay::new(d(2026, 10, 25));
        day.start(t(0, 0), off(2));
        day.start_break(t(1, 30), off(2));
        day.end_break(t(2, 30), off(1));
        assert_eq!(day.break_duration(&zurich()).seconds(), 7200);
    }

    #[test]
    fn offsetless_legacy_record_on_the_october_night() {
        // Older version: 00:00–04:00 with no offsets → 00:00 +02:00 to 04:00 +01:00 = 5 h.
        let day: WorkDay = serde_json::from_str(
            r#"{"date":"2026-10-25","start_time":"00:00:00","breaks":[],"end_time":"04:00:00"}"#,
        )
        .unwrap();
        assert_eq!(
            day.worked_hours(ts(&zurich(), d(2026, 10, 25), 12, 0), &zurich()),
            5.0
        );
    }

    #[test]
    fn offsetless_legacy_time_in_the_skipped_march_hour() {
        // 02:30 reads as 03:30 CEST: 00:00 +01:00 → 03:30 +02:00 = 2 h 30.
        let day: WorkDay = serde_json::from_str(
            r#"{"date":"2026-03-29","start_time":"00:00:00","breaks":[],"end_time":"02:30:00"}"#,
        )
        .unwrap();
        assert_eq!(
            day.worked_hours(ts(&zurich(), d(2026, 3, 29), 12, 0), &zurich()),
            2.5
        );
    }

    #[test]
    fn recorded_offsets_survive_a_zone_change() {
        // Recorded across the October switch (00:00 +02:00 → 04:00 +01:00 is
        // 5 h) and read in UTC: UTC would give both times the same offset and
        // yield 4 h if the stored offsets were ignored.
        let mut day = WorkDay::new(d(2026, 10, 25));
        day.start(t(0, 0), off(2));
        day.end(t(4, 0), off(1));
        assert_eq!(
            day.worked_hours(ts(&utc(), d(2026, 10, 27), 0, 0), &utc()),
            5.0
        );
    }

    #[test]
    fn midnight_end_with_an_offset_survives_a_zone_change() {
        // Recorded in Zurich in winter: 21:00 +01:00 → 24:00 +01:00 is 3 h; read
        // in UTC, start_of_day would give 4 h.
        let mut day = WorkDay::new(d(2026, 1, 14));
        day.start(t(21, 0), off(1));
        day.end_at(DayEnd::Midnight, off(1));
        assert_eq!(
            day.worked_hours(ts(&utc(), d(2026, 1, 16), 0, 0), &utc()),
            3.0
        );
    }

    #[test]
    fn flag_wins_over_the_stored_end() {
        let day: WorkDay = serde_json::from_str(
            r#"{"date":"2026-04-10","start_time":"21:00:00","breaks":[],"end_time":"23:00:00","ends_at_midnight":true}"#,
        )
        .unwrap();
        assert_eq!(day.day_end(), Some(DayEnd::Midnight));
    }

    #[test]
    fn last_second_without_flag_stays_a_time() {
        let day: WorkDay = serde_json::from_str(
            r#"{"date":"2026-04-10","start_time":"21:00:00","breaks":[],"end_time":"23:59:59"}"#,
        )
        .unwrap();
        assert_eq!(day.day_end(), Some(DayEnd::At(Time::LAST_SECOND)));
    }

    #[test]
    fn flag_with_null_end_is_ignored() {
        let day: WorkDay = serde_json::from_str(
            r#"{"date":"2026-04-10","start_time":"21:00:00","breaks":[{"start":"22:00:00","end":null,"ends_at_midnight":true}],"end_time":null,"ends_at_midnight":true}"#,
        )
        .unwrap();
        assert_eq!(day.day_end(), None);
        assert_eq!(day.breaks[0].end_stamp(), None);
        assert_eq!(day.phase(), WorkPhase::OnBreak);
    }

    #[test]
    fn set_end_keeps_the_invariant() {
        let mut day = WorkDay::new(date());
        day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
        assert_eq!(
            (day.end_time, day.ends_at_midnight),
            (Some(Time::LAST_SECOND), true)
        );
        day.set_end(Some(Stamp::new(DayEnd::At(t(17, 0)), None)));
        assert!(!day.ends_at_midnight);
        assert_eq!(day.end_offset, None);
        day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
        day.set_end(None);
        assert_eq!(
            (day.end_time, day.end_offset, day.ends_at_midnight),
            (None, None, false)
        );
    }

    #[test]
    fn break_set_end_keeps_the_invariant() {
        let mut b = Break::new(
            Stamp::new(t(22, 0), Some(off(1))),
            Some(Stamp::new(DayEnd::Midnight, Some(off(1)))),
        );
        assert_eq!((b.end, b.ends_at_midnight), (Some(Time::LAST_SECOND), true));
        b.set_end(None);
        assert_eq!(
            (b.end, b.end_offset, b.ends_at_midnight),
            (None, None, false)
        );
        assert_eq!(b.start_stamp(), Stamp::new(t(22, 0), Some(off(1))));
    }

    #[test]
    fn set_start_writes_time_and_offset() {
        let mut day = WorkDay::new(date());
        day.set_start(Some(Stamp::new(t(8, 0), Some(off(2)))));
        assert_eq!(day.start_stamp(), Some(Stamp::new(t(8, 0), Some(off(2)))));
        day.set_start(Some(Stamp::new(t(9, 0), None)));
        assert_eq!(day.start_offset, None);
        day.set_start(None);
        assert_eq!(day.start_stamp(), None);
    }

    #[test]
    fn transitions_record_their_offsets() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0), off(2));
        day.start_break(t(12, 0), off(2));
        day.end_break(t(13, 0), off(2));
        day.end(t(17, 0), off(2));
        assert_eq!(day.start_offset, Some(off(2)));
        assert_eq!(
            (day.breaks[0].start_offset, day.breaks[0].end_offset),
            (Some(off(2)), Some(off(2)))
        );
        assert_eq!(
            day.end_stamp(),
            Some(Stamp::new(DayEnd::At(t(17, 0)), Some(off(2))))
        );
    }

    #[test]
    fn open_means_started_and_not_ended() {
        let mut day = WorkDay::new(date());
        assert!(!day.is_open());
        day.start(t(20, 0), off(2));
        assert!(day.is_open());
        day.end_at(DayEnd::Midnight, off(2));
        assert!(!day.is_open());
    }

    #[test]
    fn end_at_midnight_closes_the_open_break() {
        let mut day = WorkDay::new(date());
        day.start(t(20, 0), off(2));
        day.start_break(t(23, 0), off(2));
        day.end_at(DayEnd::Midnight, off(2));
        let midnight = Some(Stamp::new(DayEnd::Midnight, Some(off(2))));
        assert_eq!(day.breaks[0].end_stamp(), midnight);
        assert_eq!(day.end_stamp(), midnight);
        assert_eq!(day.phase(), WorkPhase::Ended);
    }

    #[test]
    fn midnight_instant_follows_the_stored_offset() {
        let z = zurich();
        let end = Stamp::new(DayEnd::Midnight, Some(off(1)));
        assert_eq!(
            end.instant(d(2026, 1, 14), &utc()),
            utc().instant(d(2026, 1, 14), t(23, 0), None)
        );
        // Offset-less: the start of the next day in the reading zone, even
        // where that zone skips local midnight.
        let bare = Stamp::new(DayEnd::Midnight, None);
        let toronto = Zone::named("America/Toronto").unwrap();
        assert_eq!(
            bare.instant(d(1919, 3, 30), &toronto),
            toronto.start_of_day(d(1919, 3, 31))
        );
        assert_eq!(
            bare.instant(d(2026, 10, 25), &z),
            z.start_of_day(d(2026, 10, 26))
        );
        let at = Stamp::new(DayEnd::At(t(2, 30)), Some(off(1)));
        assert_eq!(
            at.instant(d(2026, 10, 25), &z),
            z.instant(d(2026, 10, 25), t(2, 30), Some(off(1)))
        );
    }

    #[test]
    fn midnight_sorts_after_every_time_and_shows_24_00() {
        assert!(DayEnd::At(Time::LAST_SECOND) < DayEnd::Midnight);
        assert_eq!(DayEnd::Midnight.hh_mm(), "24:00");
        assert_eq!(DayEnd::At(t(17, 5)).hh_mm(), "17:05");
    }

    #[test]
    fn unsplit_record_serialises_without_new_fields() {
        let mut day = WorkDay::new(date());
        day.start_time = Some(t(9, 0));
        day.end_time = Some(t(17, 0));
        day.breaks.push(Break::new(
            Stamp::new(t(12, 0), None),
            Some(Stamp::new(DayEnd::At(t(13, 0)), None)),
        ));
        let json = serde_json::to_string(&day).unwrap();
        assert!(
            !json.contains("offset") && !json.contains("ends_at_midnight"),
            "{json}"
        );
    }

    #[test]
    fn new_fields_serialise_in_order() {
        let mut day = WorkDay::new(date());
        day.start(t(22, 0), off(2));
        day.start_break(t(23, 0), off(2));
        day.end_at(DayEnd::Midnight, off(2));
        let json = serde_json::to_string(&day).unwrap();
        assert_eq!(
            json,
            r#"{"date":"2026-04-10","start_time":"22:00:00","start_offset":"+02:00","breaks":[{"start":"23:00:00","start_offset":"+02:00","end":"23:59:59","end_offset":"+02:00","ends_at_midnight":true}],"end_time":"23:59:59","end_offset":"+02:00","ends_at_midnight":true}"#
        );
        let back: WorkDay = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
