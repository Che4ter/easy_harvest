use super::super::harvest_stub::{
    Log, NOBODY, asked, carryover_answer, connected, entry_json, entry_list, finish, messages, run,
    stub,
};
use super::super::pensum::tests::set_in_force;
use super::super::tasks::balance_end_for_year;
use super::super::{Clock, NavMsg, SettingsMsg, StatsMsg, TeamMsg, WorkDayMsg};
use super::*;
use easy_harvest_core::holidays::{YearCarryover, swiss_public_holidays};
use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage, WorkHours};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::{Time, Zone};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const SAM: Person = Person::Member(9);
const BOTH: [Person; 2] = [Person::Own, SAM];
const VACATION: i64 = 99;

fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

fn pct(percent: f64) -> Percentage {
    Percentage::new(percent / 100.0).unwrap()
}

fn result(vacation_days: f64, overtime_hours: f64) -> ComputedCarryover {
    ComputedCarryover {
        vacation_days,
        overtime_hours,
        adopted: false,
        vacation_days_per_year: None,
        stale: false,
        calculated_with: None,
    }
}

/// Notes in `years` what the running job of `who` calculates with.
pub(in crate::app) fn note(
    app: &EasyHarvest,
    who: Person,
    years: &mut BTreeMap<i32, ComputedCarryover>,
) {
    if let Some(job) = app.carryover_jobs.running.get(&who) {
        for (into, result) in years {
            // The figures are invented, so none is built on the one before.
            result.calculated_with = Some(CalculatedWith {
                carried: None,
                ..job.basis.of_year(into - 1)
            });
        }
    }
}

fn adopted(vacation_days: f64, overtime_hours: f64) -> ComputedCarryover {
    ComputedCarryover {
        adopted: true,
        ..result(vacation_days, overtime_hours)
    }
}

// ── Which years ──────────────────────────────────────────────────────────────

fn person(carryover: &[(i32, ComputedCarryover)], mark: Option<i32>) -> PersonPensum {
    PersonPensum {
        pensum: Pensum::constant(Percentage::FULL),
        mirrored: Percentage::FULL,
        carryover: carryover.iter().cloned().collect(),
        recalculate_from: mark,
        extra_vacation: ExtraVacationDays::default(),
        typed_vacation: BTreeMap::new(),
    }
}

/// The years calculated in 2026, with typed carryovers into the years `typed`.
fn years(person: &PersonPensum, typed: &[i32], first_work_day: Option<Date>) -> Vec<i32> {
    let typed = typed.iter().copied().collect();
    years_to_compute(person, &typed, first_work_day, 2026)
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
fn a_mark_reaches_from_its_year_to_last_year() {
    let known = [2023, 2024, 2025, 2026].map(|year| (year, adopted(1.0, 1.0)));
    let start = Some(d(2022, 1, 1));
    for (mark, expected) in [
        (2022, vec![2022, 2023, 2024, 2025]),
        (2024, vec![2024, 2025]),
        (2025, vec![2025]),
        (2026, vec![]),
        (2027, vec![]),
    ] {
        let marked = person(&known, Some(mark));
        assert_eq!(years(&marked, &[], start), expected, "{mark}");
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
    let marked = person(&known, Some(2023));
    assert_eq!(years(&marked, &[2025], start), [2023, 2025]);
    assert_eq!(years(&person(&[], None), &[2024, 2026], start), [2024]);
    assert!(years(&person(&known, None), &[2026], start).is_empty());
}

// ── What a job stores ────────────────────────────────────────────────────────

/// `percent` before 1 July 2024, 80 % from then on.
fn reduced_in_july(percent: f64) -> Pensum {
    let mut pensum = Pensum::constant(pct(percent));
    let percentage = pct(80.0);
    let change = PensumChange { percentage };
    pensum.changes.insert(d(2024, 7, 1), change);
    pensum
}

/// Entries with exactly the hours expected of `pensum` in `year`, `extra` hours on top and
/// `days_off` days of vacation.
fn worked(pensum: &Pensum, year: i32, extra: f64, days_off: usize) -> Vec<String> {
    let hours = WorkHours {
        weekly: 41.0,
        pensum: pensum.clone(),
    };
    let holidays = swiss_public_holidays(year);
    let last = balance_end_for_year(year, d(2025, 1, 15));
    let days = std::iter::successors(Some(d(year, 1, 1)), |day| day.add_days(1));
    let mut entries: Vec<String> = days
        .take_while(|day| *day <= last)
        .map(|day| (day, hours.target(day, &holidays)))
        .filter(|(day, target)| (*target - hours.daily_hours(*day)).abs() < 1e-9)
        .enumerate()
        .map(|(n, (day, target))| {
            let task = if n < days_off { VACATION } else { 1 };
            entry_json(1, &day.iso(), target, task, false)
        })
        .collect();
    let halves = holidays.iter().filter(|h| h.half_day && h.date <= last);
    for holiday in halves {
        let target = hours.target(holiday.date, &holidays);
        entries.push(entry_json(1, &holiday.date.iso(), target, 1, false));
    }
    entries.push(entry_json(1, &format!("{year}-01-02"), extra, 1, false));
    entries
}

/// The app on 15 January 2025, connected to `url`: the user and Sam both started on 1 January
/// of `first_year` and have nothing stored.
fn app(dir: &Path, url: &str, first_year: i32) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.settings.team_lead_mode = true;
    app.settings.first_work_day = Date::new(first_year, 1, 1);
    app.settings.holiday_task_ids = vec![VACATION];
    app.settings.zero_carryovers_checked = Some(d(2025, 1, 1));
    app.team_settings.members.push(TeamMember {
        harvest_user_id: 9,
        display_name: "Sam".into(),
        work_percentage: 1.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![VACATION],
        first_work_day: Date::new(first_year, 1, 1),
        carryover: BTreeMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    });
    app
}

fn change(app: &mut EasyHarvest, who: Person, edit: impl FnOnce(&mut PersonPensum)) {
    app.change_history(|history| edit(entry_mut(history, who).unwrap()))
        .unwrap();
}

/// `who` has the computed `years`, noted as calculated with the current settings.
fn know(app: &mut EasyHarvest, who: Person, years: &[(i32, ComputedCarryover)]) {
    let files = app.other_files();
    change(app, who, |person| {
        let basis = Basis::new(person, who, &files).unwrap();
        let noted = |(into, result): &(i32, ComputedCarryover)| {
            let note = CalculatedWith {
                extra_days: 0.0,
                adjustments: None,
                carried: None,
                ..basis.of_year(into - 1)
            };
            let calculated_with = result.calculated_with.clone().or(Some(note));
            (
                *into,
                ComputedCarryover {
                    calculated_with,
                    ..result.clone()
                },
            )
        };
        person.carryover = years.iter().map(noted).collect();
    });
}

async fn calculate(app: &mut EasyHarvest, who: Person) {
    let task = app.start_carryover_job(who);
    finish(app, task).await;
}

fn stored(app: &EasyHarvest, who: Person) -> PersonPensum {
    app.person_pensum(who).unwrap().clone()
}

/// The first past year of `who` whose result is known to be wrong.
pub(in crate::app) fn outdated_from(app: &EasyHarvest, who: Person) -> Option<i32> {
    app.person_pensum(who).unwrap().recalculate_from
}

fn old_field(app: &EasyHarvest, who: Person) -> BTreeMap<i32, YearCarryover> {
    let (_, old) = old_carryover(who, &app.settings, &app.team_settings).unwrap();
    old.clone()
}

fn assert_carried(app: &EasyHarvest, who: Person, year: i32, days: f64, hours: f64) {
    let carried = app.year_inputs(who, year).unwrap().carried;
    let is_right = (carried.vacation_days - days).abs() < 1e-6
        && (carried.overtime_hours - hours).abs() < 1e-6;
    let found = (carried.vacation_days, carried.overtime_hours);
    assert!(is_right, "{who:?} into {year}: {found:?}");
}

/// 80 % since July with the bookings of 80 % is no overtime: at 100 % for the whole year it was a
/// deficit, at 80 % for the whole year about 200 hours of overtime.
#[tokio::test]
async fn a_change_in_july_of_last_year_leaves_a_balance_of_zero() {
    let dir = tempfile::tempdir().unwrap();
    let pensum = reduced_in_july(100.0);
    let (url, _) = stub({
        let pensum = pensum.clone();
        move |request, _| entry_list(&worked(&pensum, asked(request).1, 0.0, 15))
    });
    let mut app = app(dir.path(), &url, 2024);
    for who in BOTH {
        calculate(&mut app, who).await;
        assert!(stored(&app, who).carryover[&2025].overtime_hours < -190.0);
        change(&mut app, who, |person| person.pensum = pensum.clone());
        assert_eq!(outdated_from(&app, who), Some(2024), "{who:?}");
        calculate(&mut app, who).await;
        assert_carried(&app, who, 2025, 10.0, 0.0);
        assert_eq!(outdated_from(&app, who), None);
        let copied = &old_field(&app, who)[&2025];
        assert!((copied.holiday_hours - 10.0 * 6.56).abs() < 1e-6);
    }
    assert_eq!(app.error_banner, None);
    // The page shows the same.
    app.overtime_year = 2024;
    run(&mut app, Message::Stats(StatsMsg::Refresh)).await;
    let balance = app.year_balance.as_ref().unwrap().total_balance;
    assert!(balance.abs() < 1e-6, "{balance}");
}

#[tokio::test]
async fn ten_carried_days_stay_ten_after_a_change_on_1_january() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2024);
    for who in BOTH {
        change(&mut app, who, |person| {
            person.carryover.insert(2025, adopted(10.0, 4.0));
        });
        app.copy_pensum_to_old_fields();
        assert!((old_field(&app, who)[&2025].holiday_hours - 82.0).abs() < 1e-9);
        change(&mut app, who, |person| {
            let percentage = pct(50.0);
            let change = PensumChange { percentage };
            person.pensum.changes.insert(d(2025, 1, 1), change);
        });
        calculate(&mut app, who).await;
        assert_carried(&app, who, 2025, 10.0, 4.0);
        assert_eq!(outdated_from(&app, who), None, "settled");
        assert!((old_field(&app, who)[&2025].holiday_hours - 41.0).abs() < 1e-9);
    }
    assert!(log.all().is_empty(), "no past year is affected");
}

/// Each year continues from the result before it, a typed one included.
#[tokio::test]
async fn one_job_reads_the_years_in_order_and_each_continues_from_the_one_before() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|request, _| {
        let year = asked(request).1;
        let extra = f64::from(year - 2020);
        entry_list(&worked(&Pensum::constant(pct(100.0)), year, extra, 20))
    });
    let mut app = app(dir.path(), &url, 2021);
    let typed = YearCarryover {
        holiday_hours: 8.2,
        overtime_hours: 100.0,
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2024, typed.clone());
    app.team_settings.members[0].carryover.insert(2024, typed);
    for who in BOTH {
        let task = app.start_carryover_job(who);
        assert_eq!(task.units(), 1, "one task for all years");
        finish(&mut app, task).await;
        for (year, days, hours) in [
            (2022, 5.0, 1.0),
            (2023, 10.0, 3.0),
            (2024, 1.0, 100.0),
            (2025, 6.0, 104.0),
        ] {
            assert_carried(&app, who, year, days, hours);
        }
        assert!(old_field(&app, who)[&2024].is_user_defined, "{who:?}");
        assert!(!stored(&app, who).carryover.contains_key(&2024));
    }
    let asked: Vec<_> = log.all().iter().map(asked).collect();
    let per_person = |id| [2021, 2022, 2024].map(|year| (id, year));
    assert_eq!(asked, [per_person(1), per_person(9)].concat());
}

/// The user and Sam have the same bookings, pensum and start.
#[tokio::test]
async fn the_user_and_a_member_get_the_same_numbers_for_the_same_data() {
    let dir = tempfile::tempdir().unwrap();
    let pensum = reduced_in_july(90.0);
    let (url, _) = stub({
        let pensum = pensum.clone();
        move |request, _| entry_list(&worked(&pensum, asked(request).1, 3.3, 7))
    });
    let mut app = app(dir.path(), &url, 2022);
    for who in BOTH {
        change(&mut app, who, |person| person.pensum = pensum.clone());
    }
    let jobs = app.start_carryover_jobs();
    finish(&mut app, jobs).await;
    let [own, sam] = BOTH.map(|who| stored(&app, who));
    assert_eq!(
        own.carryover.keys().collect::<Vec<_>>(),
        [&2023, &2024, &2025]
    );
    assert_eq!(own.carryover, sam.carryover);
    assert_eq!(
        format!("{:?}", old_field(&app, Person::Own)),
        format!("{:?}", old_field(&app, SAM))
    );
}

#[tokio::test]
async fn a_members_carryover_is_stored_with_their_own_pensum() {
    let dir = tempfile::tempdir().unwrap();
    let half = Pensum::constant(pct(50.0));
    let (url, _) = stub(move |request, _| entry_list(&worked(&half, asked(request).1, 10.0, 20)));
    let mut app = app(dir.path(), &url, 2024);
    app.team_settings.members[0].work_percentage = 0.5;
    calculate(&mut app, SAM).await;
    assert_carried(&app, SAM, 2025, 5.0, 10.0);
    let copied = &old_field(&app, SAM)[&2025];
    assert!((copied.holiday_hours - 20.5).abs() < 1e-6, "{copied:?}");
}

// ── Failures ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_failed_year_stores_nothing_of_any_year_and_keeps_the_mark() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|request, _| match asked(request).1 {
        2023 => (500, String::new()),
        _ => entry_list(&[]),
    });
    let mut app = app(dir.path(), &url, 2022);
    let known = [2023, 2024, 2025].map(|year| (year, adopted(3.0, f64::from(year))));
    for who in BOTH {
        know(&mut app, who, &known);
        app.copy_pensum_to_old_fields();
        change(&mut app, who, |person| person.pensum.initial = pct(80.0));
        let before = (stored(&app, who), format!("{:?}", old_field(&app, who)));
        assert_eq!(before.0.recalculate_from, Some(2022));
        calculate(&mut app, who).await;
        let after = (stored(&app, who), format!("{:?}", old_field(&app, who)));
        assert_eq!(after, before, "{who:?}");
        assert!(!app.is_carryover_updating(who));
    }
    let asked: Vec<_> = log.all().iter().map(|r| asked(r).1).collect();
    assert_eq!(asked, [2022, 2023, 2022, 2023], "2024 is not asked for");
    let file = easy_harvest_store::pensum_history::load(dir.path()).0;
    assert_eq!(file.own.as_ref().unwrap().recalculate_from, Some(2022));
}

#[tokio::test]
async fn a_failure_is_said_once_per_person_and_once_for_the_team() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| (500, String::new()));
    let mut app = app(dir.path(), &url, 2023);
    let mut kim = app.team_settings.members[0].clone();
    kim.harvest_user_id = 10;
    app.team_settings.members.push(kim);
    for _ in 0..2 {
        let jobs = app.start_carryover_jobs();
        assert_eq!(jobs.units(), 3, "the next start tries again");
        finish(&mut app, jobs).await;
    }
    let banner = app.error_banner.clone().unwrap();
    let lines: Vec<_> = banner.lines().collect();
    assert_eq!(lines.len(), 2, "{banner}");
    assert!(
        lines[0].starts_with("The carryover into 2024 could not be calculated (")
            && lines[0].ends_with("), so your balance is not complete. The app tries again later."),
        "{banner}"
    );
    assert_eq!(lines[1], TEAM_CARRYOVER_FAILED);
    let when = "The app tries again later.";
    assert!(lines[1].ends_with(when), "{banner}");
    assert!(app.settings.carryover.keys().all(|year| *year == 2023));
}

/// The clock is read at noon on `day` January 2025; what follows from it runs.
async fn read_clock(app: &mut EasyHarvest, day: u32) {
    let noon = Time::new(12, 0, 0).unwrap();
    let at = Zone::utc().instant(d(2025, 1, day), noon, None).unwrap();
    app.clock = Clock::Fixed(at);
    run(app, Message::WorkDay(WorkDayMsg::Tick)).await;
}

/// The whole years asked for since `from` requests: only the carryover jobs ask for them on
/// the day page.
fn years_asked(log: &Log, from: usize) -> Vec<(i64, i32)> {
    let requests = &log.all()[from..];
    let whole_years = requests.iter().filter(|r| r.path.contains("-12-31"));
    whole_years.map(asked).collect()
}

/// A stub that fails for the user until the returned switch is off.
fn offline_for_the_user() -> (String, Log, Arc<AtomicBool>) {
    let is_offline = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&is_offline);
    let (url, log) = stub(move |request, _| {
        if request.path.contains("user_id=1&") && is_offline.load(Ordering::SeqCst) {
            (500, String::new())
        } else {
            entry_list(&[])
        }
    });
    (url, log, switch)
}

/// The computer can wake up on a new day before the network is there.
#[tokio::test]
async fn a_failed_job_is_tried_again_once_on_each_new_day() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, is_offline) = offline_for_the_user();
    let mut app = app(dir.path(), &url, 2023);
    let jobs = app.start_carryover_jobs();
    finish(&mut app, jobs).await;
    let everyone = [(1, 2023), (9, 2023), (9, 2024)];
    let mut first = years_asked(&log, 0);
    first.sort_unstable();
    assert_eq!(first, everyone);

    // Last year is calculated on each new day.
    let (nothing, failed): (Vec<_>, _) = (Vec::new(), vec![(1, 2023), (9, 2024)]);
    for (day, will_answer, expected) in [
        (15, false, nothing.clone()),
        (16, false, failed.clone()),
        (16, false, nothing.clone()),
        (18, true, vec![(1, 2023), (1, 2024), (9, 2024)]),
        (19, true, vec![(1, 2024), (9, 2024)]),
    ] {
        is_offline.store(!will_answer, Ordering::SeqCst);
        let before = log.all().len();
        read_clock(&mut app, day).await;
        run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Day))).await;
        let mut asked = years_asked(&log, before);
        asked.sort_unstable();
        assert_eq!(asked, expected, "{day} January");
    }
    assert!(stored(&app, Person::Own).carryover.contains_key(&2025));
}

#[tokio::test]
async fn log_out_forgets_a_failed_job() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = offline_for_the_user();
    let mut app = app(dir.path(), &url, 2023);
    calculate(&mut app, Person::Own).await;
    assert_eq!(years_asked(&log, 0), [(1, 2023)]);
    assert!(app.carryover_jobs.failed.contains(&Person::Own));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert!(app.carryover_jobs.failed.is_empty());
}

// ── Which answer counts ──────────────────────────────────────────────────────

/// Two changes one after the other: the first answer comes while the second job runs.
#[tokio::test]
async fn an_answer_from_before_a_second_change_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    for who in BOTH {
        drop(app.start_carryover_job(who));
        let first = app.carryover_jobs.last_number;
        change(&mut app, who, |person| person.pensum.initial = pct(50.0));
        drop(app.start_carryover_job(who));
        let second = app.carryover_jobs.last_number;
        let answer = |number, hours| {
            let years = BTreeMap::from([(2025, result(1.0, hours))]);
            Message::CarryoverComputed(who, number, Ok(years))
        };
        drop(app.update(answer(first, 999.0)));
        assert!(stored(&app, who).carryover.is_empty(), "{who:?}");
        drop(app.update(answer(second, 7.0)));
        assert_carried(&app, who, 2025, 1.0, 7.0);
        drop(app.update(answer(second, 999.0)));
        assert_carried(&app, who, 2025, 1.0, 7.0);
    }
}

#[tokio::test]
async fn an_answer_belongs_to_its_person_whoever_is_viewed() {
    let dir = tempfile::tempdir().unwrap();
    for viewed in [None, Some(9)] {
        let mut app = app(dir.path(), NOBODY, 2024);
        app.impersonating = viewed;
        for (who, hours) in [(Person::Own, 1.0), (SAM, 2.0)] {
            drop(app.start_carryover_job(who));
            let years = BTreeMap::from([(2025, result(0.0, hours))]);
            let answer = carryover_answer(&app, who, years);
            drop(app.update(answer));
        }
        assert_carried(&app, Person::Own, 2025, 0.0, 1.0);
        assert_carried(&app, SAM, 2025, 0.0, 2.0);
    }
}

#[tokio::test]
async fn log_out_stops_the_requests_and_their_answers() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2023);
    let jobs = app.start_carryover_jobs();
    let years = BTreeMap::from([(2024, result(1.0, 1.0))]);
    let answer = carryover_answer(&app, SAM, years);
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert!(messages(jobs).await.is_empty());
    assert!(log.all().is_empty());
    drop(app.update(answer));
    assert!(stored(&app, SAM).carryover.is_empty());
}

#[tokio::test]
async fn an_answer_for_a_removed_member_is_dropped_when_they_are_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2023);
    drop(app.start_carryover_job(SAM));
    let years = BTreeMap::from([(2024, result(1.0, 1.0))]);
    let answer = carryover_answer(&app, SAM, years);
    drop(app.update(Message::Team(TeamMsg::RemoveMember(9))));
    app.team.add_form.id_input = "9".into();
    app.team.add_form.name_input = "Sam".into();
    drop(app.update(Message::Team(TeamMsg::AddMember)));
    drop(app.update(answer));
    assert!(stored(&app, SAM).carryover.is_empty());
}

/// The user typed the value while the job was on its way.
#[test]
fn an_answer_does_not_replace_a_typed_value() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    let typed = YearCarryover {
        holiday_hours: 16.4,
        overtime_hours: -8.0,
        is_user_defined: true,
        ..Default::default()
    };
    for who in BOTH {
        drop(app.start_carryover_job(who));
        app.settings.carryover.insert(2025, typed.clone());
        let sam = &mut app.team_settings.members[0].carryover;
        sam.insert(2025, typed.clone());
        let years = BTreeMap::from([(2025, result(9.0, 9.0))]);
        let answer = carryover_answer(&app, who, years);
        drop(app.update(answer));
        assert_carried(&app, who, 2025, 2.0, -8.0);
        assert!(old_field(&app, who)[&2025].is_user_defined);
    }
}

// ── When jobs run and what they show ─────────────────────────────────────────

/// Harvest allows 100 requests in 15 seconds.
#[tokio::test]
async fn members_are_calculated_one_after_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2022);
    for id in [10, 11] {
        let mut member = app.team_settings.members[0].clone();
        member.harvest_user_id = id;
        app.team_settings.members.push(member);
    }
    app.settings.first_work_day = None;
    let jobs = app.start_carryover_jobs();
    finish(&mut app, jobs).await;
    let asked: Vec<_> = log.all().iter().map(asked).collect();
    let mut grouped = asked.clone();
    grouped.sort_unstable();
    assert_eq!(asked.len(), 9);
    assert_eq!(asked, grouped);
}

#[test]
fn members_are_calculated_only_in_team_lead_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    assert_eq!(app.start_carryover_jobs().units(), 2);
    app.settings.team_lead_mode = false;
    assert_eq!(app.start_carryover_jobs().units(), 1);
}

/// While it was off nothing was calculated for them, and the weekly hours changed.
#[tokio::test]
async fn switching_team_lead_mode_on_calculates_the_members() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2023);
    calculate(&mut app, SAM).await;
    app.settings.team_lead_mode = false;
    app.settings.total_weekly_hours = 40.0;
    let before = log.all().len();
    let toggle = || Message::Settings(SettingsMsg::TeamLeadModeToggle);
    run(&mut app, toggle()).await;
    assert_eq!(years_asked(&log, before), [(9, 2023), (9, 2024)]);
    for result in stored(&app, SAM).carryover.into_values() {
        let computed_for = result.calculated_with.unwrap().computed_for.unwrap();
        assert_eq!(computed_for.weekly_hours, 40.0);
    }

    run(&mut app, toggle()).await;
    assert_eq!(log.all().len(), before + 2, "nothing when it goes off");
    app.harvest_user_id = None;
    assert_eq!(app.update(toggle()).units(), 0, "the sign-in starts them");
}

#[test]
fn a_note_is_shown_only_while_wrong_years_are_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    for who in BOTH {
        drop(app.start_carryover_job(who));
        assert!(!app.is_carryover_updating(who), "only missing years");
        let years = BTreeMap::from([(2025, result(1.0, 1.0))]);
        let answer = carryover_answer(&app, who, years.clone());
        drop(app.update(answer));

        let reset = match who {
            Person::Own => Message::Settings(SettingsMsg::CarryoverReset),
            Person::Member(id) => Message::Team(TeamMsg::CarryoverReset(id)),
        };
        drop(app.update(reset));
        assert!(app.is_carryover_updating(who));
        assert_carried(&app, who, 2025, 1.0, 1.0);
        let answer = carryover_answer(&app, who, years);
        drop(app.update(answer));
        assert!(!app.is_carryover_updating(who));
    }
}

/// The banner says why, and is gone with the next page.
#[test]
fn after_a_failed_job_a_note_stays_as_long_as_the_mark() {
    const OLD: Option<&str> = Some("Carryover is not up to date");
    const RUNS: Option<&str> = Some("Carryover is being updated");
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    for who in BOTH {
        know(&mut app, who, &[(2025, result(1.0, 1.0))]);
    }
    for who in BOTH {
        assert_eq!(app.carryover_note(who), None);
        change(&mut app, who, |person| person.recalculate_from = Some(2024));
        assert_eq!(app.carryover_note(who), OLD);
        drop(app.start_carryover_job(who));
        assert_eq!(app.carryover_note(who), RUNS);
        let number = app.carryover_jobs.last_number;
        drop(app.update(Message::CarryoverComputed(
            who,
            number,
            Err("offline".into()),
        )));
        drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));
        assert_eq!(app.error_banner, None);
        assert_eq!(app.carryover_note(who), OLD);
        drop(app.start_carryover_job(who));
        let years = BTreeMap::from([(2025, result(1.0, 1.0))]);
        let answer = carryover_answer(&app, who, years);
        drop(app.update(answer));
        assert_eq!(app.carryover_note(who), None);
    }
}

#[tokio::test]
async fn new_values_reload_the_balance_on_screen_and_the_same_ones_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    for (page, who, viewed) in [
        (Page::Stats, Person::Own, None),
        (Page::Stats, SAM, Some(9)),
        (Page::Team, SAM, None),
    ] {
        app.page = page;
        app.impersonating = viewed;
        for (hours, units) in [(1.0, 1), (1.0, 0)] {
            let years = BTreeMap::from([(2025, result(0.0, hours))]);
            change(&mut app, who, |person| {
                person.carryover.entry(2025).or_insert(result(0.0, 0.0));
            });
            drop(app.start_carryover_job(who));
            let answer = carryover_answer(&app, who, years);
            let task = app.update(answer);
            assert_eq!(task.units(), units, "{who:?} {hours}");
        }
        change(&mut app, who, |person| person.carryover.clear());
    }
    // The viewed member's answer does not reload the user's page, and the other way round.
    app.page = Page::Stats;
    app.impersonating = None;
    drop(app.start_carryover_job(SAM));
    let years = BTreeMap::from([(2025, result(0.0, 5.0))]);
    let answer = carryover_answer(&app, SAM, years);
    let task = app.update(answer);
    assert_eq!(task.units(), 0);
}

/// The card was asked for before the job and answers after it.
#[tokio::test]
async fn an_earlier_card_request_does_not_bring_the_old_balance_back() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2024);
    let mut kim = app.team_settings.members[0].clone();
    kim.harvest_user_id = 10;
    app.team_settings.members.push(kim);
    app.page = Page::Team;
    let early = app.update(Message::Team(TeamMsg::Refresh));
    let early = messages(early).await;
    assert_eq!(early.len(), 2);

    drop(app.start_carryover_job(SAM));
    let years = BTreeMap::from([(2025, result(0.0, 500.0))]);
    let answer = carryover_answer(&app, SAM, years);
    let card = app.update(answer);
    finish(&mut app, card).await;
    for answer in early {
        drop(app.update(answer));
    }
    for (id, carried) in [(9, 500.0), (10, 0.0)] {
        let card = &app.team.stats[&id];
        assert!(!card.loading, "{id}");
        let balance = card.year_balance.as_ref().unwrap();
        assert_eq!(balance.carryover_hours, carried, "{id}");
    }
}

// ── What starts from scratch ─────────────────────────────────────────────────

/// Recalculate All: typed values stay, computed ones are replaced, also taken over ones.
#[tokio::test]
async fn recalculating_all_replaces_every_computed_year_and_keeps_typed_ones() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 2.0, 25)));
    let mut app = app(dir.path(), &url, 2022);
    let typed = YearCarryover {
        holiday_hours: 16.4,
        overtime_hours: 4.0,
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2024, typed.clone());
    app.team_settings.members[0].carryover.insert(2024, typed);
    for (who, reset) in [
        (Person::Own, Message::Settings(SettingsMsg::CarryoverReset)),
        (SAM, Message::Team(TeamMsg::CarryoverReset(9))),
    ] {
        change(&mut app, who, |person| {
            let wrong = [2022, 2023, 2025].map(|year| (year, adopted(9.0, 9.0)));
            person.carryover = wrong.into();
        });
        run(&mut app, reset).await;
        assert_carried(&app, who, 2022, 0.0, 0.0);
        assert_carried(&app, who, 2023, 0.0, 2.0);
        assert_carried(&app, who, 2024, 2.0, 4.0);
        assert_carried(&app, who, 2025, 2.0, 6.0);
        assert!(old_field(&app, who)[&2024].is_user_defined);
    }
}

/// Someone without any computed year can have a mark too, from a changed pensum.
#[tokio::test]
async fn a_mark_without_a_computed_year_is_settled() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2024);
    app.settings.first_work_day = None;
    for who in BOTH {
        change(&mut app, who, |person| {
            person.pensum = reduced_in_july(100.0);
        });
        change(&mut app, who, |person| person.recalculate_from = Some(2024));
        calculate(&mut app, who).await;
        assert_eq!(outdated_from(&app, who), None, "{who:?}");
    }
    assert!(stored(&app, Person::Own).carryover.is_empty());
    assert!(stored(&app, SAM).carryover.contains_key(&2025));
    let asked: Vec<_> = log.all().iter().map(asked).collect();
    assert_eq!(asked, [(9, 2024)]);
}

/// Without a first work day the years before the first known one stay unknown.
#[tokio::test]
async fn without_a_first_work_day_a_recalculation_continues_from_the_first_known_year() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, log) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    let mut app = app(dir.path(), &url, 2022);
    app.settings.first_work_day = None;
    calculate(&mut app, Person::Own).await;
    assert!(stored(&app, Person::Own).carryover.is_empty());
    assert!(log.all().is_empty(), "nothing is known");

    change(&mut app, Person::Own, |person| {
        let known = [2023, 2024, 2025].map(|year| (year, adopted(3.0, 10.0)));
        person.carryover = known.into();
    });
    run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
    for (year, hours) in [(2023, 10.0), (2024, 11.0), (2025, 12.0)] {
        assert_carried(&app, Person::Own, year, 3.0, hours);
    }
}

/// Nothing is carried into the first work year, whatever was calculated for it before.
#[tokio::test]
async fn another_first_work_day_calculates_from_its_year_on() {
    let full_time = Pensum::constant(pct(100.0));
    for (year, expected) in [(2021, 4.0), (2023, 2.0)] {
        let dir = tempfile::tempdir().unwrap();
        let full_time = full_time.clone();
        let (url, _) =
            stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
        let mut app = app(dir.path(), &url, 2022);
        for who in BOTH {
            calculate(&mut app, who).await;
            assert_carried(&app, who, 2025, 0.0, 3.0);
        }
        let first = format!("01.01.{year}");
        app.fill_profile_form();
        app.settings_form.first_work_day_input = first.clone();
        run(&mut app, Message::Settings(SettingsMsg::SaveProfile)).await;
        app.team.first_work_day_inputs.insert(9, first);
        run(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9))).await;
        for who in BOTH {
            assert_carried(&app, who, year, 0.0, 0.0);
            assert_carried(&app, who, 2025, 0.0, expected);
            let years = stored(&app, who).carryover;
            assert!(years.keys().all(|into| *into > year), "{years:?}");
        }
    }
}

#[tokio::test]
async fn a_detected_first_work_day_calculates_the_years_since() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    let mut app = app(dir.path(), &url, 2020);
    app.team_settings.members[0].first_work_day = None;
    know(&mut app, SAM, &[(2021, result(5.0, 5.0))]);
    let typed = YearCarryover {
        overtime_hours: 99.0,
        is_user_defined: true,
        ..Default::default()
    };
    app.team_settings.members[0].carryover.insert(2024, typed);
    let detected = TeamMsg::FirstWorkDayDetected(9, Ok(Some(d(2023, 1, 1))));
    run(&mut app, Message::Team(detected)).await;
    let years = stored(&app, SAM).carryover;
    assert_eq!(years.keys().collect::<Vec<_>>(), [&2025]);
    assert_carried(&app, SAM, 2024, 0.0, 99.0);
    assert_carried(&app, SAM, 2025, 0.0, 100.0);
}

/// Every balance is calculated with the full-time week of the settings.
#[tokio::test]
async fn other_weekly_hours_calculate_the_user_and_the_team_again() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 0.0, 25)));
    let mut app = app(dir.path(), &url, 2024);
    for who in BOTH {
        calculate(&mut app, who).await;
        assert_carried(&app, who, 2025, 0.0, 0.0);
    }
    let save = |app: &mut EasyHarvest, hours: &str| {
        app.fill_profile_form();
        app.settings_form.weekly_hours_input = hours.into();
        app.update(Message::Settings(SettingsMsg::SaveProfile))
    };
    assert_eq!(save(&mut app, "41,0").units(), 0, "same value is no change");
    let task = save(&mut app, "40");
    assert_eq!(task.units(), 2);
    for who in BOTH {
        assert!(app.is_carryover_updating(who));
    }
    finish(&mut app, task).await;
    for who in BOTH {
        let hours = stored(&app, who).carryover[&2025].overtime_hours;
        assert!(hours > 40.0, "{who:?}: {hours}");
    }
}

#[tokio::test]
async fn a_pensum_saved_in_the_list_calculates_the_years_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| {
        let eighty = Pensum::constant(pct(80.0));
        entry_list(&worked(&eighty, asked(request).1, 0.0, 25))
    });
    let mut app = app(dir.path(), &url, 2023);
    for who in BOTH {
        calculate(&mut app, who).await;
        assert!(stored(&app, who).carryover[&2025].overtime_hours < -700.0);
    }
    for who in BOTH {
        let job = set_in_force(&mut app, who, "80");
        finish(&mut app, job).await;
        assert_carried(&app, who, 2025, 0.0, 0.0);
    }
}

#[tokio::test]
async fn stored_zeros_are_calculated_again_once() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, log) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    let mut app = app(dir.path(), &url, 2021);
    app.settings.zero_carryovers_checked = None;
    let auto = |overtime_hours| YearCarryover {
        overtime_hours,
        ..Default::default()
    };
    let typed = YearCarryover {
        is_user_defined: true,
        ..Default::default()
    };
    let entries = [
        (2021, auto(0.0)),
        (2022, auto(3.0)),
        (2023, auto(0.0)),
        (2024, typed),
        (2025, auto(0.0)),
    ];
    app.settings.carryover = entries.clone().into();
    app.team_settings.members[0].carryover = entries.into();
    let jobs = app.start_carryover_jobs();
    finish(&mut app, jobs).await;
    for who in BOTH {
        assert_carried(&app, who, 2022, 0.0, 3.0);
        assert_carried(&app, who, 2023, 0.0, 4.0);
        assert_carried(&app, who, 2024, 0.0, 0.0);
        assert_carried(&app, who, 2025, 0.0, 1.0);
    }
    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert_eq!(saved.zero_carryovers_checked, Some(d(2025, 1, 15)));

    // A zero from now on is a result: only last year is read again.
    change(&mut app, Person::Own, |person| {
        person.carryover.insert(2023, adopted(0.0, 0.0));
    });
    let before = log.all().len();
    let jobs = app.start_carryover_jobs();
    finish(&mut app, jobs).await;
    let asked: Vec<_> = log.all()[before..].iter().map(asked).collect();
    assert_eq!(asked, [(1, 2024), (9, 2024)]);
}

/// The page of a past year only shows its balance.
#[tokio::test]
async fn the_statistics_page_stores_no_carryover() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2020);
    for viewed in [None, Some(9)] {
        app.impersonating = viewed;
        app.overtime_year = 2023;
        run(&mut app, Message::Stats(StatsMsg::Refresh)).await;
        assert!(app.year_balance.is_some());
        assert!(app.settings.carryover.is_empty());
        assert!(app.team_settings.members[0].carryover.is_empty());
    }
}

mod adjusted;
mod any_order;
mod chain;
mod empty_years;
mod extra_vacation;
mod late_bookings;
mod late_files;
mod reasons;
mod tasks_of_the_lead;
mod two_computers;
mod typed;
mod typed_days;
mod vacation_days;
mod vacation_tasks;
mod warning;
