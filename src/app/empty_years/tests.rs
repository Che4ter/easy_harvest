use super::*;
use crate::app::drawn::{fields, room_on_the_right, shown, texts_in};
use crate::app::harvest_stub::{NOBODY, connected, entry, have_booked};
use crate::app::pensum::tests::state_of;
use crate::app::{Clock, Message, Page, SetupMsg, SetupStep, Since, WorkDayMsg};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::{Date, Time, Zone};
use std::path::Path;

const WHEATLEY: Person = Person::Member(9);
const TEXT: &str = "Almost nothing is booked in Harvest in 2022 to 2023, so the app counts missing hours for these years.";

fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

pub(in crate::app) const TWO_EMPTY: RangeInclusive<i32> = 2022..=2023;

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

/// The past years of `who` are loaded. In those that are not `empty` a whole year of work is booked.
pub(in crate::app) fn give(app: &mut EasyHarvest, who: Person, empty: RangeInclusive<i32>) {
    let years = 2022..=2025;
    let booked = years.clone().filter(|year| !empty.contains(year));
    let booked = booked.map(|year| entry(year.into(), &format!("{year}-06-04"), 2050.0, 1, false));
    have_booked(app, who, years, &booked.collect::<Vec<_>>());
}

#[test]
fn the_text_names_the_years() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    for who in [Person::Own, WHEATLEY] {
        assert_eq!(app.empty_years_text(who), None, "nothing is loaded");
        give(&mut app, who, TWO_EMPTY);
        assert_eq!(app.empty_years_text(who).as_deref(), Some(TEXT));
        give(&mut app, who, 2022..=2022);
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
        assert_eq!(times(&app).await, 0, "nothing is loaded");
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
    give(&mut app, Person::Own, 2022..=2024);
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
    let into = app.start_into(Person::Own, 2024).unwrap();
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
