//! The time facade (ADR-0005): `Date`, `Time`, `Timestamp`, `LocalDateTime`
//! and `Weekday`, plus checked calendar-date construction.
//!
//! The time library stays inside this module: no public signature names it,
//! so a library swap changes this file only. Every helper returns `None` for
//! an impossible value instead of panicking, so callers decide what an empty
//! range means for them. Serde output is the persisted format of the existing
//! files (`tests/persisted_format.rs`).

use std::fmt;

use chrono::{
    DateTime, Datelike, Duration as ChronoDuration, FixedOffset, Local, NaiveDate, NaiveDateTime,
    NaiveTime, Utc,
};
use serde::{Deserialize, Serialize};

/// A calendar date. Serialises as `"YYYY-MM-DD"`, also as a map key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Date(NaiveDate);

/// A wall-clock time of day. Serialises as `"HH:MM:SS"` (a fraction only when
/// the time has one).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Time(NaiveTime);

/// An instant in UTC. Serialises as RFC 3339 with a `Z` suffix and the
/// sub-second digits in groups of three (`"2026-03-02T08:15:31.500Z"`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(DateTime<Utc>);

/// A date and a time of day on the local wall clock. Not persisted.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDateTime(NaiveDateTime);

/// A span of whole seconds. Not persisted. Each span is truncated to whole
/// seconds before summing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Duration(i64);

/// A day of the week, Monday first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weekday {
    /// Monday.
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
    /// Sunday.
    Sunday,
}

const MONTH_ABBREV: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl Weekday {
    /// The English name (`Monday` .. `Sunday`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Monday => "Monday",
            Self::Tuesday => "Tuesday",
            Self::Wednesday => "Wednesday",
            Self::Thursday => "Thursday",
            Self::Friday => "Friday",
            Self::Saturday => "Saturday",
            Self::Sunday => "Sunday",
        }
    }

    /// 0 for Monday .. 6 for Sunday.
    #[must_use]
    pub fn days_from_monday(self) -> u32 {
        match self {
            Self::Monday => 0,
            Self::Tuesday => 1,
            Self::Wednesday => 2,
            Self::Thursday => 3,
            Self::Friday => 4,
            Self::Saturday => 5,
            Self::Sunday => 6,
        }
    }
}

impl Duration {
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub fn from_seconds(seconds: i64) -> Self {
        Self(seconds)
    }

    /// Saturates instead of overflowing.
    #[must_use]
    pub fn from_minutes(minutes: i64) -> Self {
        Self(minutes.saturating_mul(60))
    }

    #[must_use]
    pub fn seconds(self) -> i64 {
        self.0
    }

    /// Whole minutes, truncated toward zero.
    #[must_use]
    pub fn minutes(self) -> i64 {
        self.0 / 60
    }
}

impl std::ops::Add for Duration {
    type Output = Self;

    /// Saturates instead of overflowing.
    fn add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }
}

impl std::ops::Sub for Duration {
    type Output = Self;

    /// Saturates instead of overflowing.
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

impl Date {
    /// `None` for an impossible date.
    #[must_use]
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        NaiveDate::from_ymd_opt(year, month, day).map(Self)
    }

    /// The calendar year.
    #[must_use]
    pub fn year(self) -> i32 {
        self.0.year()
    }

    /// 1..=12.
    #[must_use]
    pub fn month(self) -> u32 {
        self.0.month()
    }

    /// 1..=31.
    #[must_use]
    pub fn day(self) -> u32 {
        self.0.day()
    }

    /// The day of the week.
    #[must_use]
    pub fn weekday(self) -> Weekday {
        match self.0.weekday() {
            chrono::Weekday::Mon => Weekday::Monday,
            chrono::Weekday::Tue => Weekday::Tuesday,
            chrono::Weekday::Wed => Weekday::Wednesday,
            chrono::Weekday::Thu => Weekday::Thursday,
            chrono::Weekday::Fri => Weekday::Friday,
            chrono::Weekday::Sat => Weekday::Saturday,
            chrono::Weekday::Sun => Weekday::Sunday,
        }
    }

    /// The ISO 8601 week-numbering year and week number (1..=53).
    #[must_use]
    pub fn iso_week(self) -> (i32, u32) {
        let week = self.0.iso_week();
        (week.year(), week.week())
    }

    /// `days` later (earlier when negative); `None` outside the supported range.
    #[must_use]
    pub fn add_days(self, days: i64) -> Option<Self> {
        self.0
            .checked_add_signed(ChronoDuration::try_days(days)?)
            .map(Self)
    }

    /// Whole days from `self` to `other`; negative when `other` is earlier.
    #[must_use]
    pub fn days_until(self, other: Self) -> i64 {
        other.0.signed_duration_since(self.0).num_days()
    }

    /// `YYYY-MM-DD`.
    #[must_use]
    pub fn iso(self) -> String {
        self.0.format("%Y-%m-%d").to_string()
    }

    /// `DD.MM.YYYY`.
    #[must_use]
    pub fn swiss(self) -> String {
        self.0.format("%d.%m.%Y").to_string()
    }

    /// `YYYY/MM/DD`.
    #[must_use]
    pub fn slash(self) -> String {
        self.0.format("%Y/%m/%d").to_string()
    }

    /// English three-letter month name (`Jan` .. `Dec`).
    #[must_use]
    pub fn month_abbrev(self) -> &'static str {
        usize::try_from(self.0.month0())
            .ok()
            .and_then(|index| MONTH_ABBREV.get(index))
            .copied()
            .unwrap_or_default()
    }

    /// Parses `YYYY-MM-DD` (single-digit month and day accepted).
    #[must_use]
    pub fn parse_iso(s: &str) -> Option<Self> {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().map(Self)
    }

    /// Parses `DD.MM.YYYY` (single-digit day and month accepted).
    #[must_use]
    pub fn parse_swiss(s: &str) -> Option<Self> {
        NaiveDate::parse_from_str(s, "%d.%m.%Y").ok().map(Self)
    }

    /// First day of the given month; `None` for a month outside 1..=12 or a
    /// year outside the supported range.
    #[must_use]
    pub fn month_start(year: i32, month: u32) -> Option<Self> {
        Self::new(year, month, 1)
    }

    /// First day of the month after the given one (rolls December into
    /// January).
    #[must_use]
    pub fn next_month_start(year: i32, month: u32) -> Option<Self> {
        Self::month_start(year, month)?;
        if month == 12 {
            Self::month_start(year.checked_add(1)?, 1)
        } else {
            Self::month_start(year, month + 1)
        }
    }

    /// Last day of the given month.
    #[must_use]
    pub fn month_end(year: i32, month: u32) -> Option<Self> {
        Self::next_month_start(year, month)?.0.pred_opt().map(Self)
    }

    /// 1 January and 31 December of `year`.
    #[must_use]
    pub fn year_bounds(year: i32) -> Option<(Self, Self)> {
        Some((Self::new(year, 1, 1)?, Self::new(year, 12, 31)?))
    }

    /// The first of the month `delta` months away from this date's month.
    #[must_use]
    pub fn shift_month(self, delta: i32) -> Option<Self> {
        // Months since year 0, so the arithmetic is one checked sum.
        let index = i64::from(self.0.year())
            .checked_mul(12)?
            .checked_add(i64::from(self.0.month0()))?
            .checked_add(i64::from(delta))?;
        let year = i32::try_from(index.div_euclid(12)).ok()?;
        let month = u32::try_from(index.rem_euclid(12)).ok()? + 1;
        Self::month_start(year, month)
    }
}

impl Time {
    /// The span from `self` to `other`, whole seconds; negative when `other`
    /// is earlier.
    #[must_use]
    pub fn duration_until(self, other: Self) -> Duration {
        Duration(other.0.signed_duration_since(self.0).num_seconds())
    }

    /// `None` for an impossible time.
    #[must_use]
    pub fn new(hour: u32, minute: u32, second: u32) -> Option<Self> {
        NaiveTime::from_hms_opt(hour, minute, second).map(Self)
    }

    /// `minutes` earlier on the same day; `None` when that crosses midnight.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn minus_minutes(self, minutes: i64) -> Option<Self> {
        let (time, wrapped) = self
            .0
            .overflowing_sub_signed(ChronoDuration::try_minutes(minutes)?);
        (wrapped == 0).then_some(Self(time))
    }

    /// `HH:MM`.
    #[must_use]
    pub fn hh_mm(self) -> String {
        self.0.format("%H:%M").to_string()
    }

    /// Parses `H:MM`/`HH:MM` (single-digit fields accepted, seconds zero).
    #[must_use]
    pub fn parse_hh_mm(s: &str) -> Option<Self> {
        NaiveTime::parse_from_str(s, "%H:%M").ok().map(Self)
    }

    /// Whole minutes from `self` to `other`, truncated toward zero; negative
    /// when `other` is earlier.
    #[must_use]
    pub fn minutes_until(self, other: Self) -> i64 {
        other.0.signed_duration_since(self.0).num_minutes()
    }
}

impl Timestamp {
    /// Seconds since 1970-01-01T00:00:00Z; `None` outside the supported range.
    #[must_use]
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        DateTime::from_timestamp(seconds, 0).map(Self)
    }

    /// Whole seconds from `earlier` to `self`, truncated toward zero.
    #[must_use]
    pub fn seconds_since(self, earlier: Self) -> i64 {
        self.0.signed_duration_since(earlier.0).num_seconds()
    }

    /// The local wall-clock time of this instant in the system time zone.
    #[must_use]
    pub fn to_local(self) -> LocalDateTime {
        LocalDateTime(self.0.with_timezone(&Local).naive_local())
    }

    /// The wall-clock time at a fixed UTC offset (seconds east of UTC), for
    /// tests; `None` for an offset of a day or more.
    #[must_use]
    pub fn to_local_at_offset(self, offset_seconds: i32) -> Option<LocalDateTime> {
        if offset_seconds.unsigned_abs() >= 86_400 {
            return None;
        }
        let zone = FixedOffset::east_opt(offset_seconds)?;
        Some(LocalDateTime(self.0.with_timezone(&zone).naive_local()))
    }
}

/// The current local date and time.
///
/// Temporary until clock injection (Task 22/23): the one place the not yet
/// injected clock reads of the domain and view modules go through.
#[must_use]
pub(crate) fn bridge_local_now() -> LocalDateTime {
    LocalDateTime(Local::now().naive_local())
}

/// The current instant.
///
/// Temporary until clock injection (Task 22/23), like `bridge_local_now`.
#[must_use]
pub(crate) fn bridge_utc_now() -> Timestamp {
    Timestamp(Utc::now())
}

impl LocalDateTime {
    /// The given date at the given time of day.
    #[must_use]
    pub fn new(date: Date, time: Time) -> Self {
        Self(date.0.and_time(time.0))
    }

    /// The date part.
    #[must_use]
    pub fn date(self) -> Date {
        Date(self.0.date())
    }

    /// The time-of-day part.
    #[must_use]
    pub fn time(self) -> Time {
        Time(self.0.time())
    }
}

impl fmt::Debug for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Debug for LocalDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_navigation_crosses_year_boundaries() {
        assert_eq!(d(2026, 12, 1).shift_month(1), Some(d(2027, 1, 1)));
        assert_eq!(d(2026, 1, 1).shift_month(-1), Some(d(2025, 12, 1)));
        assert_eq!(d(2026, 5, 1).shift_month(0), Some(d(2026, 5, 1)));
        assert_eq!(d(2026, 5, 1).shift_month(-17), Some(d(2024, 12, 1)));
        assert_eq!(Date(NaiveDate::MAX).shift_month(12), None);
    }

    #[test]
    fn month_end_respects_leap_years() {
        assert_eq!(Date::month_end(2024, 2), Some(d(2024, 2, 29)));
        assert_eq!(Date::month_end(2026, 2), Some(d(2026, 2, 28)));
        assert_eq!(Date::month_end(2026, 12), Some(d(2026, 12, 31)));
    }

    #[test]
    fn duration_arithmetic_in_whole_seconds() {
        let ninety = Duration::from_minutes(90);
        assert_eq!(ninety.seconds(), 5400);
        assert_eq!(ninety.minutes(), 90);
        assert_eq!(Duration::from_seconds(119).minutes(), 1);
        assert_eq!(Duration::from_seconds(-119).minutes(), -1);
        assert_eq!(Duration::ZERO, Duration::from_seconds(0));
        assert_eq!(
            ninety + Duration::from_minutes(5),
            Duration::from_minutes(95)
        );
        assert_eq!(
            ninety - Duration::from_minutes(100),
            Duration::from_minutes(-10)
        );
        assert_eq!(ninety.max(Duration::ZERO), ninety);
        assert_eq!(
            Duration::from_seconds(i64::MAX) + ninety,
            Duration::from_seconds(i64::MAX)
        );
        assert_eq!(Duration::from_minutes(i64::MAX).seconds(), i64::MAX);
    }

    #[test]
    fn time_duration_until_is_signed_seconds() {
        let start = Time::new(8, 0, 0).expect("t");
        let end = Time::new(9, 30, 15).expect("t");
        assert_eq!(start.duration_until(end), Duration::from_seconds(5415));
        assert_eq!(end.duration_until(start), Duration::from_seconds(-5415));
    }

    #[test]
    fn invalid_month_is_none() {
        assert_eq!(Date::month_start(2026, 13), None);
        assert_eq!(Date::month_start(2026, 0), None);
        assert_eq!(Date::next_month_start(2026, 13), None);
        assert_eq!(Date::month_end(2026, 0), None);
        assert_eq!(Date::month_start(2026, 3), Some(d(2026, 3, 1)));
        assert_eq!(Date::next_month_start(2026, 12), Some(d(2027, 1, 1)));
    }

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).expect("test date")
    }

    fn t(h: u32, m: u32) -> Time {
        Time::new(h, m, 0).expect("test time")
    }

    /// Results of chrono's `parse_from_str` with the patterns in use today
    /// (`%H:%M`, `%d.%m.%Y`, `%Y-%m-%d`), recorded once as literals.
    #[test]
    fn parsers_match_recorded_chrono_behaviour() {
        let times: [(&str, Option<Time>); 11] = [
            ("8:05", Some(t(8, 5))),
            ("08:05", Some(t(8, 5))),
            ("24:00", None),
            (" 08:00", Some(t(8, 0))),
            ("08:00 ", None),
            ("08:5", Some(t(8, 5))),
            ("8:5", Some(t(8, 5))),
            ("0805", None),
            ("08:05:00", None),
            ("23:59", Some(t(23, 59))),
            ("", None),
        ];
        for (input, expected) in times {
            assert_eq!(Time::parse_hh_mm(input), expected, "parse_hh_mm({input:?})");
        }
        // (input, parse_swiss, parse_iso)
        let dates: [(&str, Option<Date>, Option<Date>); 8] = [
            ("1.2.2026", Some(d(2026, 2, 1)), None),
            ("01.02.2026", Some(d(2026, 2, 1)), None),
            (" 01.02.2026", Some(d(2026, 2, 1)), None),
            ("01.02.2026 ", None, None),
            ("1.2.26", Some(d(26, 2, 1)), None),
            ("31.02.2026", None, None),
            ("2026-2-1", None, Some(d(2026, 2, 1))),
            ("2026-02-01", None, Some(d(2026, 2, 1))),
        ];
        for (input, swiss, iso) in dates {
            assert_eq!(Date::parse_swiss(input), swiss, "parse_swiss({input:?})");
            assert_eq!(Date::parse_iso(input), iso, "parse_iso({input:?})");
        }
    }

    #[test]
    fn date_fields_formats_and_arithmetic() {
        let date = d(2026, 3, 2);
        assert_eq!((date.year(), date.month(), date.day()), (2026, 3, 2));
        assert_eq!(date.weekday(), Weekday::Monday);
        assert_eq!(d(2026, 3, 8).weekday(), Weekday::Sunday);
        assert_eq!(date.iso(), "2026-03-02");
        assert_eq!(date.swiss(), "02.03.2026");
        assert_eq!(date.slash(), "2026/03/02");
        assert_eq!(date.to_string(), "2026-03-02");
        assert_eq!(format!("{date:?}"), "2026-03-02");
        assert_eq!(date.iso_week(), (2026, 10));
        assert_eq!(d(2025, 12, 29).iso_week(), (2026, 1));
        assert_eq!(d(2027, 1, 1).iso_week(), (2026, 53));
        assert_eq!(date.month_abbrev(), "Mar");
        assert_eq!(d(2026, 12, 31).month_abbrev(), "Dec");
        assert_eq!(date.add_days(-2), Some(d(2026, 2, 28)));
        assert_eq!(d(2026, 12, 31).add_days(1), Some(d(2027, 1, 1)));
        assert_eq!(date.add_days(i64::MAX), None);
        assert_eq!(d(2026, 2, 28).days_until(date), 2);
        assert_eq!(date.days_until(d(2026, 2, 28)), -2);
        assert_eq!(Date::new(2026, 2, 29), None);
        assert!(Weekday::Monday < Weekday::Sunday);
        let week = [
            (Weekday::Monday, "Monday", 0),
            (Weekday::Tuesday, "Tuesday", 1),
            (Weekday::Wednesday, "Wednesday", 2),
            (Weekday::Thursday, "Thursday", 3),
            (Weekday::Friday, "Friday", 4),
            (Weekday::Saturday, "Saturday", 5),
            (Weekday::Sunday, "Sunday", 6),
        ];
        for (day, name, index) in week {
            assert_eq!(day.name(), name);
            assert_eq!(day.days_from_monday(), index);
        }
    }

    #[test]
    fn minus_minutes_stays_within_the_day() {
        let noon = Time::new(12, 0, 30).unwrap();
        assert_eq!(noon.minus_minutes(77), Time::new(10, 43, 30));
        assert_eq!(Time::new(0, 30, 0).unwrap().minus_minutes(31), None);
        assert_eq!(
            Time::new(0, 30, 0).unwrap().minus_minutes(30),
            Time::new(0, 0, 0)
        );
    }

    #[test]
    fn all_twelve_month_abbreviations() {
        let expected = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        for (index, name) in expected.into_iter().enumerate() {
            let month = u32::try_from(index).unwrap() + 1;
            assert_eq!(d(2026, month, 1).month_abbrev(), name);
        }
    }

    #[test]
    fn date_month_helpers_match_the_free_functions() {
        assert_eq!(Date::month_start(2026, 3), Some(d(2026, 3, 1)));
        assert_eq!(Date::next_month_start(2026, 12), Some(d(2027, 1, 1)));
        assert_eq!(Date::month_end(2024, 2), Some(d(2024, 2, 29)));
        assert_eq!(Date::month_start(2026, 13), None);
        assert_eq!(
            Date::year_bounds(2026),
            Some((d(2026, 1, 1), d(2026, 12, 31)))
        );
        assert_eq!(d(2026, 1, 1).shift_month(-1), Some(d(2025, 12, 1)));
    }

    #[test]
    fn time_format_and_difference() {
        let start = Time::new(8, 3, 27).expect("test time");
        assert_eq!(start.hh_mm(), "08:03");
        assert_eq!(start.to_string(), "08:03:27");
        assert_eq!(format!("{start:?}"), "08:03:27");
        assert_eq!(Time::new(24, 0, 0), None);
        assert_eq!(t(8, 0).minutes_until(t(17, 30)), 570);
        assert_eq!(t(17, 30).minutes_until(t(8, 0)), -570);
        // 59 s short of a minute truncates to zero.
        assert_eq!(start.minutes_until(Time::new(8, 4, 26).expect("t")), 0);
    }

    #[test]
    fn timestamp_difference_and_local_view() {
        let epoch = Timestamp::from_unix_seconds(0).expect("epoch");
        let later = Timestamp::from_unix_seconds(86_399).expect("later");
        assert_eq!(later.seconds_since(epoch), 86_399);
        assert_eq!(epoch.seconds_since(later), -86_399);
        let zurich_summer = later.to_local_at_offset(2 * 3600).expect("offset");
        assert_eq!(zurich_summer.date(), d(1970, 1, 2));
        assert_eq!(zurich_summer.time(), Time::new(1, 59, 59).expect("t"));
        assert_eq!(later.to_local_at_offset(86_400), None);
        assert_eq!(later.to_local_at_offset(-86_400), None);
        assert_eq!(later.to_local_at_offset(i32::MIN), None);
        let local = LocalDateTime::new(d(2026, 3, 2), t(8, 15));
        assert_eq!((local.date(), local.time()), (d(2026, 3, 2), t(8, 15)));
        // The system zone is unknown here: the local date is within a day of UTC.
        assert!(epoch.to_local().date().days_until(d(1970, 1, 1)).abs() <= 1);
    }

    /// The facade writes exactly the strings of the persisted fixtures.
    #[test]
    fn serde_matches_the_persisted_format() {
        let date: Date = serde_json::from_str(r#""2026-03-02""#).expect("date");
        assert_eq!(date, d(2026, 3, 2));
        assert_eq!(
            serde_json::to_string(&date).expect("ser"),
            r#""2026-03-02""#
        );
        let days = std::collections::BTreeMap::from([(date, 1_u8)]);
        let keyed = serde_json::to_string(&days).expect("ser");
        assert_eq!(keyed, r#"{"2026-03-02":1}"#);
        assert_eq!(
            serde_json::from_str::<std::collections::BTreeMap<Date, u8>>(&keyed).expect("de"),
            days
        );

        let time: Time = serde_json::from_str(r#""08:03:27""#).expect("time");
        assert_eq!(time, Time::new(8, 3, 27).expect("t"));
        assert_eq!(serde_json::to_string(&time).expect("ser"), r#""08:03:27""#);
        let none: Option<Time> = serde_json::from_str("null").expect("null");
        assert_eq!(none, None);

        for (input, output) in [
            (
                "\"2026-03-02T08:15:30.123456789Z\"",
                "\"2026-03-02T08:15:30.123456789Z\"",
            ),
            ("\"2026-03-02T08:15:31.5Z\"", "\"2026-03-02T08:15:31.500Z\""),
            (
                "\"2026-03-02T08:15:31.500Z\"",
                "\"2026-03-02T08:15:31.500Z\"",
            ),
        ] {
            let stamp: Timestamp = serde_json::from_str(input).expect("timestamp");
            assert_eq!(serde_json::to_string(&stamp).expect("ser"), output);
        }
    }

    #[test]
    fn bridge_local_now_reads_the_local_clock() {
        let before = LocalDateTime(Local::now().naive_local());
        let got = bridge_local_now();
        let after = LocalDateTime(Local::now().naive_local());
        assert!(before <= got && got <= after);
    }

    #[test]
    fn year_bounds_are_first_and_last_day() {
        assert_eq!(
            Date::year_bounds(2026),
            Some((d(2026, 1, 1), d(2026, 12, 31)))
        );
        assert_eq!(Date::year_bounds(i32::MAX), None);
    }
}
