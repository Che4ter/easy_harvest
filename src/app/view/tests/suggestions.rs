//! The projects offered below the search field of a new entry.

use iced::{Size, window};

use crate::app::drawn::draw;
use crate::app::harvest_stub::assignment;
use crate::app::{EasyHarvest, EntryForm, Page};

/// The list is as high as a few rows and scrolls to the others.
#[tokio::test]
async fn many_matching_projects_scroll_in_a_low_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.page = Page::Day;
    let names = (10..20).map(|id| assignment(id, &format!("Test Chamber {id}"), 1));
    app.assignments = names.collect();
    app.assignments_load = crate::app::AssignmentsLoad::Loaded;
    app.recompute_task_list();
    app.recompute_project_options();
    let mut form = EntryForm::new();
    form.project_query = "Chamber".into();
    app.entry_form = Some(form);
    let view = app.view(window::Id::unique());
    let drawn = draw(view, Size::new(520.0, 3000.0)).await;
    // The text of a row of the list, from the client on.
    let last = "C > Test Chamber 19 — T1";
    let (seen, all) = drawn.list_around(last);
    assert!(seen.height <= 210.0, "{seen:?}");
    assert!(all.height > seen.height + 0.5, "{all:?} in {seen:?}");
}
