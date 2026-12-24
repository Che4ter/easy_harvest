use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::holidays::YearCarryover;
use crate::pensum::{Pensum, Percentage, WorkHours};
use crate::state::extra_vacation::ExtraVacationDays;
use crate::time::Date;

/// Hours that differ by less are the same, written by another version.
const SAME_HOURS: f64 = 1e-9;

/// The pensum history of the user and of each team member.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PensumHistory {
    /// Left out of the file while there is none: a `null` in its place would let the first entry
    /// of one computer replace that of another as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<PersonPensum>,
    /// By Harvest user id.
    #[serde(default)]
    pub members: BTreeMap<i64, PersonPensum>,
}

/// One person's pensum and what was calculated from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersonPensum {
    #[serde(flatten)]
    pub pensum: Pensum,
    /// The percentage this app last wrote into the old field `work_percentage`.
    pub mirrored: Percentage,
    /// The computed carryover by the year it is carried into.
    #[serde(default)]
    pub carryover: BTreeMap<i32, ComputedCarryover>,
    /// The first year to calculate again after a change, `None` when nothing is pending.
    #[serde(default)]
    pub recalculate_from: Option<i32>,
    /// Days given once; left out of the file until the first entry.
    #[serde(default, skip_serializing_if = "ExtraVacationDays::is_unused")]
    pub extra_vacation: ExtraVacationDays,
    /// The vacation days the user typed for the start of a year. Their carryover itself is in
    /// the old field, which holds hours; see [`PersonPensum::vacation_days_into`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub typed_vacation: BTreeMap<i32, TypedVacation>,
}

impl PersonPensum {
    /// The vacation days that `entry` of the old carryover field carries into `year`: the typed
    /// ones while `entry` still holds the hours written with them, whatever the pensum is now.
    /// Other hours were typed in an older version, or have not arrived here yet, and count.
    pub fn vacation_days_into(&self, year: i32, entry: &YearCarryover, hours: &WorkHours) -> f64 {
        let typed = self.typed_vacation.get(&year).filter(|typed| {
            entry.is_user_defined && (typed.holiday_hours - entry.holiday_hours).abs() < SAME_HOURS
        });
        typed.map_or_else(
            || entry.vacation_days(year, hours),
            |typed| typed.vacation_days,
        )
    }
}

/// Vacation days typed for the start of a year.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TypedVacation {
    pub vacation_days: f64,
    /// The hours written into the old field with them.
    pub holiday_hours: f64,
    /// The overtime typed with them. An older version on another computer writes the settings it has
    /// in memory, maybe without the start day and the entry; then this is what is left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overtime_hours: Option<f64>,
}

/// The settings a carryover depends on besides the pensum.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ComputedFor {
    pub first_work_day: Option<Date>,
    /// The full-time week.
    pub weekly_hours: f64,
}

/// What a year starts with, calculated from the year before it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputedCarryover {
    pub vacation_days: f64,
    pub overtime_hours: f64,
    /// Taken over from the old files. Kept, also when it is of last year, until something it
    /// was calculated with changes (see [`CalculatedWith`]), a carryover
    /// before it is typed or deleted, or the user has all years calculated again.
    #[serde(default)]
    pub adopted: bool,
    /// The vacation days per year the year before was calculated with, or that were set when it was
    /// adopted, so that another number later does not change what a past year left. `None` when
    /// it was not noted: then the number in the settings counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vacation_days_per_year: Option<u32>,
    /// Known to be wrong although its note is right, or the note cannot tell: a booking came late, a
    /// figure before one that was taken over changed, or the user has all years calculated again.
    /// The calculation puts another result in its place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
    /// `None` when it was not noted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculated_with: Option<CalculatedWith>,
}

/// What the year before was calculated with.
///
/// When something else applies to that year now, the result is not right any more, however the
/// change came in. A calculation notes every part; those that are `None` in a result of an older
/// version are not known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalculatedWith {
    /// As [`Pensum::of_year`] gives it.
    pub pensum: Pensum,
    /// The extra vacation days.
    pub extra_days: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed_for: Option<ComputedFor>,
    /// The sum of the manual overtime adjustments, in hours. `None` while their file could not be
    /// read since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustments: Option<f64>,
    /// The tasks whose entries counted as vacation. `None` while the settings could not be read
    /// since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vacation_task_ids: Option<BTreeSet<i64>>,
    /// What the year itself started with. An older version did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<Carried>,
}

/// What a year starts with, typed or calculated.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Carried {
    pub vacation_days: f64,
    pub overtime_hours: f64,
}

impl From<&ComputedCarryover> for Carried {
    fn from(computed: &ComputedCarryover) -> Self {
        Self {
            vacation_days: computed.vacation_days,
            overtime_hours: computed.overtime_hours,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hours(share: f64) -> WorkHours {
        WorkHours {
            weekly: 42.0,
            pensum: Pensum::constant(Percentage::new(share).unwrap()),
        }
    }

    /// Someone who typed 3 days at 60 % of 42 hours, with the entry of the old field.
    fn three_days_typed() -> (PersonPensum, YearCarryover) {
        let three = Carried {
            vacation_days: 3.0,
            overtime_hours: 12.5,
        };
        let entry = YearCarryover::typed(2026, three, &hours(0.6));
        let typed = TypedVacation {
            vacation_days: 3.0,
            holiday_hours: entry.holiday_hours,
            overtime_hours: None,
        };
        let person = PersonPensum {
            pensum: Pensum::constant(Percentage::FULL),
            mirrored: Percentage::FULL,
            carryover: BTreeMap::new(),
            recalculate_from: None,
            extra_vacation: ExtraVacationDays::default(),
            typed_vacation: BTreeMap::from([(2026, typed)]),
        };
        (person, entry)
    }

    #[test]
    fn overtime_beside_the_typed_days_is_left_out_without_any() {
        let without = r#"{"vacation_days":3.0,"holiday_hours":15.12}"#;
        let with = r#"{"vacation_days":3.0,"holiday_hours":15.12,"overtime_hours":-4.5}"#;
        for (text, overtime) in [(without, None), (with, Some(-4.5))] {
            let typed: TypedVacation = serde_json::from_str(text).unwrap();
            assert_eq!(typed.overtime_hours, overtime);
            assert_eq!(serde_json::to_string(&typed).unwrap(), text);
        }
    }

    #[test]
    fn typed_days_count_while_the_old_field_holds_their_hours() {
        let (person, entry) = three_days_typed();
        assert!((entry.holiday_hours - 15.12).abs() < 1e-9, "{entry:?}");
        assert!(entry.is_user_defined);
        assert_eq!(entry.overtime_hours, 12.5);
        let days =
            |entry: &YearCarryover, year| person.vacation_days_into(year, entry, &hours(1.0));
        assert_eq!(days(&entry, 2026), 3.0);
        // An older version writes the number with fewer digits.
        let rounded = YearCarryover {
            holiday_hours: 15.12,
            ..entry
        };
        assert_eq!(days(&rounded, 2026), 3.0);

        let by_hours = 15.12 / 8.4;
        assert!((days(&entry, 2027) - by_hours).abs() < 1e-9, "another year");
        let computed = YearCarryover {
            is_user_defined: false,
            ..entry
        };
        assert!((days(&computed, 2026) - by_hours).abs() < 1e-9);
        let other = YearCarryover {
            holiday_hours: 25.2,
            ..entry
        };
        assert!(
            (days(&other, 2026) - 3.0).abs() < 1e-9,
            "25.2 h are 3 days of 8.4 h"
        );
        let other = YearCarryover {
            holiday_hours: 42.0,
            ..other
        };
        assert!((days(&other, 2026) - 5.0).abs() < 1e-9);
    }
}
