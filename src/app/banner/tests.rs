use crate::app::drawn::{click, texts_in};
use crate::app::harvest_stub::{
    Log, NO_ANSWER, NOBODY, connected, entry, entry_json, entry_list, entry_msg, finish,
    no_entries, run, stub,
};
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, BillableMsg, Clock, CurrentUserInfo, EasyHarvest, EntryMsg, Message, NavMsg,
    Page, ProjectTrackingMsg, SaveError, SettingsMsg, StatsMsg, VacationMsg, WorkDayMsg,
};
use crate::app::{Notices, Topic};
use crate::app::{PensumMsg, TeamMsg, YearError};
use easy_harvest_core::pensum::{PensumChange, Percentage};
use easy_harvest_core::time::{Date, Time, Timestamp, UtcOffset, Zone};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const NOTICE: &str = "Something else to know.";

/// Something that can fail, how its line begins, and its answer.
type Cause = (
    &'static str,
    fn(&EasyHarvest, Result<(), String>) -> Message,
);

const CAUSES: [Cause; 11] = [
    ("Could not load user profile: ", |_, r| {
        Message::CurrentUserLoaded(r.map(|()| CurrentUserInfo {
            id: 1,
            is_admin: false,
            name: "Chell".into(),
        }))
    }),
    ("Could not load the day: ", |_, r| {
        entry_msg(EntryMsg::Loaded(r.map(|()| Vec::new())))
    }),
    ("Could not load your projects and tasks: ", |_, r| {
        let answer = r.map(|()| Vec::new());
        entry_msg(EntryMsg::AssignmentsLoaded(answer))
    }),
    ("Could not load the vacation: ", |_, r| {
        let answer = r.map(|()| Vec::new());
        Message::Vacation(VacationMsg::EntriesLoaded(answer))
    }),
    ("Could not load the billable hours: ", |_, r| {
        let answer = r.map(|()| Vec::new());
        Message::Billable(BillableMsg::EntriesLoaded(answer))
    }),
    ("Could not load the overtime: ", |app, r| {
        let inputs = app.year_inputs(crate::app::Person::Own, 2025).unwrap();
        let (balance, _) =
            crate::app::tasks::year_balance_and_holidays(&[], 2025, app.now.date(), &inputs);
        let answer = r.map(|()| (balance, Vec::new()));
        let answer = answer.map_err(YearError::Load);
        Message::Stats(StatsMsg::Loaded(answer))
    }),
    (
        "Could not load the hours of your manual budgets: ",
        |_, r| {
            let answer = r.map(|()| Vec::new());
            Message::ProjectTracking(ProjectTrackingMsg::EntriesLoaded(answer))
        },
    ),
    ("Could not load the budgets of your projects: ", |_, r| {
        let answer = r.map(|()| None);
        Message::ProjectTracking(ProjectTrackingMsg::ManagedLoaded(answer))
    }),
    ("A booking was not deleted: ", |_, r| {
        entry_msg(EntryMsg::Deleted(5, r.map_err(SaveError::Refused)))
    }),
    ("The timer was not started: ", |_, r| {
        let answer = r.map(|()| entry(5, "2025-01-15", 0.0, 1, true));
        entry_msg(EntryMsg::TimerStarted(5, answer))
    }),
    ("The timer was not stopped: ", |_, r| {
        let answer = r.map(|()| entry(5, "2025-01-15", 0.0, 1, false));
        entry_msg(EntryMsg::TimerStopped(5, answer))
    }),
];

fn answer(app: &mut EasyHarvest, cause: &Cause, result: Result<(), &str>) {
    let message = cause.1(app, result.map_err(str::to_owned));
    drop(app.update(message));
}

fn lines(app: &EasyHarvest) -> Vec<String> {
    let banner = app.notices.text().unwrap_or_default();
    banner.lines().map(str::to_owned).collect()
}

#[test]
fn each_failure_has_its_own_line_until_the_same_thing_works() {
    let dir = tempfile::tempdir().unwrap();
    for (nr, cause) in CAUSES.iter().enumerate() {
        let mut app = connected(dir.path(), NOBODY);
        app.notices.add(Topic::Files, NOTICE);
        let other = &CAUSES[(nr + 1) % CAUSES.len()];
        answer(&mut app, cause, Err("The lift is stuck."));
        answer(&mut app, other, Err("The lift is stuck."));
        let line = |cause: &Cause, text: &str| format!("{}{text}", cause.0);
        let of_other = line(other, "The lift is stuck.");
        let first = [NOTICE, &line(cause, "The lift is stuck."), &of_other];
        assert_eq!(lines(&app), first);
        answer(&mut app, cause, Err("The cake\nis a lie."));
        let second = [NOTICE, &line(cause, "The cake is a lie."), &of_other];
        assert_eq!(lines(&app), second, "its newer text");
        answer(&mut app, cause, Ok(()));
        assert_eq!(lines(&app), [NOTICE, &of_other]);
        answer(&mut app, other, Ok(()));
        assert_eq!(lines(&app), [NOTICE]);
    }
}

/// A Harvest with one booking on every day, out of reach while the switch is off.
fn harvest() -> (String, Log, Arc<AtomicBool>) {
    let is_online = Arc::new(AtomicBool::new(false));
    let switch = Arc::clone(&is_online);
    let (url, log) = stub(move |request, _| {
        if !switch.load(Ordering::SeqCst) {
            NO_ANSWER
        } else if let Some((_, day)) = request.path.split_once("from=") {
            let day = day.split('&').next().unwrap();
            entry_list(&[entry_json(5, day, 2.0, 1, false)])
        } else if request.path.starts_with("/users/me/project_assignments") {
            (200, r#"{"project_assignments":[],"total_pages":1}"#.into())
        } else if request.path.starts_with("/users/me") {
            let user =
                r#"{"id":1,"first_name":"Chell","last_name":"","email":"c@aperture.example"}"#;
            (200, user.into())
        } else if request.path.starts_with("/reports") {
            (403, "{}".into())
        } else {
            no_entries()
        }
    });
    (url, log, is_online)
}

const NOON: i64 = 1_736_942_400;

fn at(seconds: i64) -> Clock {
    Clock::Fixed(Timestamp::from_unix_seconds(seconds).unwrap())
}

/// On Monday the start ends the work day of Friday at midnight. Only the banner says so.
#[tokio::test]
async fn a_start_without_a_network_still_tells_about_the_open_work_day() {
    use easy_harvest_core::state::settings::Settings;
    use easy_harvest_core::state::work_day::WorkDay;
    use easy_harvest_store::persistence::WorkDayStore;
    let dir = tempfile::tempdir().unwrap();
    let mut friday = WorkDay::new(Date::new(2025, 1, 10).unwrap());
    let utc = UtcOffset::from_seconds(0).unwrap();
    friday.start(Time::new(8, 0, 0).unwrap(), utc);
    let mut store = WorkDayStore::load(dir.path(), 2025, 1).0;
    store.set(friday);
    store.save(dir.path()).unwrap();
    let settings = Settings {
        data_dir: dir.path().to_path_buf(),
        midnight_split_since: Date::new(2025, 1, 1),
        ..Default::default()
    };
    easy_harvest_store::settings::save(&settings).unwrap();
    let bootstrap = crate::app::BootstrapConfig {
        data_dir: dir.path().to_path_buf(),
    };
    let monday = Timestamp::from_unix_seconds(NOON - 2 * 86_400).unwrap();
    let at = (monday, &Zone::utc());
    let stores = crate::app::load_startup_stores(&bootstrap, None, at, false);

    let (url, _, _) = harvest();
    let mut app = connected(dir.path(), &url);
    app.clock = Clock::Fixed(monday);
    app.now = Zone::utc().local(monday);
    app.current_date = app.now.date();
    app.midnight = crate::app::MidnightState::after_startup(app.current_date, stores.split_days);
    app.notices = stores.notices;
    app.harvest_user_id = None;
    run(&mut app, Message::LoadProfile).await;
    let shown = lines(&app);
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown[0].starts_with("The work day of 10.01.2025 was still open"));
    assert!(shown[1].starts_with("Could not load user profile: "));
}

/// The laptop wakes up without a network; when the window is opened, it is there.
#[tokio::test]
async fn a_day_that_loads_takes_the_error_of_the_night_away() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, is_online) = harvest();
    let mut app = connected(dir.path(), &url);
    app.window.tray_available = true;
    app.clock = at(NOON + 19 * 3600);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert!(lines(&app)[0].starts_with("Could not load the day: "));
    is_online.store(true, Ordering::SeqCst);
    run(&mut app, Message::TrayToggle).await;
    assert_eq!(app.entries.len(), 1);
    assert_eq!(app.notices.text(), None);
}

/// The history says itself what is wrong with it, once.
#[test]
fn the_overtime_page_does_not_repeat_the_notice_about_the_history() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("pensum_history.json"), "{").unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let notice = app.history_notice().unwrap();
    for _ in 0..2 {
        let answer = StatsMsg::Loaded(Err(YearError::NoHistory(notice)));
        drop(app.update(Message::Stats(answer)));
        assert_eq!(app.notices.text().as_deref(), Some(notice));
    }
}

/// What was typed wrong and what was not saved leave the other lines alone too.
#[test]
fn a_change_that_is_refused_keeps_the_other_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.notices.add(Topic::Files, NOTICE);
    drop(app.update(Message::WorkDay(WorkDayMsg::EditStart)));
    drop(app.update(Message::WorkDay(WorkDayMsg::StartInputChanged("x".into()))));
    drop(app.update(Message::WorkDay(WorkDayMsg::EditSave)));
    let shown = lines(&app);
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(
        shown[1].starts_with("The work day was not saved: "),
        "{shown:?}"
    );
    drop(app.update(Message::WorkDay(WorkDayMsg::StartInputChanged(
        "08:00".into(),
    ))));
    drop(app.update(Message::WorkDay(WorkDayMsg::EditSave)));
    assert_eq!(lines(&app), [NOTICE]);

    // A folder in the place of the file cannot be written.
    let file = dir.path().join("templates.json");
    std::fs::create_dir(&file).unwrap();
    let template = easy_harvest_core::state::templates::EntryTemplate {
        label: "Test Chamber 17".into(),
        project_id: 10,
        task_id: 1,
        hours: String::new(),
        notes: String::new(),
    };
    app.templates.entries.push(template);
    app.save_templates_or_warn();
    let shown = lines(&app);
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown[1].starts_with("Failed to save templates: "));
    std::fs::remove_dir(&file).unwrap();
    app.save_templates_or_warn();
    assert_eq!(lines(&app), [NOTICE]);
}

/// The folder is there again, and the next save works.
#[test]
fn a_save_of_the_settings_that_works_takes_the_line_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.page = Page::Settings;
    let file = dir.path().join("settings.json");
    std::fs::create_dir(&file).unwrap();
    for _ in 0..2 {
        drop(app.update(Message::Settings(SettingsMsg::TeamLeadModeToggle)));
    }
    let failed = app.notices.text().unwrap();
    assert!(failed.contains("Failed to save settings"), "{failed}");
    std::fs::remove_dir(&file).unwrap();
    drop(app.update(Message::Settings(SettingsMsg::TeamLeadModeToggle)));
    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert_eq!(saved.team_lead_mode, app.settings.team_lead_mode);
    assert!(file.is_file());
    assert_eq!(app.notices.text(), None, "{} lines", failed.lines().count());
}

/// The same with the work day.
#[test]
fn a_save_of_the_work_day_that_works_takes_the_line_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let folder = dir.path().join("work_days");
    std::fs::write(&folder, "not a folder").unwrap();
    for _ in 0..2 {
        drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    }
    let failed = app.notices.text().unwrap();
    assert!(failed.contains("Failed to save work day"), "{failed}");
    std::fs::remove_file(&folder).unwrap();
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    let month = folder.join("2025-01.json");
    assert!(month.is_file(), "{:?}", app.notices.text());
    assert_eq!(app.notices.text(), None, "{} lines", failed.lines().count());
}

/// The line of another day stays: that day is still not saved.
#[test]
fn a_saved_work_day_keeps_the_line_of_another_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let folder = dir.path().join("work_days");
    std::fs::write(&folder, "not a folder").unwrap();
    let today = app.current_date;
    app.current_date = today.add_days(-1).unwrap();
    drop(app.update(Message::WorkDay(WorkDayMsg::EditStart)));
    drop(app.update(Message::WorkDay(WorkDayMsg::StartInputChanged(
        "08:00".into(),
    ))));
    drop(app.update(Message::WorkDay(WorkDayMsg::EditSave)));
    let failed = app.notices.text().unwrap();
    std::fs::remove_file(&folder).unwrap();
    app.current_date = today;
    app.work_day_edit = crate::app::WorkDayEditState::default();
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    assert!(folder.join("2025-01.json").is_file());
    assert_eq!(app.notices.text(), Some(failed));
}

/// The history is one file: what could not be written is over once it is written.
#[test]
fn a_save_of_the_pensum_history_that_works_takes_the_line_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let file = dir.path().join("pensum_history.json");
    if file.is_file() {
        std::fs::remove_file(&file).unwrap();
    }
    std::fs::create_dir(&file).unwrap();
    let change = |app: &mut EasyHarvest, month| {
        app.change_history_or_warn(|history| {
            let own = history.own.as_mut().unwrap();
            let percentage = Percentage::new(0.5).unwrap();
            let change = PensumChange { percentage };
            let day = Date::new(2025, month, 1).unwrap();
            own.pensum.changes.insert(day, change);
        })
    };
    assert!(!change(&mut app, 2));
    let failed = app.notices.text().unwrap();
    assert!(
        failed.starts_with("Failed to save the pensum history: "),
        "{failed}"
    );
    std::fs::remove_dir(&file).unwrap();
    assert!(change(&mut app, 3));
    assert_eq!(app.notices.text(), None);
}

/// The same failure again says nothing new.
#[test]
fn a_failure_that_comes_again_is_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.page = Page::Settings;
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    std::fs::write(dir.path().join("work_days"), "not a folder").unwrap();
    for _ in 0..2 {
        drop(app.update(Message::Settings(SettingsMsg::TeamLeadModeToggle)));
        drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    }
    let shown = lines(&app);
    assert_eq!(shown.len(), 2, "{shown:?}");
}

/// The split runs with each new day, and finds the same month unreadable.
#[test]
fn the_same_note_of_a_later_split_is_no_new_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    std::fs::write(dir.path().join("work_days"), "not a folder").unwrap();
    for day in 1..=2 {
        app.clock = at(NOON + day * 86_400);
        drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    }
    let shown = lines(&app);
    let of_split = |line: &&String| line.starts_with("Failed to save work day: ");
    assert_eq!(shown.iter().filter(of_split).count(), 1, "{shown:?}");
}

/// What may be left in Harvest under another account says nothing about the one in use.
#[tokio::test]
async fn a_failure_of_an_account_that_was_left_stays_when_the_same_action_works_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let refused = |text: &str| Err(SaveError::Refused(text.into()));
    let answer = EntryMsg::Deleted(5, refused("The lift is stuck."));
    let late = app.answer_for_account(iced::Task::done(entry_msg(answer)));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    finish(&mut app, late).await;
    let left = "A booking was not deleted: The lift is stuck.";
    assert_eq!(lines(&app), [left]);
    drop(app.update(entry_msg(EntryMsg::Deleted(
        5,
        refused("The cake is a lie."),
    ))));
    drop(app.update(entry_msg(EntryMsg::Deleted(5, Ok(())))));
    assert_eq!(lines(&app), [left]);
}

/// A failure about one booking, and how each action on a booking answers.
type OfBooking = (&'static str, fn(i64, Result<(), String>) -> Message);

const OF_BOOKINGS: [OfBooking; 4] = [
    ("A booking was not deleted: ", |id, r| {
        entry_msg(EntryMsg::Deleted(id, r.map_err(SaveError::Refused)))
    }),
    ("A booking was not deleted: ", |id, r| {
        Message::Vacation(VacationMsg::EntryDeleted(id, r.map_err(SaveError::Refused)))
    }),
    ("The timer was not started: ", |id, r| {
        let answer = r.map(|()| entry(id, "2025-01-15", 0.0, 1, true));
        entry_msg(EntryMsg::TimerStarted(id, answer))
    }),
    ("The timer was not stopped: ", |id, r| {
        let answer = r.map(|()| entry(id, "2025-01-15", 0.0, 1, false));
        entry_msg(EntryMsg::TimerStopped(id, answer))
    }),
];

#[test]
fn a_booking_that_works_leaves_the_line_about_another_booking() {
    let dir = tempfile::tempdir().unwrap();
    for (what, message) in OF_BOOKINGS {
        let mut app = connected(dir.path(), NOBODY);
        let mut send = |id, result: Result<(), &str>| {
            drop(app.update(message(id, result.map_err(str::to_owned))));
            lines(&app)
        };
        let a = format!("{what}The lift is stuck.");
        assert_eq!(send(5, Err("The lift is stuck.")), std::slice::from_ref(&a));
        assert_eq!(
            send(6, Ok(())),
            std::slice::from_ref(&a),
            "{what}another one worked"
        );
        let both = send(6, Err("The lift is stuck."));
        assert_eq!(both, [a.clone(), a.clone()], "{what}two bookings");
        assert_eq!(send(5, Ok(())), [a], "{what}only its own goes");
    }
}

#[test]
fn a_start_day_of_one_member_leaves_the_line_about_another() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![team_member(7, "Chell"), team_member(8, "Wheatley")];
    let detected = |id, result: Result<(), &str>| {
        let result = result.map(|()| None).map_err(str::to_owned);
        Message::Team(TeamMsg::FirstWorkDayDetected(id, result))
    };
    drop(app.update(detected(7, Err("The lift is stuck."))));
    drop(app.update(detected(8, Ok(()))));
    assert_eq!(lines(&app).len(), 1, "another one was found");
    drop(app.update(detected(8, Err("The lift is stuck."))));
    assert_eq!(lines(&app).len(), 2, "two members");
    drop(app.update(detected(7, Ok(()))));
    assert_eq!(lines(&app).len(), 1);

    app.notices.clear();
    let typed = |app: &mut EasyHarvest, id, text: &str| {
        let typed = TeamMsg::FirstWorkDayInputChanged(id, text.into());
        drop(app.update(Message::Team(typed)));
        drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(id))));
    };
    typed(&mut app, 7, "cake");
    typed(&mut app, 8, "01.01.2025");
    assert_eq!(lines(&app).len(), 1, "another one was saved");
    typed(&mut app, 8, "cake");
    assert_eq!(lines(&app).len(), 2, "two members");
}

/// A folder in the place of the history file, which cannot be written then.
fn with_history_blocked(app: &mut EasyHarvest, act: impl FnOnce(&mut EasyHarvest)) {
    let file = app.settings.data_dir.join("pensum_history.json");
    if file.is_file() {
        std::fs::remove_file(&file).unwrap();
    }
    std::fs::create_dir(&file).unwrap();
    act(app);
    std::fs::remove_dir(&file).unwrap();
}

/// A change of the history that the app makes by itself.
fn upkeep(app: &mut EasyHarvest, month: u32) {
    app.change_history_or_warn(|history| {
        let own = history.own.as_mut().unwrap();
        let percentage = Percentage::new(0.5).unwrap();
        let day = Date::new(2025, month, 1).unwrap();
        own.pensum.changes.insert(day, PensumChange { percentage });
    });
}

fn delete(app: &mut EasyHarvest, month: u32) {
    let day = Date::new(2025, month, 1).unwrap();
    let delete = PensumMsg::Delete(crate::app::Person::Own, day);
    drop(app.update(Message::Pensum(delete)));
}

#[test]
fn a_change_of_the_user_that_was_not_saved_is_told_until_a_change_of_theirs_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    upkeep(&mut app, 2);
    upkeep(&mut app, 3);
    with_history_blocked(&mut app, |app| delete(app, 2));
    let failed = lines(&app);
    assert_eq!(failed.len(), 1, "{failed:?}");
    upkeep(&mut app, 4);
    assert_eq!(lines(&app), failed, "the app saved something else");
    delete(&mut app, 3);
    assert_eq!(app.notices.text(), None);
}

#[test]
fn what_the_app_could_not_save_by_itself_is_over_with_a_change_of_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    upkeep(&mut app, 2);
    with_history_blocked(&mut app, |app| upkeep(app, 3));
    assert_eq!(lines(&app).len(), 1);
    delete(&mut app, 2);
    assert_eq!(app.notices.text(), None);
}

/// What the start reports and that logging is off are two things; each can go without the other.
#[test]
fn two_notices_of_the_start_are_two_lines_and_close_alone() {
    let mut read = Notices::default();
    read.add(Topic::Files, NOTICE);
    let off = "Logging is off.";
    let mut notices = crate::app::join_notices(read, Some(off));
    assert_eq!(notices.text(), Some(format!("{NOTICE}\n{off}")));
    notices.close(|topic| topic == Topic::Logging);
    assert_eq!(notices.text().as_deref(), Some(NOTICE));
}

/// An app that was started without a network, and the network.
async fn started_offline(dir: &std::path::Path) -> (EasyHarvest, Log, Arc<AtomicBool>) {
    let (url, log, is_online) = harvest();
    let mut app = connected(dir, &url);
    app.harvest_user_id = None;
    app.window.tray_available = true;
    run(&mut app, Message::LoadProfile).await;
    assert_eq!(lines(&app).len(), 1);
    (app, log, is_online)
}

fn asked_for_user(log: &Log) -> usize {
    let requests = log.all();
    requests.iter().filter(|r| r.path == "/users/me").count()
}

/// The computer starts the app before the Wi-Fi is there.
#[tokio::test]
async fn a_start_without_a_network_recovers_with_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log, is_online) = started_offline(dir.path()).await;
    for second in [30, 60, 90, 120] {
        app.clock = at(NOON + second);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    }
    assert_eq!(asked_for_user(&log), 3, "the start and once a minute");
    assert_eq!(lines(&app).len(), 1);
    is_online.store(true, Ordering::SeqCst);
    for minute in 3..10 {
        app.clock = at(NOON + minute * 60);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    }
    assert_eq!(asked_for_user(&log), 4, "until it is known");
    assert_eq!((app.harvest_user_id, app.entries.len()), (Some(1), 1));
    assert_eq!(app.notices.text(), None);
}

#[tokio::test]
async fn a_start_without_a_network_recovers_when_the_window_is_opened() {
    for is_open in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _, is_online) = started_offline(dir.path()).await;
        app.window_id = is_open.then(iced::window::Id::unique);
        is_online.store(true, Ordering::SeqCst);
        run(&mut app, Message::TrayToggle).await;
        assert_eq!((app.harvest_user_id, app.entries.len()), (Some(1), 1));
        assert_eq!(app.notices.text(), None);
    }
}

/// Three causes are three things, not one long text.
#[tokio::test]
async fn there_is_a_gap_between_the_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.notices.add(Topic::Files, NOTICE);
    app.notices.add(Topic::Files, "The cake is a lie.");
    let texts = texts_in(app.view(iced::window::Id::unique()), 520.0).await;
    let place = |wanted: &str| texts.iter().find(|(text, _)| text == wanted).unwrap().1;
    let (first, second) = (place(NOTICE), place("The cake is a lie."));
    let gap = second.y - (first.y + first.height);
    assert!((4.0..=8.0).contains(&gap), "{gap}");
}

/// Whoever closes the line knows that there is no network.
#[tokio::test]
async fn a_closed_line_does_not_come_back_with_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log, _) = started_offline(dir.path()).await;
    app.settings.first_work_day = Date::new(2025, 1, 1);
    let line = lines(&app)[0].clone();
    click(&mut app, "\u{d7}").await;
    assert_eq!(app.notices.text(), None);
    for minute in 1..10 {
        app.clock = at(NOON + minute * 60);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        assert_eq!(app.notices.text(), None, "minute {minute}");
    }
    assert_eq!(asked_for_user(&log), 10, "it is asked for all the same");

    for action in [
        Message::Nav(NavMsg::PageChanged(Page::Day)),
        Message::Nav(NavMsg::DatePrev),
        Message::TrayToggle,
    ] {
        let name = format!("{action:?}");
        app.window_id = None;
        run(&mut app, action).await;
        assert_eq!(lines(&app), std::slice::from_ref(&line), "{name}");
        click(&mut app, "\u{d7}").await;
        assert_eq!(app.notices.text(), None);
    }
}

#[tokio::test]
async fn a_closed_line_comes_back_with_another_cause_or_after_a_success() {
    let dir = tempfile::tempdir().unwrap();
    for cause in &CAUSES[..2] {
        let mut app = connected(dir.path(), NOBODY);
        app.settings.first_work_day = Date::new(2025, 1, 1);
        let line = |text: &str| format!("{}{text}", cause.0);
        answer(&mut app, cause, Err("The lift is stuck."));
        click(&mut app, "\u{d7}").await;
        answer(&mut app, cause, Err("The lift is stuck."));
        assert_eq!(app.notices.text(), None, "{}", cause.0);
        answer(&mut app, cause, Err("The cake is a lie."));
        assert_eq!(lines(&app), [line("The cake is a lie.")]);
        answer(&mut app, cause, Ok(()));
        assert_eq!(app.notices.text(), None);
        answer(&mut app, cause, Err("The lift is stuck."));
        assert_eq!(lines(&app), [line("The lift is stuck.")]);
    }
}

/// Both stay closed: what was read once is not said again by the clock.
#[tokio::test]
async fn another_failure_of_the_same_thing_shows_although_one_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    for cause in &CAUSES[..2] {
        let mut app = connected(dir.path(), NOBODY);
        app.settings.first_work_day = Date::new(2025, 1, 1);
        answer(&mut app, cause, Err("The lift is stuck."));
        click(&mut app, "\u{d7}").await;
        answer(&mut app, cause, Err("The cake is a lie."));
        assert_eq!(lines(&app), [format!("{}The cake is a lie.", cause.0)]);
        click(&mut app, "\u{d7}").await;
        for text in ["The lift is stuck.", "The cake is a lie."] {
            answer(&mut app, cause, Err(text));
            assert_eq!(app.notices.text(), None, "{}{text}", cause.0);
        }
    }
}

/// The rest is asked for by the user only, so each failure answers a new press.
#[tokio::test]
async fn a_closed_line_about_something_the_user_does_comes_back_each_time() {
    let dir = tempfile::tempdir().unwrap();
    for cause in &CAUSES[2..] {
        let mut app = connected(dir.path(), NOBODY);
        app.settings.first_work_day = Date::new(2025, 1, 1);
        for _ in 0..2 {
            answer(&mut app, cause, Err("The lift is stuck."));
            assert_eq!(lines(&app), [format!("{}The lift is stuck.", cause.0)]);
            click(&mut app, "\u{d7}").await;
            assert_eq!(app.notices.text(), None);
        }
    }
}

/// An app with a known user whose day did not load, and how often the day was asked for.
async fn day_not_loaded(dir: &std::path::Path) -> (EasyHarvest, Log, Arc<AtomicBool>) {
    let (url, log, is_online) = harvest();
    let mut app = connected(dir, &url);
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Day))).await;
    assert_eq!(app.day_note(), Some("Not loaded."));
    assert_eq!(asked_for_day(&log), 1);
    (app, log, is_online)
}

fn asked_for_day(log: &Log) -> usize {
    let requests = log.all();
    let of_day = requests.iter().filter(|r| r.path.contains("from="));
    of_day.count()
}

/// The window is open on a day while the network is away for hours.
#[tokio::test]
async fn a_day_that_did_not_load_recovers_with_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log, is_online) = day_not_loaded(dir.path()).await;
    let is_of_day = |line: &String| line.starts_with("Could not load the day: ");
    assert!(lines(&app).iter().any(is_of_day));
    for second in [30, 60, 90, 120] {
        app.clock = at(NOON + second);
        let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
        assert_eq!(app.day_note(), Some("Not loaded."), "nothing flashes");
        finish(&mut app, task).await;
    }
    assert_eq!(asked_for_day(&log), 3, "once a minute");
    assert!(lines(&app).iter().any(is_of_day));
    is_online.store(true, Ordering::SeqCst);
    for minute in 3..10 {
        app.clock = at(NOON + minute * 60);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    }
    assert_eq!(asked_for_day(&log), 4, "until it has loaded");
    assert_eq!((app.entries.len(), app.day_note()), (1, None));
    assert!(!lines(&app).iter().any(is_of_day));
}

#[tokio::test]
async fn the_clock_asks_for_a_day_only_when_it_is_shown_and_missing() {
    type Case = (&'static str, fn(&mut EasyHarvest));
    let cases: [Case; 5] = [
        ("another page", |app| app.page = Page::Bookings),
        ("logged out", |app| app.client = None),
        ("a load that runs", |app| {
            drop(app.update(Message::Nav(NavMsg::DatePrev)));
        }),
        ("a question about an entry", |app| {
            app.pending_delete = Some(5);
        }),
        ("the clock's own load that runs", |app| {
            app.clock = at(NOON + 60);
            drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
        }),
    ];
    for (name, change) in cases {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _, _) = day_not_loaded(dir.path()).await;
        change(&mut app);
        let number = |app: &EasyHarvest| app.account_requests.reads.number_of(AccountRequest::Day);
        let before = number(&app);
        app.clock = at(NOON + 3600);
        drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
        assert_eq!(number(&app), before, "{name}");
    }
}
