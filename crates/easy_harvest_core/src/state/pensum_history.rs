use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::carryover::YearStart;
use crate::pensum::{Pensum, Percentage};
use crate::state::employment::DaysPerYear;
use crate::state::extra_vacation::ExtraVacationDays;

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

/// One person's pensum and what goes with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersonPensum {
    #[serde(flatten)]
    pub pensum: Pensum,
    /// The percentage this app last wrote into the old field `work_percentage`.
    pub mirrored: Percentage,
    /// The figures taken over from the old files, by the year that starts with them.
    #[serde(default)]
    pub carryover: BTreeMap<i32, ComputedCarryover>,
    /// Days given once; left out of the file until the first entry.
    #[serde(default, skip_serializing_if = "ExtraVacationDays::is_unused")]
    pub extra_vacation: ExtraVacationDays,
    /// The vacation days the user typed for the start of a year. Their carryover itself is in
    /// the old field, which holds hours. The days count while it still has those written with them,
    /// whatever the pensum is now: other hours were typed in an older version, or have not arrived
    /// here yet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub typed_vacation: BTreeMap<i32, TypedVacation>,
    /// `None` until it is noted: then the number in the settings counts for every year.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vacation_days_per_year: Option<DaysPerYear>,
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

/// What a year starts with, as a file of the history has it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputedCarryover {
    pub vacation_days: f64,
    pub overtime_hours: f64,
    /// Taken over from the old files. Any other one was calculated by a test version and counts
    /// for nothing.
    #[serde(default)]
    pub adopted: bool,
}

/// What a year starts with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Carried {
    pub vacation_days: f64,
    pub overtime_hours: f64,
}

impl From<YearStart> for Carried {
    fn from(start: YearStart) -> Self {
        Self {
            vacation_days: start.vacation_days,
            overtime_hours: start.overtime_hours,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
