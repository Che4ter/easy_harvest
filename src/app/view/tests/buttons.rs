//! The buttons on a card are recognisable as buttons.

use iced::{Rectangle, Size, window};

use crate::app::drawn::{Drawn, Picture, draw};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::project_tracking::EntriesKnown;
use crate::app::tests::team_member;
use crate::app::{
    EasyHarvest, ExtraVacationMsg, Message, Page, PensumMsg, Person, ProjectTrackingMsg, StatsMsg,
    TeamMsg,
};
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

/// How far a border is from the colour of the card, of 255.
const VISIBLE: u32 = 40;

/// Whether the left edge of `button` stands out from the card around it.
fn has_border(picture: &Picture, button: Rectangle) -> bool {
    let middle = Rectangle {
        y: button.center_y(),
        ..button
    };
    let Rectangle { x, y, .. } = middle.snap().unwrap();
    let [x, y] = [x, y].map(|pixel| usize::try_from(pixel).unwrap());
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
    let year = app.project_tracking.year;
    app.project_tracking.entries_known = EntriesKnown::Year(year);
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
        let drawn = draw(app.view(window::Id::unique()), Size::new(520.0, 720.0)).await;
        for label in labels {
            if !has_border(&drawn.picture, drawn.button(label)) {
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
        let drawn = draw(app.view(window::Id::unique()), page).await;
        for label in labels {
            // The templates have an orange "+ Add" as well, further up.
            let button = *drawn.buttons(label).last().unwrap();
            assert!(button.y < page.height, "{label}");
            if !has_border(&drawn.picture, button) {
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
        let drawn = draw(view, Size::new(520.0, 6000.0)).await;
        let name = |(text, _): &&(String, Rectangle)| text.starts_with("Chell");
        let card = drawn.texts.iter().find(name).unwrap().1;
        for label in labels {
            let mut buttons = drawn.buttons(label);
            buttons.retain(|button| button.y > card.y);
            assert!(!buttons.is_empty(), "{label}: {:?}", drawn.texts);
            if buttons
                .iter()
                .any(|button| !has_border(&drawn.picture, *button))
            {
                faint.push(*label);
            }
        }
    }
    assert!(faint.is_empty(), "{faint:?}");
}

/// Whether the answer `label` is not the chosen one, which is orange up to its edge, and has a
/// visible border.
fn is_off_with_border(drawn: &Drawn, label: &str) -> bool {
    let button = drawn.button(label);
    let [x, y] = [button.x + 4.0, button.center_y()].map(f32::floor);
    let at = Rectangle::with_size(Size::new(x, y)).snap().unwrap();
    let [x, y] = [at.width, at.height].map(|pixel| usize::try_from(pixel).unwrap());
    let is_orange = drawn.picture[y][x] == crate::ui::theme::ACCENT.into_rgba8()[..3];
    !is_orange && has_border(&drawn.picture, button)
}

#[tokio::test]
async fn an_answer_of_the_vacation_form_that_can_be_chosen_has_a_visible_border() {
    let dir = tempfile::tempdir().unwrap();
    let app = super::rows::vacation(dir.path());
    let view = app.view(window::Id::unique());
    let drawn = draw(view, Size::new(520.0, 2000.0)).await;
    let is_off = |label: &str| is_off_with_border(&drawn, label);
    assert_eq!(["Half day", "T2"].map(is_off), [true, true]);
}

#[tokio::test]
async fn the_answer_of_the_budget_form_that_can_be_chosen_has_a_visible_border() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = super::rows::projects(dir.path());
    drop(app.update(Message::ProjectTracking(ProjectTrackingMsg::ShowForm)));
    let mut found = Vec::new();
    for (scope, off) in [
        (BudgetScope::Me, "Me + team"),
        (BudgetScope::MeAndTeam, "Me"),
    ] {
        let chosen = ProjectTrackingMsg::ScopeChanged(scope);
        drop(app.update(Message::ProjectTracking(chosen)));
        let view = app.view(window::Id::unique());
        let drawn = draw(view, Size::new(520.0, 2000.0)).await;
        found.push(is_off_with_border(&drawn, off));
    }
    assert_eq!(found, [true, true]);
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
            let drawn = draw(app.view(window::Id::unique()), page).await;
            let (texts, buttons) = (&drawn.texts, drawn.buttons("Save"));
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
                assert!(at.x + at.width < buttons[0].x, "{text}: {at:?}");
            }
        }
    }
}
