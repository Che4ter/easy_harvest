use crate::app::harvest_stub::{NOBODY, connected, entry, entry_msg};
use crate::app::{
    BillableMsg, Clock, CreatedEntry, EasyHarvest, EntryMsg, Message, NavMsg, Page,
    ProjectTrackingMsg, SaveRequest, SettingsMsg, VacationMsg, WorkDayMsg,
};
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};
use easy_harvest_core::time::Timestamp;

const TODAY: &str = "2025-01-15";
/// 2025-01-15 12:00 UTC, the clock of `test_instance`.
const NOON: i64 = 1_736_942_400;

fn at(seconds: i64) -> Clock {
    Clock::Fixed(Timestamp::from_unix_seconds(seconds).unwrap())
}

fn tick(app: &mut EasyHarvest) {
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
}

fn loaded(app: &mut EasyHarvest, entries: Vec<TimeEntry>) {
    let msg = EntryMsg::Loaded(app.entries_gen, Ok(entries));
    drop(app.update(entry_msg(msg)));
}

#[test]
fn a_running_timer_counts_its_hours_until_now() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    // One hour on the clock and half an hour booked, read at 12:00; the work day is new.
    let entries = vec![
        entry(5, TODAY, 1.0, 1, true),
        entry(6, TODAY, 0.5, 1, false),
    ];
    loaded(&mut app, entries);
    app.clock = at(NOON + 3 * 3600);
    tick(&mut app);
    assert_eq!(app.booked_hours(), 4.5);
    assert_eq!(app.hours_to_fill(), 0.0, "3:00 worked, all of it booked");

    // Editing the running entry: only the other half hour counts as booked.
    drop(app.update(entry_msg(EntryMsg::Edit(5))));
    assert_eq!(app.entry_form.as_ref().unwrap().hours_input, "4:00");
    drop(app.update(entry_msg(EntryMsg::FillRemaining)));
    assert_eq!(app.entry_form.as_ref().unwrap().hours_input, "2:30");
}

#[test]
fn a_started_timer_counts_from_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    loaded(&mut app, vec![entry(5, TODAY, 1.0, 1, false)]);
    app.clock = at(NOON + 3600);
    let started = EntryMsg::TimerStarted(Ok(entry(5, TODAY, 1.0, 1, true)));
    drop(app.update(entry_msg(started)));
    app.clock = at(NOON + 2 * 3600);
    tick(&mut app);
    assert_eq!(app.booked_hours(), 2.0);
}

/// The app with one booked day of task 1 on the Vacation, Billable and Projects pages.
fn with_loaded_pages(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.holiday_task_ids = vec![1];
    app.project_tracking
        .budgets
        .budgets_for_mut(2025)
        .push(ProjectBudget {
            id: 1,
            name: "B".into(),
            budget_hours: 50.0,
            project_ids: vec![10],
            task_ids: Vec::new(),
            scope: BudgetScope::Me,
        });
    let day = || Ok(vec![entry(1, "2025-01-10", 8.2, 1, false)]);
    for message in [
        Message::Vacation(VacationMsg::EntriesLoaded(app.vacation_gen, day())),
        Message::Billable(BillableMsg::EntriesLoaded(app.billable_gen, day())),
        Message::ProjectTracking(ProjectTrackingMsg::EntriesLoaded(
            app.project_tracking_gen,
            day(),
        )),
    ] {
        drop(app.update(message));
    }
    app
}

/// The request numbers of the three pages: a page that loads again has a higher one.
fn page_loads(app: &mut EasyHarvest) -> [u64; 3] {
    for page in [Page::Vacation, Page::Billable, Page::ProjectTracking] {
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
    }
    [app.vacation_gen, app.billable_gen, app.project_tracking_gen]
}

#[test]
fn a_booking_makes_the_other_pages_load_again_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    let before = page_loads(&mut app);
    assert_eq!(before, [0; 3], "nothing was booked yet");

    let request = SaveRequest {
        number: 1,
        date: app.current_date,
    };
    let saved = || entry(2, TODAY, 8.2, 1, false);
    let changes = [
        EntryMsg::Created(
            request,
            Ok(CreatedEntry {
                entry: saved(),
                timer_error: None,
            }),
        ),
        EntryMsg::Updated(request, Ok(saved())),
        EntryMsg::TimerStarted(Ok(saved())),
        EntryMsg::TimerStopped(Ok(saved())),
        EntryMsg::Deleted(2, Ok(())),
    ];
    for (n, change) in (1..).zip(changes) {
        let name = format!("{change:?}");
        drop(app.update(entry_msg(change)));
        assert_eq!(page_loads(&mut app), [n; 3], "{name}");
        assert_eq!(page_loads(&mut app), [n; 3], "{name}: only once");
    }
}

#[test]
fn a_new_day_reloads_the_open_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    app.page = Page::Vacation;
    app.clock = at(NOON + 24 * 3600);
    tick(&mut app);
    assert_eq!(app.vacation_gen, 1);
    assert!(app.billable.stale && app.project_tracking.stale);
}

#[test]
fn a_failed_reload_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    app.mark_booked_pages_stale();
    assert_eq!(page_loads(&mut app)[0], 1);
    let failed = VacationMsg::EntriesLoaded(app.vacation_gen, Err("offline".into()));
    drop(app.update(Message::Vacation(failed)));
    assert_eq!(page_loads(&mut app)[0], 2);
}

#[test]
fn choosing_a_holiday_task_updates_the_vacation_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    app.settings.holiday_task_ids.clear();
    drop(app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(1))));
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Vacation))));
    let used = app.vacation.summary.unwrap().used_days;
    assert!((used - 1.0).abs() < 1e-9, "{used}");
}

#[test]
fn a_budget_keeps_projects_without_an_assignment() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    app.project_tracking.budgets.budgets_for_mut(2025)[0].project_ids = vec![10, 555];
    for msg in [
        ProjectTrackingMsg::EditBudget(1),
        ProjectTrackingMsg::NameChanged("Renamed".into()),
        ProjectTrackingMsg::FormSubmit,
    ] {
        drop(app.update(Message::ProjectTracking(msg)));
    }
    let budget = &app.project_tracking.budgets.budgets_for(2025)[0];
    assert_eq!(budget.name, "Renamed");
    assert_eq!(budget.project_ids, vec![10, 555]);
}
