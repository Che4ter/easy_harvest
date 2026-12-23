//! The card of a team member in the settings.

use crate::app::drawn::{shown, texts_in};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::pensum::entry_mut;
use crate::app::tests::team_member;
use crate::app::{EasyHarvest, Message, Page, Person, TeamMsg};
use easy_harvest_core::state::pensum_history::ComputedCarryover;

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

/// A figure into this year counts for them, and a start day on 1 January would remove it.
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
                calculated_with: None,
            };
            wheatley.carryover = [(into, result)].into();
        })
        .unwrap();
        assert_eq!(count(&shown(&app).await, NO_START), times, "{into}: {days}");
    }
}
