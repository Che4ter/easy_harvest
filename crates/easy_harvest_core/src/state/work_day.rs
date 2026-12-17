use serde::{Deserialize, Serialize};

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
    /// The instant of this end on `date`: [`DayEnd::Midnight`] is the start of
    /// the next day in `zone`; [`DayEnd::At`] resolves like a [`Stamp<Time>`].
    #[must_use]
    pub fn instant(self, date: Date, zone: &Zone) -> Option<Timestamp> {
        match self.value {
            DayEnd::Midnight => zone.start_of_day(date.add_days(1)?),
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

/// A single break period within a work day.
///
/// Write the end through [`Break::set_end`], which keeps `ends_at_midnight`
/// set only while `end` is `Some`.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
}

/// A single work day's time-tracking record.
///
/// Supports an arbitrary number of breaks.  Transition methods (`start`,
/// `start_break`, etc.) are pure state mutations — all I/O is handled by
/// `store::persistence::WorkDayStore`. Each time carries the UTC offset it
/// was recorded at when known; write times through the setters, which keep
/// `ends_at_midnight` set only while `end_time` is `Some`.
#[derive(Debug, Clone, Serialize, Deserialize)]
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

    /// Begin the work day.
    pub fn start(&mut self, time: Time) {
        self.set_start(Some(Stamp::new(time, None)));
    }

    /// Begin a new break.  Multiple breaks are tracked independently.
    pub fn start_break(&mut self, time: Time) {
        self.breaks.push(Break::new(Stamp::new(time, None), None));
    }

    /// End the current (last) open break.
    pub fn end_break(&mut self, time: Time) {
        if let Some(last) = self.breaks.last_mut()
            && last.end.is_none()
        {
            last.set_end(Some(Stamp::new(DayEnd::At(time), None)));
        }
    }

    /// End the work day.  Automatically closes an open break.
    pub fn end(&mut self, time: Time) {
        let stamp = Some(Stamp::new(DayEnd::At(time), None));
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

    /// Total duration of all completed breaks.
    pub fn break_duration(&self) -> Duration {
        self.breaks
            .iter()
            .filter_map(|b| {
                b.end.map(|e| {
                    if e > b.start {
                        b.start.duration_until(e)
                    } else {
                        Duration::ZERO
                    }
                })
            })
            .fold(Duration::ZERO, |acc, d| acc + d)
    }

    /// Net worked duration, excluding all breaks, up to `now` (or `end_time`
    /// if set).
    ///
    /// While on break, time stops accumulating at the current break's start
    /// so the break does not inflate the count.  Returns zero if the day has
    /// not started yet.
    pub fn worked_duration(&self, now: Time) -> Duration {
        let Some(start) = self.start_time else {
            return Duration::ZERO;
        };

        // Choose the reference upper bound.
        let upper = match self.end_time {
            Some(t) => t,
            None => {
                // If currently on break, cap at that break's start.
                if let Some(last) = self.breaks.last() {
                    if last.end.is_none() { last.start } else { now }
                } else {
                    now
                }
            }
        };

        let gross = if upper > start {
            start.duration_until(upper)
        } else {
            Duration::ZERO
        };

        (gross - self.break_duration()).max(Duration::ZERO)
    }

    /// Worked hours as a decimal fraction.
    pub fn worked_hours(&self, now: Time) -> f64 {
        // A work day lasts at most 86 400 s, far inside `i32`; the saturating
        // fallback only exists to avoid a cast.
        let secs = i32::try_from(self.worked_duration(now).seconds()).unwrap_or(i32::MAX);
        f64::from(secs) / 3600.0
    }

    /// Hours worked but not yet logged in Harvest (`worked − booked`).
    /// Returns 0.0 when the day is over-logged.
    pub fn unbooked_hours(&self, booked_hours: f64, now: Time) -> f64 {
        (self.worked_hours(now) - booked_hours).max(0.0)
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

    fn zurich() -> Zone {
        Zone::named("Europe/Zurich").unwrap()
    }

    fn off(h: i32) -> UtcOffset {
        UtcOffset::from_seconds(h * 3600).unwrap()
    }

    // --- hours_to_minutes ---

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
        day.start(t(9, 0));
        assert_eq!(day.phase(), WorkPhase::Working);
    }

    #[test]
    fn test_phase_on_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(12, 0));
        assert_eq!(day.phase(), WorkPhase::OnBreak);
    }

    #[test]
    fn test_phase_working_after_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(12, 0));
        day.end_break(t(13, 0));
        assert_eq!(day.phase(), WorkPhase::Working);
    }

    #[test]
    fn test_phase_ended() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(12, 0));
        day.end_break(t(13, 0));
        day.end(t(17, 0));
        assert_eq!(day.phase(), WorkPhase::Ended);
    }

    // --- worked_duration ---

    #[test]
    fn test_worked_not_started() {
        let day = WorkDay::new(date());
        assert_eq!(day.worked_duration(t(10, 0)), Duration::ZERO);
    }

    #[test]
    fn test_worked_no_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        assert_eq!(day.worked_hours(t(11, 0)), 2.0);
    }

    #[test]
    fn test_worked_with_completed_break() {
        // Start 9, break 12–13, end 17 → 8h gross − 1h break = 7h
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(12, 0));
        day.end_break(t(13, 0));
        day.end(t(17, 0));
        assert_eq!(day.worked_hours(t(17, 0)), 7.0);
    }

    #[test]
    fn test_worked_during_active_break() {
        // Start 9, break starts 12, now 13 (still on break) → should count only 3h
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(12, 0));
        assert_eq!(day.worked_hours(t(13, 0)), 3.0);
    }

    #[test]
    fn test_worked_partial_day_no_end() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        assert!((day.worked_hours(t(14, 30)) - 5.5).abs() < 1e-9);
    }

    // --- multiple breaks ---

    #[test]
    fn test_multiple_breaks() {
        // Start 8, coffee 10:00-10:15, lunch 12:00-13:00, end 17:00
        // Gross = 9h, breaks = 0:15 + 1:00 = 1:15h → worked = 7:45 = 7.75h
        let mut day = WorkDay::new(date());
        day.start(t(8, 0));
        day.start_break(t(10, 0));
        day.end_break(t(10, 15));
        day.start_break(t(12, 0));
        day.end_break(t(13, 0));
        day.end(t(17, 0));
        assert_eq!(day.worked_hours(t(17, 0)), 7.75);
        assert_eq!(day.breaks.len(), 2);
    }

    #[test]
    fn test_three_breaks() {
        // Start 8, three 15-min breaks, end 17
        // Gross = 9h, breaks = 3×15m = 45m → worked = 8:15 = 8.25h
        let mut day = WorkDay::new(date());
        day.start(t(8, 0));
        day.start_break(t(10, 0));
        day.end_break(t(10, 15));
        day.start_break(t(12, 0));
        day.end_break(t(12, 15));
        day.start_break(t(15, 0));
        day.end_break(t(15, 15));
        day.end(t(17, 0));
        assert_eq!(day.worked_hours(t(17, 0)), 8.25);
    }

    #[test]
    fn test_end_auto_closes_open_break() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(16, 0));
        // Don't call end_break — end() should close it
        day.end(t(17, 0));
        assert_eq!(day.phase(), WorkPhase::Ended);
        assert_eq!(day.breaks[0].end, Some(t(17, 0)));
        // Gross 8h, break 1h → 7h worked
        assert_eq!(day.worked_hours(t(17, 0)), 7.0);
    }

    #[test]
    fn test_worked_during_second_break() {
        // Start 8, break1 10-10:15, break2 starts 12 (still open), now 13
        // Worked = (12:00 - 8:00) - 15min = 3:45 = 3.75h
        let mut day = WorkDay::new(date());
        day.start(t(8, 0));
        day.start_break(t(10, 0));
        day.end_break(t(10, 15));
        day.start_break(t(12, 0));
        assert_eq!(day.phase(), WorkPhase::OnBreak);
        assert_eq!(day.worked_hours(t(13, 0)), 3.75);
    }

    // --- unbooked_hours ---

    #[test]
    fn test_unbooked_positive() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.end(t(17, 0));
        assert_eq!(day.unbooked_hours(6.0, t(17, 0)), 2.0);
    }

    #[test]
    fn test_unbooked_zero_when_over_logged() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.end(t(17, 0));
        assert_eq!(day.unbooked_hours(9.0, t(17, 0)), 0.0);
    }

    #[test]
    fn test_unbooked_not_started() {
        let day = WorkDay::new(date());
        assert_eq!(day.unbooked_hours(0.0, t(9, 0)), 0.0);
    }

    // --- break_duration ---

    #[test]
    fn test_break_duration_incomplete() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(12, 0));
        assert_eq!(day.break_duration(), Duration::ZERO);
    }

    #[test]
    fn test_break_duration_complete() {
        let mut day = WorkDay::new(date());
        day.start(t(9, 0));
        day.start_break(t(12, 0));
        day.end_break(t(13, 30));
        assert_eq!(day.break_duration(), Duration::from_minutes(90));
    }

    #[test]
    fn test_break_duration_multiple() {
        let mut day = WorkDay::new(date());
        day.start(t(8, 0));
        day.start_break(t(10, 0));
        day.end_break(t(10, 15)); // 15 min
        day.start_break(t(12, 0));
        day.end_break(t(13, 0)); // 60 min
        assert_eq!(day.break_duration(), Duration::from_minutes(75));
    }

    // --- stamps, offsets and 24:00 ---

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
    fn midnight_instant_is_the_next_day_start() {
        let z = zurich();
        let end = Stamp::new(DayEnd::Midnight, Some(off(1)));
        assert_eq!(
            end.instant(d(2026, 10, 25), &z),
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
}
