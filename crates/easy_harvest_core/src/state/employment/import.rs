//! The fields of versions before 1.14, in both directions: the facts of a person are made from them
//! once, and a new member or a new folder gets them once, because v1.13.0 takes a file without them
//! for a damaged one. Nothing else reads or writes them.

use std::collections::BTreeMap;

use super::{CarriedVacation, DaysPerYear, Employment, Figure, FigureOrigin, PLAUSIBLE_YEARS};
use crate::carryover::Carried;
use crate::holidays::YearCarryover;
use crate::pensum::{Pensum, Percentage, WorkHours};
use crate::state::extra_vacation::ExtraVacationDays;
use crate::state::overtime_adjustments::OvertimeAdjustmentStore;
use crate::state::settings::Settings;
use crate::state::team::TeamMember;
use crate::time::Date;

/// What the files of older versions say about one person.
#[derive(Debug, Clone, Copy)]
pub struct OldPerson<'a> {
    first_work_day: Option<Date>,
    work_percentage: f64,
    vacation_days_per_year: u32,
    carryover: &'a BTreeMap<i32, YearCarryover>,
    /// The full-time week.
    weekly_hours: f64,
}

impl<'a> OldPerson<'a> {
    pub fn user(settings: &'a Settings) -> Self {
        Self {
            first_work_day: settings.old_first_work_day,
            work_percentage: settings.old_work_percentage,
            vacation_days_per_year: settings.old_vacation_days_per_year,
            carryover: &settings.old_carryover,
            weekly_hours: settings.total_weekly_hours,
        }
    }

    /// `weekly_hours` is the full-time week, which only the settings have.
    pub fn member(member: &'a TeamMember, weekly_hours: f64) -> Self {
        Self {
            first_work_day: member.old_first_work_day,
            work_percentage: member.old_work_percentage,
            vacation_days_per_year: member.old_vacation_days_per_year,
            carryover: &member.old_carryover,
            weekly_hours,
        }
    }
}

impl Employment {
    /// The facts of a person of whom only the fields of older versions are known.
    ///
    /// A first work day outside [`PLAUSIBLE_YEARS`] is a typing error of an older version and
    /// counts as unknown. A calculated zero is left out when a first work day is known: v1.13.0
    /// wrote one for the first year and after a failed request, and a right one is calculated as
    /// zero again.
    pub fn imported(old: &OldPerson<'_>) -> Self {
        let percentage = Percentage::new(old.work_percentage).unwrap_or(Percentage::FULL);
        let hours = WorkHours {
            weekly: old.weekly_hours,
            pensum: Pensum::constant(percentage),
        };
        let first_work_day = old.first_work_day;
        let first_work_day = first_work_day.filter(|day| PLAUSIBLE_YEARS.contains(&day.year()));
        let figures = old.carryover.iter();
        let figures = figures.map(|(&year, entry)| (year, figure(year, entry, &hours)));
        let is_kept = |figure: &Figure| first_work_day.is_none() || !is_calculated_zero(figure);
        Self {
            first_work_day,
            figures: figures.filter(|(_, figure)| is_kept(figure)).collect(),
            pensum: hours.pensum.clone(),
            vacation_days_per_year: DaysPerYear::constant(old.vacation_days_per_year),
            extra_vacation: ExtraVacationDays::default(),
        }
    }
}

impl Settings {
    /// Writes what is `known` of the user on the day `today` into the fields of older versions, for
    /// a folder without settings.
    pub fn fill_old_fields(&mut self, known: &Employment, today: Date) {
        self.old_first_work_day = known.first_work_day;
        self.old_work_percentage = known.pensum.at(today).share();
        self.old_vacation_days_per_year = known.vacation_days_per_year.of_year(today.year());
        self.old_carryover = known.old_carryover(self.total_weekly_hours);
    }
}

impl TeamMember {
    /// Somebody who joins the team on the day `today`, with the full-time week of the settings.
    pub fn new(
        (harvest_user_id, display_name): (i64, String),
        holiday_task_ids: Vec<i64>,
        known: &Employment,
        (today, weekly_hours): (Date, f64),
    ) -> Self {
        Self {
            harvest_user_id,
            display_name,
            old_work_percentage: known.pensum.at(today).share(),
            old_vacation_days_per_year: known.vacation_days_per_year.of_year(today.year()),
            holiday_task_ids,
            old_first_work_day: known.first_work_day,
            old_carryover: known.old_carryover(weekly_hours),
            overtime_adjustments: OvertimeAdjustmentStore::default(),
        }
    }
}

impl Employment {
    /// The figures as older versions have them: vacation in the hours of 1 January.
    fn old_carryover(&self, weekly: f64) -> BTreeMap<i32, YearCarryover> {
        let hours = WorkHours {
            weekly,
            pensum: self.pensum.clone(),
        };
        let entry = |(&year, figure): (&i32, &Figure)| {
            let carried = Carried {
                vacation_days: match figure.vacation {
                    CarriedVacation::Days(days) => days,
                    CarriedVacation::Hours(_) => 0.0,
                },
                overtime_hours: figure.overtime_hours,
            };
            let mut entry = YearCarryover::typed(year, carried, &hours);
            if let CarriedVacation::Hours(hours) = figure.vacation {
                entry.holiday_hours = hours;
            }
            entry.is_user_defined = figure.origin == FigureOrigin::Typed;
            (year, entry)
        };
        self.figures.iter().map(entry).collect()
    }
}

/// What the old `entry` carries into `year`. The oldest entries have days and no hours.
fn figure(year: i32, entry: &YearCarryover, hours: &WorkHours) -> Figure {
    let days = CarriedVacation::Days(entry.vacation_days(year, hours));
    let (origin, vacation) = if !entry.is_user_defined {
        (FigureOrigin::Imported, days)
    } else if entry.holiday_hours == 0.0 {
        (FigureOrigin::Typed, days)
    } else {
        let hours = CarriedVacation::Hours(entry.holiday_hours);
        (FigureOrigin::Typed, hours)
    };
    Figure {
        origin,
        vacation,
        overtime_hours: entry.overtime_hours,
    }
}

fn is_calculated_zero(figure: &Figure) -> bool {
    figure.origin == FigureOrigin::Imported
        && figure.vacation == CarriedVacation::Days(0.0)
        && figure.overtime_hours == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 41 hours a week at 80 %: 6.56 h a day.
    fn chell(first_work_day: Option<Date>, carryover: &[(i32, YearCarryover)]) -> Settings {
        Settings {
            total_weekly_hours: 41.0,
            old_work_percentage: 0.8,
            old_vacation_days_per_year: 27,
            old_first_work_day: first_work_day,
            old_carryover: carryover.iter().cloned().collect(),
            ..Settings::default()
        }
    }

    fn entry(holiday_hours: f64, overtime_hours: f64, is_user_defined: bool) -> YearCarryover {
        YearCarryover {
            holiday_hours,
            legacy_holiday_days: 0.0,
            overtime_hours,
            is_user_defined,
        }
    }

    fn march_2024() -> Option<Date> {
        Date::new(2024, 3, 1)
    }

    fn years(person: &Employment) -> Vec<i32> {
        person.figures.keys().copied().collect()
    }

    fn assert_days(vacation: CarriedVacation, expected: f64) {
        let CarriedVacation::Days(days) = vacation else {
            panic!("{vacation:?}");
        };
        assert!((days - expected).abs() < 1e-9, "{days} != {expected}");
    }

    #[test]
    fn computed_entries_become_days_and_typed_ones_keep_their_hours() {
        let carryover = [
            (2025, entry(65.6, 12.5, false)),
            (2026, entry(82.0, -4.0, true)),
        ];
        let settings = chell(march_2024(), &carryover);
        let person = Employment::imported(&OldPerson::user(&settings));

        assert_eq!(years(&person), [2025, 2026]);
        let computed = person.figures[&2025];
        assert_eq!(computed.origin, FigureOrigin::Imported);
        assert_days(computed.vacation, 10.0);
        assert_eq!(computed.overtime_hours, 12.5);
        let typed = Figure {
            origin: FigureOrigin::Typed,
            vacation: CarriedVacation::Hours(82.0),
            overtime_hours: -4.0,
        };
        assert_eq!(person.figures[&2026], typed);
    }

    #[test]
    fn start_day_pensum_and_vacation_days_stay_as_they_are() {
        let settings = chell(march_2024(), &[]);
        let expected = Employment {
            first_work_day: march_2024(),
            pensum: Pensum::constant(Percentage::new(0.8).unwrap()),
            vacation_days_per_year: DaysPerYear::constant(27),
            extra_vacation: ExtraVacationDays::default(),
            figures: BTreeMap::new(),
        };
        assert_eq!(Employment::imported(&OldPerson::user(&settings)), expected);
    }

    #[test]
    fn a_member_counts_with_the_full_time_week_of_the_settings() {
        let wheatley: TeamMember = serde_json::from_value(serde_json::json!({
            "harvest_user_id": 9, "display_name": "Wheatley", "work_percentage": 0.5,
            "total_holiday_days_per_year": 20, "first_work_day": "2024-03-01",
            "carryover": { "2025": { "holiday_hours": 12.0, "overtime_hours": 1.0 } }
        }))
        .unwrap();
        let person = Employment::imported(&OldPerson::member(&wheatley, 40.0));
        assert_eq!(person.first_work_day, march_2024());
        assert_eq!(person.pensum.initial.share(), 0.5);
        assert_eq!(person.vacation_days_per_year, DaysPerYear::constant(20));
        assert_days(person.figures[&2025].vacation, 3.0);
    }

    /// The oldest files have days in place of hours, whoever entered them.
    #[test]
    fn an_entry_in_days_keeps_its_days() {
        let old = |is_user_defined| YearCarryover {
            legacy_holiday_days: 2.5,
            ..entry(0.0, 0.0, is_user_defined)
        };
        let settings = chell(march_2024(), &[(2025, old(false)), (2026, old(true))]);
        let person = Employment::imported(&OldPerson::user(&settings));
        let days =
            [2025, 2026].map(|year| (person.figures[&year].origin, person.figures[&year].vacation));
        let expected = [FigureOrigin::Imported, FigureOrigin::Typed]
            .map(|origin| (origin, CarriedVacation::Days(2.5)));
        assert_eq!(days, expected);
    }

    #[test]
    fn zeros_are_left_out_when_a_start_day_is_known() {
        let carryover = [
            (2025, entry(0.0, 0.0, false)),
            (2026, entry(0.0, 0.0, true)),
            (2027, entry(0.0, 1.0, false)),
            (2028, entry(1.0, 0.0, false)),
        ];
        let settings = chell(march_2024(), &carryover);
        let person = Employment::imported(&OldPerson::user(&settings));
        assert_eq!(years(&person), [2026, 2027, 2028], "a typed zero counts");

        // Nothing would calculate them.
        let settings = chell(None, &carryover);
        let person = Employment::imported(&OldPerson::user(&settings));
        assert_eq!(years(&person), [2025, 2026, 2027, 2028]);
    }

    /// v1.13.0 puts one there.
    #[test]
    fn zeros_stay_out_of_the_first_year() {
        let settings = chell(march_2024(), &[(2024, entry(0.0, 0.0, false))]);
        let person = Employment::imported(&OldPerson::user(&settings));
        assert_eq!(years(&person), [0; 0]);

        // v1.13.0 counts anything else, so it stays.
        let settings = chell(march_2024(), &[(2024, entry(0.0, 5.0, false))]);
        let person = Employment::imported(&OldPerson::user(&settings));
        assert_eq!(years(&person), [2024]);
    }

    /// "01.02.25" was stored as a day of the year 25. Without a start day nothing is calculated, so
    /// the zeros stay.
    #[test]
    fn a_start_day_in_an_impossible_year_is_unknown() {
        let zero = [(2025, entry(0.0, 0.0, false))];
        for (year, is_known) in [(25, false), (1949, false), (1950, true), (2101, false)] {
            let day = Date::new(year, 2, 1);
            let settings = chell(day, &zero);
            let person = Employment::imported(&OldPerson::user(&settings));
            assert_eq!(person.first_work_day, day.filter(|_| is_known), "{year}");
            assert_eq!(years(&person).is_empty(), is_known, "{year}");
        }
    }

    #[test]
    fn a_percentage_out_of_range_is_100() {
        for share in [0.0, -0.5, 1.2, f64::NAN] {
            let settings = Settings {
                old_work_percentage: share,
                ..chell(march_2024(), &[(2025, entry(82.0, 0.0, false))])
            };
            let person = Employment::imported(&OldPerson::user(&settings));
            assert_eq!(person.pensum, Pensum::constant(Percentage::FULL), "{share}");
            assert_days(person.figures[&2025].vacation, 10.0);
        }
    }

    /// 80 % from July on, days and hours that were typed, and a figure of an older version.
    fn everything() -> Employment {
        let figure = |origin, vacation| Figure {
            origin,
            vacation,
            overtime_hours: -4.5,
        };
        let mut known = Employment::imported(&OldPerson::user(&chell(march_2024(), &[])));
        known.pensum.initial = Percentage::FULL;
        let percentage = Percentage::new(0.8).unwrap();
        let change = crate::pensum::PensumChange { percentage };
        let july = Date::new(2026, 7, 1).unwrap();
        known.pensum.changes.insert(july, change);
        known.vacation_days_per_year.enter(2026, 25, Some(2024));
        known.figures = BTreeMap::from([
            (
                2024,
                figure(FigureOrigin::Typed, CarriedVacation::Days(3.0)),
            ),
            (
                2025,
                figure(FigureOrigin::Typed, CarriedVacation::Hours(16.4)),
            ),
            (
                2026,
                figure(FigureOrigin::Imported, CarriedVacation::Days(2.0)),
            ),
        ]);
        known
    }

    #[test]
    fn an_older_version_gets_the_values_of_the_day() {
        let mut settings = Settings::default();
        let day = |month| Date::new(2026, month, 10).unwrap();
        settings.fill_old_fields(&everything(), day(9));
        assert_eq!(settings.old_first_work_day, march_2024());
        assert_eq!(settings.old_work_percentage, 0.8);
        assert_eq!(settings.old_vacation_days_per_year, 25);
        let expected = [
            (2024, entry(24.6, -4.5, true)),
            (2025, entry(16.4, -4.5, true)),
            (2026, entry(16.4, -4.5, false)),
        ];
        for (year, expected) in expected {
            let written = &settings.old_carryover[&year];
            let is_same = (written.holiday_hours - expected.holiday_hours).abs() < 1e-9;
            assert!(is_same, "{written:?}");
            assert_eq!(written.overtime_hours, expected.overtime_hours);
            assert_eq!(written.is_user_defined, expected.is_user_defined);
        }

        let chell = (17, "Chell".to_owned());
        let member = TeamMember::new(chell, vec![9001], &everything(), (day(3), 41.0));
        assert_eq!(member.old_work_percentage, 1.0);
        assert_eq!(member.old_vacation_days_per_year, 25);
        assert_eq!(member.old_first_work_day, march_2024());
        assert_eq!(member.old_carryover.len(), 3);
    }

    /// Somebody new whose settings are saved and whose facts are not: the next start takes them over.
    #[test]
    fn what_a_new_folder_gets_is_the_same_person_again() {
        let mut known = Employment::imported(&OldPerson::user(&chell(march_2024(), &[])));
        let brought = Figure {
            origin: FigureOrigin::Typed,
            vacation: CarriedVacation::Days(3.0),
            overtime_hours: 12.5,
        };
        known.figures.insert(2024, brought);
        let mut settings = Settings::default();
        settings.fill_old_fields(&known, Date::new(2026, 9, 10).unwrap());
        let again = Employment::imported(&OldPerson::user(&settings));
        let CarriedVacation::Hours(hours) = again.figures[&2024].vacation else {
            panic!("{again:?}");
        };
        // 41 hours at 80 % are 6.56 h a day.
        assert!((hours - 19.68).abs() < 1e-9, "{hours}");
        known.figures.get_mut(&2024).unwrap().vacation = CarriedVacation::Hours(hours);
        assert_eq!(again, known);
    }
}
