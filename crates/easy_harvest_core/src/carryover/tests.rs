use super::*;
use crate::models::TimeEntry;
use crate::pensum::{Pensum, PensumChange, Percentage};
use crate::state::employment::DaysPerYear;
use crate::state::extra_vacation::ExtraVacationDays;
use std::sync::atomic::{AtomicI64, Ordering};

const WORK: i64 = 1;
const VACATION: i64 = 7;

/// Days, hours and where they come from; `None` when a year is not loaded.
type Start = Option<Known>;
type Known = (f64, f64, Origin);

pub(super) fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

pub(super) fn entry(date: Date, hours: f64, task: i64) -> TimeEntry {
    // Harvest gives each entry an ID of its own.
    static NEXT_ID: AtomicI64 = AtomicI64::new(1);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    serde_json::from_value(serde_json::json!({
        "id": id, "spent_date": date.iso(), "hours": hours,
        "notes": null, "is_locked": false, "is_running": false, "is_billed": false,
        "project": { "id": 1, "name": "Test Chamber", "code": null },
        "task": { "id": task, "name": "Turret QA" },
        "client": { "id": 1, "name": "Aperture Science" },
        "user": { "id": 1, "name": null }
    }))
    .unwrap()
}

/// Full time with 25 days of vacation and no figures.
pub(super) fn since(first_work_day: Option<Date>) -> Employment {
    Employment {
        first_work_day,
        pensum: Pensum::constant(Percentage::FULL),
        vacation_days_per_year: DaysPerYear::constant(25),
        extra_vacation: ExtraVacationDays::default(),
        figures: BTreeMap::new(),
    }
}

pub(super) fn week_of<'a>(
    weekly_hours: f64,
    employment: &'a Employment,
    adjustments: &'a BTreeMap<i32, f64>,
) -> Facts<'a> {
    Facts {
        employment,
        weekly_hours,
        vacation_tasks: &[VACATION],
        adjustments,
    }
}

fn since_2023() -> Employment {
    since(Some(d(2023, 1, 1)))
}

fn share(share: f64) -> Percentage {
    Percentage::new(share).unwrap()
}

/// 100 % and from `date` on 80 %.
fn reduced_from(date: Date) -> Pensum {
    let percentage = share(0.8);
    Pensum {
        initial: Percentage::FULL,
        changes: BTreeMap::from([(date, PensumChange { percentage })]),
    }
}

fn figure(origin: FigureOrigin, vacation_days: f64, overtime_hours: f64) -> Figure {
    Figure {
        origin,
        vacation: CarriedVacation::Days(vacation_days),
        overtime_hours,
    }
}

/// Each year as `(year, overtime, days taken)` of a 40 h week: what is expected and the overtime,
/// with the vacation in it. All of it is booked on the last day of the year.
fn booked(person: &Employment, years: &[(i32, f64, f64)]) -> BTreeMap<i32, BookedHours> {
    let hours = WorkHours {
        weekly: 40.0,
        pensum: person.pensum.clone(),
    };
    let year = |&(year, overtime, days): &(i32, f64, f64)| {
        let (start, last) = Date::year_bounds(year).unwrap();
        let from = person.first_work_day.map_or(start, |day| day.max(start));
        let expected = hours.expected(from, last, &swiss_public_holidays(year));
        let vacation = days * hours.daily_hours(last);
        let entries = [
            entry(last, expected + overtime - vacation, WORK),
            entry(last, vacation, VACATION),
        ];
        (year, BookedHours::of(&entries))
    };
    years.iter().map(year).collect()
}

/// What `years` start with, at 40 hours a week, where the last one is this year.
fn starts(
    person: &Employment,
    booked: &BTreeMap<i32, BookedHours>,
    years: RangeInclusive<i32>,
) -> Vec<Start> {
    let adjustments = BTreeMap::new();
    let facts = week_of(40.0, person, &adjustments);
    let starts = year_starts(&facts, booked, *years.end());
    years.map(|year| shown(&starts, year)).collect()
}

fn shown(starts: &YearStarts, year: i32) -> Start {
    let start = starts.start_of(year)?;
    Some((start.vacation_days, start.overtime_hours, start.origin))
}

const ZERO: Start = Some((0.0, 0.0, Origin::Nothing));

fn calculated(days: f64, hours: f64) -> Known {
    (days, hours, Origin::Calculated)
}

#[track_caller]
fn assert_starts(actual: &[Start], expected: &[Start]) {
    let is_same = |a: &Start, b: &Start| match (a, b) {
        (Some(a), Some(b)) => (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9 && a.2 == b.2,
        (None, None) => true,
        (Some(_), None) | (None, Some(_)) => false,
    };
    let all = actual.len() == expected.len();
    let same = all && actual.iter().zip(expected).all(|(a, b)| is_same(a, b));
    assert!(same, "{actual:?}\nin place of {expected:?}");
}

#[test]
fn each_year_starts_with_what_is_left_of_the_one_before() {
    let chell = since_2023();
    let booked = booked(&chell, &[(2023, 10.0, 20.0), (2024, 5.0, 25.0)]);
    let expected = [
        ZERO,
        Some(calculated(5.0, 10.0)),
        Some(calculated(5.0, 15.0)),
    ];
    assert_starts(&starts(&chell, &booked, 2023..=2025), &expected);
}

#[test]
fn a_figure_takes_the_place_of_the_result() {
    let years = [(2023, 10.0, 20.0), (2024, 5.0, 25.0), (2025, 1.0, 20.0)];
    for (stored, origin) in [
        (FigureOrigin::Typed, Origin::Typed),
        (FigureOrigin::Imported, Origin::Imported),
    ] {
        let mut chell = since_2023();
        chell.figures.insert(2025, figure(stored, 3.0, 12.5));
        let expected = [
            ZERO,
            Some(calculated(5.0, 10.0)),
            Some((3.0, 12.5, origin)),
            Some(calculated(8.0, 13.5)),
        ];
        let booked = booked(&chell, &years);
        assert_starts(&starts(&chell, &booked, 2023..=2026), &expected);
    }
}

/// It is what was there before the app.
#[test]
fn a_figure_of_the_first_year_starts_the_chain() {
    let mut chell = since_2023();
    let typed = figure(FigureOrigin::Typed, 3.0, 12.5);
    chell.figures.insert(2023, typed);
    let booked = booked(&chell, &[(2023, 10.0, 20.0)]);
    let expected = [
        Some((3.0, 12.5, Origin::Typed)),
        Some(calculated(8.0, 22.5)),
    ];
    assert_starts(&starts(&chell, &booked, 2023..=2024), &expected);
}

#[test]
fn a_year_that_is_not_loaded_ends_the_chain_until_the_next_figure() {
    let mut chell = since_2023();
    let imported = figure(FigureOrigin::Imported, 2.0, -4.0);
    chell.figures.insert(2026, imported);
    // 2024 and 2027 are missing; 2025 and 2028 alone say nothing.
    let years = [2023, 2025, 2026, 2028].map(|year| (year, 10.0, 20.0));
    let mut years = booked(&chell, &years);
    let expected = [
        ZERO,
        Some(calculated(5.0, 10.0)),
        None,
        Some((2.0, -4.0, Origin::Imported)),
        Some(calculated(7.0, 6.0)),
        None,
        None,
    ];
    assert_starts(&starts(&chell, &years, 2023..=2029), &expected);

    // An empty year is one that is loaded.
    let empty = BookedHours::by_year(&[], 2024..=2024);
    years.extend(empty);
    let into_2025 = starts(&chell, &years, 2023..=2025)[2].unwrap();
    assert_eq!((into_2025.0, into_2025.2), (30.0, Origin::Calculated));
    assert!(into_2025.1 < -1900.0, "{into_2025:?}");
}

#[test]
fn without_a_start_day_only_figures_count() {
    let mut chell = since(None);
    let typed = figure(FigureOrigin::Typed, 0.0, 10.0);
    chell.figures.insert(2025, typed);
    let expected = [ZERO, Some((0.0, 10.0, Origin::Typed)), ZERO];
    let loaded = booked(&chell, &[(2024, 5.0, 0.0), (2025, -50.0, 0.0)]);
    for booked in [loaded, BTreeMap::new()] {
        assert_starts(&starts(&chell, &booked, 2024..=2026), &expected);
    }
    let adjustments = BTreeMap::new();
    assert_eq!(
        week_of(40.0, &chell, &adjustments).needed_years(2026),
        None,
        "nothing is loaded for it"
    );
}

#[test]
fn the_first_year_to_last_year_are_needed() {
    let adjustments = BTreeMap::new();
    let needed = |first| {
        let chell = since(Some(first));
        week_of(40.0, &chell, &adjustments).needed_years(2026)
    };
    assert_eq!(needed(d(2023, 8, 14)), Some(2023..=2025));
    for first in [d(2026, 3, 1), d(2027, 1, 1)] {
        assert!(needed(first).unwrap().is_empty(), "{first:?}");
    }
}

#[test]
fn years_before_the_first_and_after_this_one_start_with_0() {
    let mut chell = since_2023();
    let adjustments = BTreeMap::new();
    let years = booked(&chell, &[(2023, 10.0, 20.0), (2024, 5.0, 25.0)]);
    for booked in [years, BTreeMap::new()] {
        let starts = year_starts(&week_of(40.0, &chell, &adjustments), &booked, 2024);
        assert_starts(&[2022, 2025].map(|year| shown(&starts, year)), &[ZERO; 2]);
    }
    // Entered early.
    let typed = figure(FigureOrigin::Typed, 3.0, 12.5);
    chell.figures.insert(2025, typed);
    let starts = year_starts(&week_of(40.0, &chell, &adjustments), &BTreeMap::new(), 2024);
    let into = [2024, 2025, 2026].map(|year| shown(&starts, year));
    assert_starts(&into, &[None, Some((3.0, 12.5, Origin::Typed)), ZERO]);
}

/// It is shown for its own year only.
#[test]
fn a_figure_before_the_first_year_counts_nowhere() {
    let chell = since_2023();
    let years = [(2021, 1.0, 0.0), (2022, 1.0, 0.0), (2023, 10.0, 20.0)];
    let booked = booked(&chell, &years);
    let mut with_figure = chell.clone();
    let typed = figure(FigureOrigin::Typed, 3.0, 12.5);
    with_figure.figures.insert(2021, typed);
    let expected = [ZERO, ZERO, Some(calculated(5.0, 10.0))];
    for person in [&chell, &with_figure] {
        assert_starts(&starts(person, &booked, 2022..=2024), &expected);
    }
    let into_2021 = starts(&with_figure, &booked, 2021..=2024)[0];
    assert_starts(&[into_2021], &[Some((3.0, 12.5, Origin::Typed))]);
}

#[test]
fn hours_typed_in_v1_13_0_follow_the_pensum_of_1_january() {
    let mut chell = since_2023();
    let typed = Figure {
        vacation: CarriedVacation::Hours(82.0),
        ..figure(FigureOrigin::Typed, 0.0, 0.0)
    };
    chell.figures.insert(2024, typed);
    let adjustments = BTreeMap::new();
    for (pensum, days) in [
        (Pensum::constant(share(0.8)), 12.5),
        // Corrected later: the reduction began in summer.
        (reduced_from(d(2024, 7, 1)), 10.0),
    ] {
        chell.pensum = pensum;
        let starts = year_starts(&week_of(41.0, &chell, &adjustments), &BTreeMap::new(), 2024);
        assert_starts(&[shown(&starts, 2024)], &[Some((days, 0.0, Origin::Typed))]);
    }
}

#[test]
fn a_past_year_keeps_its_number_of_vacation_days() {
    let mut chell = since_2023();
    chell.vacation_days_per_year.enter(2026, 27, Some(2023));
    let typed = figure(FigureOrigin::Typed, 0.0, 0.0);
    chell.figures.insert(2025, typed);
    let booked = booked(&chell, &[(2025, 0.0, 21.0), (2026, 0.0, 21.0)]);
    let into = starts(&chell, &booked, 2025..=2027);
    let expected = [Some(calculated(4.0, 0.0)), Some(calculated(10.0, 0.0))];
    assert_starts(&into[1..], &expected);
}

/// 306 of 365 days.
#[test]
fn a_start_in_mid_year_gives_a_part_of_the_days() {
    let chell = since(Some(d(2023, 3, 1)));
    let years = booked(&chell, &[(2023, 10.0, 5.0)]);
    let into_2024 = starts(&chell, &years, 2023..=2024);
    let days = 25.0 * 306.0 / 365.0 - 5.0;
    assert_starts(&into_2024, &[ZERO, Some(calculated(days, 10.0))]);
}

/// The year ends with the 218 working days from March on, less 10.5 holidays, all of them missing.
#[test]
fn of_bookings_before_the_first_day_only_vacation_counts_as_days_taken() {
    let chell = since(Some(d(2023, 3, 1)));
    for (task, taken) in [(WORK, 0.0), (VACATION, 1.0)] {
        let early = BookedHours::of(&[entry(d(2023, 2, 28), 8.0, task)]);
        let years = BTreeMap::from([(2023, early)]);
        let days = 25.0 * 306.0 / 365.0 - taken;
        let expected = [ZERO, Some(calculated(days, -207.5 * 8.0))];
        assert_starts(&starts(&chell, &years, 2023..=2024), &expected);
    }
}

/// Owed days and missing hours are carried too.
#[test]
fn extra_days_and_adjustments_count_in_their_year() {
    let mut chell = since_2023();
    let extra = &mut chell.extra_vacation;
    extra.add(2023, 2.0, "Test Chamber 17".into());
    extra.add(2023, 1.0, "Cake".into());
    // Before the first year and this year.
    extra.add(2022, 50.0, "gift".into());
    extra.add(2025, 50.0, "gift".into());
    let adjustments = BTreeMap::from([(2022, 500.0), (2023, -12.0), (2025, 500.0)]);
    let years = booked(&chell, &[(2023, 10.0, 30.5), (2024, 0.0, 25.0)]);
    let facts = week_of(40.0, &chell, &adjustments);
    let starts = year_starts(&facts, &years, 2025);
    let into = [2023, 2024, 2025].map(|year| shown(&starts, year));
    let left = Some(calculated(-2.5, -2.0));
    assert_starts(&into, &[ZERO, left, left]);

    let this_year = facts.year(2025, starts.start_of(2025).unwrap());
    assert_eq!((this_year.extra_days, this_year.adjustments), (50.0, 500.0));
    assert!((this_year.entitlement - 72.5).abs() < 1e-9, "{this_year:?}");
}

/// On its own page a correction counts and an extra day does not; the first year has neither.
#[test]
fn a_year_before_the_first_one_counts_its_adjustments_and_no_extra_days() {
    let mut chell = since_2023();
    chell.extra_vacation.add(2022, 50.0, "gift".into());
    let typed = figure(FigureOrigin::Typed, 3.0, 12.5);
    chell.figures.insert(2022, typed);
    let adjustments = BTreeMap::from([(2022, -7.0)]);
    let facts = week_of(40.0, &chell, &adjustments);
    let starts = year_starts(&facts, &BTreeMap::new(), 2024);

    let before = facts.year(2022, starts.start_of(2022).unwrap());
    assert_eq!(
        (before.start.overtime_hours, before.adjustments),
        (12.5, -7.0)
    );
    assert_eq!((before.extra_days, before.entitlement), (0.0, 0.0));

    assert_starts(&[shown(&starts, 2023)], &[ZERO]);
    let first = facts.year(2023, starts.start_of(2023).unwrap());
    assert_eq!((first.adjustments, first.extra_days), (0.0, 0.0));
    assert_eq!(first.entitlement, 25.0);
}

/// 8 hours are a day before the change, 6.4 after it.
#[test]
fn a_change_of_the_pensum_in_mid_year_counts_from_its_day() {
    let mut chell = since_2023();
    chell.pensum = reduced_from(d(2023, 7, 1));
    let entries = [
        entry(d(2023, 3, 1), 40.0, VACATION),
        entry(d(2023, 9, 1), 32.0, VACATION),
        // 130 working days in each half, less 5.5 holidays until June and 5 after it.
        entry(d(2023, 6, 30), 124.5 * 8.0 - 40.0, WORK),
        entry(d(2023, 12, 29), 125.0 * 6.4 - 32.0 + 3.0, WORK),
    ];
    let booked = BTreeMap::from([(2023, BookedHours::of(&entries))]);
    let expected = [ZERO, Some(calculated(15.0, 3.0))];
    assert_starts(&starts(&chell, &booked, 2023..=2024), &expected);
}

/// The hours left of vacation and the overtime after `year` without its adjustments, as v1.13.0
/// calculated them with one number of hours a day. Before the first work day only vacation counts.
fn after_the_year_in_v1_13_0(
    year: i32,
    first_work_day: Date,
    daily: f64,
    entries: &[TimeEntry],
    (holiday_hours, overtime_hours): (f64, f64),
) -> (f64, f64) {
    let (start, last) = Date::year_bounds(year).unwrap();
    let from = start.max(first_work_day);
    let is_working_day = |day: Date| day.weekday().days_from_monday() < 5;
    let days = from.days_until(last) + 1;
    let working_days = (0..days).filter(|&n| is_working_day(from.add_days(n).unwrap()));
    let working_days = f64::from(u32::try_from(working_days.count()).unwrap());
    let holidays = swiss_public_holidays(year);
    let holidays = holidays.iter().filter(|h| h.date >= from);
    let off = holidays.filter(|h| is_working_day(h.date));
    let credit: f64 = off
        .map(|h| if h.half_day { daily / 2.0 } else { daily })
        .sum();
    let expected = working_days * daily - credit;

    let day = |e: &TimeEntry| Date::parse_iso(&e.spent_date).unwrap();
    let of_year = entries.iter().filter(|e| day(e).year() == year);
    let booked = of_year.clone().filter(|e| day(e) >= from);
    let booked: f64 = booked.map(|e| e.hours).sum();
    let taken = of_year.filter(|e| e.task.id == VACATION);
    let taken: f64 = taken.map(|e| e.hours).sum();

    let share_of_year = crate::holidays::days_as_f64(days)
        / crate::holidays::days_as_f64(start.days_until(last) + 1);
    let total_days = 25.0 * share_of_year + holiday_hours / daily;
    let days_remaining = total_days - taken / daily;
    let overtime = overtime_hours + (booked - expected);
    (days_remaining * daily, overtime)
}

#[test]
fn without_a_change_every_balance_is_that_of_v1_13_0() {
    // Vacation hours and overtime typed into 2024.
    for typed in [None, Some((82.0, 12.5))] {
        for percentage in [1.0, 0.8, 0.5] {
            compare_with_v1_13_0(percentage, typed);
        }
    }
}

/// Three years from 14 August 2023 on, two entries a day in odd hours, and two before the first day.
#[track_caller]
fn compare_with_v1_13_0(percentage: f64, typed: Option<(f64, f64)>) {
    let first = d(2023, 8, 14);
    let daily = 41.0 * percentage / 5.0;
    let days = (0..=first.days_until(d(2025, 12, 31))).map(|n| first.add_days(n).unwrap());
    let working_days = days.filter(|day| day.weekday().days_from_monday() < 5);
    let mut entries = vec![
        entry(d(2023, 8, 10), 3.3, WORK),
        entry(d(2023, 8, 11), 4.7, VACATION),
    ];
    entries.extend(working_days.flat_map(|day| {
        let odd = f64::from(day.day()) / 100.0;
        let task = if day.month() == 7 { VACATION } else { WORK };
        [
            entry(day, daily * 0.6 + odd, task),
            entry(day, daily * 0.4, WORK),
        ]
    }));

    let mut chell = since(Some(first));
    chell.pensum = Pensum::constant(share(percentage));
    if let Some((holiday_hours, overtime_hours)) = typed {
        let typed = Figure {
            origin: FigureOrigin::Typed,
            vacation: CarriedVacation::Hours(holiday_hours),
            overtime_hours,
        };
        chell.figures.insert(2024, typed);
    }
    let adjustments = BTreeMap::from([(2024, -7.35), (2025, 2.1)]);
    let booked = BookedHours::by_year(&entries, 2023..=2025);
    let starts = year_starts(&week_of(41.0, &chell, &adjustments), &booked, 2026);

    let mut then = (0.0, 0.0);
    for year in 2023..=2025 {
        then = after_the_year_in_v1_13_0(year, first, daily, &entries, then);
        then.1 += adjustments.get(&year).copied().unwrap_or(0.0);
        let mut origin = Origin::Calculated;
        if let Some(typed) = typed.filter(|_| year == 2023) {
            (then, origin) = (typed, Origin::Typed);
        }
        let expected = Some((then.0 / daily, then.1, origin));
        assert_starts(&[shown(&starts, year + 1)], &[expected]);
    }
}

/// How long a page with a team of twenty takes: core reads no clock, so it is calculated 1000 times,
/// and the seconds after "finished in" are the milliseconds of one page.
#[test]
#[ignore = "a measurement: cargo test --release -p easy_harvest_core twenty_members -- --ignored"]
fn twenty_members_with_ten_years() {
    let mut chell = since(Some(d(2016, 1, 1)));
    chell.pensum = reduced_from(d(2021, 7, 1));
    let entries: Vec<_> = (2016..2026)
        .flat_map(|year| (0..250).map(move |n| d(year, 1, 1).add_days(n).unwrap()))
        .flat_map(|day| [1, 2, VACATION].map(|task| entry(day, 2.7, task)))
        .collect();
    let booked = BookedHours::by_year(&entries, 2016..=2025);
    let team = vec![booked; 20];
    let adjustments = BTreeMap::new();
    let facts = week_of(41.0, &chell, &adjustments);
    for _ in 0..1000 {
        for booked in &team {
            let starts = year_starts(std::hint::black_box(&facts), booked, 2026);
            assert!(std::hint::black_box(starts).start_of(2026).is_some());
        }
    }
}
