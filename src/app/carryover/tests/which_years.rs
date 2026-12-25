//! Which past years a job calculates.

use super::*;
use crate::app::pensum::{JustRead, OtherFiles};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;

fn person(carryover: &[(i32, ComputedCarryover)], stale: Option<i32>) -> PersonPensum {
    let mut person = PersonPensum {
        pensum: Pensum::constant(Percentage::FULL),
        mirrored: Percentage::FULL,
        carryover: carryover.iter().cloned().collect(),
        extra_vacation: ExtraVacationDays::default(),
        typed_vacation: BTreeMap::new(),
    };
    stale_from(&mut person, stale);
    person
}

/// The years calculated in 2026, with typed carryovers into the years `typed`.
fn years(person: &PersonPensum, typed: &[i32], first_work_day: Option<Date>) -> Vec<i32> {
    let entry = |&year: &i32| {
        let typed = YearCarryover {
            is_user_defined: true,
            ..YearCarryover::default()
        };
        (year, typed)
    };
    let settings = Settings {
        first_work_day,
        carryover: typed.iter().map(entry).collect(),
        ..Settings::default()
    };
    let files = OtherFiles {
        settings: &settings,
        team: &TeamSettings::default(),
        adjustments: &OvertimeAdjustmentStore::default(),
        read: JustRead::NOTHING,
    };
    let inputs = Inputs::new(Person::Own, person, files).unwrap();
    inputs.years_to_compute(2026)
}

#[test]
fn every_past_year_since_the_first_work_day_is_calculated_once() {
    let start = Some(d(2023, 3, 1));
    assert_eq!(years(&person(&[], None), &[], start), [2023, 2024, 2025]);
    let known = [(2024, result(1.0, 1.0)), (2025, adopted(1.0, 1.0))];
    assert_eq!(years(&person(&known, None), &[], start), [2025]);
    let gap = [(2024, result(1.0, 1.0)), (2026, adopted(1.0, 1.0))];
    assert_eq!(years(&person(&gap, None), &[], start), [2024]);
    let later = Some(d(2026, 1, 1));
    assert!(years(&person(&[], None), &[], later).is_empty());
}

#[test]
fn last_year_is_taken_again_unless_it_was_taken_over() {
    for start in [None, Some(d(2024, 1, 1))] {
        let known = |last| person(&[(2025, result(1.0, 1.0)), (2026, last)], None);
        assert_eq!(years(&known(result(2.0, 2.0)), &[], start), [2025]);
        assert!(years(&known(adopted(2.0, 2.0)), &[], start).is_empty());
    }
}

#[test]
fn a_stale_result_makes_every_year_after_it_due() {
    let known = [2023, 2024, 2025, 2026].map(|year| (year, adopted(1.0, 1.0)));
    let start = Some(d(2022, 1, 1));
    for (stale, expected) in [
        (2022, vec![2022, 2023, 2024, 2025]),
        (2024, vec![2024, 2025]),
        (2025, vec![2025]),
        (2026, vec![]),
        (2027, vec![]),
    ] {
        let stale = person(&known, Some(stale));
        assert_eq!(years(&stale, &[], start), expected);
    }
}

#[test]
fn without_a_first_work_day_only_known_years_are_calculated_again() {
    let known = [(2024, adopted(1.0, 1.0)), (2026, adopted(1.0, 1.0))];
    assert_eq!(years(&person(&known, Some(2020)), &[], None), [2023, 2025]);
    assert_eq!(years(&person(&known, Some(2024)), &[], None), [2025]);
    assert!(years(&person(&known, None), &[], None).is_empty());
    assert!(years(&person(&[], Some(2020)), &[], None).is_empty());
}

#[test]
fn a_year_with_a_typed_result_is_left_out() {
    let known = [2024, 2025, 2026].map(|year| (year, result(1.0, 1.0)));
    let start = Some(d(2023, 1, 1));
    let stale = person(&known, Some(2023));
    assert_eq!(years(&stale, &[2025], start), [2023, 2025]);
    assert_eq!(years(&person(&[], None), &[2024, 2026], start), [2024]);
    assert!(years(&person(&known, None), &[2026], start).is_empty());
}
