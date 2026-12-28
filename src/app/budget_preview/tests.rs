use super::*;
use crate::app::entry_save::{CreatedEntry, SaveRequest};
use crate::app::harvest_stub::{NOBODY, answer_to, connected, entry, entry_msg};
use crate::app::{EntryMsg, NavMsg, Page, ProjectTrackingMsg};
use easy_harvest_core::budget_split::PersonSplit;
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};
use easy_harvest_core::time::Timestamp;

/// The clock of `test_instance` stands on it.
const TODAY: &str = "2025-01-15";
/// The project of every entry of the stub.
const PROJECT: i64 = 10;

fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

fn managed(project_id: i64, is_monthly: bool) -> ManagedBudget {
    ManagedBudget {
        project_id,
        project_name: "Test Chamber 17".into(),
        client_name: "Aperture Science".into(),
        budget_hours: 100.0,
        spent_hours: 40.0,
        remaining_hours: 60.0,
        is_monthly,
        budget_by: "project".into(),
        personal: false,
    }
}

/// The day page with a budget of Harvest, loaded this month, and a manual one for this year.
fn app(dir: &std::path::Path, is_monthly: bool) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.project_tracking.managed = vec![managed(PROJECT, is_monthly)];
    app.project_tracking.managed_month = Some(d(2025, 1, 1));
    let budgets = app.project_tracking.budgets.budgets_for_mut(2025);
    budgets.push(ProjectBudget {
        id: 1,
        name: "Cake".into(),
        budget_hours: 50.0,
        project_ids: vec![PROJECT],
        task_ids: Vec::new(),
        scope: BudgetScope::Me,
    });
    app
}

fn act(app: &mut EasyHarvest, msg: EntryMsg) {
    drop(app.update(entry_msg(msg)));
}

/// The answer to the request for the entries of the manual budgets.
fn entries_arrive(app: &mut EasyHarvest, entries: Vec<TimeEntry>) {
    let answer = Message::ProjectTracking(ProjectTrackingMsg::EntriesLoaded(Ok(entries)));
    let answer = answer_to(app, AccountRequest::Projects, answer);
    drop(app.update(answer));
}

/// The hours used of the budget of Harvest and of the manual one.
fn used(app: &EasyHarvest) -> (f64, f64) {
    let pt = &app.project_tracking;
    (pt.managed[0].spent_hours, pt.summaries[0].used_hours)
}

/// The names of the budgets that count an entry on `date`, by which one is left without the others.
fn title_on(app: &EasyHarvest, date: Date) -> Option<String> {
    budget_preview(&app.project_tracking, PROJECT, date, 0.0).map(|p| p.title)
}

#[test]
fn the_tightest_budget_is_shown_and_what_is_left_after_the_booking() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), false);
    let mut unread = managed(7, false);
    unread.personal = true;
    app.project_tracking.managed.push(unread);
    let shown = |app: &EasyHarvest, project, delta| {
        budget_preview(&app.project_tracking, project, d(2025, 1, 15), delta)
            .map(|p| p.remaining_after)
    };
    assert_eq!(shown(&app, PROJECT, 70.0), Some(-10.0));
    assert_eq!(shown(&app, 7, 1.0), None, "their hours have not loaded");
    assert_eq!(shown(&app, 99, 1.0), None);
    let split = PersonSplit {
        segments: Vec::new(),
        approximate: false,
    };
    let splits = &mut app.project_tracking.managed_splits;
    splits.insert(7, SplitState::Ready(split));
    assert_eq!(shown(&app, 7, 1.0), Some(59.0));
}

/// The first form of the session asks for the entries: the Projects page need not be opened first.
#[test]
fn the_form_loads_the_manual_budgets_of_its_year_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), false);
    let today = d(2025, 1, 15);
    act(&mut app, EntryMsg::ShowForm);
    assert!(app.is_running(AccountRequest::Projects));
    assert_eq!(
        title_on(&app, today).unwrap(),
        "Test Chamber 17 · Aperture Science"
    );
    entries_arrive(&mut app, vec![entry(1, "2025-01-10", 8.0, 1, false)]);
    assert_eq!(title_on(&app, today).unwrap(), "Cake");
    act(&mut app, EntryMsg::ShowForm);
    assert!(!app.is_running(AccountRequest::Projects));
}

#[test]
fn a_manual_budget_of_another_year_is_not_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), false);
    app.project_tracking.managed.clear();
    act(&mut app, EntryMsg::ShowForm);
    entries_arrive(&mut app, Vec::new());
    assert_eq!(title_on(&app, d(2025, 12, 31)).unwrap(), "Cake");
    assert_eq!(title_on(&app, d(2024, 12, 31)), None);
}

/// Neither shown nor moved by an entry of another month, and loaded again in a new one.
#[test]
fn a_monthly_budget_counts_only_its_month() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), true);
    assert!(title_on(&app, d(2025, 1, 31)).is_some());
    assert_eq!(title_on(&app, d(2024, 12, 31)), None);
    let before = entry(1, "2024-12-31", 8.0, 1, false);
    app.apply_booking_to_budgets(None, Some(&before));
    assert_eq!(app.project_tracking.managed[0].spent_hours, 40.0);
    let in_month = entry(2, "2025-01-31", 8.0, 1, false);
    app.apply_booking_to_budgets(None, Some(&in_month));
    assert_eq!(app.project_tracking.managed[0].spent_hours, 48.0);

    act(&mut app, EntryMsg::ShowForm);
    assert!(!app.is_running(AccountRequest::Budgets));
    app.project_tracking.managed_month = Some(d(2024, 12, 1));
    act(&mut app, EntryMsg::ShowForm);
    assert!(app.is_running(AccountRequest::Budgets));
}

/// Every step of an entry with a timer leaves both budgets with the hours it has then.
#[test]
fn the_budgets_follow_a_timer_and_the_deletion_of_its_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), false);
    act(&mut app, EntryMsg::ShowForm);
    entries_arrive(&mut app, vec![entry(1, "2025-01-10", 8.0, 1, false)]);
    assert_eq!(used(&app), (40.0, 8.0));

    let request = SaveRequest {
        number: 1,
        date: app.current_date,
    };
    let started = CreatedEntry {
        entry: entry(5, TODAY, 0.0, 1, true),
        timer_error: None,
    };
    act(&mut app, EntryMsg::Created(request, Ok(started)));
    let stopped = |hours| Ok(entry(5, TODAY, hours, 1, false));
    act(&mut app, EntryMsg::TimerStopped(5, stopped(2.0)));
    assert_eq!(used(&app), (42.0, 10.0));
    act(&mut app, EntryMsg::Updated(request, stopped(3.0)));
    assert_eq!(used(&app), (43.0, 11.0));
    act(&mut app, EntryMsg::Deleted(5, Ok(())));
    assert_eq!(used(&app), (40.0, 8.0));
    assert!(!app.is_running(AccountRequest::Budgets));
}

/// Harvest ends it when another one starts.
#[test]
fn a_timer_that_another_one_ends_counts_with_its_hours_until_then() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), false);
    let day = vec![
        entry(5, TODAY, 1.0, 1, true),
        entry(6, TODAY, 0.5, 1, false),
    ];
    act(&mut app, EntryMsg::Loaded(Ok(day)));
    // 10:00 UTC, two hours before the clock of the test.
    app.booking.hours_read_at = Timestamp::from_unix_seconds(1_736_935_200).unwrap();
    let started = Ok(entry(6, TODAY, 0.5, 1, true));
    act(&mut app, EntryMsg::TimerStarted(6, started));
    assert_eq!(app.entries[0].hours, 3.0);
    assert_eq!(app.project_tracking.managed[0].spent_hours, 42.0);
}

/// The answer comes when the user looks at another day: the hours before the change are not known.
#[test]
fn a_change_of_an_entry_of_a_day_that_was_left_loads_the_budgets_again() {
    let dir = tempfile::tempdir().unwrap();
    let request = SaveRequest {
        number: 1,
        date: d(2025, 1, 15),
    };
    let saved = || Ok(entry(5, TODAY, 2.0, 1, false));
    for answer in [
        EntryMsg::Updated(request, saved()),
        EntryMsg::TimerStopped(5, saved()),
        EntryMsg::Deleted(5, Ok(())),
    ] {
        let name = format!("{answer:?}");
        let mut app = app(dir.path(), false);
        act(&mut app, EntryMsg::ShowForm);
        entries_arrive(&mut app, Vec::new());
        let day = vec![entry(5, TODAY, 1.0, 1, false)];
        act(&mut app, EntryMsg::Loaded(Ok(day)));
        drop(app.update(Message::Nav(NavMsg::DatePrev)));
        act(&mut app, answer);
        assert_eq!(app.project_tracking.managed[0].spent_hours, 40.0, "{name}");
        assert!(app.is_running(AccountRequest::Budgets), "{name}");
        assert!(app.is_running(AccountRequest::Projects), "{name}");
    }
}

/// The card shows the new hours at once, but nothing it has no entries for.
#[test]
fn a_changed_budget_shows_its_new_hours_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), false);
    app.page = Page::ProjectTracking;
    drop(app.load_project_entries());
    entries_arrive(&mut app, vec![entry(1, "2025-01-10", 8.0, 1, false)]);
    let change = |app: &mut EasyHarvest, hours: &str, project: Option<i64>| {
        drop(app.update_project_tracking(ProjectTrackingMsg::EditBudget(1)));
        let form = app.project_tracking.form.as_mut().unwrap();
        form.budget_hours_input = hours.into();
        let project = project.map(|id| (id, "Turrets".into(), String::new()));
        form.selected_projects.extend(project);
        drop(app.update_project_tracking(ProjectTrackingMsg::FormSubmit));
        assert!(app.project_tracking.form.is_none());
        let first = app.project_tracking.summaries.first();
        first.map(|s| (s.budget.budget_hours, s.used_hours))
    };
    assert_eq!(change(&mut app, "60", None), Some((60.0, 8.0)));
    assert_eq!(change(&mut app, "60", Some(11)), None, "not loaded yet");
}
