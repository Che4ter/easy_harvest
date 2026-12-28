use super::*;
use crate::app::harvest_stub::{
    NO_ANSWER, NOBODY, Request, assignment, connected, entry, entry_json, entry_list, entry_msg,
    messages, no_entries, run, stub,
};
use crate::app::tests::team_member;
use crate::app::{EntryForm, LeavingMsg, NavMsg, Page, TeamMsg};
use easy_harvest_core::state::templates::EntryTemplate;

const TODAY: &str = "2025-01-15";

/// Opens a new form for project 10 with `hours` typed.
fn fill_form(app: &mut EasyHarvest, hours: &str) {
    for msg in [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged(hours.into()),
    ] {
        drop(app.update(entry_msg(msg)));
    }
}

fn form(app: &EasyHarvest) -> &EntryForm {
    app.entry_form.as_ref().unwrap()
}

fn sent(app: &EasyHarvest) -> SaveRequest {
    SaveRequest {
        number: app.booking.last_request,
        date: app.current_date,
    }
}

fn created(id: i64) -> CreatedEntry {
    CreatedEntry {
        entry: entry(id, TODAY, 1.0, 1, false),
        timer_error: None,
    }
}

#[tokio::test]
async fn a_new_entry_is_sent_for_the_shown_day_with_its_hours() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (201, entry_json(7, "2025-01-10", 2.5, 1, false)));
    let mut app = connected(dir.path(), &url);
    app.current_date = Date::new(2025, 1, 10).unwrap();
    fill_form(&mut app, "2:30");
    run(&mut app, entry_msg(EntryMsg::Submit)).await;
    let requests = log.all();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].line(), "POST /time_entries");
    assert_eq!(
        requests[0].json(),
        serde_json::json!({"project_id": 10, "task_id": 1, "spent_date": "2025-01-10", "hours": 2.5})
    );
    assert!(app.entry_form.is_none());
    assert_eq!(app.entries.len(), 1);
}

#[tokio::test]
async fn a_timer_with_typed_hours_is_started_after_the_entry() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|r, _| (200, entry_json(7, TODAY, 1.5, 1, r.method == "PATCH")));
    let mut app = connected(dir.path(), &url);
    fill_form(&mut app, "1:30");
    run(&mut app, entry_msg(EntryMsg::StartTimer)).await;
    let lines: Vec<String> = log.all().iter().map(Request::line).collect();
    assert_eq!(
        lines,
        ["POST /time_entries", "PATCH /time_entries/7/restart"]
    );
    assert_eq!(log.all()[0].json()["hours"], 1.5);
    assert!(app.entries[0].is_running);
    assert_eq!(app.notices.text(), None);
}

#[tokio::test]
async fn a_reordered_project_list_does_not_change_the_chosen_project() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (201, entry_json(7, TODAY, 1.0, 1, false)));
    let mut app = connected(dir.path(), &url);
    fill_form(&mut app, "1:00");
    assert_eq!(form(&app).selected_project_key, Some((10, 1)));
    app.assignments = vec![assignment(20, "Aaa", 1), assignment(10, "Alpha", 1)];
    app.recompute_project_options();
    assert_eq!(app.cached_project_options[0].project_id, 20);
    run(&mut app, entry_msg(EntryMsg::Submit)).await;
    assert_eq!(log.all()[0].json()["project_id"], 10);
}

#[tokio::test]
async fn a_failed_timer_start_shows_the_saved_entry_and_does_not_book_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|r, _| match r.method.as_str() {
        "POST" => (201, entry_json(7, TODAY, 1.5, 1, false)),
        _ => (422, "{}".into()),
    });
    let mut app = connected(dir.path(), &url);
    fill_form(&mut app, "1:30");
    // The second press is the user's retry.
    run(&mut app, entry_msg(EntryMsg::StartTimer)).await;
    run(&mut app, entry_msg(EntryMsg::StartTimer)).await;

    assert_eq!(log.count("POST"), 1);
    assert!(app.entry_form.is_none());
    assert_eq!(app.entries.len(), 1);
    let banner = app.notices.text().unwrap();
    assert!(
        banner.contains("saved, but its timer did not start"),
        "{banner}"
    );
}

#[tokio::test]
async fn a_lost_answer_reloads_the_day_and_warns_before_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|r, _| match r.method.as_str() {
        "POST" => NO_ANSWER,
        _ => entry_list(&[entry_json(7, TODAY, 1.5, 1, false)]),
    });
    let mut app = connected(dir.path(), &url);
    fill_form(&mut app, "1:30");
    run(&mut app, entry_msg(EntryMsg::Submit)).await;

    let f = form(&app);
    assert!(!f.submitting && f.check_day);
    assert_eq!(f.hours_input, "1:30", "the typed text stays");
    let error = f.error.clone().unwrap();
    assert!(error.contains("may already be saved"), "{error}");
    assert_eq!(app.entries.len(), 1, "the day was read again");
}

#[tokio::test]
async fn a_refused_entry_can_simply_be_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (422, "{}".into()));
    let mut app = connected(dir.path(), &url);
    fill_form(&mut app, "1:30");
    run(&mut app, entry_msg(EntryMsg::Submit)).await;
    assert_eq!(form(&app).error.as_deref(), Some("API error (422)"));
    assert!(!form(&app).check_day);
    assert_eq!(log.all().len(), 1, "no reload");
}

#[test]
fn a_result_leaves_another_form_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    fill_form(&mut app, "1:00");
    drop(app.update(entry_msg(EntryMsg::Submit)));
    let first = sent(&app);
    drop(app.update(Message::Nav(NavMsg::DatePrev)));
    fill_form(&mut app, "2:00");
    drop(app.update(entry_msg(EntryMsg::Submit)));

    drop(app.update(entry_msg(EntryMsg::Created(first, Ok(created(1))))));
    assert_eq!(form(&app).hours_input, "2:00");
    assert!(form(&app).submitting, "its own request still runs");
}

#[test]
fn an_old_failure_is_named_in_the_banner_and_unlocks_no_other_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    fill_form(&mut app, "1:00");
    drop(app.update(entry_msg(EntryMsg::Submit)));
    let first = sent(&app);
    drop(app.update(Message::Nav(NavMsg::DatePrev)));
    fill_form(&mut app, "2:00");
    drop(app.update(entry_msg(EntryMsg::Submit)));

    let failed = Err(SaveError::Unconfirmed("timeout".into()));
    drop(app.update(entry_msg(EntryMsg::Created(first, failed))));
    assert!(form(&app).submitting);
    assert_eq!(form(&app).error, None);
    let banner = app.notices.text().unwrap();
    assert!(banner.contains("15.01.2025"), "{banner}");
    assert!(banner.contains("may already be saved"), "{banner}");
}

#[test]
fn cancel_waits_for_a_running_request() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    fill_form(&mut app, "1:00");
    drop(app.update(entry_msg(EntryMsg::Submit)));
    drop(app.update(entry_msg(EntryMsg::CancelForm)));
    assert!(app.entry_form.is_some());

    let failed = Err(SaveError::Refused("no".into()));
    drop(app.update(entry_msg(EntryMsg::Created(sent(&app), failed))));
    drop(app.update(entry_msg(EntryMsg::CancelForm)));
    assert!(app.entry_form.is_none());
}

#[test]
fn an_entry_the_day_already_lists_is_not_listed_twice() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    fill_form(&mut app, "1:00");
    drop(app.update(entry_msg(EntryMsg::Submit)));
    // The user left the day and came back: the reload already holds the entry.
    app.entries = vec![entry(1, TODAY, 1.0, 1, false)];
    drop(app.update(entry_msg(EntryMsg::Created(sent(&app), Ok(created(1))))));
    assert_eq!(app.entries.len(), 1);
}

/// Edits entry 5, which stands at `hours`, through `changes` and returns the update's body.
async fn update_body(
    hours: f64,
    running: bool,
    changes: Vec<EntryMsg>,
) -> Option<serde_json::Value> {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(move |_, _| (200, entry_json(5, TODAY, hours, 1, running)));
    let mut app = connected(dir.path(), &url);
    app.entries = vec![entry(5, TODAY, hours, 1, running)];
    drop(app.update(entry_msg(EntryMsg::Edit(5))));
    for change in changes {
        drop(app.update(entry_msg(change)));
    }
    let task = app.update(entry_msg(EntryMsg::Submit));
    drop(messages(task).await);
    let request = log.all().into_iter().next()?;
    assert_eq!(request.line(), "PATCH /time_entries/5");
    Some(request.json())
}

fn note(text: &str) -> EntryMsg {
    EntryMsg::NotesChanged(text.into())
}

#[tokio::test]
async fn a_changed_note_does_not_send_the_hours() {
    // 0.04 h is shown as 0:02, which reads back as 0.03 h; 0:00 is a timer just started.
    for (hours, running) in [(0.75, true), (0.0, true), (0.04, false)] {
        let body = update_body(hours, running, vec![note("what I did")])
            .await
            .unwrap();
        assert!(body.get("hours").is_none(), "{hours} h: {body}");
        assert_eq!(body["notes"], "what I did");
    }
}

#[tokio::test]
async fn changed_hours_are_sent() {
    let body = update_body(0.75, false, vec![EntryMsg::HoursChanged("2:30".into())])
        .await
        .unwrap();
    assert_eq!(
        body,
        serde_json::json!({"spent_date": TODAY, "hours": 2.5, "notes": "old note"})
    );
}

/// Harvest closed the task or the project after the entry was booked.
#[tokio::test]
async fn an_entry_on_a_task_nobody_can_choose_any_more_can_be_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (200, entry_json(5, TODAY, 1.0, 1, false)));
    let mut app = connected(dir.path(), &url);
    app.entries = vec![entry(5, TODAY, 1.0, 1, false)];
    app.cached_project_options.clear();
    drop(app.update(entry_msg(EntryMsg::Edit(5))));
    drop(app.update(entry_msg(note("The cake is a lie"))));
    let task = app.update(entry_msg(EntryMsg::Submit));
    drop(messages(task).await);
    let sent = log.all().pop().expect("the change is sent").json();
    let expected = serde_json::json!({"spent_date": TODAY, "notes": "The cake is a lie"});
    assert_eq!(sent, expected);

    // Another text in the project field is another project, and that has to be chosen.
    drop(app.update(entry_msg(EntryMsg::Edit(5))));
    let typed = EntryMsg::ProjectQueryChanged("Test Chamber".into());
    drop(app.update(entry_msg(typed)));
    drop(app.update(entry_msg(EntryMsg::Submit)));
    assert_eq!(
        form(&app).error.as_deref(),
        Some("Select a project and task")
    );
}

#[tokio::test]
async fn hours_that_are_no_time_are_not_sent() {
    for hours in ["0:00", "inf", "nan", "inf:30", "1e999"] {
        let changes = vec![EntryMsg::HoursChanged(hours.into())];
        assert_eq!(update_body(0.75, false, changes).await, None, "{hours}");
    }
}

#[tokio::test]
async fn an_emptied_note_reaches_harvest() {
    let body = update_body(1.0, false, vec![note("")]).await.unwrap();
    assert_eq!(body["notes"], "");
}

#[test]
fn a_template_of_an_unknown_project_keeps_no_earlier_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.templates.entries = vec![EntryTemplate {
        label: "Gone".into(),
        project_id: 999,
        task_id: 1,
        hours: "2:00".into(),
        notes: "for project 999".into(),
    }];
    fill_form(&mut app, "1:00");
    drop(app.update(entry_msg(EntryMsg::TemplateApply(0))));
    let f = form(&app);
    assert_eq!(
        (f.selected_project_key, f.selected_project_idx),
        (None, None)
    );
    assert_eq!(f.project_query, "");
    assert!(f.error.clone().unwrap().contains("Select a project"));

    drop(app.update(entry_msg(EntryMsg::Submit)));
    assert!(!form(&app).submitting, "nothing to book on");
}

/// A team lead looking at a member's day cannot change that member's entries.
#[test]
fn viewing_a_member_sends_no_change() {
    use crate::app::VacationMsg;
    for change in [
        entry_msg(EntryMsg::Delete(5)),
        entry_msg(EntryMsg::TimerStart(5)),
        entry_msg(EntryMsg::TimerStop(5)),
        Message::Vacation(VacationMsg::DeleteEntry(6)),
    ] {
        for member in [None, Some(9)] {
            // A new app each time: a change under way holds back a second one of the same entry.
            let dir = tempfile::tempdir().unwrap();
            let mut app = connected(dir.path(), NOBODY);
            app.entries = vec![entry(5, TODAY, 1.0, 1, false)];
            app.vacation.entries = vec![entry(6, TODAY, 8.0, 1, false)];
            let sam = crate::app::tests::team_member(9, "Sam");
            app.team_settings.members.push(sam);
            app.impersonating = member;
            let name = format!("{change:?}, member: {member:?}");
            let is_sent = app.update(change.clone()).units() > 0;
            assert_eq!(is_sent, member.is_none(), "{name}");
        }
    }
}

/// Runs `task` and the profile request it asks for, but nothing after its answer.
async fn ask_for_the_profile(app: &mut EasyHarvest, task: Task<Message>) {
    for message in messages(task).await {
        if matches!(message, Message::LoadProfile) {
            let request = app.update(message);
            drop(messages(request).await);
        }
    }
}

#[tokio::test]
async fn no_load_asks_harvest_for_everybodys_entries() {
    use crate::app::{BillableMsg, ProjectTrackingMsg, StatsMsg, VacationMsg};
    use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = connected(dir.path(), &url);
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
    app.harvest_user_id = None;
    let loads = [
        Message::Nav(NavMsg::DatePrev),
        Message::Nav(NavMsg::DateToday),
        Message::Stats(StatsMsg::Refresh),
        Message::Vacation(VacationMsg::Refresh),
        Message::Billable(BillableMsg::Refresh),
        Message::ProjectTracking(ProjectTrackingMsg::Refresh),
        Message::Nav(NavMsg::PageChanged(Page::Stats)),
        Message::Nav(NavMsg::PageChanged(Page::Day)),
    ];
    for load in loads {
        let before = log.all().len();
        let name = format!("{load:?}");
        let task = app.update(load);
        ask_for_the_profile(&mut app, task).await;
        let requests = log.all().split_off(before);
        assert!(!requests.is_empty(), "{name} loads the profile first");
        for r in requests {
            assert_eq!(r.path, "/users/me", "{name}");
        }
    }
    app.own_mut().first_work_day = Date::new(2024, 1, 1);
    let task = app.load_missing_years();
    ask_for_the_profile(&mut app, task).await;
    assert_eq!(log.all().last().unwrap().path, "/users/me");
}

#[tokio::test]
async fn the_profile_loads_the_page_that_waited_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|r, _| {
        if r.path == "/users/me" {
            let user = r#"{"id":1,"first_name":"A","last_name":"B","email":"a@b.c"}"#;
            (200, user.into())
        } else {
            no_entries()
        }
    });
    let mut app = connected(dir.path(), &url);
    app.harvest_user_id = None;
    run(&mut app, Message::Nav(NavMsg::DatePrev)).await;
    assert_eq!(app.harvest_user_id, Some(1));
    let wanted = "/time_entries?user_id=1&from=2025-01-14&to=2025-01-14&page=1";
    let paths: Vec<String> = log.all().into_iter().map(|r| r.path).collect();
    assert!(paths.iter().any(|p| p == wanted), "{paths:?}");
    assert!(!app.is_loading(&Page::Day));
}

#[test]
fn a_page_without_a_connection_is_not_loading() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    for page in [Page::Day, Page::Stats] {
        let open = Message::Nav(NavMsg::PageChanged(page.clone()));
        drop(app.update(open));
        assert!(!app.is_loading(&page), "{page:?}");
    }
    drop(app.update(Message::Nav(NavMsg::DatePrev)));
    assert!(!app.is_loading(&Page::Day));

    // The data of a member are three pages at once.
    app.team_settings.members.push(team_member(9, "Wheatley"));
    for view in [TeamMsg::ImpersonationStart(9), TeamMsg::ImpersonationExit] {
        drop(app.update(Message::Team(view.clone())));
        for page in [Page::Day, Page::Stats, Page::Vacation] {
            assert!(!app.is_loading(&page), "{view:?}: {page:?}");
        }
    }
}

/// Who wants to quit is told in the banner too that the save has failed. That is over with the next
/// save of the same form, but not with one of another.
#[test]
fn a_failure_told_to_who_quits_goes_with_the_next_try_of_that_form() {
    let refused = || Err(SaveError::Refused("The project is archived.".into()));
    let told = "The entry of 15.01.2025 was not saved: The project is archived.";
    for is_same_form in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        fill_form(&mut app, "1:00");
        // Two failures, each with a wish to quit.
        for _ in 0..2 {
            drop(app.update(entry_msg(EntryMsg::Submit)));
            drop(app.update(Message::QuitApp));
            let failed = EntryMsg::Created(sent(&app), refused());
            drop(app.update(entry_msg(failed)));
            drop(app.update(Message::Leaving(LeavingMsg::Finished(Change::Entry))));
            assert_eq!(app.notices.text().as_deref(), Some(told));
        }
        if !is_same_form {
            drop(app.update(entry_msg(EntryMsg::CancelForm)));
            fill_form(&mut app, "2:00");
        }
        drop(app.update(entry_msg(EntryMsg::Submit)));
        let saved = EntryMsg::Created(sent(&app), Ok(created(1)));
        drop(app.update(entry_msg(saved)));
        assert!(app.entry_form.is_none());
        let left = (!is_same_form).then_some(told);
        assert_eq!(app.notices.text().as_deref(), left);
    }
}
