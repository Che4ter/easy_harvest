//! The card of a team member in the settings.

use super::not_loaded;
use crate::app::drawn::{all, fields, fields_in, place, room_on_the_right, shown, texts_in};
use crate::app::harvest_stub::{NOBODY, connected, type_adjustment};
use crate::app::pensum::entry_mut;
use crate::app::tests::team_member;
use crate::app::{
    AdjustmentMsg, EasyHarvest, Message, NavMsg, Page, PensumMsg, Person, SettingsMsg, StatsMsg,
    TeamMsg,
};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::state::pensum_history::ComputedCarryover;

const THEIR_DAY: &str =
    "The day they started, or 1 January of the year from which the app shall count.";
const NO_START: &str = "No start day: nothing is carried over for this person. Enter the day they started, or 1 January of this year.";

/// The settings of a team lead with Wheatley in the team.
pub(super) fn with_wheatley(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.page = Page::Settings;
    app.settings.team_lead_mode = true;
    app.team_settings.members.push(team_member(9, "Wheatley"));
    app
}

fn count(texts: &[String], wanted: &str) -> usize {
    texts.iter().filter(|text| *text == wanted).count()
}

#[tokio::test]
async fn a_member_without_a_start_day_has_a_text_until_one_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    assert_eq!(count(&shown(&app).await, NO_START), 1);
    for width in [480.0, 520.0] {
        let texts = texts_in(app.view(iced::window::Id::unique()), width).await;
        let at = place(&texts, NO_START);
        // As much room right of it as left.
        assert!(room_on_the_right(at, at.x, width), "{width}: {at:?}");
    }
    drop(app.update(Message::Team(TeamMsg::FirstWorkDayInputChanged(
        9,
        "01.01.2025".into(),
    ))));
    assert_eq!(count(&shown(&app).await, NO_START), 1, "it is only typed");
    drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(9))));
    assert!(
        app.team_settings
            .member(9)
            .unwrap()
            .first_work_day
            .is_some()
    );
    assert_eq!(count(&shown(&app).await, NO_START), 0);
}

/// Also in the narrowest window, where the example "DD.MM.YYYY" was cut in one of them.
#[tokio::test]
async fn the_fields_for_a_day_are_equally_wide_on_the_settings_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    let days = ["01.01.2025", "02.01.2025", "03.01.2025", "04.01.2025"];
    let [profile, pensum, start, adjustment] = days.map(str::to_owned);
    for message in [
        Message::Settings(SettingsMsg::FirstWorkDayChanged(profile)),
        Message::Pensum(PensumMsg::AddOpen(Person::Own)),
        Message::Pensum(PensumMsg::DateChanged(pensum)),
        Message::Team(TeamMsg::FirstWorkDayInputChanged(9, start)),
    ] {
        drop(app.update(message));
    }
    type_adjustment(&mut app, Person::Member(9), [&adjustment, "2", "cake"]);
    for width in [480.0, 520.0] {
        let fields = fields_in(&app, width).await;
        let widths = days.map(|day| place(&fields, day).width);
        let is_equal = |one: &f32| (one - widths[0]).abs() < 0.1;
        assert!(widths.iter().all(is_equal), "{widths:?}");
    }
}

/// One name for the day, on the card and in the profile.
#[tokio::test]
async fn the_start_day_has_the_same_name_as_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let app = with_wheatley(dir.path());
    let texts = shown(&app).await;
    assert_eq!(count(&texts, "Counts from"), 2, "{texts:?}");
    assert_eq!(count(&texts, "First work day"), 0);
}

/// A figure into this year counts for them, and a start day on 1 January would remove it: then the
/// card does not ask for one.
#[tokio::test]
async fn the_text_is_only_there_while_nothing_is_carried_into_this_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    let this = app.now.date().year();
    for (into, days, times) in [(this - 1, 3.0, 1), (this, 0.0, 1), (this, 3.0, 0)] {
        app.change_history(|history| {
            let wheatley = entry_mut(history, Person::Member(9)).unwrap();
            let result = ComputedCarryover {
                vacation_days: days,
                overtime_hours: 0.0,
                adopted: true,
                vacation_days_per_year: None,
                stale: false,
                calculated_with: None,
            };
            wheatley.carryover = [(into, result)].into();
        })
        .unwrap();
        let texts = shown(&app).await;
        assert_eq!(count(&texts, NO_START), times, "{into}: {days}");
        assert_eq!(count(&texts, THEIR_DAY), 0, "{into}: {days}");
    }
}

/// Whoever was there before the app must not get a share of the days for the year they are in.
#[tokio::test]
async fn the_start_day_is_explained_as_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    let start = easy_harvest_core::time::Date::new(2025, 1, 1);
    app.team_settings.member_mut(9).unwrap().first_work_day = start;
    app.settings.first_work_day = start;
    let own = "The day you started, or 1 January of the year from which the app shall count.";
    for width in [480.0, 520.0] {
        let texts = texts_in(app.view(iced::window::Id::unique()), width).await;
        for wanted in [own, THEIR_DAY] {
            let at = place(&texts, wanted);
            // As much room right of it as left.
            assert!(room_on_the_right(at, at.x, width), "{width}: {at:?}");
        }
    }
}

/// 12.46 hours are 12.46 hours on every page.
#[tokio::test]
async fn overtime_has_two_decimals_on_every_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    let carryover = YearCarryover {
        overtime_hours: 12.46,
        ..Default::default()
    };
    app.settings.carryover.insert(2025, carryover.clone());
    let wheatley = app.team_settings.member_mut(9).unwrap();
    wheatley.carryover.insert(2025, carryover);
    let texts = shown(&app).await;
    assert_eq!(count(&texts, "+12.46h"), 1, "{texts:?}");
    assert_eq!(count(&texts, "+12.46h OT"), 1, "{texts:?}");
}

/// The user's form and those of two members are open at the same time. Closing one leaves the
/// others.
#[tokio::test]
async fn several_open_forms_for_adjustments_keep_their_texts() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    app.team_settings.members.push(team_member(11, "GLaDOS"));
    let own = ["10.01.2025", "2", "cake"];
    let wheatley = ["11.01.2025", "-3", "moon"];
    let glados = ["12.01.2025", "4.5", "neurotoxin"];
    type_adjustment(&mut app, Person::Own, own);
    type_adjustment(&mut app, Person::Member(9), wheatley);
    type_adjustment(&mut app, Person::Member(11), glados);
    let are_in = |shown: &[String], typed: [&str; 3]| shown.windows(3).any(|three| three == typed);

    let cards = fields(&app).await;
    assert!(are_in(&cards, wheatley), "{cards:?}");
    assert!(are_in(&cards, glados), "{cards:?}");
    assert!(!are_in(&cards, own), "{cards:?}");
    drop(app.update(Message::Adjustment(
        Person::Member(9),
        AdjustmentMsg::Cancel,
    )));
    let cards = fields(&app).await;
    assert!(!are_in(&cards, wheatley), "{cards:?}");
    assert!(are_in(&cards, glados), "{cards:?}");

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));
    let loaded = not_loaded::overtime(&app);
    drop(app.update(loaded));
    assert_eq!(fields(&app).await, own);
}

/// The user's own form belongs to the year of the page.
#[tokio::test]
async fn another_year_or_person_on_the_overtime_page_leaves_the_form_on_the_card() {
    for message in [
        Message::Stats(StatsMsg::YearPrev),
        Message::Team(TeamMsg::ImpersonationStart(9)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_wheatley(dir.path());
        type_adjustment(&mut app, Person::Own, ["10.01.2025", "2", "cake"]);
        type_adjustment(&mut app, Person::Member(9), ["11.01.2025", "-3", "moon"]);
        drop(app.update(message));
        assert_ne!(app.page_with_form(), Some(Page::Stats));
        drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
        let card = fields(&app).await;
        assert!(card.iter().any(|text| text == "moon"), "{card:?}");
    }
}

#[tokio::test]
async fn the_date_of_an_adjustment_is_written_as_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    let wheatley = app.team_settings.member_mut(9).unwrap();
    let list = wheatley.overtime_adjustments.adjustments_for_mut(2025);
    list.push(OvertimeAdjustment {
        id: 0,
        date: "2025-01-10".into(),
        hours: 1.0,
        reason: "cake".into(),
    });
    let texts = shown(&app).await;
    assert_eq!(count(&texts, "10.01.2025"), 1, "{texts:?}");
    assert_eq!(count(&texts, "2025-01-10"), 0, "{texts:?}");
}

/// Full time of 50 hours a week is the first day with two digits before the point. The widest row
/// has a date, "planned" and both buttons.
#[tokio::test]
async fn ten_hours_a_day_stay_on_one_line_of_the_pensum_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    app.settings.total_weekly_hours = 50.0;
    let who = Person::Member(9);
    let planned = [
        PensumMsg::AddOpen(who),
        PensumMsg::DateChanged("01.02.2025".into()),
        PensumMsg::PercentageChanged("100".into()),
        PensumMsg::Save,
    ];
    for message in planned {
        drop(app.update(Message::Pensum(message)));
    }
    for width in [480.0, 520.0] {
        let texts = texts_in(app.view(iced::window::Id::unique()), width).await;
        let one_line = place(&texts, "100 %").height;
        let hours = all(&texts, "10.00 h/day");
        assert_eq!(hours.len(), 3, "own, and two of Wheatley: {texts:?}");
        let row = ["from 01.02.2025", "planned"].map(|text| place(&texts, text));
        for at in hours.into_iter().chain(row) {
            assert!(at.height < one_line + 0.5, "{width}: {at:?}");
        }
        let delete = place(&texts, "Delete");
        assert!(room_on_the_right(delete, 0.0, width), "{width}: {delete:?}");
    }
}
