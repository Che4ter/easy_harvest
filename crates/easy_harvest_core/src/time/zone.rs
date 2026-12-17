//! Time zones and UTC offsets of the time facade (ADR-0005, Amendment 3).
//!
//! A [`Zone`] turns an instant into wall-clock fields and back. Stored work-day
//! times carry an optional [`UtcOffset`], which fixes the instant of a wall
//! time that a daylight-saving switch makes ambiguous or that was recorded in
//! another zone.

use std::fmt;

use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use super::{Date, LocalDateTime, SECONDS_PER_DAY, Time, Timestamp};

/// A time zone: the system zone, UTC or a named IANA zone.
#[derive(Clone, Debug)]
pub struct Zone(TimeZone);

/// A fixed offset from UTC of less than a day. Displays and serialises as
/// `±HH:MM`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UtcOffset(Offset);

impl Zone {
    /// The system zone: jiff reads `TZ` and the zone database. Called by the
    /// app only; core tests use [`Zone::named`] or [`Zone::utc`].
    #[must_use]
    pub fn system() -> Self {
        Self(TimeZone::system())
    }

    /// Coordinated Universal Time.
    #[must_use]
    pub fn utc() -> Self {
        Self(TimeZone::UTC)
    }

    /// An IANA zone from the bundled database; `None` for an unknown name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        TimeZone::get(name).ok().map(Self)
    }

    /// The wall-clock time of `instant` in this zone.
    #[must_use]
    pub fn local(&self, instant: Timestamp) -> LocalDateTime {
        LocalDateTime(self.0.to_datetime(instant.0))
    }

    /// The offset from UTC in force at `instant`.
    #[must_use]
    pub fn offset_at(&self, instant: Timestamp) -> UtcOffset {
        UtcOffset(self.0.to_offset(instant.0))
    }

    /// The instant of a wall time. With an offset: exactly that instant. Without:
    /// a repeated wall time reads at the earlier offset and a skipped one as the
    /// later instant. `None` only when the result is out of range.
    #[must_use]
    pub fn instant(&self, date: Date, time: Time, offset: Option<UtcOffset>) -> Option<Timestamp> {
        let wall = date.0.to_datetime(time.0);
        match offset {
            Some(offset) => offset.0.to_timestamp(wall).ok().map(Timestamp),
            None => self
                .0
                .to_ambiguous_timestamp(wall)
                .compatible()
                .ok()
                .map(Timestamp),
        }
    }

    /// The offset a typed wall time has in this zone: `None` when a switch skips
    /// the wall time, the earlier offset when it repeats.
    #[must_use]
    pub fn offset_of_wall_time(&self, date: Date, time: Time) -> Option<UtcOffset> {
        let wall = date.0.to_datetime(time.0);
        match self.0.to_ambiguous_timestamp(wall).offset() {
            AmbiguousOffset::Unambiguous { offset }
            | AmbiguousOffset::Fold { before: offset, .. } => Some(UtcOffset(offset)),
            AmbiguousOffset::Gap { .. } => None,
        }
    }

    /// The first instant of `date`: local midnight, or the first instant of the
    /// day where a switch skips midnight.
    #[must_use]
    pub fn start_of_day(&self, date: Date) -> Option<Timestamp> {
        let zoned = date.0.to_zoned_datetime(self.0.clone()).ok()?;
        Some(Timestamp(zoned.timestamp()))
    }
}

impl UtcOffset {
    /// `None` for an offset of a day or more.
    #[must_use]
    pub fn from_seconds(seconds: i32) -> Option<Self> {
        if i64::from(seconds).abs() >= SECONDS_PER_DAY {
            return None;
        }
        Offset::from_seconds(seconds).ok().map(Self)
    }

    /// Seconds east of UTC.
    #[must_use]
    pub fn seconds(self) -> i32 {
        self.0.seconds()
    }

    /// Exactly `[+-]HH:MM` with HH at most 23 and MM at most 59.
    fn parse(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        let [sign, h1, h2, b':', m1, m2] = *bytes else {
            return None;
        };
        let negative = match sign {
            b'+' => false,
            b'-' => true,
            _ => return None,
        };
        let digit = |b: u8| b.is_ascii_digit().then(|| i32::from(b - b'0'));
        let hours = digit(h1)? * 10 + digit(h2)?;
        let minutes = digit(m1)? * 10 + digit(m2)?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        let seconds = hours * 3600 + minutes * 60;
        Self::from_seconds(if negative { -seconds } else { seconds })
    }
}

impl fmt::Display for UtcOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.seconds();
        let sign = if seconds < 0 { '-' } else { '+' };
        let minutes = seconds.abs() / 60;
        write!(f, "{sign}{:02}:{:02}", minutes / 60, minutes % 60)
    }
}

impl Serialize for UtcOffset {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for UtcOffset {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| {
            de::Error::custom(format!("invalid UTC offset {text:?}, expected ±HH:MM"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zurich() -> Zone {
        Zone::named("Europe/Zurich").unwrap()
    }
    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }
    fn t(h: u32, m: u32) -> Time {
        Time::new(h, m, 0).unwrap()
    }

    #[test]
    fn utc_offset_text_round_trips() {
        for s in ["+01:00", "+02:00", "-05:30", "+00:00"] {
            let o: UtcOffset = serde_json::from_str(&format!("\"{s}\"")).unwrap();
            assert_eq!(serde_json::to_string(&o).unwrap(), format!("\"{s}\""));
        }
        for bad in ["+1:00", "01:00", "+24:00", "+01:60", "+0100", ""] {
            assert!(
                serde_json::from_str::<UtcOffset>(&format!("\"{bad}\"")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn instant_with_offset_is_exact() {
        // 2026-10-25 02:30 exists twice in Europe/Zurich.
        let first = zurich()
            .instant(d(2026, 10, 25), t(2, 30), UtcOffset::from_seconds(7200))
            .unwrap();
        let second = zurich()
            .instant(d(2026, 10, 25), t(2, 30), UtcOffset::from_seconds(3600))
            .unwrap();
        assert_eq!(second.seconds_since(first), 3600);
    }

    #[test]
    fn instant_without_offset_is_compatible() {
        let z = zurich();
        let plus2 = UtcOffset::from_seconds(7200);
        assert_eq!(
            z.instant(d(2026, 10, 25), t(2, 30), None),
            z.instant(d(2026, 10, 25), t(2, 30), plus2)
        );
        // Skipped March hour: 02:30 reads as 03:30 CEST.
        assert_eq!(
            z.instant(d(2026, 3, 29), t(2, 30), None),
            z.instant(d(2026, 3, 29), t(3, 30), plus2)
        );
    }

    #[test]
    fn offsets_across_both_zurich_switches() {
        let z = zurich();
        let at = |dd, h, m| z.instant(dd, t(h, m), None).unwrap();
        assert_eq!(z.offset_at(at(d(2026, 3, 29), 0, 30)).seconds(), 3600);
        assert_eq!(z.offset_at(at(d(2026, 3, 29), 4, 0)).seconds(), 7200);
        assert_eq!(z.offset_at(at(d(2026, 10, 25), 0, 30)).seconds(), 7200);
        assert_eq!(z.offset_at(at(d(2026, 10, 25), 4, 0)).seconds(), 3600);
    }

    #[test]
    fn offset_of_wall_time_rejects_skipped_and_takes_earlier() {
        let z = zurich();
        assert_eq!(z.offset_of_wall_time(d(2026, 3, 29), t(2, 30)), None);
        assert_eq!(
            z.offset_of_wall_time(d(2026, 10, 25), t(2, 30))
                .unwrap()
                .seconds(),
            7200
        );
        assert_eq!(
            z.offset_of_wall_time(d(2026, 7, 1), t(9, 0))
                .unwrap()
                .seconds(),
            7200
        );
    }

    #[test]
    fn start_of_day_where_a_switch_skips_midnight() {
        // America/Havana: 2025-03-09 00:00 -> 01:00.
        let z = Zone::named("America/Havana").unwrap();
        let start = z.start_of_day(d(2025, 3, 9)).unwrap();
        assert_eq!(z.local(start).time(), t(1, 0));
        assert_eq!(
            z.local(z.start_of_day(d(2025, 3, 10)).unwrap()).time(),
            t(0, 0)
        );
    }

    #[test]
    fn named_rejects_an_unknown_zone() {
        assert!(Zone::named("Mars/Olympus").is_none());
    }

    #[test]
    fn utc_zone_has_offset_zero() {
        assert_eq!(
            Zone::utc()
                .offset_at(Timestamp::from_unix_seconds(0).unwrap())
                .seconds(),
            0
        );
    }

    #[test]
    fn last_second_is_the_end_of_the_day() {
        assert_eq!(Time::LAST_SECOND, Time::new(23, 59, 59).unwrap());
    }
}
