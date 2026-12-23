//! The card of a team member in the settings.

use crate::app::drawn::{shown, texts_in};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::tests::team_member;
use crate::app::{EasyHarvest, Message, Page, TeamMsg};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;

const NO_START: &str = "No start day: nothing is carried over for this person. Enter the day they started, or 1 January of this year.";

/// The settings of a team lead with Wheatley in the team.
fn with_wheatley(dir: &std::path::Path) -> EasyHarvest {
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
        let at = texts.iter().find(|(text, _)| text == NO_START).unwrap().1;
        assert!(at.x + at.width <= width - 20.0, "{width}: {at:?}");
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

/// One name for the day, on the card and in the profile.
#[tokio::test]
async fn the_start_day_has_the_same_name_as_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let app = with_wheatley(dir.path());
    let texts = shown(&app).await;
    assert_eq!(count(&texts, "Counts from"), 2, "{texts:?}");
    assert_eq!(count(&texts, "First work day"), 0);
}

/// Whoever was there before the app must not get a share of the days for the year they are in.
#[tokio::test]
async fn the_start_day_is_explained_as_in_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_wheatley(dir.path());
    app.team_settings.member_mut(9).unwrap().first_work_day =
        easy_harvest_core::time::Date::new(2025, 1, 1);
    let own = "The day you started, or 1 January of the year from which the app shall count.";
    let theirs = "The day they started, or 1 January of the year from which the app shall count.";
    for width in [480.0, 520.0] {
        let texts = texts_in(app.view(iced::window::Id::unique()), width).await;
        for wanted in [own, theirs] {
            let (_, at) = texts.iter().find(|(text, _)| text == wanted).unwrap();
            assert!(at.x + at.width <= width - 20.0, "{width}: {at:?}");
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
