//! The time facade (ADR-0005): `Date`, `Time`, `Timestamp`, `LocalDateTime`
//! and `Weekday`, plus checked calendar-date construction.
//!
//! The time library (jiff) stays inside this module: no public signature
//! names it, so a library swap changes this file only. Every helper returns
//! `None` for an impossible value instead of panicking, so callers decide what
//! an empty range means for them. Serde output is the persisted format of the
//! existing files (`tests/persisted_format.rs`); the parsers and the serde
//! text are written here, so they keep the behaviour the files and the forms
//! had under chrono.

use std::fmt;

use jiff::SignedDuration;
use jiff::civil;
use jiff::tz::{Offset, TimeZone};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// A calendar date. Serialises as `"YYYY-MM-DD"`, also as a map key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(civil::Date);

/// A wall-clock time of day. Serialises as `"HH:MM:SS"` (a fraction only when
/// the time has one).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(civil::Time);

/// An instant in UTC. Serialises as RFC 3339 with a `Z` suffix and the
/// sub-second digits in groups of three (`"2026-03-02T08:15:31.500Z"`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(jiff::Timestamp);

/// A date and a time of day on the local wall clock. Not persisted.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDateTime(civil::DateTime);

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

const SECONDS_PER_DAY: i64 = 86_400;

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
    /// `None` for an impossible date or a year outside -9999..=9999.
    #[must_use]
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        civil::Date::new(
            i16::try_from(year).ok()?,
            i8::try_from(month).ok()?,
            i8::try_from(day).ok()?,
        )
        .ok()
        .map(Self)
    }

    /// The calendar year.
    #[must_use]
    pub fn year(self) -> i32 {
        i32::from(self.0.year())
    }

    /// 1..=12.
    #[must_use]
    pub fn month(self) -> u32 {
        u32::from(self.0.month().unsigned_abs())
    }

    /// 1..=31.
    #[must_use]
    pub fn day(self) -> u32 {
        u32::from(self.0.day().unsigned_abs())
    }

    /// The day of the week.
    #[must_use]
    pub fn weekday(self) -> Weekday {
        match self.0.weekday() {
            civil::Weekday::Monday => Weekday::Monday,
            civil::Weekday::Tuesday => Weekday::Tuesday,
            civil::Weekday::Wednesday => Weekday::Wednesday,
            civil::Weekday::Thursday => Weekday::Thursday,
            civil::Weekday::Friday => Weekday::Friday,
            civil::Weekday::Saturday => Weekday::Saturday,
            civil::Weekday::Sunday => Weekday::Sunday,
        }
    }

    /// The ISO 8601 week-numbering year and week number (1..=53).
    #[must_use]
    pub fn iso_week(self) -> (i32, u32) {
        let week = self.0.iso_week_date();
        (
            i32::from(week.year()),
            u32::from(week.week().unsigned_abs()),
        )
    }

    /// `days` later (earlier when negative); `None` outside the supported range.
    #[must_use]
    pub fn add_days(self, days: i64) -> Option<Self> {
        let seconds = days.checked_mul(SECONDS_PER_DAY)?;
        self.0
            .checked_add(SignedDuration::from_secs(seconds))
            .ok()
            .map(Self)
    }

    /// Whole days from `self` to `other`; negative when `other` is earlier.
    #[must_use]
    pub fn days_until(self, other: Self) -> i64 {
        self.0.duration_until(other.0).as_secs() / SECONDS_PER_DAY
    }

    /// `YYYY-MM-DD`.
    #[must_use]
    pub fn iso(self) -> String {
        self.to_string()
    }

    /// `DD.MM.YYYY`.
    #[must_use]
    pub fn swiss(self) -> String {
        format!(
            "{:02}.{:02}.{}",
            self.0.day(),
            self.0.month(),
            Year(self.0.year())
        )
    }

    /// `YYYY/MM/DD`.
    #[must_use]
    pub fn slash(self) -> String {
        format!(
            "{}/{:02}/{:02}",
            Year(self.0.year()),
            self.0.month(),
            self.0.day()
        )
    }

    /// English three-letter month name (`Jan` .. `Dec`).
    #[must_use]
    pub fn month_abbrev(self) -> &'static str {
        usize::from(self.0.month().unsigned_abs())
            .checked_sub(1)
            .and_then(|index| MONTH_ABBREV.get(index))
            .copied()
            .unwrap_or_default()
    }

    /// Parses `YYYY-MM-DD` (single-digit month and day accepted; chrono's
    /// `%Y-%m-%d`).
    #[must_use]
    pub fn parse_iso(s: &str) -> Option<Self> {
        let mut scan = Scan(s);
        let year = scan.year()?;
        scan.literal("-")?;
        let month = scan.number(2)?;
        scan.literal("-")?;
        let day = scan.number(2)?;
        scan.end()?;
        date_from_fields(year, month, day)
    }

    /// Parses `DD.MM.YYYY` (single-digit day and month accepted; chrono's
    /// `%d.%m.%Y`).
    #[must_use]
    pub fn parse_swiss(s: &str) -> Option<Self> {
        let mut scan = Scan(s);
        let day = scan.number(2)?;
        scan.literal(".")?;
        let month = scan.number(2)?;
        scan.literal(".")?;
        let year = scan.year()?;
        scan.end()?;
        date_from_fields(year, month, day)
    }

    /// The serde reading of a date: chrono's `NaiveDate::from_str`, which also
    /// allows whitespace around the separators and at the end.
    fn parse_serde(s: &str) -> Option<Self> {
        let mut scan = Scan(s);
        let year = scan.year()?;
        scan.space();
        scan.literal("-")?;
        let month = scan.number(2)?;
        scan.space();
        scan.literal("-")?;
        let day = scan.number(2)?;
        scan.space();
        scan.end()?;
        date_from_fields(year, month, day)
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
        Self::next_month_start(year, month)?
            .0
            .yesterday()
            .ok()
            .map(Self)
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
        let index = i64::from(self.year())
            .checked_mul(12)?
            .checked_add(i64::from(self.month()) - 1)?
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
        Duration(self.0.duration_until(other.0).as_secs())
    }

    /// `None` for an impossible time.
    #[must_use]
    pub fn new(hour: u32, minute: u32, second: u32) -> Option<Self> {
        civil::Time::new(
            i8::try_from(hour).ok()?,
            i8::try_from(minute).ok()?,
            i8::try_from(second).ok()?,
            0,
        )
        .ok()
        .map(Self)
    }

    /// `minutes` earlier on the same day; `None` when that crosses midnight.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn minus_minutes(self, minutes: i64) -> Option<Self> {
        let seconds = minutes.checked_mul(60)?;
        self.0
            .checked_sub(SignedDuration::from_secs(seconds))
            .ok()
            .map(Self)
    }

    /// `HH:MM`.
    #[must_use]
    pub fn hh_mm(self) -> String {
        format!("{:02}:{:02}", self.0.hour(), self.0.minute())
    }

    /// Parses `H:MM`/`HH:MM` (single-digit fields accepted, seconds zero;
    /// chrono's `%H:%M`).
    #[must_use]
    pub fn parse_hh_mm(s: &str) -> Option<Self> {
        let mut scan = Scan(s);
        let hour = scan.number(2)?;
        scan.literal(":")?;
        let minute = scan.number(2)?;
        scan.end()?;
        time_from_fields(hour, minute, 0, 0)
    }

    /// The serde reading of a time: chrono's `NaiveTime::from_str`, which
    /// makes the seconds optional and allows whitespace around the separators
    /// and at the end.
    fn parse_serde(s: &str) -> Option<Self> {
        let mut scan = Scan(s);
        let hour = scan.number(2)?;
        scan.space();
        scan.literal(":")?;
        let minute = scan.number(2)?;
        // Seconds are optional: on a mismatch the text after the minutes is
        // left to the end check, as in chrono.
        let mut with_seconds = scan;
        let (second, nanosecond) = match with_seconds.seconds_and_fraction() {
            Some(fields) => {
                scan = with_seconds;
                fields
            }
            None => (0, 0),
        };
        scan.space();
        scan.end()?;
        time_from_fields(hour, minute, second, nanosecond)
    }

    /// Whole minutes from `self` to `other`, truncated toward zero; negative
    /// when `other` is earlier.
    #[must_use]
    pub fn minutes_until(self, other: Self) -> i64 {
        self.0.duration_until(other.0).as_secs() / 60
    }
}

impl Timestamp {
    /// Seconds since 1970-01-01T00:00:00Z; `None` outside the supported range.
    #[must_use]
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        jiff::Timestamp::from_second(seconds).ok().map(Self)
    }

    /// Whole seconds from `earlier` to `self`, truncated toward zero.
    #[must_use]
    pub fn seconds_since(self, earlier: Self) -> i64 {
        self.0.duration_since(earlier.0).as_secs()
    }

    /// The local wall-clock time of this instant in the system time zone.
    #[must_use]
    pub fn to_local(self) -> LocalDateTime {
        LocalDateTime(TimeZone::system().to_datetime(self.0))
    }

    /// The wall-clock time in UTC.
    #[must_use]
    pub fn to_utc(self) -> LocalDateTime {
        LocalDateTime(Offset::UTC.to_datetime(self.0))
    }

    /// The wall-clock time at a fixed UTC offset (seconds east of UTC), for
    /// tests; `None` for an offset of a day or more.
    #[must_use]
    pub fn to_local_at_offset(self, offset_seconds: i32) -> Option<LocalDateTime> {
        if i64::from(offset_seconds).abs() >= SECONDS_PER_DAY {
            return None;
        }
        let offset = Offset::from_seconds(offset_seconds).ok()?;
        Some(LocalDateTime(offset.to_datetime(self.0)))
    }

    /// The serde reading of an instant: chrono's relaxed RFC 3339 (a `T`,
    /// `t` or space between date and time, unpadded fields, whitespace
    /// between the parts, `Z`, `UTC` or a numeric offset with or without a
    /// colon, trailing whitespace).
    fn parse_serde(s: &str) -> Option<Self> {
        let mut scan = Scan(s);
        let year = scan.year()?;
        scan.space();
        scan.literal("-")?;
        let month = scan.number(2)?;
        scan.space();
        scan.literal("-")?;
        let day = scan.number(2)?;
        let date = date_from_fields(year, month, day)?;
        scan.date_time_separator()?;
        let hour = scan.number(2)?;
        scan.space();
        scan.literal(":")?;
        let minute = scan.number(2)?;
        let (second, nanosecond) = scan.seconds_and_fraction()?;
        let time = time_from_fields(hour, minute, second, nanosecond)?;
        scan.space();
        let offset_seconds = scan.utc_offset()?;
        scan.space();
        scan.end()?;
        if i64::from(offset_seconds).abs() >= SECONDS_PER_DAY {
            return None;
        }
        Offset::from_seconds(offset_seconds)
            .ok()?
            .to_timestamp(date.0.to_datetime(time.0))
            .ok()
            .map(Self)
    }
}

/// The current instant: the one clock read of the program (ADR-0005). Local
/// values come from [`Timestamp::to_local`].
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that reads the system clock (ADR-0005)"
)]
pub fn system_now() -> Timestamp {
    Timestamp(jiff::Timestamp::now())
}

impl LocalDateTime {
    /// The given date at the given time of day.
    #[must_use]
    pub fn new(date: Date, time: Time) -> Self {
        Self(date.0.to_datetime(time.0))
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

/// A date from parsed fields, with chrono's range checks (month 1..=12,
/// day 1..=31, then a real calendar date).
fn date_from_fields(year: i64, month: i64, day: i64) -> Option<Date> {
    Date::new(
        i32::try_from(year).ok()?,
        u32::try_from(month).ok()?,
        u32::try_from(day).ok()?,
    )
}

/// A time from parsed fields. chrono read a second of 60 as a leap second;
/// jiff has none, so such a time is rejected.
fn time_from_fields(hour: i64, minute: i64, second: i64, nanosecond: i32) -> Option<Time> {
    civil::Time::new(
        i8::try_from(hour).ok()?,
        i8::try_from(minute).ok()?,
        i8::try_from(second).ok()?,
        nanosecond,
    )
    .ok()
    .map(Time)
}

/// A cursor with the scanning rules of chrono's `parse_from_str`: a numeric
/// field skips leading whitespace and reads one digit up to its width, a
/// literal matches exactly, and the input must be used up.
#[derive(Clone, Copy)]
struct Scan<'a>(&'a str);

impl Scan<'_> {
    /// Skips whitespace (chrono's `Space` item).
    fn space(&mut self) {
        self.0 = self.0.trim_start();
    }

    fn literal(&mut self, literal: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(literal)?;
        Some(())
    }

    /// `Some` when nothing is left.
    fn end(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }

    /// One to `max_digits` ASCII digits, no whitespace skipped.
    fn digits(&mut self, max_digits: usize) -> Option<i64> {
        let len = self
            .0
            .bytes()
            .take(max_digits)
            .take_while(u8::is_ascii_digit)
            .count();
        let (digits, rest) = self.0.split_at_checked(len)?;
        if digits.is_empty() {
            return None;
        }
        let value = digits.bytes().try_fold(0_i64, |value, digit| {
            value
                .checked_mul(10)?
                .checked_add(i64::from(digit.wrapping_sub(b'0')))
        })?;
        self.0 = rest;
        Some(value)
    }

    /// An unsigned field of up to `max_digits` digits after optional
    /// whitespace (`%m`, `%d`, `%H`, `%M`, `%S`).
    fn number(&mut self, max_digits: usize) -> Option<i64> {
        self.space();
        self.digits(max_digits)
    }

    /// `%Y`: up to four digits, or any number of digits after a sign.
    fn year(&mut self) -> Option<i64> {
        self.space();
        if let Some(rest) = self.0.strip_prefix('-') {
            self.0 = rest;
            self.digits(usize::MAX)?.checked_neg()
        } else if let Some(rest) = self.0.strip_prefix('+') {
            self.0 = rest;
            self.digits(usize::MAX)
        } else {
            self.digits(4)
        }
    }

    /// `:SS` with an optional `.fraction` (chrono's `%.f`: one to nine
    /// digits, further digits skipped), then whitespace.
    fn seconds_and_fraction(&mut self) -> Option<(i64, i32)> {
        self.space();
        self.literal(":")?;
        let second = self.number(2)?;
        let mut nanosecond = 0;
        if let Some(rest) = self.0.strip_prefix('.') {
            self.0 = rest;
            let before = self.0.len();
            let value = self.digits(9)?;
            let used = u32::try_from(before - self.0.len()).ok()?;
            let scaled = value.checked_mul(10_i64.checked_pow(9_u32.checked_sub(used)?)?)?;
            nanosecond = i32::try_from(scaled).ok()?;
            self.0 = self.0.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        self.space();
        Some((second, nanosecond))
    }

    /// `T`, `t` or one space between the date and the time.
    fn date_time_separator(&mut self) -> Option<()> {
        self.0 = self.0.strip_prefix(['T', 't', ' '])?;
        Some(())
    }

    /// `UTC` (any case), `Z`, `z` or `±HH[:]MM` (the colon may be missing or
    /// repeated, whitespace allowed in its place; `−` U+2212 counts as minus).
    fn utc_offset(&mut self) -> Option<i32> {
        if let Some(prefix) = self.0.get(..3)
            && prefix.eq_ignore_ascii_case("UTC")
        {
            self.0 = self.0.get(3..)?;
            return Some(0);
        }
        if let Some(rest) = self.0.strip_prefix(['Z', 'z']) {
            self.0 = rest;
            return Some(0);
        }
        let negative = if let Some(rest) = self.0.strip_prefix('+') {
            self.0 = rest;
            false
        } else {
            self.0 = self.0.strip_prefix(['-', '\u{2212}'])?;
            true
        };
        let hours = self.two_digits()?;
        self.0 = self
            .0
            .trim_start_matches(|c: char| c == ':' || c.is_whitespace());
        let minutes = self.two_digits()?;
        if minutes > 59 {
            return None;
        }
        let seconds = hours * 3600 + minutes * 60;
        Some(if negative { -seconds } else { seconds })
    }

    /// Exactly two ASCII digits.
    fn two_digits(&mut self) -> Option<i32> {
        let (digits, rest) = self.0.split_at_checked(2)?;
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        self.0 = rest;
        digits.parse().ok()
    }
}

/// chrono's year: four digits in 0..=9999, otherwise with a sign (`-0001`).
struct Year(i16);

impl fmt::Display for Year {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if (0..=9999).contains(&self.0) {
            write!(f, "{:04}", self.0)
        } else {
            write!(f, "{:+05}", self.0)
        }
    }
}

/// The sub-second digits in groups of three, nothing when zero (chrono's
/// `AutoSi`).
struct Fraction(i32);

impl fmt::Display for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let nanos = self.0;
        if nanos == 0 {
            Ok(())
        } else if nanos % 1_000_000 == 0 {
            write!(f, ".{:03}", nanos / 1_000_000)
        } else if nanos % 1_000 == 0 {
            write!(f, ".{:06}", nanos / 1_000)
        } else {
            write!(f, ".{nanos:09}")
        }
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}-{:02}-{:02}",
            Year(self.0.year()),
            self.0.month(),
            self.0.day()
        )
    }
}

impl fmt::Debug for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}{}",
            self.0.hour(),
            self.0.minute(),
            self.0.second(),
            Fraction(self.0.subsec_nanosecond())
        )
    }
}

impl fmt::Debug for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Debug for LocalDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}T{}", self.date(), self.time())
    }
}

/// RFC 3339 in UTC with a `Z` suffix, the serde text of a [`Timestamp`].
struct Rfc3339(Timestamp);

impl fmt::Display for Rfc3339 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}Z", self.0.to_utc())
    }
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&Rfc3339(*self), f)
    }
}

impl Serialize for Date {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Serialize for Time {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&Rfc3339(*self))
    }
}

/// Reads a string with one of the facade's serde parsers.
struct TextVisitor<T> {
    parse: fn(&str) -> Option<T>,
    expecting: &'static str,
}

impl<T> de::Visitor<'_> for TextVisitor<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.expecting)
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<T, E> {
        (self.parse)(v).ok_or_else(|| E::invalid_value(de::Unexpected::Str(v), &self))
    }
}

impl<'de> Deserialize<'de> for Date {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(TextVisitor {
            parse: Self::parse_serde,
            expecting: "a date as YYYY-MM-DD",
        })
    }
}

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(TextVisitor {
            parse: Self::parse_serde,
            expecting: "a time as HH:MM:SS",
        })
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(TextVisitor {
            parse: Self::parse_serde,
            expecting: "an RFC 3339 timestamp",
        })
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
        assert_eq!(Date(civil::Date::MAX).shift_month(12), None);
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
                "\"2026-03-02T08:15:31.123456Z\"",
                "\"2026-03-02T08:15:31.123456Z\"",
            ),
            (
                "\"2026-03-02T08:15:31.500Z\"",
                "\"2026-03-02T08:15:31.500Z\"",
            ),
        ] {
            let stamp: Timestamp = serde_json::from_str(input).expect("timestamp");
            assert_eq!(serde_json::to_string(&stamp).expect("ser"), output);
        }
    }

    /// serde reads the shapes chrono's `FromStr` read (checked against
    /// chrono 0.4.46 before the swap); a leap second is the one exception.
    #[test]
    fn serde_reads_what_chrono_read() {
        let time = |s: &str| serde_json::from_str::<Time>(s).ok();
        assert_eq!(time(r#""08:03""#), Time::new(8, 3, 0));
        assert_eq!(time(r#"" 08 : 03 : 27 ""#), Time::new(8, 3, 27));
        assert_eq!(time(r#""08:03:27 x""#), None);
        assert_eq!(time(r#""23:59:60""#), None);
        let fraction = time(r#""08:03:27.5""#).expect("fraction");
        assert_eq!(
            serde_json::to_string(&fraction).expect("ser"),
            r#""08:03:27.500""#
        );

        let date = |s: &str| serde_json::from_str::<Date>(s).ok();
        assert_eq!(date(r#"" 2026 - 3 - 2 ""#), Some(d(2026, 3, 2)));
        assert_eq!(date(r#""2026-02-30""#), None);

        let stamp = |s: &str| {
            serde_json::from_str::<Timestamp>(s)
                .ok()
                .map(|t| serde_json::to_string(&t).expect("ser"))
        };
        let utc = Some(r#""2026-03-02T08:15:31Z""#.to_owned());
        assert_eq!(stamp(r#""2026-03-02 09:15:31+01:00""#), utc);
        assert_eq!(stamp(r#""2026-03-02T09:15:31 +0100""#), utc);
        assert_eq!(stamp(r#""2026-03-02t08:15:31 utc ""#), utc);
        assert_eq!(stamp(r#""2026-03-02T03:15:31−05:00""#), utc);
        assert_eq!(
            stamp(r#""2026-03-02T08:15:31.1234567891z""#),
            Some(r#""2026-03-02T08:15:31.123456789Z""#.to_owned())
        );
        assert_eq!(stamp(r#""2026-03-02T08:15:31""#), None);
        assert_eq!(stamp(r#""2026-03-02T08:15:31+24:00""#), None);
        assert_eq!(stamp(r#""2026-03-02T08:15:31+01:60""#), None);
    }

    #[test]
    fn timestamp_debug_and_utc_view() {
        let stamp: Timestamp =
            serde_json::from_str(r#""2026-03-02T08:15:30.120Z""#).expect("timestamp");
        assert_eq!(format!("{stamp:?}"), "2026-03-02T08:15:30.120Z");
        let utc = stamp.to_utc();
        assert_eq!(format!("{utc:?}"), "2026-03-02T08:15:30.120");
        assert_eq!(Some(utc), stamp.to_local_at_offset(0));
        assert_eq!(utc.date(), d(2026, 3, 2));
    }

    #[test]
    fn years_outside_four_digits_format_with_a_sign() {
        assert_eq!(d(26, 2, 1).iso(), "0026-02-01");
        assert_eq!(d(-1, 2, 1).swiss(), "01.02.-0001");
        assert_eq!(d(-1, 2, 1).slash(), "-0001/02/01");
        assert_eq!(Date::parse_iso("-0001-02-01"), Some(d(-1, 2, 1)));
        assert_eq!(Date::parse_iso("+2026-02-01"), Some(d(2026, 2, 1)));
        assert_eq!(Date::parse_iso("+12026-02-01"), None);
    }

    #[test]
    fn system_now_lies_between_two_reads() {
        let before = system_now();
        let got = system_now();
        let after = system_now();
        assert!(before <= got && got <= after);
        assert!(got.seconds_since(Timestamp::from_unix_seconds(0).expect("epoch")) > 1_700_000_000);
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
