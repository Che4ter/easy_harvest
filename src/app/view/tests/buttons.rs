//! The buttons on a card are recognisable as buttons.

use iced::{Rectangle, window};

use crate::app::drawn::drawn_in;
use crate::app::tests::team_member;
use crate::app::{EasyHarvest, ExtraVacationMsg, Message, Page, Person, StatsMsg};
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
    for msg in [
        StatsMsg::ShowAdjForm,
        StatsMsg::AdjDateChanged(app.now.date().swiss()),
        StatsMsg::AdjHoursChanged("2".into()),
        StatsMsg::AdjReasonChanged("cake".into()),
        StatsMsg::AdjSubmit,
    ] {
        drop(app.update(Message::Stats(msg)));
    }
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
        (Page::Stats, &["Delete"]),
    ] {
        app.page = page;
        let (texts, picture) = drawn_in(app.view(window::Id::unique()), 520.0).await;
        for label in labels {
            let (_, text) = texts.iter().find(|(text, _)| text == label).unwrap();
            // The padding of the button is 12 px, its border lies inside.
            let button = Rectangle::new(text.position(), text.size()).expand([0.0, 12.0]);
            let Rectangle { x, y, .. } = button.snap().unwrap();
            let [x, y] = [x, y + 8].map(|pixel| usize::try_from(pixel).unwrap());
            let row = &picture[y];
            let card = row[x - 4];
            if row[x - 1..=x + 1].iter().all(|pixel| *pixel == card) {
                without.push(label);
            }
        }
    }
    assert!(without.is_empty(), "{without:?}");
}
