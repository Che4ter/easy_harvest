use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::pensum::{Pensum, Percentage};
use crate::state::extra_vacation::ExtraVacationDays;
use crate::time::Date;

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
    /// What the computed carryover was calculated with, `None` without any and in a file without
    /// this note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed_for: Option<ComputedFor>,
    /// Days given once; left out of the file until the first entry.
    #[serde(default, skip_serializing_if = "ExtraVacationDays::is_unused")]
    pub extra_vacation: ExtraVacationDays,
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
    /// was calculated with changes (see [`CalculatedWith`] and [`ComputedFor`]), a carryover
    /// before it is typed or deleted, or the user has all years calculated again.
    #[serde(default)]
    pub adopted: bool,
    /// The vacation days per year the year before was calculated with, or that were set when it was
    /// adopted, so that another number later does not change what a past year left. `None` when
    /// it was not noted: then the number in the settings counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vacation_days_per_year: Option<u32>,
    /// `None` when it was not noted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculated_with: Option<CalculatedWith>,
}

/// What the year before was calculated with. When something else applies to that year now, the
/// result is not right any more, however the change came in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalculatedWith {
    /// As [`Pensum::of_year`] gives it.
    pub pensum: Pensum,
    /// The extra vacation days.
    pub extra_days: f64,
    /// The sum of the manual overtime adjustments, in hours. `None` for a result of an older
    /// version while their file could not be read since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustments: Option<f64>,
    /// The tasks whose entries counted as vacation.
    pub vacation_task_ids: BTreeSet<i64>,
    /// What the year itself started with. `None` for a result of an older version.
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
