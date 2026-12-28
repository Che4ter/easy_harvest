use crate::app::drawn::said_by;
use crate::app::entry_save::{CreatedEntry, SaveRequest};
use crate::app::harvest_stub::{
    NO_ANSWER, NOBODY, answer_to, connected, entry, entry_json, entry_list, entry_msg, messages,
    numbers_of, run, shown_vacation, stub,
};
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, BillableMsg, Clock, EasyHarvest, EntryMsg, Message, NavMsg, Page,
    ProjectTrackingMsg, SaveError, SettingsMsg, VacationMsg, WorkDayMsg,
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
    drop(app.update(entry_msg(EntryMsg::Loaded(Ok(entries)))));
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

/// Harvest keeps 0:20 as 0.33 h, so three of them are not quite an hour.
#[test]
fn an_hour_booked_in_three_parts_leaves_nothing_to_fill() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    let part = |id| entry(id, TODAY, 0.33, 1, false);
    loaded(&mut app, vec![part(5), part(6), part(7)]);
    app.clock = at(NOON + 3600);
    tick(&mut app);
    assert_eq!(app.hours_to_fill(), 0.0);
    app.clock = at(NOON + 3660);
    tick(&mut app);
    assert_eq!(easy_harvest_core::show::h_mm(app.hours_to_fill()), "0:01");
}

#[test]
fn a_started_timer_counts_from_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    loaded(&mut app, vec![entry(5, TODAY, 1.0, 1, false)]);
    app.clock = at(NOON + 3600);
    let started = EntryMsg::TimerStarted(5, Ok(entry(5, TODAY, 1.0, 1, true)));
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
        Message::Vacation(VacationMsg::EntriesLoaded(day())),
        Message::Billable(BillableMsg::EntriesLoaded(day())),
        Message::ProjectTracking(ProjectTrackingMsg::EntriesLoaded(day())),
    ] {
        drop(app.update(message));
    }
    app
}

/// The requests of the three pages, which nobody answers: a page that loads again has one with a
/// higher number.
fn page_loads(app: &mut EasyHarvest) -> [Option<u64>; 3] {
    for page in [Page::Vacation, Page::Billable, Page::ProjectTracking] {
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
    }
    let kinds = [
        AccountRequest::Vacation,
        AccountRequest::Billable,
        AccountRequest::Projects,
    ];
    numbers_of(app, kinds)
}

#[test]
fn a_booking_makes_the_other_pages_load_again_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    let mut before = page_loads(&mut app);
    assert_eq!(before, [None; 3], "nothing was booked yet");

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
        EntryMsg::TimerStarted(5, Ok(saved())),
        EntryMsg::TimerStopped(5, Ok(saved())),
        EntryMsg::Deleted(2, Ok(())),
    ];
    for change in changes {
        let name = format!("{change:?}");
        drop(app.update(entry_msg(change)));
        let after = page_loads(&mut app);
        let is_new = before.iter().zip(&after).all(|(old, new)| new > old);
        assert!(is_new, "{name}: {before:?} {after:?}");
        assert_eq!(page_loads(&mut app), after, "{name}: only once");
        before = after;
    }
}

#[test]
fn a_new_day_reloads_the_open_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    app.page = Page::Vacation;
    app.clock = at(NOON + 24 * 3600);
    assert!(!app.is_running(AccountRequest::Vacation));
    tick(&mut app);
    assert!(app.is_running(AccountRequest::Vacation));
    assert!(app.billable.stale && app.project_tracking.stale);
}

#[test]
fn a_failed_reload_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    app.mark_booked_pages_stale();
    assert!(page_loads(&mut app)[0].is_some());
    let first = page_loads(&mut app)[0];
    let failed = Message::Vacation(VacationMsg::EntriesLoaded(Err("offline".into())));
    let failed = answer_to(&app, AccountRequest::Vacation, failed);
    drop(app.update(failed));
    assert!(page_loads(&mut app)[0] > first);
}

#[test]
fn choosing_a_holiday_task_updates_the_vacation_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_loaded_pages(dir.path());
    app.settings.holiday_task_ids.clear();
    drop(app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(1))));
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Vacation))));
    let used = shown_vacation(&app).unwrap().used_days;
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

/// A team lead looks at a member while the answer to an own deletion or timer is on its way.
#[test]
fn an_answer_that_comes_while_a_member_is_shown_counts_too() {
    type Answer = fn(Result<TimeEntry, String>) -> Message;
    let answers: [(&str, Answer); 4] = [
        ("A booking was not deleted", |r| {
            entry_msg(EntryMsg::Deleted(
                5,
                r.map(drop).map_err(SaveError::Refused),
            ))
        }),
        ("The timer was not started", |r| {
            entry_msg(EntryMsg::TimerStarted(5, r.map_err(SaveError::Refused)))
        }),
        ("The timer was not stopped", |r| {
            entry_msg(EntryMsg::TimerStopped(5, r.map_err(SaveError::Refused)))
        }),
        ("A booking was not deleted", |r| {
            Message::Vacation(VacationMsg::EntryDeleted(
                5,
                r.map(drop).map_err(SaveError::Refused),
            ))
        }),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (what, answer) in answers {
        for failure in [None, Some("The server did not answer in time.")] {
            let mut app = with_loaded_pages(dir.path());
            app.team_settings.members = vec![team_member(9, "Wheatley")];
            app.impersonating = Some(9);
            let members = vec![entry(7, TODAY, 1.0, 1, true)];
            app.entries.clone_from(&members);
            let result = failure.map_or(Ok(entry(5, TODAY, 1.0, 1, true)), |e| Err(e.to_owned()));
            drop(app.update(answer(result)));
            let stale = [
                app.vacation.stale,
                app.billable.stale,
                app.project_tracking.stale,
                app.bookings.stale,
            ];
            assert_eq!(stale, [true; 4], "{what} {failure:?}");
            let told = failure.map(|failure| format!("{what}: {failure}"));
            assert_eq!(app.notices.text(), told);
            let ids: Vec<_> = app.entries.iter().map(|e| (e.id, e.is_running)).collect();
            assert_eq!(ids, [(7, true)], "{what}: the entries of the member");
        }
    }
}

/// A timeout does not say whether Harvest made the change, so the app may not deny it either.
#[tokio::test]
async fn a_change_without_an_answer_may_have_worked_and_the_day_is_read_again() {
    type Case = (Message, bool, Vec<bool>, &'static str);
    let gone = "Harvest did not confirm that a booking was deleted, so it may be gone. (";
    // What the user does, whether the timer ran before, whether it runs in what Harvest has now.
    let cases: [Case; 4] = [
        (
            entry_msg(EntryMsg::TimerStart(5)),
            false,
            vec![true],
            "Harvest did not confirm that the timer started, so it may be running. (",
        ),
        (
            entry_msg(EntryMsg::TimerStop(5)),
            true,
            vec![false],
            "Harvest did not confirm that the timer stopped, so it may have stopped. (",
        ),
        (entry_msg(EntryMsg::Delete(5)), false, vec![], gone),
        (
            Message::Vacation(VacationMsg::DeleteEntry(5)),
            false,
            vec![],
            gone,
        ),
    ];
    for (change, ran, now, told) in cases {
        let dir = tempfile::tempdir().unwrap();
        let in_harvest: Vec<_> = now
            .iter()
            .map(|runs| entry_json(5, TODAY, 1.0, 1, *runs))
            .collect();
        let (url, _) = stub(move |r, _| match r.method.as_str() {
            "GET" => entry_list(&in_harvest),
            _ => NO_ANSWER,
        });
        let mut app = connected(dir.path(), &url);
        app.vacation.entries = vec![entry(5, TODAY, 1.0, 1, ran)];
        loaded(&mut app, vec![entry(5, TODAY, 1.0, 1, ran)]);
        run(&mut app, change).await;
        let banner = app.notices.text().unwrap();
        assert!(banner.starts_with(told), "{banner}");
        let running: Vec<_> = app.entries.iter().map(|e| e.is_running).collect();
        assert_eq!(running, now, "{told}: the day as Harvest has it");
    }
}

/// Whatever nobody knew about a timer is over once Harvest confirms what it does now.
#[test]
fn a_confirmed_timer_ends_what_was_said_about_it() {
    let unknown = || Err(SaveError::Unconfirmed("no answer".into()));
    let done = |is_running| Ok(entry(5, TODAY, 1.0, 1, is_running));
    for (first, then) in [
        (
            EntryMsg::TimerStarted(5, unknown()),
            EntryMsg::TimerStopped(5, done(false)),
        ),
        (
            EntryMsg::TimerStopped(5, unknown()),
            EntryMsg::TimerStarted(5, done(true)),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        drop(app.update(entry_msg(first)));
        assert!(app.notices.text().is_some());
        drop(app.update(entry_msg(then)));
        assert_eq!(app.notices.text(), None);
    }
}

/// The answer of Harvest that starts a timer: on another entry of the day, and on a new one.
fn other_timer(app: &EasyHarvest, is_new: bool) -> EntryMsg {
    let running = |id| entry(id, TODAY, 0.0, 1, true);
    if is_new {
        let request = SaveRequest {
            number: app.booking.last_request,
            date: app.current_date,
        };
        let created = CreatedEntry {
            entry: running(7),
            timer_error: None,
        };
        EntryMsg::Created(request, Ok(created))
    } else {
        EntryMsg::TimerStarted(6, Ok(running(6)))
    }
}

/// Harvest stops the first timer: its three hours stay booked, and "Fill" offers what is open.
#[test]
fn another_timer_leaves_the_hours_of_the_first_one() {
    for is_new in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
        let entries = vec![
            entry(5, TODAY, 0.0, 1, true),
            entry(6, TODAY, 0.0, 1, false),
        ];
        loaded(&mut app, entries);
        app.clock = at(NOON + 3 * 3600);
        tick(&mut app);
        assert_eq!((app.booked_hours(), app.hours_to_fill()), (3.0, 0.0));

        let answer = other_timer(&app, is_new);
        drop(app.update(entry_msg(answer)));
        assert_eq!(app.booked_hours(), 3.0, "new entry: {is_new}");
        app.clock = at(NOON + 4 * 3600);
        tick(&mut app);
        assert_eq!(app.booked_hours(), 4.0, "new entry: {is_new}");

        // The second timer is stopped, and half an hour later the rest is filled in.
        let stopped = if is_new { 7 } else { 6 };
        let stopped = EntryMsg::TimerStopped(stopped, Ok(entry(stopped, TODAY, 1.0, 1, false)));
        drop(app.update(entry_msg(stopped)));
        app.clock = at(NOON + 4 * 3600 + 1800);
        drop(app.update(entry_msg(EntryMsg::ShowForm)));
        drop(app.update(entry_msg(EntryMsg::FillRemaining)));
        let form = app.entry_form.as_ref().unwrap();
        assert_eq!(form.hours_input, "0:30", "new entry: {is_new}");
    }
}

/// What "Fill" and "Save" send to Harvest after a second timer was started.
#[tokio::test]
async fn fill_after_another_timer_books_nothing_twice() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = crate::app::harvest_stub::stub(|request, _| {
        let hours = request.json()["hours"].as_f64().unwrap();
        let json = crate::app::harvest_stub::entry_json(8, TODAY, hours, 1, false);
        (201, json)
    });
    let mut app = connected(dir.path(), &url);
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    let entries = vec![
        entry(5, TODAY, 0.0, 1, true),
        entry(6, TODAY, 0.0, 1, false),
    ];
    loaded(&mut app, entries);
    // No timer of an earlier day runs.
    let none = entry_msg(EntryMsg::RunningLoaded(Ok(None)));
    let none = answer_to(&app, AccountRequest::RunningTimer, none);
    drop(app.update(none));
    app.clock = at(NOON + 3 * 3600);
    let answer = other_timer(&app, false);
    drop(app.update(entry_msg(answer)));
    let stopped = EntryMsg::TimerStopped(6, Ok(entry(6, TODAY, 0.0, 1, false)));
    drop(app.update(entry_msg(stopped)));
    app.clock = at(NOON + 3 * 3600 + 1800);
    for message in [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::FillRemaining,
        EntryMsg::Submit,
    ] {
        crate::app::harvest_stub::run(&mut app, entry_msg(message)).await;
    }
    let sent = log.all();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].json()["hours"], 0.5);
    assert_eq!(app.booked_hours(), 3.5);
    assert_eq!(app.hours_to_fill(), 0.0);
}

/// Harvest stopped the one of yesterday too.
#[test]
fn another_timer_ends_the_notice_about_the_one_of_an_earlier_day() {
    for is_new in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        loaded(&mut app, vec![entry(6, TODAY, 0.0, 1, false)]);
        app.running_since = Some(crate::app::RunningSince {
            date: app.current_date.add_days(-1).unwrap(),
            project: "Test Chamber 17".into(),
            task: "Testing".into(),
        });
        let answer = other_timer(&app, is_new);
        drop(app.update(entry_msg(answer)));
        assert_eq!(app.running_since, None, "new entry: {is_new}");
    }
}

/// The answers to what two clicks on the button of a timer send, before the first one arrives.
async fn sent_by_two_clicks(app: &mut EasyHarvest, label: &str) -> Vec<Message> {
    let mut sent = Vec::new();
    for _ in 0..2 {
        for message in said_by(app, label).await {
            sent.extend(messages(app.update(message)).await);
        }
    }
    sent
}

/// The hours of today would count on the day of the entry.
#[tokio::test]
async fn a_timer_is_started_only_on_an_entry_of_today() {
    for (day, wanted) in [("2025-01-14", false), (TODAY, true), ("2025-01-16", false)] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.page = Page::Day;
        app.current_date = easy_harvest_core::time::Date::parse_iso(day).unwrap();
        let running = entry(6, day, 1.0, 1, true);
        loaded(&mut app, vec![entry(5, day, 1.0, 1, false), running]);
        let texts = crate::app::drawn::shown(&app).await;
        let has = |label: &str| texts.iter().any(|text| text == label);
        assert_eq!(has("▶  Start"), wanted, "{day}: {texts:?}");
        assert!(has("■  Stop") && has("Edit"), "{day}: {texts:?}");
    }
}

#[tokio::test]
async fn a_second_click_on_a_timer_waits_for_the_answer_to_the_first() {
    for is_refused in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = stub(move |request, _| {
            if is_refused {
                return (422, r#"{"message":"The project is archived."}"#.into());
            }
            let is_running = request.path.ends_with("/restart");
            (200, entry_json(5, TODAY, 1.0, 1, is_running))
        });
        let mut app = connected(dir.path(), &url);
        app.page = Page::Day;
        loaded(&mut app, vec![entry(5, TODAY, 1.0, 1, false)]);
        app.account_requests.reads.stop_all();
        let second = if is_refused {
            "▶  Start"
        } else {
            "■  Stop"
        };
        // The last click finds the entry free again after each kind of answer.
        for (at, label) in ["▶  Start", second, "▶  Start"].into_iter().enumerate() {
            let answers = sent_by_two_clicks(&mut app, label).await;
            assert_eq!(answers.len(), 1, "{label}, refused: {is_refused}");
            assert_eq!(log.count("PATCH"), at + 1);
            for answer in answers {
                drop(app.update(answer));
            }
            assert_eq!(app.notices.text().is_some(), is_refused);
        }
    }
}

/// Another entry has a timer of its own, and so has the same id in another account.
#[test]
fn a_timer_under_way_holds_back_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let start = |id| entry_msg(EntryMsg::TimerStart(id));
    for (id, requests) in [(5, 1), (5, 0), (6, 1)] {
        assert_eq!(app.update(start(id)).units(), requests, "{id}");
    }
    app.forget_account();
    app.client = Some(crate::app::harvest_stub::client(NOBODY));
    assert_eq!(app.update(start(5)).units(), 1);
}
