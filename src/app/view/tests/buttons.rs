//! The buttons on a card are recognisable as buttons.

use iced::{Rectangle, Size, window};

use crate::app::drawn::{Picture, drawn_in, drawn_on};
use crate::app::tests::team_member;
use crate::app::{EasyHarvest, ExtraVacationMsg, Message, Page, Person};
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

/// The border has another colour than the card around it.
#[tokio::test]
async fn a_button_on_a_card_has_a_visible_border() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![team_member(11, "Chell")];
    let budget = ProjectBudget {
        id: 1,
        name: "Test Chamber 17".into(),
        budget_hours: 50.0,
        project_ids: vec![10],
        task_ids: Vec::new(),
        scope: BudgetScope::Me,
    };
    app.project_tracking
        .budgets
        .budgets_for_mut(app.project_tracking.year)
        .push(budget);
    app.recompute_project_tracking_summaries();
    app.settings.holiday_task_ids = vec![99];
    app.vacation.year = app.now.date().year();
    for msg in [
        ExtraVacationMsg::Open(Person::Own),
        ExtraVacationMsg::DaysChanged("5".into()),
        ExtraVacationMsg::NoteChanged("cake".into()),
        ExtraVacationMsg::Save,
    ] {
        drop(app.update(Message::ExtraVacation(msg)));
    }

    let mut without = Vec::new();
    for (page, labels) in [
        (Page::Team, &["Impersonate"][..]),
        (Page::ProjectTracking, &["Edit", "Hide", "Delete"]),
        (Page::Vacation, &["Delete"]),
    ] {
        app.page = page;
        let (texts, picture) = drawn_in(app.view(window::Id::unique()), 520.0).await;
        for label in labels {
            let (_, text) = texts.iter().find(|(text, _)| text == label).unwrap();
            if !has_border(&picture, *text) {
                without.push(label);
            }
        }
    }
    assert!(without.is_empty(), "{without:?}");
}

/// Whether the button around `text` has a border of another colour than the card.
fn has_border(picture: &Picture, text: Rectangle) -> bool {
    // The padding of a button is 12 px, that of a switch 14; the border lies inside.
    let button = Rectangle::new(text.position(), text.size()).expand([0.0, 12.0]);
    let Rectangle { x, y, .. } = button.snap().unwrap();
    let [x, y] = [x, y + 8].map(|pixel| usize::try_from(pixel).unwrap());
    let row = &picture[y];
    let card = row[x - 4];
    row[x - 3..=x + 1].iter().any(|pixel| *pixel != card)
}

#[tokio::test]
async fn the_buttons_on_the_settings_cards_have_one_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = super::settings_page(dir.path());
    app.settings.account_id = "1".into();
    app.harvest_user_is_admin = true;
    let mut without = Vec::new();
    // Turned on, team lead mode has the list of users in place of the hint.
    for (is_lead, labels) in [
        (
            false,
            &[
                "+ Pensum change",
                "↺ Recalculate All",
                "Browse…",
                "Dismiss",
                "Log out",
                "Turn on",
                "Disabled",
            ][..],
        ),
        (true, &["↺ Refresh directory", "+ Add"]),
    ] {
        app.settings.team_lead_mode = is_lead;
        // All of the page at once.
        let page = Size::new(520.0, 3000.0);
        let (texts, picture) = drawn_on(app.view(window::Id::unique()), page).await;
        for label in labels {
            // The templates have an orange "+ Add" as well, further up.
            let (_, text) = texts.iter().rfind(|(text, _)| text == label).unwrap();
            assert!(text.y < page.height, "{label}");
            if !has_border(&picture, *text) {
                without.push(label);
            }
        }
    }
    assert!(without.is_empty(), "{without:?}");
}
