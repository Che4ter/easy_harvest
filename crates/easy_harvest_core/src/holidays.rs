//! Swiss public holidays, the year carryover and the vacation entitlement: pure data and
//! calculations shared by the settings, the team members and the statistics.

use serde::{Deserialize, Serialize};

use crate::carryover::Carried;
use crate::pensum::WorkHours;
use crate::time::Date;

// ---------------------------------------------------------------------------
// Year-indexed carryover
// ---------------------------------------------------------------------------

/// Carryover values for a specific year (carried *into* that year).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct YearCarryover {
    /// Vacation hours carried into this year, see [`YearCarryover::vacation_days`].
    #[serde(default)]
    pub holiday_hours: f64,
    /// Legacy field — persisted as days before the rename to `holiday_hours`.
    /// Kept read-only for backward-compatible migration; never written by new code.
    #[serde(default, rename = "holiday_days", skip_serializing)]
    pub legacy_holiday_days: f64,
    /// Overtime hours carried into this year (positive = banked, negative = deficit).
    #[serde(default)]
    pub overtime_hours: f64,
    /// True when the user manually entered this entry via the Settings UI.
    /// The others were calculated by a version before 1.14.
    #[serde(default)]
    pub is_user_defined: bool,
}

impl YearCarryover {
    /// The entry that carries what was `typed` into `year`, its vacation in the hours of 1 January:
    /// the opposite of [`YearCarryover::vacation_days`].
    pub fn typed(year: i32, typed: Carried, hours: &WorkHours) -> Self {
        let daily = Date::new(year, 1, 1).map_or(0.0, |start| hours.daily_hours(start));
        Self {
            holiday_hours: typed.vacation_days * daily,
            legacy_holiday_days: 0.0,
            overtime_hours: typed.overtime_hours,
            is_user_defined: true,
        }
    }

    /// The vacation days carried into `year`, the year this entry is stored under.
    ///
    /// The hours count with the daily hours of 1 January, whatever the pensum is later.
    pub fn vacation_days(&self, year: i32, hours: &WorkHours) -> f64 {
        if self.holiday_hours == 0.0 && self.legacy_holiday_days > 0.0 {
            self.legacy_holiday_days
        } else {
            Date::new(year, 1, 1).map_or(0.0, |start| hours.days(self.holiday_hours, start))
        }
    }
}

// ---------------------------------------------------------------------------
// Public holidays
// ---------------------------------------------------------------------------

/// A public/national holiday that reduces expected working hours.
///
/// The credit is resolved at calculation time from `half_day` and the daily hours of the
/// date, so it follows the pensum.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicHoliday {
    pub date: Date,
    pub name: String,
    /// If true, only half a working day's credit (e.g. "Tag der Arbeit ab 12:00").
    #[serde(default)]
    pub half_day: bool,
}

impl PublicHoliday {
    /// The hours this holiday takes off a day of `daily_hours`.
    pub fn credit_hours(&self, daily_hours: f64) -> f64 {
        if self.half_day {
            daily_hours / 2.0
        } else {
            daily_hours
        }
    }
}

/// A day count as `f64`. Counts here span at most one year; values outside
/// `i32` saturate (an `i32` converts to `f64` exactly).
pub(crate) fn days_as_f64(days: i64) -> f64 {
    f64::from(i32::try_from(days).unwrap_or(if days < 0 { i32::MIN } else { i32::MAX }))
}

/// Easter Sunday for the given year (Anonymous Gregorian algorithm / Computus).
#[expect(
    clippy::many_single_char_names,
    reason = "names follow the published Anonymous Gregorian algorithm"
)]
fn easter_sunday(year: i32) -> Option<Date> {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = ((h + l - 7 * m + 114) % 31) + 1;
    u32::try_from(month)
        .ok()
        .zip(u32::try_from(day).ok())
        .and_then(|(month, day)| Date::new(year, month, day))
}

/// Generate Swiss cantonal public holidays for the given year.
///
/// Based on a typical central-Swiss canton (Luzern-style) plus common
/// company-observed days (Ostermontag, Pfingstmontag, Heiligabend,
/// Stephanstag, Silvester).
pub fn swiss_public_holidays(year: i32) -> Vec<PublicHoliday> {
    // A year outside the supported date range has no holidays.
    let Some(easter) = easter_sunday(year) else {
        return Vec::new();
    };
    let fixed = |m, day| Date::new(year, m, day);
    let after_easter = |days| easter.add_days(days);
    let table = [
        (fixed(1, 1), "Neujahr", false),
        (after_easter(-2), "Karfreitag", false),
        (after_easter(1), "Ostermontag", false),
        (fixed(5, 1), "Tag der Arbeit", true),
        (after_easter(39), "Auffahrt", false),
        (after_easter(50), "Pfingstmontag", false),
        (after_easter(60), "Fronleichnam", false),
        (fixed(8, 1), "Bundesfeiertag", false),
        (fixed(8, 15), "Mariä Himmelfahrt", false),
        (fixed(11, 1), "Allerheiligen", false),
        (fixed(12, 24), "Heiligabend", true),
        (fixed(12, 25), "Weihnachtstag", false),
        (fixed(12, 26), "Stephanstag", false),
        (fixed(12, 31), "Silvester", true),
    ];
    table
        .into_iter()
        .filter_map(|(date, name, half_day)| {
            Some(PublicHoliday {
                date: date?,
                name: name.into(),
                half_day,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Vacation entitlement
// ---------------------------------------------------------------------------

/// Effective vacation-day entitlement for `year`.
///
/// Base days per year, prorated by `first_work_day` when employment started
/// mid-year, plus `unreduced_days`: those carried over from the previous year and those given
/// once. The pensum does not matter: part-time gives the same number of days, each with fewer
/// hours.
pub(crate) fn effective_holiday_days(
    total_holiday_days_per_year: u32,
    first_work_day: Option<Date>,
    unreduced_days: f64,
    year: i32,
) -> f64 {
    // years entirely before employment started contribute zero entitlement.
    if let Some(fwd) = first_work_day
        && year < fwd.year()
    {
        return 0.0;
    }
    let base = if let Some(fwd) = first_work_day
        && fwd.year() == year
        && let Some((year_start, year_end)) = crate::time::Date::year_bounds(year)
    {
        let days_in_year = year_start.days_until(year_end) + 1;
        let days_worked = (fwd.days_until(year_end) + 1).min(days_in_year).max(0);
        f64::from(total_holiday_days_per_year) * days_as_f64(days_worked)
            / days_as_f64(days_in_year)
    } else {
        f64::from(total_holiday_days_per_year)
    };
    base + unreduced_days
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::pensum::{Pensum, PensumChange, Percentage};

    /// 41 hours a week, 100 % and from `date` on 80 %.
    fn reduced_from(date: Date) -> WorkHours {
        let percentage = Percentage::new(0.8).unwrap();
        WorkHours {
            weekly: 41.0,
            pensum: Pensum {
                initial: Percentage::FULL,
                changes: BTreeMap::from([(date, PensumChange { percentage })]),
            },
        }
    }

    #[test]
    fn carried_days_stay_the_same_whenever_the_pensum_changes() {
        let typed = Carried {
            vacation_days: 10.0,
            overtime_hours: 12.0,
        };
        // In the year before, on the day the days are carried over, and after it.
        for (change, stored) in [
            (Date::new(2026, 7, 1), 65.6),
            (Date::new(2027, 1, 1), 65.6),
            (Date::new(2027, 1, 2), 82.0),
        ] {
            let hours = reduced_from(change.unwrap());
            let entry = YearCarryover::typed(2027, typed, &hours);
            assert_eq!(entry.overtime_hours, 12.0);
            assert!((entry.holiday_hours - stored).abs() < 1e-9, "{entry:?}");
            let days = entry.vacation_days(2027, &hours);
            assert!((days - 10.0).abs() < 1e-9, "{change:?}: {days}");
        }
    }

    #[test]
    fn the_first_year_counts_from_the_first_day_and_what_is_carried_in_full() {
        let day = |y, m, d| Date::new(y, m, d);
        // From 15 November to 31 December are 47 days, from 1 July 184.
        for (first, carried, year, expected) in [
            (None, 3.5, 2026, 28.5),
            (day(2025, 11, 15), 0.0, 2025, 25.0 * 47.0 / 365.0),
            (day(2025, 7, 1), 2.0, 2025, 25.0 * 184.0 / 365.0 + 2.0),
            (day(2025, 11, 15), 0.0, 2026, 25.0),
            (day(2026, 1, 1), 0.0, 2026, 25.0),
            (day(2025, 11, 15), 0.0, 2024, 0.0),
        ] {
            let days = effective_holiday_days(25, first, carried, year);
            assert!((days - expected).abs() < 1e-9, "{first:?} {year}: {days}");
        }
    }

    #[test]
    fn days_as_f64_is_exact_in_range_and_saturates_outside() {
        assert!(days_as_f64(0).abs() < f64::EPSILON);
        assert!((days_as_f64(366) - 366.0).abs() < f64::EPSILON);
        assert!((days_as_f64(-5) + 5.0).abs() < f64::EPSILON);
        assert!((days_as_f64(i64::MAX) - f64::from(i32::MAX)).abs() < f64::EPSILON);
        assert!((days_as_f64(i64::MIN) - f64::from(i32::MIN)).abs() < f64::EPSILON);
    }

    #[test]
    fn test_public_holiday_credit_full_day() {
        let h = PublicHoliday {
            date: Date::new(2026, 1, 1).unwrap(),
            name: "Neujahr".into(),
            half_day: false,
        };
        assert_eq!(h.credit_hours(8.2), 8.2);
        assert_eq!(h.credit_hours(6.56), 6.56);
    }

    #[test]
    fn test_public_holiday_credit_half_day() {
        let h = PublicHoliday {
            date: Date::new(2026, 5, 1).unwrap(),
            name: "Tag der Arbeit".into(),
            half_day: true,
        };
        assert_eq!(h.credit_hours(8.2), 4.1);
        assert_eq!(h.credit_hours(6.56), 3.28);
    }

    #[test]
    fn test_swiss_public_holidays_2026() {
        let holidays = swiss_public_holidays(2026);
        assert_eq!(holidays.len(), 14);

        let by_name = |n: &str| holidays.iter().find(|h| h.name == n).unwrap();

        assert_eq!(by_name("Neujahr").date, Date::new(2026, 1, 1).unwrap());
        assert_eq!(by_name("Karfreitag").date, Date::new(2026, 4, 3).unwrap());
        assert_eq!(by_name("Ostermontag").date, Date::new(2026, 4, 6).unwrap());
        assert_eq!(
            by_name("Tag der Arbeit").date,
            Date::new(2026, 5, 1).unwrap()
        );
        assert!(by_name("Tag der Arbeit").half_day);
        assert_eq!(by_name("Auffahrt").date, Date::new(2026, 5, 14).unwrap());
        assert_eq!(
            by_name("Pfingstmontag").date,
            Date::new(2026, 5, 25).unwrap()
        );
        assert_eq!(by_name("Fronleichnam").date, Date::new(2026, 6, 4).unwrap());
        assert_eq!(
            by_name("Bundesfeiertag").date,
            Date::new(2026, 8, 1).unwrap()
        );
        assert_eq!(
            by_name("Mariä Himmelfahrt").date,
            Date::new(2026, 8, 15).unwrap()
        );
        assert_eq!(
            by_name("Allerheiligen").date,
            Date::new(2026, 11, 1).unwrap()
        );
        assert_eq!(
            by_name("Heiligabend").date,
            Date::new(2026, 12, 24).unwrap()
        );
        assert!(by_name("Heiligabend").half_day);
        assert_eq!(
            by_name("Weihnachtstag").date,
            Date::new(2026, 12, 25).unwrap()
        );
        assert_eq!(
            by_name("Stephanstag").date,
            Date::new(2026, 12, 26).unwrap()
        );
        assert_eq!(by_name("Silvester").date, Date::new(2026, 12, 31).unwrap());
        assert!(by_name("Silvester").half_day);
    }

    #[test]
    fn test_swiss_public_holidays_2025_matches_company_calendar() {
        // Validated against official Feiertagskalender 2025 PDF.
        let holidays = swiss_public_holidays(2025);
        let by_name = |n: &str| holidays.iter().find(|h| h.name == n).unwrap();

        assert_eq!(by_name("Neujahr").date, Date::new(2025, 1, 1).unwrap());
        assert_eq!(by_name("Karfreitag").date, Date::new(2025, 4, 18).unwrap());
        assert_eq!(by_name("Ostermontag").date, Date::new(2025, 4, 21).unwrap());
        assert_eq!(
            by_name("Tag der Arbeit").date,
            Date::new(2025, 5, 1).unwrap()
        );
        assert_eq!(by_name("Auffahrt").date, Date::new(2025, 5, 29).unwrap());
        assert_eq!(
            by_name("Pfingstmontag").date,
            Date::new(2025, 6, 9).unwrap()
        );
        assert_eq!(
            by_name("Fronleichnam").date,
            Date::new(2025, 6, 19).unwrap()
        );
        assert_eq!(
            by_name("Bundesfeiertag").date,
            Date::new(2025, 8, 1).unwrap()
        );
        assert_eq!(
            by_name("Mariä Himmelfahrt").date,
            Date::new(2025, 8, 15).unwrap()
        );
        assert_eq!(
            by_name("Allerheiligen").date,
            Date::new(2025, 11, 1).unwrap()
        );
        assert_eq!(
            by_name("Heiligabend").date,
            Date::new(2025, 12, 24).unwrap()
        );
        assert_eq!(
            by_name("Weihnachtstag").date,
            Date::new(2025, 12, 25).unwrap()
        );
        assert_eq!(
            by_name("Stephanstag").date,
            Date::new(2025, 12, 26).unwrap()
        );
        assert_eq!(by_name("Silvester").date, Date::new(2025, 12, 31).unwrap());
    }

    #[test]
    fn test_swiss_public_holidays_2027() {
        // Easter 2027 is March 28 — an early Easter, good edge-case coverage.
        let holidays = swiss_public_holidays(2027);
        assert_eq!(holidays.len(), 14);

        let by_name = |n: &str| holidays.iter().find(|h| h.name == n).unwrap();

        assert_eq!(by_name("Neujahr").date, Date::new(2027, 1, 1).unwrap());
        assert_eq!(by_name("Karfreitag").date, Date::new(2027, 3, 26).unwrap());
        assert_eq!(by_name("Ostermontag").date, Date::new(2027, 3, 29).unwrap());
        assert_eq!(
            by_name("Tag der Arbeit").date,
            Date::new(2027, 5, 1).unwrap()
        );
        assert!(by_name("Tag der Arbeit").half_day);
        assert_eq!(by_name("Auffahrt").date, Date::new(2027, 5, 6).unwrap());
        assert_eq!(
            by_name("Pfingstmontag").date,
            Date::new(2027, 5, 17).unwrap()
        );
        assert_eq!(
            by_name("Fronleichnam").date,
            Date::new(2027, 5, 27).unwrap()
        );
        assert_eq!(
            by_name("Bundesfeiertag").date,
            Date::new(2027, 8, 1).unwrap()
        );
        assert_eq!(
            by_name("Mariä Himmelfahrt").date,
            Date::new(2027, 8, 15).unwrap()
        );
        assert_eq!(
            by_name("Allerheiligen").date,
            Date::new(2027, 11, 1).unwrap()
        );
        assert_eq!(
            by_name("Heiligabend").date,
            Date::new(2027, 12, 24).unwrap()
        );
        assert!(by_name("Heiligabend").half_day);
        assert_eq!(
            by_name("Weihnachtstag").date,
            Date::new(2027, 12, 25).unwrap()
        );
        assert_eq!(
            by_name("Stephanstag").date,
            Date::new(2027, 12, 26).unwrap()
        );
        assert_eq!(by_name("Silvester").date, Date::new(2027, 12, 31).unwrap());
        assert!(by_name("Silvester").half_day);
    }

    #[test]
    fn test_easter_known_years() {
        // Dates verified against https://www.timeanddate.com/calendar/catholic-easter.html
        let known = [
            (2020, 4, 12),
            (2021, 4, 4),
            (2022, 4, 17),
            (2023, 4, 9),
            (2024, 3, 31),
            (2025, 4, 20),
            (2026, 4, 5),
            (2027, 3, 28),
            (2028, 4, 16),
            (2029, 4, 1),
            (2030, 4, 21),
            (2031, 4, 13),
            (2032, 3, 28),
            (2033, 4, 17),
            (2034, 4, 9),
            (2035, 3, 25),
        ];
        for (year, month, day) in known {
            assert_eq!(
                easter_sunday(year),
                Date::new(year, month, day),
                "Easter {year}",
            );
        }
    }

    /// Renders Easter and the holiday list for 1900-2200 in the fixture's format.
    fn render_swiss_holidays_1900_to_2200() -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for year in 1900..=2200 {
            let easter = easter_sunday(year).unwrap();
            writeln!(out, "easter {year} {easter}").unwrap();
            for h in swiss_public_holidays(year) {
                writeln!(out, "{year} {} {} {}", h.date, h.name, h.half_day).unwrap();
            }
        }
        out
    }

    #[test]
    fn swiss_holidays_unchanged_1900_to_2200() {
        // The fixture was captured from the implementation before the checked
        // date construction rewrite (commit 81ea66d).
        let expected = include_str!("../tests/fixtures/swiss_holidays_1900_2200.txt");
        assert!(
            render_swiss_holidays_1900_to_2200() == expected,
            "holiday output differs from tests/fixtures/swiss_holidays_1900_2200.txt"
        );
    }

    #[test]
    fn easter_sunday_none_outside_supported_range() {
        assert_eq!(easter_sunday(i32::MAX), None);
        assert_eq!(easter_sunday(i32::MIN), None);
        assert!(swiss_public_holidays(i32::MAX).is_empty());
        assert!(swiss_public_holidays(i32::MIN).is_empty());
        assert!(easter_sunday(1900).is_some());
        assert!(easter_sunday(2200).is_some());
    }

    #[test]
    fn test_swiss_public_holidays_structural_invariants() {
        // Run structural checks for every year 2020–2035.
        for year in 2020..=2035 {
            let holidays = swiss_public_holidays(year);
            let by_name = |n: &str| {
                holidays
                    .iter()
                    .find(|h| h.name == n)
                    .unwrap_or_else(|| panic!("{n} missing for {year}"))
            };

            // Always 14 holidays.
            assert_eq!(holidays.len(), 14, "wrong count for {year}");

            // All dates must fall within the correct year.
            for h in &holidays {
                assert_eq!(h.date.year(), year, "{} date year wrong for {year}", h.name);
            }

            // Fixed-date holidays are always the same calendar date.
            assert_eq!(by_name("Neujahr").date.month(), 1);
            assert_eq!(by_name("Neujahr").date.day(), 1);
            assert_eq!(by_name("Tag der Arbeit").date.month(), 5);
            assert_eq!(by_name("Tag der Arbeit").date.day(), 1);
            assert_eq!(by_name("Bundesfeiertag").date.month(), 8);
            assert_eq!(by_name("Bundesfeiertag").date.day(), 1);
            assert_eq!(by_name("Mariä Himmelfahrt").date.month(), 8);
            assert_eq!(by_name("Mariä Himmelfahrt").date.day(), 15);
            assert_eq!(by_name("Allerheiligen").date.month(), 11);
            assert_eq!(by_name("Allerheiligen").date.day(), 1);
            assert_eq!(by_name("Heiligabend").date.month(), 12);
            assert_eq!(by_name("Heiligabend").date.day(), 24);
            assert_eq!(by_name("Weihnachtstag").date.month(), 12);
            assert_eq!(by_name("Weihnachtstag").date.day(), 25);
            assert_eq!(by_name("Stephanstag").date.month(), 12);
            assert_eq!(by_name("Stephanstag").date.day(), 26);
            assert_eq!(by_name("Silvester").date.month(), 12);
            assert_eq!(by_name("Silvester").date.day(), 31);

            // Easter-derived holidays have the correct offset from Easter Sunday.
            let easter = easter_sunday(year).unwrap();
            assert_eq!(by_name("Karfreitag").date, easter.add_days(-2).unwrap());
            assert_eq!(by_name("Ostermontag").date, easter.add_days(1).unwrap());
            assert_eq!(by_name("Auffahrt").date, easter.add_days(39).unwrap());
            assert_eq!(by_name("Pfingstmontag").date, easter.add_days(50).unwrap());
            assert_eq!(by_name("Fronleichnam").date, easter.add_days(60).unwrap());

            // Half-day flags.
            assert!(
                by_name("Tag der Arbeit").half_day,
                "Tag der Arbeit should be half-day for {year}"
            );
            assert!(
                by_name("Heiligabend").half_day,
                "Heiligabend should be half-day for {year}"
            );
            assert!(
                by_name("Silvester").half_day,
                "Silvester should be half-day for {year}"
            );
            assert!(
                !by_name("Karfreitag").half_day,
                "Karfreitag should be full-day for {year}"
            );
            assert!(
                !by_name("Ostermontag").half_day,
                "Ostermontag should be full-day for {year}"
            );
            assert!(
                !by_name("Weihnachtstag").half_day,
                "Weihnachtstag should be full-day for {year}"
            );

            // Chronological ordering of Easter cluster.
            assert!(by_name("Karfreitag").date < by_name("Ostermontag").date);
            assert!(by_name("Ostermontag").date < by_name("Auffahrt").date);
            assert!(by_name("Auffahrt").date < by_name("Pfingstmontag").date);
            assert!(by_name("Pfingstmontag").date < by_name("Fronleichnam").date);
        }
    }
}
