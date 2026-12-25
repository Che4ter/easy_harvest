//! `settings.json` is synced before `pensum_history.json`: the app reads the history as soon as it
//! is there, without a restart.

use super::delete_question::assert_cancel_is_under_the_pointer;
use super::unusable::{break_history, folder};
use super::*;
use crate::app::{AccountRequest, NavMsg};

/// How the history is not there yet when the app starts.
const WAYS: [&str; 4] = ["missing", "half", "damaged", "unreadable"];

/// What the user reads when they start the app on a second computer too early.
const MISSING: &str = "Your pensum history is not in the data folder yet, probably because the folder is still syncing. No balance is shown until it is there. See Settings \u{2192} Pensum.";

/// What makes the app look at the folder.
type Look = (&'static str, fn(&mut EasyHarvest));

const LOOKS: [Look; 3] = [
    ("open a page", |app| {
        send(app, Message::Nav(NavMsg::PageChanged(Page::Day)));
    }),
    ("show the window", |app| send(app, Message::TrayToggle)),
    ("a new day", |app| {
        let tomorrow = app.now.date().add_days(1).unwrap();
        read_clock_on(app, tomorrow);
    }),
];

fn open_day(app: &mut EasyHarvest) {
    LOOKS[0].1(app);
}

/// A folder in which the user has 60 % since 10 January and Sam 40 %, and its history.
fn planned() -> (tempfile::TempDir, Vec<u8>) {
    let dir = old_folder();
    let mut app = started(dir.path());
    for (who, percent) in [(Person::Own, 60.0), (SAM, 40.0)] {
        plan(&mut app, who, d(2025, 1, 10), percent);
        // No past year is affected.
        assert_eq!(app.start_carryover_job(who).units(), 0);
    }
    let history = read(dir.path(), HISTORY);
    (dir, history)
}

/// The app started on a folder whose history is late the given way.
fn started_too_early(way: &str) -> (tempfile::TempDir, Vec<u8>, EasyHarvest) {
    let (dir, history) = planned();
    break_history(dir.path(), way);
    if way == "half" {
        std::fs::write(dir.path().join(HISTORY), &history[..history.len() / 2]).unwrap();
    }
    let app = started(dir.path());
    assert!(!app.has_usable_history(), "{way}");
    (dir, history, app)
}

fn remove(dir: &Path) {
    let file = dir.join(HISTORY);
    if file.is_dir() {
        std::fs::remove_dir(&file).unwrap();
    } else if file.exists() {
        std::fs::remove_file(&file).unwrap();
    }
}

fn arrive(dir: &Path, history: &[u8]) {
    remove(dir);
    std::fs::write(dir.join(HISTORY), history).unwrap();
}

#[test]
fn a_look_reads_a_history_that_arrived_after_the_start() {
    for way in WAYS {
        for (name, look) in LOOKS {
            let (dir, history, mut app) = started_too_early(way);
            look(&mut app);
            assert!(!app.has_usable_history(), "{way}, {name}: not there yet");

            arrive(dir.path(), &history);
            look(&mut app);
            assert_eq!(app.notices.text(), None, "{way}, {name}");
            assert_eq!(app.pensum_today(Person::Own), pct(60.0), "{way}, {name}");
            assert_eq!(app.pensum_today(SAM), pct(40.0), "{way}, {name}");
            for who in [Person::Own, SAM] {
                assert!(app.year_inputs(who, 2025).is_some(), "{way}, {name}");
            }
            assert!(app.vacation.summary.is_some(), "{way}, {name}");
            assert!((app.cached_expected_hours - 4.92).abs() < 1e-9, "{way}");
            assert_eq!(read(dir.path(), HISTORY), history, "{way}, {name}");
        }
    }
}

/// The calculations that waited for it start, one for each.
#[test]
fn a_late_history_starts_the_calculations() {
    let dir = old_folder();
    drop(started(dir.path()));
    let history = read(dir.path(), HISTORY);
    break_history(dir.path(), "missing");
    let mut app = started_on(dir.path(), d(2026, 1, 15));
    assert_eq!(app.follow_other_computers_on_page().units(), 0);
    arrive(dir.path(), &history);
    assert_eq!(app.follow_other_computers_on_page().units(), 2);
}

/// As at a start: nobody here wrote the other percentage.
#[test]
fn a_change_by_an_older_version_is_told_with_the_late_history() {
    for is_before_start in [true, false] {
        let (dir, history) = planned();
        break_history(dir.path(), "missing");
        let older = |json: &mut serde_json::Value| json["work_percentage"] = 0.7.into();
        if is_before_start {
            edit(dir.path(), "settings.json", older);
        }
        let mut app = started(dir.path());
        if !is_before_start {
            edit(dir.path(), "settings.json", older);
        }
        arrive(dir.path(), &history);
        open_day(&mut app);
        assert_eq!(app.pensum_today(Person::Own), pct(60.0));
        let outside = app.pensum_changed_outside(Person::Own);
        assert_eq!(outside, Some(pct(70.0)), "{is_before_start}");
    }
}

/// An older version changed it before this one started, so a start with the history finds it too.
#[test]
fn another_first_work_day_outdates_the_late_history() {
    let (dir, history) = planned();
    break_history(dir.path(), "missing");
    let older = |json: &mut serde_json::Value| json["first_work_day"] = "2023-04-01".into();
    edit(dir.path(), "settings.json", older);
    let mut app = started(dir.path());
    arrive(dir.path(), &history);
    app.follow_other_computers();
    assert_eq!(outdated_from(&app, Person::Own), Some(2024));
    assert_eq!(outdated_from(&app, SAM), None);
}

#[test]
fn a_member_removed_meanwhile_leaves_the_late_history() {
    let (dir, history, mut app) = started_too_early("missing");
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    arrive(dir.path(), &history);
    open_day(&mut app);
    assert!(json(dir.path(), HISTORY)["members"]["9"].is_null());
    assert!(app.person_pensum(Person::Own).is_some());
}

/// The page after a log in while only the old field is known.
fn after_a_log_in_at_80_percent(app: &mut EasyHarvest) {
    app.settings.work_percentage = 0.8;
    open_work(app);
    send(app, Message::Setup(SetupMsg::Change));
    assert_eq!(app.shown_pensum(), Some(pct(80.0)));
}

/// The hours of the week and the days are not those of another pensum, so they stay.
#[test]
fn what_was_typed_after_a_log_in_stays_when_the_history_arrives() {
    for by_button in [false, true] {
        let (dir, history, mut app) = started_too_early("missing");
        after_a_log_in_at_80_percent(&mut app);
        for typed in [
            SetupMsg::WeekChanged("42".into()),
            SetupMsg::DaysChanged("27".into()),
        ] {
            send(&mut app, Message::Setup(typed));
        }
        app.settings_form.first_work_day_input = "01.02.2023".into();
        arrive(dir.path(), &history);
        send(
            &mut app,
            if by_button {
                Message::Pensum(PensumMsg::TryAgain)
            } else {
                Message::TrayToggle
            },
        );
        assert_eq!(
            app.setup.error.as_deref(),
            Some("Your pensum is 60 %, not 80 %. Check the hours a week.")
        );
        assert_eq!(
            app.work().unwrap().line(),
            "You work 25.2 h a week: 60 % of 42 h."
        );
        assert_eq!(app.settings_form.first_work_day_input, "01.02.2023");
        send(&mut app, Message::Setup(SetupMsg::FitsMe));
        assert_eq!((app.setup.step, app.setup.error.clone()), (None, None));
        assert_eq!(app.settings.total_weekly_hours, 42.0);
        assert_eq!(app.settings.total_holiday_days_per_year, 27);
    }
}

/// The hours were saved as they are typed, so nothing of them is lost when they follow.
#[test]
fn the_hours_of_another_computer_are_shown_when_they_arrive_with_the_history() {
    let (dir, history, mut app) = started_too_early("missing");
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Settings)));
    let typed = format!("{},0", app.settings.total_weekly_hours);
    for message in [
        SettingsMsg::WeeklyHoursChanged(typed.clone()),
        SettingsMsg::HolidaysChanged("27".into()),
        SettingsMsg::SaveProfile,
    ] {
        send(&mut app, Message::Settings(message));
    }
    assert_eq!(app.settings.total_holiday_days_per_year, 27);
    assert_eq!(app.settings_form.weekly_hours_input, typed);
    let theirs = |json: &mut serde_json::Value| json["total_weekly_hours"] = 36.0.into();
    edit(dir.path(), "settings.json", theirs);
    arrive(dir.path(), &history);
    send(&mut app, Message::TrayToggle);
    assert_eq!(app.settings.total_weekly_hours, 36.0);
    assert_eq!(app.settings_form.weekly_hours_input, "36");
}

#[test]
fn a_missing_history_is_said_to_be_syncing_and_a_damaged_one_not() {
    for way in WAYS {
        let (dir, _, mut app) = started_too_early(way);
        let is_missing = way == "missing";
        let shown = if is_missing {
            MISSING
        } else {
            HISTORY_UNUSABLE
        };
        assert_eq!(
            app.notices.text().as_deref().unwrap().lines().last(),
            Some(shown)
        );
        let problem = app.history_problem().unwrap();
        assert_eq!(
            problem.contains("is missing"),
            is_missing,
            "{way}: {problem}"
        );

        // It arrives damaged, or a damaged one is deleted.
        if is_missing {
            arrive(dir.path(), b"{ \"own\": {");
        } else {
            remove(dir.path());
        }
        send(&mut app, Message::TrayToggle);
        let shown = if is_missing {
            HISTORY_UNUSABLE
        } else {
            MISSING
        };
        let banner = app.notices.text().unwrap();
        assert_eq!(banner.lines().last(), Some(shown), "{way}");
        assert_eq!(
            banner.matches("pensum history").count(),
            1,
            "{way}: {banner}"
        );
        assert!(!app.has_usable_history(), "{way}");
    }
}

/// Such a file has never been there for them.
#[test]
fn a_user_of_v1_13_0_gets_no_banner() {
    let dir = old_folder();
    let mut app = started(dir.path());
    assert_eq!(app.notices.text(), None);
    for (name, look) in LOOKS {
        look(&mut app);
        assert_eq!(app.notices.text(), None, "{name}");
        assert!(app.has_usable_history(), "{name}");
    }
}

#[test]
fn a_look_writes_nothing_while_the_history_is_not_there() {
    for way in ["missing", "damaged", "unreadable"] {
        let dir = folder(way);
        let mut app = started(dir.path());
        let before = state_of(dir.path());
        for (name, look) in LOOKS {
            look(&mut app);
            assert_eq!(state_of(dir.path()), before, "{way}, {name}");
            assert!(app.year_inputs(Person::Own, 2025).is_none(), "{way}");
        }
    }
}

/// On a folder that is still syncing it would be written beside the one on its way.
#[tokio::test]
async fn a_new_history_in_place_of_a_missing_one_asks_first() {
    const QUESTION: &str = "The folder may still be syncing. Start a new history anyway?";
    for step in [None, Some(SetupStep::Work)] {
        for width in [480.0, 520.0] {
            let (dir, history, mut app) = started_too_early("missing");
            app.page = Page::Settings;
            app.setup.step = step;
            let ask = PensumMsg::DeleteAsk(Person::Own, ListEntry::MissingHistory);
            let button = "Start a new history";
            let ask = Message::Pensum(ask);
            let [before, after] =
                assert_cancel_is_under_the_pointer(&mut app, width, button, ask.clone()).await;
            let is_asked = |texts: &[(String, _)]| texts.iter().any(|(text, _)| text == QUESTION);
            assert_eq!([is_asked(&before), is_asked(&after)], [false, true]);
            let others = ["Try again", "Start a new history"];
            let stays = |text: &&(String, _)| after.contains(text) || others.contains(&&*text.0);
            let moved = before.iter().find(|text| !stays(text));
            assert_eq!(moved, None, "step {step:?} at {width}");
            assert!(!dir.path().join(HISTORY).exists());

            send(&mut app, Message::Pensum(PensumMsg::DeleteCancel));
            assert!(app.pensum.question.is_none());
            send(&mut app, ask.clone());
            send(&mut app, Message::Pensum(PensumMsg::StartNew));
            assert!(app.pensum.question.is_none());
            assert!(app.has_usable_history());

            // The question is void once the history is there.
            remove(dir.path());
            app = started(dir.path());
            send(&mut app, ask);
            assert!(app.pensum.question.is_some());
            arrive(dir.path(), &history);
            send(&mut app, Message::TrayToggle);
            assert!(app.pensum.question.is_none());
        }
    }
}

#[tokio::test]
async fn a_new_history_in_place_of_a_damaged_one_asks_nothing() {
    for way in ["damaged", "unreadable"] {
        let (_dir, _, mut app) = started_too_early(way);
        app.page = Page::Settings;
        assert!(!app.asks_before_new_history(), "{way}");
        let texts = shown(&app).await;
        assert!(texts.iter().any(|text| text == "Start a new history"));
    }
}

/// More of the file arrives, and it is still not whole.
#[test]
fn a_file_that_grows_leaves_one_backup() {
    let (dir, history, mut app) = started_too_early("half");
    for part in [history.len() * 2 / 3, history.len() - 3] {
        std::fs::write(dir.path().join(HISTORY), &history[..part]).unwrap();
        send(&mut app, Message::TrayToggle);
        assert!(!app.has_usable_history(), "{part} bytes");
    }
    let files = std::fs::read_dir(dir.path()).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    let backups: Vec<_> = names.filter(|name| name.contains("corrupt")).collect();
    assert_eq!(backups.len(), 1, "{backups:?}");
}

/// The team page is open in the tray, and the team file is the last to arrive.
#[test]
fn a_member_who_arrives_after_the_history_gets_a_card() {
    let dir = old_folder();
    drop(started(dir.path()));
    let team = read(dir.path(), "team_settings.json");
    std::fs::remove_file(dir.path().join("team_settings.json")).unwrap();
    let mut app = started(dir.path());
    app.page = Page::Team;
    send(&mut app, Message::TrayToggle);
    assert!(!app.is_running(AccountRequest::Member(9)));
    std::fs::write(dir.path().join("team_settings.json"), team).unwrap();
    send(&mut app, Message::TrayToggle);
    assert!(app.is_running(AccountRequest::Member(9)));
}
