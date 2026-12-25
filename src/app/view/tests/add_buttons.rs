//! The buttons that open a form.

use super::focus::entry_form;
use super::not_loaded;
use crate::app::drawn::{double_click, draw, said_by, shown, texts_in};
use crate::app::harvest_stub::{NOBODY, answer_to, connected};
use crate::app::{AccountRequest, EasyHarvest, Message, Page, ProjectTrackingMsg};
use crate::ui::theme::FONT_REGULAR;
use crate::ui::vacation_view::TO_EXAMPLE;

/// A page, the button that opens its form, and whether that is open.
type Case = (Page, &'static str, fn(&EasyHarvest) -> bool);

const FORMS: [Case; 3] = [
    (Page::Vacation, "+ Add", |app| app.vacation.form.is_some()),
    (Page::ProjectTracking, "+ Add manual budget", |app| {
        app.project_tracking.form.is_some()
    }),
    (Page::Settings, "+ Add", |app| app.template_form.open),
];

fn opened(dir: &std::path::Path, page: Page) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.holiday_task_ids = vec![1];
    app.page = page;
    app.recompute_vacation_summary();
    app
}

/// The second click finds no "Cancel" there; that is in the form.
#[tokio::test]
async fn a_double_click_opens_the_form_and_leaves_it_open() {
    for (page, add, is_open) in FORMS {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path(), page.clone());
        double_click(&mut app, add).await;
        assert!(is_open(&app), "{page:?}");
        let texts = shown(&app).await;
        let count = |wanted: &str| texts.iter().filter(|text| *text == wanted).count();
        assert_eq!((count(add), count("Cancel")), (0, 1), "{page:?}: {texts:?}");

        double_click(&mut app, "Cancel").await;
        assert!(!is_open(&app), "{page:?}");
        assert!(shown(&app).await.iter().any(|text| text == add));
    }
}

/// Its result needs a place.
#[tokio::test]
async fn the_form_of_a_running_vacation_booking_cannot_be_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), Page::Vacation);
    double_click(&mut app, "+ Add").await;
    app.vacation.form.as_mut().unwrap().submitting = true;
    double_click(&mut app, "Cancel").await;
    assert!(app.vacation.form.is_some());
}

#[tokio::test]
async fn the_buttons_of_a_running_vacation_booking_are_switched_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), Page::Vacation);
    double_click(&mut app, "+ Add").await;
    for label in ["Add vacation", "Cancel"] {
        assert_eq!(said_by(&app, label).await.len(), 1, "{label}");
    }
    app.vacation.form.as_mut().unwrap().submitting = true;
    for label in ["Adding…", "Cancel"] {
        assert!(said_by(&app, label).await.is_empty(), "{label}");
    }
}

#[tokio::test]
async fn the_buttons_of_an_entry_that_is_being_saved_are_switched_off() {
    const BUTTONS: [&str; 3] = ["Cancel", "▶  Start Timer", "Add Entry"];
    let dir = tempfile::tempdir().unwrap();
    let mut app = entry_form(dir.path(), true);
    for label in BUTTONS {
        assert_eq!(said_by(&app, label).await.len(), 1, "{label}");
    }
    app.entry_form.as_mut().unwrap().submitting = true;
    for label in BUTTONS {
        assert!(said_by(&app, label).await.is_empty(), "{label}");
    }
}

#[tokio::test]
async fn refresh_is_switched_off_while_the_page_loads() {
    const REFRESH: &str = "↻  Refresh";
    type Answer = fn(&EasyHarvest) -> Message;
    let budgets: Answer = |app| {
        let none = ProjectTrackingMsg::ManagedLoaded(Ok(None));
        answer_to(app, AccountRequest::Budgets, Message::ProjectTracking(none))
    };
    let cases: [(Page, &str, Answer); 4] = [
        (Page::Vacation, REFRESH, |app| {
            not_loaded::vacation(app, Ok(Vec::new()))
        }),
        (Page::Billable, REFRESH, |app| {
            not_loaded::billable(app, Ok(Vec::new()))
        }),
        (Page::Stats, "Syncing…", not_loaded::overtime),
        (Page::ProjectTracking, REFRESH, budgets),
    ];
    for (page, while_loading, answer) in cases {
        let dir = tempfile::tempdir().unwrap();
        let mut app = not_loaded::opened(dir.path(), &page);
        assert!(said_by(&app, while_loading).await.is_empty(), "{page:?}");
        let answer = answer(&app);
        drop(app.update(answer));
        assert_eq!(said_by(&app, REFRESH).await.len(), 1, "{page:?}");
    }
}

#[tokio::test]
async fn the_example_in_an_empty_date_field_is_not_cut() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), Page::Vacation);
    double_click(&mut app, "+ Add").await;
    app.vacation.form.as_mut().unwrap().to_input = "the last day".into();
    let example = iced::widget::text(TO_EXAMPLE).font(FONT_REGULAR).size(13);
    let needed = texts_in(example.into(), 2000.0).await[0].1.width;
    for width in [480.0, 520.0] {
        let size = iced::Size::new(width, 1600.0);
        let drawn = draw(app.view(iced::window::Id::unique()), size).await;
        let to = drawn
            .fields
            .iter()
            .find(|(text, ..)| text == "the last day");
        let field = to.unwrap().2.width;
        assert!(needed <= field, "{needed} in {field} at {width}");
    }
}
