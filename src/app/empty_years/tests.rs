use super::*;
use crate::app::drawn::{fields, room_on_the_right, shown, texts_in};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::pensum::entry_mut;
use crate::app::pensum::tests::state_of;
use crate::app::{Clock, Message, Page, SetupMsg, SetupStep, Since, WorkDayMsg};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::PensumChange;
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::pensum_history::{CalculatedWith, ComputedCarryover};
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::{Time, Zone};
use std::collections::BTreeMap;
use std::path::Path;

const WHEATLEY: Person = Person::Member(9);
const TEXT: &str = "Almost nothing is booked in Harvest in 2022 to 2023, so the app counts missing hours for these years.";

fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

fn full_time() -> WorkHours {
    WorkHours {
        weekly: 41.0,
        pensum: Pensum::constant(Percentage::FULL),
    }
}

/// The overtime after 2022, 2023 and 2024, with the adjustments of each year.
fn results(years: [(f64, f64); 3]) -> BTreeMap<i32, ComputedCarryover> {
    let results = (2023..).zip(years).map(|(into, (overtime_hours, sum))| {
        let calculated_with = CalculatedWith {
            pensum: Pensum::constant(Percentage::FULL),
            extra_days: 0.0,
            adjustments: Some(sum),
            computed_for: None,
            vacation_task_ids: None,
            carried: None,
        };
        let result = ComputedCarryover {
            vacation_days: 25.0,
            overtime_hours,
            adopted: false,
            vacation_days_per_year: Some(25),
            stale: false,
            calculated_with: Some(calculated_with),
        };
        (into, result)
    });
    results.collect()
}

fn person(carryover: BTreeMap<i32, ComputedCarryover>) -> PersonPensum {
    PersonPensum {
        pensum: Pensum::constant(Percentage::FULL),
        mirrored: Percentage::FULL,
        carryover,
        extra_vacation: ExtraVacationDays::default(),
        typed_vacation: BTreeMap::new(),
    }
}

/// Of someone since 1 January 2022, with typed carryovers into the years `typed`.
fn found(person: &PersonPensum, typed: &[i32]) -> Option<RangeInclusive<i32>> {
    let typed = typed.iter().copied().collect();
    empty_years(person, None, &typed, d(2022, 1, 1), &full_time())
}

/// Nothing is booked in 2022 and 2023, and exactly what is expected in 2024.
pub(in crate::app) const TWO_EMPTY: [(f64, f64); 3] =
    [(-2058.2, 0.0), (-4104.1, 0.0), (-4104.1, 0.0)];

#[test]
fn years_below_five_percent_are_empty() {
    assert_eq!(found(&person(results(TWO_EMPTY)), &[]), Some(2022..=2023));
    let booked_in_2022 = |hours: f64| {
        let years = TWO_EMPTY.map(|(overtime, sum)| (overtime + hours, sum));
        found(&person(results(years)), &[])
    };
    assert_eq!(booked_in_2022(102.0), Some(2022..=2023));
    assert_eq!(booked_in_2022(103.0), None);
    let all = [(-2058.2, 0.0), (-4104.1, 0.0), (-6150.0, 0.0)];
    assert_eq!(found(&person(results(all)), &[]), Some(2022..=2024));
}

/// Somebody who took a year off later did not start too early.
#[test]
fn an_empty_year_after_a_worked_one_does_not_count() {
    let years = [(0.0, 0.0), (-2045.9, 0.0), (-2045.9, 0.0)];
    assert_eq!(found(&person(results(years)), &[]), None);
    let years = [(-2058.2, 0.0), (-2058.2, 0.0), (-4104.1, 0.0)];
    assert_eq!(found(&person(results(years)), &[]), Some(2022..=2022));
}

/// It hides the hours that are missing and books none.
#[test]
fn an_adjustment_makes_no_year_a_worked_one() {
    let years = [(0.0, 2058.2), (-2045.9, 0.0), (-2045.9, 0.0)];
    assert_eq!(found(&person(results(years)), &[]), Some(2022..=2023));
    // All hours are booked, and an adjustment takes them away.
    let years = [(-2058.2, -2058.2), (-4104.1, 0.0), (-4104.1, 0.0)];
    assert_eq!(found(&person(results(years)), &[]), None);
}

/// It replaces every year before it. Typed into the first one, it is what was before the app.
#[test]
fn a_typed_carryover_settles_the_years_before_it() {
    let two_empty = person(results(TWO_EMPTY));
    for year in 2022..=2027 {
        assert_eq!(found(&two_empty, &[year]), None, "{year}");
    }
    assert_eq!(found(&two_empty, &[2021]), Some(2022..=2023));
}

#[test]
fn it_ends_at_an_outdated_and_a_missing_year() {
    let two_empty = person(results(TWO_EMPTY));
    for (outdated, expected) in [
        (2022, None),
        (2023, Some(2022..=2022)),
        (2024, Some(2022..=2023)),
    ] {
        let from = Some(outdated);
        let found = empty_years(
            &two_empty,
            from,
            &BTreeSet::new(),
            d(2022, 1, 1),
            &full_time(),
        );
        assert_eq!(found, expected, "{outdated}");
    }
    let mut missing = two_empty;
    missing.carryover.remove(&2024);
    assert_eq!(found(&missing, &[]), Some(2022..=2022));
    missing.carryover.remove(&2023);
    assert_eq!(found(&missing, &[]), None);
}

/// The hours expected of the year begin on the first work day and follow the pensum.
#[test]
fn a_part_of_a_year_and_a_changed_pensum_are_compared_with_their_own_hours() {
    let mut hours = full_time();
    let percentage = Percentage::new(0.5).unwrap();
    let change = PensumChange { percentage };
    hours.pensum.changes.insert(d(2022, 10, 1), change);
    // 65 days from October on, 2 1/2 of them holidays or halves of one.
    let first = d(2022, 7, 1);
    let holidays = swiss_public_holidays(2022);
    let expected = hours.expected(first, d(2022, 12, 31), &holidays);
    assert!(expected > 700.0 && expected < 850.0, "{expected}");
    for (booked, is_empty) in [(0.0, true), (0.049, true), (0.051, false)] {
        let after = -expected * (1.0 - booked);
        let person = person(results([(after, 0.0), (after, 0.0), (after, 0.0)]));
        let found = empty_years(&person, None, &BTreeSet::new(), first, &hours);
        assert_eq!(found, is_empty.then_some(2022..=2022), "{booked}");
    }
}

/// v1.13.0 kept its results when the pensum was corrected, so nobody knows the one it used.
#[test]
fn a_part_time_year_booked_in_full_is_never_empty_after_an_older_version() {
    // `missing` is the share of a full-time year; 2024 is booked as expected.
    let found = |missing: f64, share: f64| {
        let years = TWO_EMPTY.map(|(overtime, sum)| (overtime * missing, sum));
        let mut person = person(results(years));
        for result in person.carryover.values_mut() {
            result.adopted = true;
        }
        let mut hours = full_time();
        hours.pensum = Pensum::constant(Percentage::new(share).unwrap());
        empty_years(&person, None, &BTreeSet::new(), d(2022, 1, 1), &hours)
    };
    for share in [0.8, 0.5, 0.2] {
        assert_eq!(
            found(1.0 - share, share),
            None,
            "{share}, calculated with 100 %"
        );
        assert_eq!(found(1.0 - share, 1.0), None, "{share} then, 100 % now");
        assert_eq!(found(1.0, share), Some(2022..=2023), "nothing booked");
        // Empty for sure only at that share, which is not known.
        assert_eq!(found(share, share), None);
    }
    // Entered after the calculation, an adjustment for the missing half is not in the result.
    let half = [(-1029.1, 1029.1), (-2052.1, 1023.0), (-2052.1, 0.0)];
    let mut balanced = person(results(half));
    for result in balanced.carryover.values_mut() {
        result.adopted = true;
    }
    assert_eq!(
        empty_years(
            &balanced,
            None,
            &BTreeSet::new(),
            d(2022, 1, 1),
            &full_time()
        ),
        None
    );
    assert_eq!(found(0.96, 1.0), Some(2022..=2023));
    assert_eq!(found(0.94, 1.0), None);
}

/// Hired on the last days of December, with nothing booked in the rest of the year.
#[test]
fn a_few_missing_days_are_not_worth_a_word() {
    let empty = |first: Date, years: [(f64, f64); 3]| {
        empty_years(
            &person(results(years)),
            None,
            &BTreeSet::new(),
            first,
            &full_time(),
        )
    };
    let friday = d(2022, 12, 30);
    assert_eq!(empty(friday, [(-8.2, 0.0), (-8.2, 0.0), (-8.2, 0.0)]), None);
    // The year after it is empty too.
    let years = [(-8.2, 0.0), (-2054.1, 0.0), (-2054.1, 0.0)];
    assert_eq!(empty(friday, years), Some(2022..=2023));
}

/// First work day on the last weekend of a year: nothing is expected there, so the years after it
/// are looked at, and only they are named.
#[test]
fn a_year_without_expected_hours_is_skipped() {
    let saturday = d(2022, 12, 31);
    let empty = |years: [(f64, f64); 3], typed: &[i32]| {
        let typed = typed.iter().copied().collect();
        empty_years(
            &person(results(years)),
            None,
            &typed,
            saturday,
            &full_time(),
        )
    };
    let one = [(0.0, 0.0), (-2045.9, 0.0), (-2045.9, 0.0)];
    assert_eq!(empty(one, &[]), Some(2023..=2023));
    let two = [(0.0, 0.0), (-2045.9, 0.0), (-4100.0, 0.0)];
    assert_eq!(empty(two, &[]), Some(2023..=2024));
    // Somebody who tried Harvest on that day.
    let tried = [(8.0, 0.0), (-2037.9, 0.0), (-2037.9, 0.0)];
    assert_eq!(empty(tried, &[]), Some(2023..=2023));
    assert_eq!(empty([(0.0, 0.0); 3], &[]), None);
    assert_eq!(empty(one, &[2025]), None);
}

/// Chell on 23 December 2026, at 41 hours a week since 2022, with Wheatley in her team.
pub(in crate::app) fn chell(dir: &Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    let zone = Zone::utc();
    let noon = Time::new(12, 0, 0).unwrap();
    let at = zone.instant(d(2026, 12, 23), noon, None).unwrap();
    app.clock = Clock::Fixed(at);
    app.now = zone.local(at);
    app.settings.first_work_day = Some(d(2022, 1, 1));
    app.settings.team_lead_mode = true;
    let wheatley: TeamMember = serde_json::from_value(serde_json::json!({
        "harvest_user_id": 9,
        "display_name": "Wheatley",
        "total_holiday_days_per_year": 25,
        "first_work_day": "2022-01-01",
    }))
    .unwrap();
    app.team_settings.members.push(wheatley);
    app.change_history(|_| {}).unwrap();
    app
}

pub(in crate::app) fn give(app: &mut EasyHarvest, who: Person, years: [(f64, f64); 3]) {
    app.change_history(|history| {
        entry_mut(history, who).unwrap().carryover = results(years);
    })
    .unwrap();
}

#[test]
fn the_text_names_the_years() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    for who in [Person::Own, WHEATLEY] {
        assert_eq!(app.empty_years_text(who), None, "nothing is calculated");
        give(&mut app, who, TWO_EMPTY);
        assert_eq!(app.empty_years_text(who).as_deref(), Some(TEXT));
        give(
            &mut app,
            who,
            [(-2058.2, 0.0), (-2058.2, 0.0), (-2058.2, 0.0)],
        );
        let one = "Almost nothing is booked in Harvest in 2022, so the app counts missing hours for this year.";
        assert_eq!(app.empty_years_text(who).as_deref(), Some(one));
    }
    assert_eq!(app.empty_years_text(Person::Member(4)), None);
    let typed = YearCarryover {
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2023, typed);
    assert_eq!(app.empty_years_text(Person::Own), None);
    app.team_settings.member_mut(9).unwrap().first_work_day = None;
    assert_eq!(app.empty_years_text(WHEATLEY), None);
}

#[tokio::test]
async fn it_is_on_the_overtime_page_and_on_both_carryover_cards() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    let times = async |app: &EasyHarvest| {
        let texts = shown(app).await;
        texts.iter().filter(|text| *text == TEXT).count()
    };
    for page in [Page::Stats, Page::Settings] {
        app.page = page;
        assert_eq!(times(&app).await, 0, "nothing is calculated");
    }
    give(&mut app, Person::Own, TWO_EMPTY);
    assert_eq!(times(&app).await, 1, "her own card");
    app.page = Page::Stats;
    assert_eq!(times(&app).await, 1);
    app.impersonating = Some(9);
    assert_eq!(times(&app).await, 0, "the years of Wheatley are fine");
    give(&mut app, WHEATLEY, TWO_EMPTY);
    assert_eq!(times(&app).await, 1);
    app.impersonating = None;
    app.page = Page::Settings;
    assert_eq!(times(&app).await, 2, "her card and his");
    for width in [520.0, 480.0] {
        let texts = texts_in(app.view(iced::window::Id::unique()), width).await;
        for (_, at) in texts.iter().filter(|(text, _)| text == TEXT) {
            // As much room right of it as left.
            assert!(room_on_the_right(*at, at.x, width), "{width}: {at:?}");
        }
    }
}

/// How often the page has a button with this label.
async fn buttons(app: &EasyHarvest, label: &str) -> usize {
    let texts = shown(app).await;
    texts.iter().filter(|text| *text == label).count()
}

/// Only for the user: what a member brings along has no form.
#[tokio::test]
async fn the_button_counts_from_the_year_after_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    for who in [Person::Own, WHEATLEY] {
        give(&mut app, who, TWO_EMPTY);
    }
    for page in [Page::Stats, Page::Settings] {
        app.page = page;
        assert_eq!(buttons(&app, "Count from 2024").await, 1);
    }
    app.page = Page::Stats;
    app.impersonating = Some(9);
    assert_eq!(buttons(&app, TEXT).await, 1, "the text is there");
    assert_eq!(buttons(&app, "Count from 2024").await, 0);
    app.impersonating = None;
    let all = [(-2058.2, 0.0), (-4104.1, 0.0), (-6150.0, 0.0)];
    give(&mut app, Person::Own, all);
    assert_eq!(buttons(&app, "Count from 2025").await, 1);
}

/// Nothing is filled in: what the empty years left is what is wrong.
#[tokio::test]
async fn the_button_opens_the_page_with_that_year_and_empty_fields() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    give(&mut app, Person::Own, TWO_EMPTY);
    app.save_settings_or_warn();
    // The day is another one than at the start of the app.
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    let before = state_of(dir.path());
    let send = |app: &mut EasyHarvest, msg| drop(app.update(Message::Setup(msg)));
    for page in [Page::Stats, Page::Settings] {
        app.page = page.clone();
        send(&mut app, SetupMsg::CountFrom(2020));
        assert_eq!(app.setup.step, None, "not the year of the button");
        send(&mut app, SetupMsg::CountFrom(2024));
        assert_eq!(app.setup.step, Some(SetupStep::Start));
        let texts = shown(&app).await;
        for text in [
            "Before 2024",
            "The app counts from 1 January 2024. What did you have left on 31 December 2023?",
            "Earlier years are not calculated any more.",
        ] {
            assert!(texts.iter().any(|shown| shown == text), "{text}: {texts:?}");
        }
        let used = "The app has used these values until now.";
        assert!(!texts.iter().any(|text| text == used), "{texts:?}");
        assert_eq!(fields(&app).await, ["", ""]);
        send(&mut app, SetupMsg::Back);
        assert_eq!((app.setup.step, &app.page), (None, &page));
        assert_eq!(state_of(dir.path()), before);
    }

    for msg in [
        SetupMsg::CountFrom(2024),
        SetupMsg::OvertimeChanged("12.5".into()),
        SetupMsg::VacationChanged("3".into()),
        SetupMsg::Next,
    ] {
        send(&mut app, msg);
    }
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    let text =
        "The app counts from 1 January 2024, with 12.5 h overtime and 3 vacation days from before.";
    let texts = shown(&app).await;
    assert!(texts.iter().any(|shown| shown == text), "{texts:?}");
    drop(app.save_setup());
    assert_eq!((app.setup.error.clone(), app.setup.step), (None, None));
    assert_eq!(app.settings.first_work_day, Some(d(2024, 1, 1)));
    let into = app.year_inputs(Person::Own, 2024).unwrap().carried;
    assert_eq!((into.overtime_hours, into.vacation_days), (12.5, 3.0));
    assert_eq!(app.empty_years_text(Person::Own), None);
}

/// The other answer: the day is typed, and nothing is left from before.
#[test]
fn a_first_day_in_the_year_of_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    give(&mut app, Person::Own, TWO_EMPTY);
    for msg in [
        SetupMsg::CountFrom(2024),
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged("01.03.2024".into()),
        SetupMsg::Next,
    ] {
        drop(app.update(Message::Setup(msg)));
    }
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    drop(app.save_setup());
    assert_eq!(app.settings.first_work_day, Some(d(2024, 3, 1)));
}

/// "Yes" on the page behind "Change" saves nothing yet, although a start day is known.
#[test]
fn a_change_of_the_week_leads_back_to_the_page_of_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    give(&mut app, Person::Own, TWO_EMPTY);
    app.save_settings_or_warn();
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    let before = state_of(dir.path());
    for msg in [
        SetupMsg::CountFrom(2024),
        SetupMsg::OvertimeChanged("12.5".into()),
        SetupMsg::VacationChanged("3".into()),
        SetupMsg::Next,
        SetupMsg::ChangeOn(SetupStep::Work),
        SetupMsg::WeekChanged("40".into()),
        SetupMsg::FitsMe,
    ] {
        drop(app.update(Message::Setup(msg)));
    }
    assert_eq!(app.setup.error, None);
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    assert_eq!(app.setup.start.overtime_input, "12.5");
    assert_eq!(state_of(dir.path()), before);
}
