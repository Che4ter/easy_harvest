//! The Projects page with budgets, order and hidden cards of another computer.

use super::*;
use crate::app::harvest_stub::{asked, entry_json, entry_list, run, stub};
use easy_harvest_core::state::project_budgets::ProjectBudgetStore;
use easy_harvest_core::state::project_tracking_layout::CardKey::{self, Harvest as H, Manual as M};
use std::path::Path;

const ALPHA: i64 = 10;
const BETA: i64 = 20;

fn page(msg: ProjectTrackingMsg) -> Message {
    Message::ProjectTracking(msg)
}

fn send(app: &mut EasyHarvest, messages: impl IntoIterator<Item = ProjectTrackingMsg>) {
    for message in messages {
        drop(app.update(page(message)));
    }
}

/// The open Projects page of a user with the projects Alpha and Beta.
fn opened(dir: &Path, url: &str) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.assignments.push(assignment(BETA, "Beta", 1));
    app.page = Page::ProjectTracking;
    app
}

/// What the user does to type a new budget of 50 hours.
fn typed(name: &str, project: i64) -> [ProjectTrackingMsg; 4] {
    [
        ProjectTrackingMsg::ShowForm,
        ProjectTrackingMsg::NameChanged(name.into()),
        ProjectTrackingMsg::BudgetHoursChanged("50".into()),
        ProjectTrackingMsg::ProjectSelected(project),
    ]
}

/// Saves a new budget; returns its number.
fn add(app: &mut EasyHarvest, name: &str, project: i64) -> u64 {
    send(app, typed(name, project));
    send(app, [ProjectTrackingMsg::FormSubmit]);
    id_of(app, name)
}

fn id_of(app: &EasyHarvest, name: &str) -> u64 {
    let budgets = app
        .project_tracking
        .budgets
        .budgets_for(app.project_tracking.year);
    budgets.iter().find(|b| b.name == name).unwrap().id
}

/// The names of the budgets of 2025 in the file.
fn saved(dir: &Path) -> Vec<String> {
    let store = Tracked::<ProjectBudgetStore>::load(dir).0;
    let budgets = store.budgets_for(2025).iter();
    budgets.map(|b| b.name.clone()).collect()
}

fn saved_layout(dir: &Path) -> ProjectTrackingLayout {
    (*Tracked::<ProjectTrackingLayout>::load(dir).0).clone()
}

/// The used hours the card `name` shows; `None` while it has no figures.
fn used(app: &EasyHarvest, name: &str) -> Option<f64> {
    let mut summaries = app.project_tracking.summaries.iter();
    let summary = summaries.find(|s| s.budget.name == name);
    summary.map(|s| s.used_hours)
}

fn visible(app: &EasyHarvest) -> Vec<CardKey> {
    visible_and_hidden_cards(&app.project_tracking).0
}

/// An entry of `user` on `project` in the JSON of Harvest.
fn booked(id: i64, user: i64, project: i64, date: &str, hours: f64) -> String {
    let json = entry_json(id, date, hours, 1, false);
    let json = json.replace(
        r#""project":{"id":10"#,
        &format!(r#""project":{{"id":{project}"#),
    );
    json.replace(r#""user":{"id":1"#, &format!(r#""user":{{"id":{user}"#))
}

/// Harvest with 3 hours on Alpha and 5 on Beta in 2025; the budgets of projects may not be read.
fn harvest_with_hours() -> String {
    let (url, _) = stub(|request, _| {
        if !request.path.starts_with("/time_entries") {
            return (403, "{}".into());
        }
        let is_wanted = asked(request).1.contains(&2025);
        let entries = [
            booked(1, 1, ALPHA, "2025-01-10", 3.0),
            booked(2, 1, BETA, "2025-01-10", 5.0),
        ];
        entry_list(if is_wanted { &entries } else { &[] })
    });
    url
}

/// Deleting reads the budgets of the other computer too. The hours on the project of the new one
/// were never asked for, so "0:00 used" would be wrong: Harvest has 5.
#[tokio::test]
async fn a_budget_that_arrives_with_a_deletion_does_not_show_zero_hours() {
    let dir = tempfile::tempdir().unwrap();
    let url = harvest_with_hours();
    let mut here = opened(dir.path(), &url);
    let old = add(&mut here, "Old", ALPHA);
    add(&mut here, "Mine", ALPHA);
    run(&mut here, page(ProjectTrackingMsg::Refresh)).await;
    assert_eq!(used(&here, "Mine"), Some(3.0));
    let mut there = opened(dir.path(), NOBODY);
    add(&mut there, "Theirs", BETA);

    run(&mut here, page(ProjectTrackingMsg::DeleteBudget(old))).await;

    assert_eq!(saved(dir.path()), ["Mine", "Theirs"]);
    assert_eq!(visible(&here).len(), 2, "the card is there");
    assert_eq!(used(&here, "Mine"), Some(3.0));
    assert_eq!(used(&here, "Theirs"), Some(5.0));
}

/// As above, when nothing is deleted because the other computer changed the budget in question.
#[tokio::test]
async fn a_project_that_arrives_with_a_refused_deletion_does_not_go_uncounted() {
    let dir = tempfile::tempdir().unwrap();
    let url = harvest_with_hours();
    let mut here = opened(dir.path(), &url);
    let id = add(&mut here, "Cake", ALPHA);
    run(&mut here, page(ProjectTrackingMsg::Refresh)).await;
    assert_eq!(used(&here, "Cake"), Some(3.0));
    let question = PensumMsg::DeleteAsk(Person::Own, ListEntry::Budget(id));
    drop(here.update(Message::Pensum(question)));
    let mut there = opened(dir.path(), NOBODY);
    let change = [
        ProjectTrackingMsg::EditBudget(id),
        ProjectTrackingMsg::ProjectSelected(BETA),
        ProjectTrackingMsg::FormSubmit,
    ];
    send(&mut there, change);

    run(&mut here, page(ProjectTrackingMsg::DeleteBudget(id))).await;

    let budget = &here.project_tracking.budgets.budgets_for(2025)[0];
    assert_eq!(budget.project_ids, [ALPHA, BETA], "it was taken over");
    assert_eq!(used(&here, "Cake"), Some(8.0));
}

/// Cards "Project 1" to "Project 3" of Harvest, in this order.
fn with_cards(dir: &Path) -> EasyHarvest {
    let mut app = opened(dir, NOBODY);
    app.project_tracking.managed = [1, 2, 3].map(managed_budget).into();
    app
}

/// Slots 0 and 1 are both where the first card is already. With a hidden card behind it, slot 1
/// must not move the hidden card either: it would come back in another place.
#[test]
fn a_card_dropped_where_it_was_leaves_the_order_as_it_is() {
    for slot in [0, 1] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_cards(dir.path());
        send(&mut app, [ProjectTrackingMsg::HideCard(H(2))]);
        send(
            &mut app,
            [
                ProjectTrackingMsg::DragStart(H(1)),
                ProjectTrackingMsg::DragOver(slot),
                ProjectTrackingMsg::DragDrop,
            ],
        );
        assert_eq!(visible(&app), [H(1), H(3)], "slot {slot}");
        send(&mut app, [ProjectTrackingMsg::UnhideCard(H(2))]);
        assert_eq!(visible(&app), [H(1), H(2), H(3)], "slot {slot}");
    }
}

/// This app has not read the new budget of the other computer, but it is in the file.
#[test]
fn a_card_hidden_on_another_computer_stays_hidden_after_a_refresh_here() {
    let dir = tempfile::tempdir().unwrap();
    let mut here = opened(dir.path(), NOBODY);
    let mut there = opened(dir.path(), NOBODY);
    let theirs = add(&mut there, "Theirs", BETA);
    send(&mut there, [ProjectTrackingMsg::HideCard(M(theirs))]);
    // This save takes in what the other computer has hidden.
    send(&mut here, [ProjectTrackingMsg::HideCard(H(1))]);
    assert_eq!(saved_layout(dir.path()).hidden, [M(theirs), H(1)]);

    let nothing_managed = Ok(Some((Vec::new(), Vec::new())));
    send(
        &mut here,
        [
            ProjectTrackingMsg::ManagedLoaded(nothing_managed),
            ProjectTrackingMsg::HideCard(H(2)),
        ],
    );

    assert_eq!(saved(dir.path()), ["Theirs"], "the budget exists");
    let hidden = saved_layout(dir.path()).hidden;
    assert!(hidden.contains(&M(theirs)), "{hidden:?}");
}

/// The file of the budgets is held by a sync program at the start and is there again later.
#[test]
fn order_and_hidden_cards_outlive_a_start_without_the_budgets() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), NOBODY);
    let id = add(&mut app, "Cake", ALPHA);
    send(&mut app, [ProjectTrackingMsg::HideCard(M(id))]);
    drop(app);
    let file = dir.path().join("project_budgets.json");
    let away = dir.path().join("away");
    std::fs::rename(&file, &away).unwrap();
    // A folder in its place cannot be read as a file.
    std::fs::create_dir(&file).unwrap();
    let mut app = opened(dir.path(), NOBODY);
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&away, &file).unwrap();
    assert!(app.project_tracking.budgets.years.is_empty());
    // A save alone keeps what is hidden.
    send(&mut app, [ProjectTrackingMsg::HideCard(H(1))]);
    assert_eq!(saved_layout(dir.path()).hidden, [M(id), H(1)]);

    let nothing_managed = Ok(Some((Vec::new(), Vec::new())));
    send(
        &mut app,
        [
            ProjectTrackingMsg::ManagedLoaded(nothing_managed),
            ProjectTrackingMsg::HideCard(H(2)),
        ],
    );

    assert_eq!(saved(dir.path()), ["Cake"], "the budget exists");
    let hidden = saved_layout(dir.path()).hidden;
    assert!(hidden.contains(&M(id)), "{hidden:?}");
}

/// Budgets can come in while another page is open. Nothing is asked for then, but the page has the
/// hours when it is opened.
#[tokio::test]
async fn budgets_that_arrive_on_another_page_have_their_hours_when_theirs_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let url = harvest_with_hours();
    let mut here = opened(dir.path(), &url);
    add(&mut here, "Mine", ALPHA);
    run(&mut here, page(ProjectTrackingMsg::Refresh)).await;
    let mut there = opened(dir.path(), NOBODY);
    add(&mut there, "Theirs", BETA);

    here.page = Page::Settings;
    let (_, task) = here.take_over_budgets();
    assert_eq!(task.units(), 0);
    assert_eq!((used(&here, "Mine"), used(&here, "Theirs")), (None, None));
    run(
        &mut here,
        Message::Nav(NavMsg::PageChanged(Page::ProjectTracking)),
    )
    .await;
    assert_eq!(used(&here, "Mine"), Some(3.0));
    assert_eq!(used(&here, "Theirs"), Some(5.0));
}

/// On a new computer the layout arrives before the budgets. What it says about them stays, while the
/// card of a project that Harvest does not name any more goes.
#[test]
fn hidden_cards_outlive_a_file_with_budgets_that_has_not_arrived() {
    let dir = tempfile::tempdir().unwrap();
    let mut there = opened(dir.path(), NOBODY);
    let id = add(&mut there, "Cake", ALPHA);
    let hide = [H(1), M(id)].map(ProjectTrackingMsg::HideCard);
    send(&mut there, hide);
    std::fs::remove_file(dir.path().join("project_budgets.json")).unwrap();
    let mut here = opened(dir.path(), NOBODY);

    let nothing_managed = Ok(Some((Vec::new(), Vec::new())));
    send(
        &mut here,
        [
            ProjectTrackingMsg::ManagedLoaded(nothing_managed),
            ProjectTrackingMsg::HideCard(H(2)),
        ],
    );
    assert_eq!(saved_layout(dir.path()).hidden, [M(id), H(2)]);
}
