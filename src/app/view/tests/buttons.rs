//! The buttons on a card are recognisable as buttons.

use iced::{Rectangle, Size, window};

use crate::app::drawn::{Picture, drawn_in, drawn_on};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::tests::team_member;
use crate::app::{
    EasyHarvest, ExtraVacationMsg, Message, Page, PensumMsg, Person, StatsMsg, TeamMsg,
};
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

/// How far a border is from the colour of the card, of 255.
const VISIBLE: u32 = 40;

/// Whether the left edge of the button with this `text` stands out from the card around it.
fn has_border(picture: &Picture, (label, text): &(String, Rectangle)) -> bool {
    // The border lies inside the padding, which is wider in a switch.
    let is_switch = ["Turn on", "Disabled"].contains(&label.as_str());
    let padding = if is_switch { 14.0 } else { 12.0 };
    let button = Rectangle::new(text.position(), text.size()).expand([0.0, padding]);
    let Rectangle { x, y, .. } = button.snap().unwrap();
    let [x, y] = [x, y + 8].map(|pixel| usize::try_from(pixel).unwrap());
    let row = &picture[y];
    let card = row[x - 4];
    // Between two pixels the border is half in each.
    let edge = row[x - 1..=x + 1].iter().map(|pixel| {
        let channels = pixel.iter().zip(card);
        channels.map(|(a, b)| u32::from(a.abs_diff(b))).max()
    });
    edge.flatten().sum::<u32>() >= VISIBLE
}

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
    app.project_tracking.entries_year = Some(app.project_tracking.year);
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
            let button = texts.iter().find(|(text, _)| text == label).unwrap();
            if !has_border(&picture, button) {
                without.push(label);
            }
        }
    }
    assert!(without.is_empty(), "{without:?}");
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
            let button = texts.iter().rfind(|(text, _)| text == label).unwrap();
            assert!(button.1.y < page.height, "{label}");
            if !has_border(&picture, button) {
                without.push(label);
            }
        }
    }
    assert!(without.is_empty(), "{without:?}");
}

/// The card of a member in the settings, first with its forms closed.
#[tokio::test]
async fn the_buttons_of_a_members_card_have_a_visible_border() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![team_member(11, "Chell")];
    app.reload_history();
    app.page = Page::Settings;
    let chell = Person::Member(11);
    let closed = [
        "+ Pensum change",
        "Save",
        "\u{21ba} Recalculate All",
        "+ Add Adjustment",
        "+ Add days",
    ];
    let mut faint = Vec::new();
    for (open, labels) in [
        (None, &closed[..]),
        (
            Some(Message::Team(TeamMsg::AdjShowForm(11))),
            &["Cancel", "Save"],
        ),
        (
            Some(Message::ExtraVacation(ExtraVacationMsg::Open(chell))),
            &["Cancel", "Save"],
        ),
        (
            Some(Message::Pensum(PensumMsg::AddOpen(chell))),
            &["Cancel"],
        ),
    ] {
        drop(open.map(|open| app.update(open)));
        let view = app.view(window::Id::unique());
        let (texts, picture) = drawn_on(view, Size::new(520.0, 6000.0)).await;
        let card = texts.iter().position(|(text, _)| text.starts_with("Chell"));
        let card = &texts[card.unwrap()..];
        for label in labels {
            let buttons: Vec<_> = card.iter().filter(|(text, _)| text == label).collect();
            assert!(!buttons.is_empty(), "{label}: {card:?}");
            if buttons.iter().any(|button| !has_border(&picture, button)) {
                faint.push(*label);
            }
        }
    }
    assert!(faint.is_empty(), "{faint:?}");
}

/// Also with something beside it: a long error keeps to the left of the button.
#[tokio::test]
async fn every_save_button_of_the_settings_ends_at_the_edge_of_its_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = super::settings_page(dir.path());
    app.settings.account_id = "1".into();
    let long = "This day is more than a year away. Check the year. ".repeat(3);
    for (is_saved, error) in [(false, None), (true, None), (false, Some(long.trim()))] {
        app.settings_form.saved.profile = is_saved;
        app.settings_form.profile_error = error.map(ToOwned::to_owned);
        for width in [480.0, 520.0] {
            let page = Size::new(width, 3000.0);
            let texts = drawn_on(app.view(window::Id::unique()), page).await.0;
            let buttons = texts.iter().filter(|(text, _)| text == "Save");
            let buttons: Vec<_> = buttons.map(|(_, at)| *at).collect();
            assert!(buttons.len() >= 2, "{texts:?}");
            let ends = buttons.iter().map(|at| at.x + at.width);
            let ends: Vec<_> = ends.collect();
            assert!(
                ends.iter().all(|end| (end - ends[0]).abs() < 0.01),
                "{width}: {ends:?}"
            );
            let beside = texts
                .iter()
                .find(|(text, _)| text == "Saved!" || Some(text.as_str()) == error);
            assert_eq!(beside.is_some(), is_saved || error.is_some());
            if let Some((text, at)) = beside {
                assert!(at.x + at.width < buttons[0].x - 18.0, "{text}: {at:?}");
            }
        }
    }
}
