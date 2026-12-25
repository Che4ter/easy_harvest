use super::*;
use crate::app::drawn::{click, shown};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::{ListEntry, Message, Page, PensumMsg, Person, ProjectTrackingMsg};

fn send(app: &mut EasyHarvest, messages: impl IntoIterator<Item = ProjectTrackingMsg>) {
    for message in messages {
        drop(app.update(Message::ProjectTracking(message)));
    }
}

fn ask_to_delete(app: &mut EasyHarvest, id: u64) {
    let question = PensumMsg::DeleteAsk(Person::Own, ListEntry::Budget(id));
    drop(app.update(Message::Pensum(question)));
}

/// The names and hours of the budgets of the shown year, in memory.
fn budgets(app: &EasyHarvest) -> Vec<(&str, f64)> {
    let page = &app.project_tracking;
    let all = page.budgets.budgets_for(page.year).iter();
    all.map(|b| (b.name.as_str(), b.budget_hours)).collect()
}

/// The Projects page with the budgets "Cake" and "Portals" of 50 hours each; returns their ids too.
fn with_two_budgets(dir: &std::path::Path) -> (EasyHarvest, [u64; 2]) {
    let mut app = connected(dir, NOBODY);
    app.page = Page::ProjectTracking;
    for name in ["Cake", "Portals"] {
        let form = [
            ProjectTrackingMsg::ShowForm,
            ProjectTrackingMsg::NameChanged(name.into()),
            ProjectTrackingMsg::BudgetHoursChanged("50".into()),
            ProjectTrackingMsg::ProjectSelected(10),
            ProjectTrackingMsg::FormSubmit,
        ];
        send(&mut app, form);
    }
    assert_eq!(budgets(&app), [("Cake", 50.0), ("Portals", 50.0)]);
    let year = app.project_tracking.year;
    let ids = [0, 1].map(|at| app.project_tracking.budgets.budgets_for(year)[at].id);
    (app, ids)
}

fn change_hours(id: u64, hours: &str) -> [ProjectTrackingMsg; 2] {
    [
        ProjectTrackingMsg::EditBudget(id),
        ProjectTrackingMsg::BudgetHoursChanged(hours.into()),
    ]
}

/// Nothing is left that the form could change.
#[test]
fn the_form_of_a_budget_closes_when_the_budget_is_deleted_below_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, [cake, portals]) = with_two_budgets(dir.path());
    send(&mut app, change_hours(cake, "80"));
    ask_to_delete(&mut app, portals);
    send(&mut app, [ProjectTrackingMsg::DeleteBudget(portals)]);
    let form = app.project_tracking.form.as_ref().unwrap();
    assert_eq!(form.budget_hours_input, "80", "the form of another budget");
    ask_to_delete(&mut app, cake);
    send(&mut app, [ProjectTrackingMsg::DeleteBudget(cake)]);
    assert!(app.project_tracking.form.is_none());
    assert_eq!(budgets(&app), []);
}

/// The refused deletion of the other budget is what takes the deletion over.
#[tokio::test]
async fn the_form_of_a_budget_that_another_computer_deleted_stays_with_what_is_typed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, [cake, portals]) = with_two_budgets(dir.path());
    send(&mut app, change_hours(cake, "80"));
    ask_to_delete(&mut app, portals);

    let mut other = connected(dir.path(), NOBODY);
    drop(other.project_tracking.budgets.take_over(dir.path()));
    send(&mut other, [ProjectTrackingMsg::DeleteBudget(cake)]);
    send(&mut other, change_hours(portals, "60"));
    send(&mut other, [ProjectTrackingMsg::FormSubmit]);
    assert_eq!(budgets(&other), [("Portals", 60.0)]);

    send(&mut app, [ProjectTrackingMsg::DeleteBudget(portals)]);
    assert_eq!(budgets(&app), [("Portals", 60.0)], "not deleted");
    for _ in 0..2 {
        click(&mut app, "Save Budget").await;
        let form = app.project_tracking.form.as_ref().unwrap();
        assert_eq!(form.budget_hours_input, "80");
        let texts = shown(&app).await;
        let error = "This budget was deleted.";
        assert!(texts.iter().any(|text| text == error), "{texts:?}");
    }
    assert_eq!(budgets(&app), [("Portals", 60.0)]);
}
