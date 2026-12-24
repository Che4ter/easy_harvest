use super::super::drawn::{draw, shown};
use super::super::harvest_stub::{NOBODY, assignment, connected};
use super::super::{Message, NavMsg, Page, ProjectTrackingMsg, SettingsMsg};
use super::*;
use easy_harvest_core::budget_split::ManagedBudget;
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};
use easy_harvest_core::time::Date;
use iced::{Size, window};

const HANDLE: &str = "••\n••\n••";

fn managed(project_id: i64, project: &str, client: &str) -> ManagedBudget {
    ManagedBudget {
        project_id,
        project_name: project.into(),
        client_name: client.into(),
        budget_hours: 100.0,
        spent_hours: 10.0,
        remaining_hours: 90.0,
        is_monthly: false,
        budget_by: "project".into(),
        personal: false,
    }
}

const CHAMBER: CardKey = CardKey::Harvest(17);
const CENTER: CardKey = CardKey::Harvest(20);
const PATENT: CardKey = CardKey::Harvest(30);
const CAKE: CardKey = CardKey::Manual(1);

/// Three projects and the manual budget "Cake fund" of "Crème fraîche", in this order; the
/// Enrichment Center is hidden.
fn projects_page(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.page = Page::ProjectTracking;
    app.assignments = vec![assignment(40, "Crème fraîche", 1)];
    app.assignments[0].client.name = "Bakery".into();
    let projects = &mut app.project_tracking;
    projects.managed = vec![
        managed(17, "Test Chamber 17", "Aperture Science"),
        managed(20, "Enrichment Center", "Aperture Science"),
        managed(30, "Portal patent dispute", "Black Mesa"),
    ];
    let year = projects.year;
    projects.budgets.budgets_for_mut(year).push(ProjectBudget {
        id: 1,
        name: "Cake fund".into(),
        budget_hours: 50.0,
        project_ids: vec![40],
        task_ids: Vec::new(),
        scope: BudgetScope::Me,
    });
    projects.layout.order = vec![PATENT, CENTER, CAKE, CHAMBER];
    projects.layout.set_hidden(CENTER, true);
    app
}

fn send(app: &mut EasyHarvest, message: ProjectTrackingMsg) {
    drop(app.update(Message::ProjectTracking(message)));
}

fn search(app: &mut EasyHarvest, text: &str) {
    send(app, ProjectTrackingMsg::SearchChanged(text.into()));
}

/// Whether `part` is one of the texts.
fn has(texts: &[String], part: &str) -> bool {
    texts.iter().any(|text| text == part)
}

#[test]
fn the_cards_are_filtered_by_all_their_names() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path());
    for (text, visible, hidden) in [
        ("", vec![PATENT, CAKE, CHAMBER], vec![CENTER]),
        ("   ", vec![PATENT, CAKE, CHAMBER], vec![CENTER]),
        // The project, the client, the name of a budget and the projects inside it.
        ("chamber", vec![CHAMBER], vec![]),
        ("MESA", vec![PATENT], vec![]),
        ("cake", vec![CAKE], vec![]),
        ("creme", vec![CAKE], vec![]),
        ("bakery", vec![CAKE], vec![]),
        // Hidden ones are found too, and the order stays.
        ("aperture", vec![CHAMBER], vec![CENTER]),
        ("center", vec![], vec![CENTER]),
        ("e", vec![PATENT, CAKE, CHAMBER], vec![CENTER]),
        ("science 17 test", vec![CHAMBER], vec![]),
        ("science 17 mesa", vec![], vec![]),
    ] {
        search(&mut app, text);
        assert_eq!(app.listed_cards(), (visible, hidden), "{text:?}");
    }
}

/// The text a budget form shows in place of an unknown name is no name.
#[test]
fn a_project_nobody_knows_is_not_found_by_the_words_in_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path());
    app.assignments.clear();
    search(&mut app, "assigned");
    assert_eq!(app.listed_cards(), (vec![], vec![]));
}

#[tokio::test]
async fn a_hidden_card_that_matches_is_shown_as_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path());
    let name = "Enrichment Center · Aperture Science";
    let before = shown(&app).await;
    assert!(!has(&before, name) && has(&before, "▶ Hidden (1)"));

    search(&mut app, "aperture");
    let texts = shown(&app).await;
    for part in [name, "Hidden (1)", "Unhide", "Hide"] {
        assert!(has(&texts, part), "{part}: {texts:?}");
    }
    // The other hidden cards stay folded in as before.
    search(&mut app, "");
    assert_eq!(shown(&app).await, before);
}

#[tokio::test]
async fn nothing_is_dragged_while_something_is_in_the_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path());
    assert!(has(&shown(&app).await, HANDLE));
    send(&mut app, ProjectTrackingMsg::DragStart(CHAMBER));
    assert!(app.project_tracking.drag.is_some());

    search(&mut app, "t");
    assert_eq!(app.project_tracking.drag, None, "typing ends a drag");
    assert!(!has(&shown(&app).await, HANDLE));
    send(&mut app, ProjectTrackingMsg::DragStart(CHAMBER));
    assert_eq!(app.project_tracking.drag, None);

    search(&mut app, "");
    assert!(has(&shown(&app).await, HANDLE));
}

#[tokio::test]
async fn the_page_says_when_nothing_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path());
    search(&mut app, " potato  battery ");
    let texts = shown(&app).await;
    let text = "No project matches \"potato  battery\".";
    assert!(has(&texts, text), "{texts:?}");

    // The projects are still on their way.
    app.project_tracking.managed_load = crate::app::ManagedLoad::Loading;
    let texts = shown(&app).await;
    assert!(has(&texts, "Loading…") && !has(&texts, text), "{texts:?}");
}

#[tokio::test]
async fn the_field_is_emptied_by_its_cross_and_stands_beside_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path());
    // Without a start day there is a bar with a cross of its own.
    app.settings.first_work_day = Date::new(2026, 1, 1);
    assert!(!has(&shown(&app).await, "×"));
    search(&mut app, "chamber");
    for width in [520.0, 480.0] {
        let size = Size::new(width, 720.0);
        let drawn = draw(app.view(window::Id::unique()), size).await;
        let (cross, add) = (drawn.button("×"), drawn.button("+ Add manual budget"));
        let texts = &drawn.texts;
        assert!((cross.center_y() - add.center_y()).abs() < 1.0, "{texts:?}");
        assert!(cross.x + cross.width < add.x, "{texts:?}");
        // As much room beside the button as left of the field.
        let (_, field, _) = drawn.fields[0];
        assert!(
            add.x + add.width <= width - field.x + 0.5,
            "{add:?} {field:?}"
        );
    }
}

#[test]
fn the_text_stays_until_the_account_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path());
    search(&mut app, "chamber");
    for page in [Page::Day, Page::ProjectTracking] {
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
    }
    send(&mut app, ProjectTrackingMsg::YearPrev);
    app.reload_stores_from(dir.path());
    assert_eq!(app.project_tracking.search, "chamber");
    // Nothing of it is saved, whatever else is.
    app.project_tracking.layout.set_hidden(CHAMBER, true);
    send(&mut app, ProjectTrackingMsg::UnhideCard(CENTER));
    let files = std::fs::read_dir(dir.path()).unwrap();
    let files = files
        .map(|file| file.unwrap().path())
        .filter(|path| path.is_file());
    let saved: String = files.map(|f| std::fs::read_to_string(f).unwrap()).collect();
    assert!(
        saved.contains("hidden") && !saved.contains("chamber"),
        "{saved}"
    );

    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert_eq!(app.project_tracking.search, "");
}
