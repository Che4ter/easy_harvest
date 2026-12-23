//! The buttons that open a form.

use crate::app::drawn::{double_click, shown};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::{EasyHarvest, Page};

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
