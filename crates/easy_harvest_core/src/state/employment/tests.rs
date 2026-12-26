use super::*;
use crate::carryover::Origin;
use crate::pensum::Percentage;

/// Two people as in the file. A member without a start day has all that may be missing left out.
const FILE: &str = r#"{
    "own": {
        "first_work_day": "2024-03-01",
        "pensum": { "initial": 1.0, "changes": { "2026-07-01": { "percentage": 0.8 } } },
        "vacation_days_per_year": { "initial": 25, "changes": { "2026": { "days": 27 } } },
        "extra_vacation": {
            "next_id": 1,
            "years": { "2025": [{ "id": 0, "days": 5.0, "note": "Test Chamber 17" }] }
        },
        "figures": { "2025": { "origin": "typed", "vacation_days": 3.0, "overtime_hours": 12.5 } }
    },
    "members": { "4242": {
        "pensum": { "initial": 0.5, "changes": {} },
        "vacation_days_per_year": { "initial": 20, "changes": {} },
        "figures": {
            "2025": { "origin": "typed", "vacation_hours": 82.0, "overtime_hours": -4.0 },
            "2026": { "origin": "imported", "vacation_days": 10.0, "overtime_hours": 0.0 }
        }
    } }
}"#;

fn date(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

fn figure(origin: FigureOrigin, overtime_hours: f64) -> Figure {
    Figure {
        origin,
        vacation: CarriedVacation::Days(0.0),
        overtime_hours,
    }
}

/// A person with figures imported into 2023 to 2026.
fn chell(first_work_day: Option<Date>) -> Employment {
    let imported = |year| (year, figure(FigureOrigin::Imported, 35.0));
    Employment {
        first_work_day,
        pensum: Pensum::constant(Percentage::FULL),
        vacation_days_per_year: DaysPerYear {
            initial: 25,
            changes: BTreeMap::from([(2026, DaysChange { days: 27 })]),
        },
        extra_vacation: ExtraVacationDays::default(),
        figures: (2023..=2026).map(imported).collect(),
    }
}

/// [`chell`], who started on 1 January 2022.
fn since_2022() -> Employment {
    chell(Some(date(2022, 1, 1)))
}

fn type_figure(person: &mut Employment, year: i32) {
    let typed = figure(FigureOrigin::Typed, 12.5);
    person.figures.insert(year, typed);
}

fn years(person: &Employment) -> Vec<i32> {
    person.figures.keys().copied().collect()
}

#[test]
fn the_file_of_the_spec_reads_and_writes_the_same() {
    let read: Employments = serde_json::from_str(FILE).unwrap();
    let own = read.own.as_ref().unwrap();
    assert_eq!(own.first_work_day, Some(date(2024, 3, 1)));
    assert_eq!(own.pensum.at(date(2026, 7, 1)).share(), 0.8);
    let days = [2025, 2026].map(|year| own.vacation_days_per_year.of_year(year));
    assert_eq!(days, [25, 27]);
    assert_eq!(own.extra_vacation.total(2025), 5.0);
    let typed = Figure {
        origin: FigureOrigin::Typed,
        vacation: CarriedVacation::Days(3.0),
        overtime_hours: 12.5,
    };
    assert_eq!(own.figures, BTreeMap::from([(2025, typed)]));
    let member = &read.members[&4242];
    assert_eq!(member.first_work_day, None);
    let vacation = [2025, 2026].map(|year| member.figures[&year].vacation);
    let expected = [CarriedVacation::Hours(82.0), CarriedVacation::Days(10.0)];
    assert_eq!(vacation, expected);

    let text: serde_json::Value = serde_json::from_str(FILE).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), text);
}

#[test]
fn a_figure_has_days_or_hours() {
    let read = |vacation: &str| {
        let text = format!(r#"{{ "origin": "typed", {vacation} "overtime_hours": 1.0 }}"#);
        serde_json::from_str::<Figure>(&text)
    };
    let (days, hours) = (r#""vacation_days": 3.0,"#, r#""vacation_hours": 24.6,"#);
    assert_eq!(read(days).unwrap().vacation, CarriedVacation::Days(3.0));
    assert_eq!(read(hours).unwrap().vacation, CarriedVacation::Hours(24.6));
    for wrong in [String::new(), format!("{days} {hours}")] {
        let e = read(&wrong).unwrap_err().to_string();
        assert!(e.starts_with("a figure has either"), "{wrong:?}: {e}");
    }
}

#[test]
fn no_own_entry_leaves_no_key() {
    let text = serde_json::to_string(&Employments::default()).unwrap();
    assert_eq!(text, r#"{"members":{}}"#);
}

/// Without its key a save would also remove what another computer added there.
#[test]
fn an_empty_map_stays_in_the_file() {
    let mut person = since_2022();
    person.recalculate_all(2026);
    let file = serde_json::to_value(&person).unwrap();
    let empty = serde_json::json!({});
    for map in [
        "/figures",
        "/pensum/changes",
        "/vacation_days_per_year/changes",
    ] {
        assert_eq!(file.pointer(map), Some(&empty), "{map}");
    }
}

/// Each of these would otherwise count as a figure nobody entered.
#[test]
fn a_damaged_value_is_an_error_and_no_default() {
    serde_json::from_str::<Employments>(FILE).unwrap();
    let damaged = [
        (
            r#""pensum": { "initial": 1.0"#,
            r#""pensum": { "first": 1.0"#,
        ),
        (r#""initial": 25"#, r#""first": 25"#),
        (r#""initial": 25"#, r#""initial": -25"#),
        (r#""initial": 1.0"#, r#""initial": 1.2"#),
        (r#""vacation_days_per_year""#, r#""days_per_year""#),
        (r#""members""#, r#""people""#),
        (r#""figures""#, r#""numbers""#),
        (
            r#""changes": { "2026": { "days""#,
            r#""later": { "2026": { "days""#,
        ),
        ("2024-03-01", "2024-02-30"),
        (r#""2026": { "days": 27"#, r#""soon": { "days": 27"#),
        (r#"{ "days": 27 }"#, "27"),
        (r#""days": 27"#, r#""days": 27.5"#),
        (r#""origin": "imported", "#, ""),
        (r#""origin": "imported""#, r#""origin": "guessed""#),
        (r#", "overtime_hours": 12.5"#, ""),
        (r#""overtime_hours": 12.5"#, r#""overtime_hours": null"#),
        (r#""overtime_hours": 12.5"#, r#""overtime_hours": 1e999"#),
        (r#""vacation_days": 3.0"#, r#""vacation_days": 1e999"#),
        (r#""vacation_hours": 82.0"#, r#""vacation_hours": -1e999"#),
    ];
    for (right, wrong) in damaged {
        assert!(FILE.contains(right), "{right}");
        let text = FILE.replacen(right, wrong, 1);
        let read = serde_json::from_str::<Employments>(&text);
        assert!(read.is_err(), "{wrong}: {read:?}");
    }
}

#[test]
fn recalculate_all_removes_imported_figures_and_no_typed_one() {
    let mut person = since_2022();
    type_figure(&mut person, 2025);
    person.recalculate_all(2026);
    assert_eq!(years(&person), [2025]);
    assert_eq!(person.vacation_days_per_year, DaysPerYear::constant(27));
}

#[test]
fn recalculate_all_leaves_the_figure_of_the_first_year() {
    let mut person = since_2022();
    let first = figure(FigureOrigin::Imported, 35.0);
    person.figures.insert(2022, first);
    person.recalculate_all(2026);
    assert_eq!(years(&person), [2022]);

    let mut person = chell(Some(date(2024, 1, 1)));
    person.recalculate_all(2026);
    assert_eq!(years(&person), [2024], "2023 is before the first year");
}

#[test]
fn recalculate_all_changes_nothing_without_a_start_day() {
    let mut person = chell(None);
    person.recalculate_all(2026);
    assert_eq!(person, chell(None));
}

#[test]
fn a_start_day_in_mid_year_removes_the_figure_imported_into_it() {
    let carried = YearStart {
        vacation_days: 3.0,
        overtime_hours: 35.0,
        origin: Origin::Imported,
    };
    for (before, carried) in [(None, Some(carried)), (Some(date(2022, 1, 1)), None)] {
        let mut person = chell(before);
        person.enter_first_work_day(date(2024, 6, 1), carried);
        assert_eq!(person.first_work_day, Some(date(2024, 6, 1)));
        assert_eq!(years(&person), [2023, 2025, 2026]);
    }

    let mut person = since_2022();
    type_figure(&mut person, 2024);
    person.enter_first_work_day(date(2024, 6, 1), None);
    assert_eq!(years(&person), [2023, 2024, 2025, 2026]);
}

/// v1.13.0 counted what it had for that year, and saving the form changes nothing.
#[test]
fn the_same_start_day_again_removes_nothing() {
    let day = date(2023, 6, 1);
    let mut person = chell(Some(day));
    person.enter_first_work_day(day, None);
    assert_eq!(person, chell(Some(day)));
}

#[test]
fn a_first_1_january_keeps_what_was_carried_as_typed() {
    let day = date(2026, 1, 1);
    let carried = |vacation_days, overtime_hours| YearStart {
        vacation_days,
        overtime_hours,
        origin: Origin::Imported,
    };
    let entered = |mut person: Employment, carried| {
        person.enter_first_work_day(day, carried);
        assert_eq!(person.first_work_day, Some(day));
        assert_eq!(years(&person)[..3], [2023, 2024, 2025]);
        person.figures.remove(&2026)
    };
    let kept = Figure {
        origin: FigureOrigin::Typed,
        vacation: CarriedVacation::Days(3.0),
        overtime_hours: 35.0,
    };
    let of_user = Some(carried(3.0, 35.0));
    assert_eq!(entered(chell(None), of_user), Some(kept));
    assert_eq!(entered(chell(None), None), None, "of somebody else");
    assert_eq!(entered(chell(None), Some(carried(0.0, 0.0))), None);

    // Hours typed in an older version stay hours.
    let mut typed = chell(None);
    let hours = Figure {
        vacation: CarriedVacation::Hours(24.6),
        ..kept
    };
    typed.figures.insert(2026, hours);
    assert_eq!(entered(typed, of_user), Some(hours));

    let imported = since_2022().figures[&2026];
    assert_eq!(entered(since_2022(), None), Some(imported), "not the first");
    assert_eq!(entered(since_2022(), of_user), Some(imported));
}

#[test]
fn a_change_reaches_up_to_the_next_figure() {
    let mut person = since_2022();
    assert_eq!(person.imported_after(2023..=2023), Some(2024));
    assert_eq!(person.imported_after(2026..=2026), None);
    type_figure(&mut person, 2024);
    assert_eq!(person.imported_after(2023..=2023), None);
    assert_eq!(person.imported_after(2024..=2024), Some(2025));

    let without_start_day = chell(None);
    assert_eq!(without_start_day.imported_after(2023..=2023), Some(2024));
}

/// It counts in the year of the typed figure too, and that year made the figure behind it.
#[test]
fn a_change_of_more_years_reaches_past_a_typed_figure() {
    let mut person = since_2022();
    type_figure(&mut person, 2023);
    type_figure(&mut person, 2024);
    assert_eq!(person.imported_after(2022..=2023), None);
    assert_eq!(person.imported_after(2022..=2024), Some(2025));
    assert_eq!(person.imported_after(i32::MIN..=i32::MAX), Some(2025));
    type_figure(&mut person, 2025);
    type_figure(&mut person, 2026);
    assert_eq!(person.imported_after(2022..=i32::MAX), None);
}

/// Figures before the first year count nowhere, so none of them is in the way.
#[test]
fn a_change_before_the_first_year_reaches_up_to_the_first_figure_after_it() {
    let mut person = chell(Some(date(2024, 6, 1)));
    type_figure(&mut person, 2023);
    assert_eq!(person.imported_after(2020..=2020), Some(2025));
    person.first_work_day = None;
    assert_eq!(person.imported_after(2020..=2020), None);
}

#[test]
fn another_number_counts_from_this_year_on() {
    let mut days = DaysPerYear::constant(25);
    days.enter(2026, 27, Some(2022));
    assert_eq!(
        [2025, 2026, 2027].map(|year| days.of_year(year)),
        [25, 27, 27]
    );
    let entered = days.clone();
    days.enter(2026, 27, Some(2022));
    assert_eq!(days, entered, "saved once more");
    days.enter(2026, 25, Some(2022));
    assert_eq!(days, DaysPerYear::constant(25), "taken back");

    let mut days = DaysPerYear::constant(30);
    days.enter(2026, 25, Some(2026));
    assert_eq!(days, DaysPerYear::constant(25), "the first year");
    let mut days = DaysPerYear::constant(30);
    days.enter(2026, 25, Some(2027));
    assert_eq!(days, DaysPerYear::constant(25), "before the first year");
    let mut days = DaysPerYear::constant(30);
    days.enter(2026, 25, None);
    assert_eq!([2025, 2026].map(|year| days.of_year(year)), [30, 25]);
}
