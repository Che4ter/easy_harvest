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

/// A fixed offset from UTC of less than a day.
///
/// Displays and serialises as `±HH:MM`, which covers every present-day
/// offset; an offset with leftover seconds (historic local mean time, e.g.
/// Zurich in 1874) adds `:SS`, so the text always round-trips to the same
/// offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UtcOffset(Offset);

impl Zone {
    /// The system zone: jiff reads `TZ` and the zone database. Without a result
    /// it [is unknown](Zone::is_unknown). Called by the app only; core tests use
    /// [`Zone::named`] or [`Zone::utc`].
    #[must_use]
    pub fn system() -> Self {
        Self(TimeZone::system())
    }

    /// What [`Zone::system`] gives when it finds no zone.
    #[cfg(any(test, feature = "test-utils"))]
    #[must_use]
    pub fn unknown() -> Self {
        Self(TimeZone::unknown())
    }

    /// Whether the system zone could not be found. It then counts as UTC, so recorded times and
    /// the change of day are off by the offset of the real zone.
    #[must_use]
    pub fn is_unknown(&self) -> bool {
        self.0.is_unknown()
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
    pub(crate) fn start_of_day(&self, date: Date) -> Option<Timestamp> {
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

    /// Exactly `[+-]HH:MM`, or `[+-]HH:MM:SS` with SS from 01 to 59, with HH at
    /// most 23 and MM at most 59: the text [`Display`](fmt::Display) produces.
    fn parse(s: &str) -> Option<Self> {
        let (sign, h1, h2, m1, m2, seconds) = match *s.as_bytes() {
            [sign, h1, h2, b':', m1, m2] => (sign, h1, h2, m1, m2, 0),
            // The long form exists only for leftover seconds, so `:00` is not valid.
            [sign, h1, h2, b':', m1, m2, b':', s1, s2] => (
                sign,
                h1,
                h2,
                m1,
                m2,
                two_digits(s1, s2).filter(|&n| n != 0)?,
            ),
            _ => return None,
        };
        let negative = match sign {
            b'+' => false,
            b'-' => true,
            _ => return None,
        };
        let hours = two_digits(h1, h2)?;
        let minutes = two_digits(m1, m2)?;
        if hours > 23 || minutes > 59 || seconds > 59 {
            return None;
        }
        let total = hours * 3600 + minutes * 60 + seconds;
        Self::from_seconds(if negative { -total } else { total })
    }
}

fn two_digits(tens: u8, ones: u8) -> Option<i32> {
    let digit = |b: u8| b.is_ascii_digit().then(|| i32::from(b - b'0'));
    Some(digit(tens)? * 10 + digit(ones)?)
}

impl fmt::Display for UtcOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.seconds();
        let sign = if seconds < 0 { '-' } else { '+' };
        let total = seconds.abs();
        let (hours, minutes, rest) = (total / 3600, total / 60 % 60, total % 60);
        write!(f, "{sign}{hours:02}:{minutes:02}")?;
        if rest != 0 {
            write!(f, ":{rest:02}")?;
        }
        Ok(())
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
            de::Error::custom(format!("invalid UTC offset {text:?}, expected ±HH:MM[:SS]"))
        })
    }
}

#[cfg(test)]
mod tests {
    //! Named zones resolve through jiff's global database: the system tzdata on
    //! Linux, where `tzdb-bundle-platform` bundles nothing, and the bundled copy
    //! only where no system database exists. jiff 1.1 offers no runtime switch
    //! to the bundled copy (`TimeZoneDatabase::bundled` is empty without
    //! `tzdb-bundle-always`, a feature change this crate does not make), so
    //! these tests depend on the host tzdata. They only use long-stable rules
    //! (Zurich since 1996, Toronto 1919), which every tzdata release carries.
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
    fn only_a_zone_that_was_not_found_is_unknown() {
        assert!(Zone::unknown().is_unknown());
        assert!(!Zone::utc().is_unknown());
        assert!(!Zone::named("Europe/Zurich").unwrap().is_unknown());
    }

    #[test]
    fn utc_offset_text_round_trips() {
        for s in [
            "+01:00",
            "+02:00",
            "-05:30",
            "+00:00",
            "-00:30",
            "+23:59",
            "-23:59",
            "+00:34:08",
            "-00:34:08",
        ] {
            let o: UtcOffset = serde_json::from_str(&format!("\"{s}\"")).unwrap();
            assert_eq!(serde_json::to_string(&o).unwrap(), format!("\"{s}\""));
        }
        for bad in [
            "+1:00",
            "01:00",
            "+24:00",
            "+01:60",
            "+0100",
            "",
            " +01:00",
            "+01:00 ",
            "Z",
            "+0a:00",
            "+01:00:00",
            "+01:00:60",
            "+01:00:1",
            "+01:00:0a",
        ] {
            assert!(
                serde_json::from_str::<UtcOffset>(&format!("\"{bad}\"")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn utc_offset_keeps_seconds_and_text_of_real_offsets() {
        let lmt = UtcOffset::from_seconds(34 * 60 + 8).unwrap();
        assert_eq!(lmt.to_string(), "+00:34:08");
        assert_eq!(
            UtcOffset::from_seconds(-3601).unwrap().to_string(),
            "-01:00:01"
        );
        assert_eq!(UtcOffset::from_seconds(3600).unwrap().to_string(), "+01:00");
        assert_eq!(
            UtcOffset::from_seconds(-1800).unwrap().to_string(),
            "-00:30"
        );
        // Zurich in 1874 ran on local mean time, with seconds in its offset.
        let early = Timestamp::from_unix_seconds(-3_000_000_000).unwrap();
        let offset = zurich().offset_at(early);
        assert_eq!(offset.seconds(), 29 * 60 + 46);
        let text = serde_json::to_string(&offset).unwrap();
        assert_eq!(serde_json::from_str::<UtcOffset>(&text).unwrap(), offset);
    }

    #[test]
    fn instant_out_of_range_is_none() {
        let last_day = d(9999, 12, 31);
        assert_eq!(zurich().instant(last_day, t(23, 0), None), None);
        assert_eq!(
            Zone::utc().instant(last_day, t(23, 0), UtcOffset::from_seconds(0)),
            None
        );
        assert!(zurich().instant(d(2026, 7, 1), t(9, 0), None).is_some());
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
    fn instant_with_offset_inside_a_gap_is_still_exact() {
        // 2026-03-29 02:30 does not exist in Europe/Zurich; a given offset
        // still fixes the instant exactly, with no gap adjustment.
        let z = zurich();
        let winter = z
            .instant(d(2026, 3, 29), t(2, 30), UtcOffset::from_seconds(3600))
            .unwrap();
        let summer = z
            .instant(d(2026, 3, 29), t(2, 30), UtcOffset::from_seconds(7200))
            .unwrap();
        let midnight = Zone::utc().instant(d(2026, 3, 29), t(0, 0), None).unwrap();
        assert_eq!(winter.seconds_since(midnight), 90 * 60);
        assert_eq!(summer.seconds_since(midnight), 30 * 60);
        assert_eq!(z.local(winter).time(), t(3, 30));
        assert_eq!(z.local(summer).time(), t(1, 30));
    }

    #[test]
    fn offset_parse_error_names_both_forms() {
        let err = serde_json::from_str::<UtcOffset>("\"+1:00\"").unwrap_err();
        assert!(err.to_string().contains("±HH:MM[:SS]"), "{err}");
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
        // America/Toronto 1919-03-31: the clocks jump 23:30 -> 00:30, so midnight
        // does not exist and the day starts at 00:30 EDT = 04:30 UTC. Resolving
        // midnight with `compatible` instead would shift it by the whole gap, to
        // 01:00 EDT = 05:00 UTC.
        let z = Zone::named("America/Toronto").unwrap();
        let start = z.start_of_day(d(1919, 3, 31)).unwrap();
        assert_eq!(start, Timestamp::from_unix_seconds(-1_601_753_400).unwrap());
        assert_eq!(z.local(start).time(), t(0, 30));
        assert_eq!(
            z.start_of_day(d(1919, 4, 1)).map(|s| z.local(s).time()),
            Some(t(0, 0))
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
