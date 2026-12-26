use super::*;
use crate::app::Clock;
use crate::app::drawn::shown;
use crate::app::harvest_stub::{Log, NOBODY, messages, names_refusal, run, stub};
use crate::app::{InstallError, Page};
use crate::app::{NavMsg, SchemaMsg, WorkDayMsg};
use crate::logging::capture::capture_log;
use easy_harvest_store::schema::FILE_NAME;

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;
/// The spread of the computer in these tests.
const SPREAD: i64 = 1200;
const BETA: &str = "v9.0.0-beta.1";

/// An app whose last check was at noon on 15 January; only the tray icon is left.
fn app(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.update_schedule.spread_secs = SPREAD;
    app
}

fn assets() -> UpdateAssets {
    UpdateAssets {
        binary_url: format!("{NOBODY}/bin"),
        expected_sha256: "aa".into(),
        size: None,
    }
}

fn available() -> UpdateState {
    UpdateState::Available {
        tag: "v9.0.0".into(),
        assets: Some(assets()),
    }
}

fn downloading() -> UpdateState {
    UpdateState::Downloading {
        tag: "v9.0.0".into(),
        assets: assets(),
    }
}

fn installing() -> UpdateState {
    UpdateState::Installing {
        tag: "v9.0.0".into(),
        assets: assets(),
    }
}

fn failed() -> UpdateState {
    UpdateState::Failed {
        tag: "v9.0.0".into(),
        reason: "disk full".into(),
        assets: assets(),
    }
}

fn by_hand() -> UpdateState {
    UpdateState::AvailableByHand {
        tag: "v9.0.0".into(),
    }
}

fn needs_restart() -> UpdateState {
    UpdateState::InstalledNeedsManualRestart {
        tag: "v9.0.0".into(),
        reason: "no".into(),
    }
}

/// The clock ticks `seconds` after the start; returns whether a check started.
fn tick(app: &mut EasyHarvest, seconds: i64) -> bool {
    let start = 1_736_942_400;
    let now = Timestamp::from_unix_seconds(start + seconds).unwrap();
    app.clock = Clock::Fixed(now);
    let before = app.update_schedule.checked_at;
    let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
    let is_started = app.update_schedule.checked_at != before;
    if is_started {
        assert_eq!(app.update_schedule.checked_at, now);
        assert!(task.units() > 0, "the request is sent");
    }
    is_started
}

fn apply(app: &mut EasyHarvest, result: UpdateCheck) {
    let channel = channel_of(&app.settings);
    drop(app.update(Message::UpdateCheckResult(channel, result)));
}

#[test]
fn a_check_runs_once_a_day_plus_the_spread_also_without_a_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    let first = DAY + SPREAD;
    for (seconds, is_due) in [
        (60, false),
        (first - 1, false),
        (first, true),
        (first + 60, false),
        (first + DAY, false),
        (2 * first, true),
        // The computer slept for a week.
        (10 * DAY, true),
        (10 * DAY + 60, false),
    ] {
        assert_eq!(tick(&mut app, seconds), is_due, "after {seconds} s");
    }
    app.window.visible = true;
    assert!(tick(&mut app, 12 * DAY), "with a window too");
}

/// A computer that starts before its network is up would otherwise never hear of a new version.
#[test]
fn after_a_failed_check_the_next_one_comes_after_an_hour_plus_the_spread() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    let again = HOUR + SPREAD;
    // Every failed check is followed after the same time: the waits do not grow.
    for failures in 0..4 {
        apply(&mut app, UpdateCheck::Failed);
        let last = failures * again;
        assert!(!tick(&mut app, last + again - 1), "{failures}");
        assert!(tick(&mut app, last + again), "{failures}");
    }
    let last = 4 * again;
    for good in [UpdateCheck::NoNewer, UpdateCheck::SwitchedOff] {
        apply(&mut app, UpdateCheck::Failed);
        apply(&mut app, good);
        assert!(!tick(&mut app, last + DAY), "a good check holds for a day");
    }
    assert!(tick(&mut app, last + DAY + SPREAD));
}

/// The check that failed asked for a channel the settings have left; the one that counts runs.
#[test]
fn a_failure_on_the_channel_left_behind_brings_no_early_check() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    drop(app.update(Message::TestVersionsToggled(true)));
    drop(app.update(Message::UpdateCheckResult(
        Channel::Stable,
        UpdateCheck::Failed,
    )));
    assert!(!tick(&mut app, HOUR + SPREAD));
}

/// The check fails while the user has already started the version offered before.
#[test]
fn a_check_that_fails_during_a_download_is_made_up_for_after_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.update_state = downloading();
    apply(&mut app, UpdateCheck::Failed);
    app.update_state = failed();
    assert!(tick(&mut app, HOUR + SPREAD));
}

/// Otherwise no check would run until the clock is back where it was.
#[test]
fn a_clock_set_back_does_not_stop_the_checks() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    assert!(tick(&mut app, -400 * DAY));
    assert!(!tick(&mut app, -400 * DAY + 60));
}

#[test]
fn the_spread_is_at_most_an_hour_and_differs() {
    let settings = Settings::default();
    let now = Timestamp::from_unix_seconds(0).unwrap();
    let spreads: std::collections::BTreeSet<i64> = (0..50)
        .map(|_| UpdateSchedule::of(None, &settings, now).spread_secs)
        .collect();
    assert!(spreads.len() > 10, "{spreads:?}");
    let within = |s: &i64| (0..=3600).contains(s);
    assert!(spreads.iter().all(within), "{spreads:?}");
}

#[test]
fn no_check_runs_while_an_update_is_under_way() {
    let dir = tempfile::tempdir().unwrap();
    for state in [downloading(), installing(), needs_restart()] {
        let mut app = app(dir.path());
        let before = format!("{state:?}");
        app.update_state = state;
        assert!(!tick(&mut app, 3 * DAY), "{before}");
        assert_eq!(format!("{:?}", app.update_state), before);
        // It is made up for once the update has failed.
        app.update_state = failed();
        assert!(tick(&mut app, 3 * DAY + 60), "{before}");
    }
}

#[test]
fn an_offer_stays_when_a_check_fails_and_goes_when_there_is_no_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    for state in [UpdateState::Idle, available(), by_hand(), failed()] {
        let before = format!("{state:?}");
        app.update_state = state;
        apply(&mut app, UpdateCheck::Failed);
        assert_eq!(format!("{:?}", app.update_state), before);
        assert_eq!(app.notices.text(), None);
        apply(&mut app, UpdateCheck::NoNewer);
        assert!(matches!(app.update_state, UpdateState::Idle), "{before}");
    }
}

/// The result of a check at `url` and what it wrote to the log.
fn checked(url: &str) -> (UpdateCheck, String) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let program = Installation::at(dir.path().join("easy_harvest"));
    let mut result = None;
    let log = capture_log(|| {
        result = Some(runtime.block_on(check(&program, Ok(url.to_owned()), Channel::Stable)));
    });
    (result.unwrap(), log)
}

#[test]
fn a_failed_check_is_logged_once_with_its_reason() {
    let (limited, _) = stub(|_, _| (403, "{}".into()));
    for url in [NOBODY, &limited] {
        let (result, log) = checked(url);
        assert_eq!(result, UpdateCheck::Failed, "{url}");
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains("the update check failed"), "{log}");
        let is_told = if url == NOBODY {
            names_refusal(&log)
        } else {
            log.contains("GitHub answered with an error (403).")
        };
        assert!(is_told, "{log}");
    }
    let (old, _) = stub(|_, _| (200, r#"{"tag_name":"v0.0.1"}"#.into()));
    assert_eq!(checked(&old), (UpdateCheck::NoNewer, String::new()));
}

/// The settings are synced: the toggle of another computer counts here too.
#[test]
fn a_channel_changed_on_another_computer_is_followed() {
    let dir = tempfile::tempdir().unwrap();
    let mut here = app(dir.path());
    drop(here.update(Message::TestVersionsToggled(true)));
    here.update_state = UpdateState::Available {
        tag: BETA.into(),
        assets: None,
    };

    let mut there = app(dir.path());
    there.take_over_settings();
    drop(there.update(Message::TestVersionsToggled(false)));

    here.take_over_settings();
    let task = here.update(Message::WorkDay(WorkDayMsg::Tick));
    assert!(matches!(here.update_state, UpdateState::Idle));
    assert!(task.units() > 0, "a check on the stable channel starts");
    let again = here.update(Message::WorkDay(WorkDayMsg::Tick));
    assert_eq!(again.units(), 0, "one check is enough");
}

/// The channel changed during a download that then fails.
#[test]
fn a_channel_left_during_a_download_is_followed_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    drop(app.update(Message::TestVersionsToggled(true)));
    app.update_state = UpdateState::Downloading {
        tag: BETA.into(),
        assets: assets(),
    };
    drop(app.update(Message::TestVersionsToggled(false)));
    assert!(matches!(app.update_state, UpdateState::Downloading { .. }));
    let task = app.update(Message::UpdateDownloaded(Err("no".into())));
    assert!(matches!(app.update_state, UpdateState::Idle));
    assert!(task.units() > 0, "a check on the stable channel starts");
}

/// The check that follows can fail, and the offer would be lost for no reason.
#[test]
fn a_stable_version_stays_offered_when_test_versions_are_switched_off() {
    let dir = tempfile::tempdir().unwrap();
    for state in [available(), by_hand(), failed()] {
        let mut app = app(dir.path());
        drop(app.update(Message::TestVersionsToggled(true)));
        let before = format!("{state:?}");
        app.update_state = state;
        let task = app.update(Message::TestVersionsToggled(false));
        assert_eq!(format!("{:?}", app.update_state), before);
        assert!(task.units() > 0, "a check on the stable channel starts");
    }
}

#[test]
fn an_offer_of_the_stable_channel_stays_when_test_versions_are_switched_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.update_state = available();
    drop(app.update(Message::TestVersionsToggled(true)));
    assert!(matches!(app.update_state, UpdateState::Available { .. }));
}

/// A program in a folder of its own, and GitHub with a newer version.
fn installed(files: &[&str]) -> (tempfile::TempDir, Installation, String, Log) {
    let dir = tempfile::tempdir().unwrap();
    for file in files {
        std::fs::write(dir.path().join(file), "").unwrap();
    }
    let program = Installation::at(dir.path().join("easy_harvest"));
    let (url, log) = stub(|_, _| (200, r#"{"tag_name":"v999.0.0"}"#.into()));
    (dir, program, url, log)
}

#[tokio::test]
async fn updates_switched_off_ask_nobody() {
    let (_dir, program, url, log) = installed(&["easy_harvest", "updates-off"]);
    let result = check(&program, Ok(url), Channel::Stable).await;
    assert_eq!(result, UpdateCheck::SwitchedOff);
    assert_eq!(log.all().len(), 0, "GitHub was asked");
}

/// Without it `updates-off` would do nothing in the real app.
#[test]
fn the_app_starts_with_its_own_program_file() {
    let now = Timestamp::from_unix_seconds(0).unwrap();
    let schedule = UpdateSchedule::new(&Settings::default(), now);
    let program = std::env::current_exe().unwrap().canonicalize().unwrap();
    let found = format!("{:?}", schedule.installation);
    let expected = format!("{:?}", Some(Installation::at(program)));
    assert_eq!(found, expected);
}

#[test]
fn the_first_check_runs_at_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.page = Page::Settings;
    let with_check = app.start_load().units();
    app.update_schedule.installation = None;
    let without = app.start_load().units();
    assert_eq!(with_check, without + 1);
}

/// Neither `updates-off` nor the folder can be looked at then.
#[test]
fn without_a_program_file_nobody_is_asked_and_nothing_is_offered() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.update_schedule.installation = None;
    assert_eq!(app.check_for_update().units(), 0, "at the start");
    app.update_schedule.checked_at = Timestamp::from_unix_seconds(0).unwrap();
    assert_eq!(app.check_for_update_when_due().units(), 0, "a day later");
    drop(app.update(Message::TestVersionsToggled(true)));
    let task = app.update(Message::TestVersionsToggled(false));
    assert_eq!(task.units(), 0, "on another channel");
    assert!(matches!(app.update_state, UpdateState::Idle));
}

/// Without "Update now": the button would fail.
#[tokio::test]
async fn a_copy_that_cannot_replace_itself_only_names_the_version() {
    let (dir, program, url, _) = installed(&["easy_harvest"]);
    let result = check(&program, Ok(url.clone()), Channel::Stable).await;
    assert!(matches!(result, UpdateCheck::Newer { .. }), "{result:?}");

    dir.close().unwrap();
    let result = check(&program, Ok(url), Channel::Stable).await;
    let tag = "v999.0.0".to_owned();
    assert_eq!(result, UpdateCheck::NewerByHand { tag });
}

#[test]
fn a_version_to_install_by_hand_is_shown_and_cannot_be_started() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    drop(app.update(Message::TestVersionsToggled(true)));
    let tag = BETA.to_owned();
    apply(&mut app, UpdateCheck::NewerByHand { tag });
    assert!(matches!(&app.update_state, UpdateState::AvailableByHand { tag } if tag == BETA));
    assert_eq!(app.update(Message::StartUpdate).units(), 0);
    drop(app.update(Message::TestVersionsToggled(false)));
    assert!(matches!(app.update_state, UpdateState::Idle), "withdrawn");
}

/// The folder took the test file, but the program in it belongs to somebody else.
#[test]
fn an_update_that_may_not_replace_the_program_is_left_to_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.update_state = installing();
    drop(app.update(Message::UpdateInstalled(Err(InstallError::NotAllowed))));
    assert_eq!(
        format!("{:?}", app.update_state),
        format!("{:?}", by_hand())
    );
}

#[test]
fn switched_off_takes_every_offer_away_until_the_file_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    for state in [UpdateState::Idle, available(), by_hand(), failed()] {
        app.update_state = state;
        apply(&mut app, UpdateCheck::SwitchedOff);
        assert!(matches!(app.update_state, UpdateState::SwitchedOff));
    }
    // The settings of another computer change the channel: the page keeps saying it.
    drop(app.update(Message::TestVersionsToggled(true)));
    drop(app.update(Message::TestVersionsToggled(false)));
    assert!(matches!(app.update_state, UpdateState::SwitchedOff));
    assert!(tick(&mut app, 2 * DAY), "it is looked for again");

    apply(&mut app, UpdateCheck::Failed);
    assert!(matches!(app.update_state, UpdateState::Idle));
}

/// The file was put there after the check that made the offer.
#[tokio::test]
async fn update_now_downloads_nothing_once_updates_are_switched_off() {
    let (_dir, program, url, log) = installed(&["easy_harvest", "updates-off"]);
    let data = tempfile::tempdir().unwrap();
    let mut app = app(data.path());
    app.update_schedule.installation = Some(program);
    app.update_state = UpdateState::Available {
        tag: "v999.0.0".into(),
        assets: Some(UpdateAssets {
            binary_url: format!("{url}/bin"),
            ..assets()
        }),
    };
    run(&mut app, Message::StartUpdate).await;
    assert_eq!(log.all().len(), 0, "the download was started");
    assert!(matches!(app.update_state, UpdateState::SwitchedOff));
}

/// The new version is in place already.
#[test]
fn switched_off_does_not_hide_a_running_install() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    for state in [installing(), needs_restart()] {
        let before = format!("{state:?}");
        app.update_state = state;
        apply(&mut app, UpdateCheck::SwitchedOff);
        assert_eq!(format!("{:?}", app.update_state), before);
    }
}

/// A version that fails before it shows anything leaves the way back.
#[tokio::test]
async fn the_replaced_version_goes_once_a_window_was_drawn() {
    use iced::advanced::subscription::{Event, into_recipes};
    use iced::futures::{StreamExt as _, stream};
    for is_setup in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        if is_setup {
            app.setup.step = Some(crate::app::setup::SetupStep::Connect);
        }
        let replaced = dir.path().join("program").join("easy_harvest.old");
        std::fs::create_dir(replaced.parent().unwrap()).unwrap();
        std::fs::write(&replaced, "the version before").unwrap();
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        assert!(replaced.exists());

        let frame = Event::Interaction {
            window: iced::window::Id::unique(),
            event: iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            )),
            status: iced::event::Status::Ignored,
        };
        let mut recipes = into_recipes(app.first_window_drawn());
        let events = Box::pin(stream::iter([frame]));
        let mut sent = recipes.remove(0).stream(events);
        run(&mut app, sent.next().await.unwrap()).await;
        assert!(!replaced.exists(), "setup: {is_setup}");
        assert!(into_recipes(app.first_window_drawn()).is_empty());
    }
}

/// The list of all releases can have a test version on top.
#[test]
fn the_link_of_the_banner_opens_the_offered_version() {
    let offered = [
        available(),
        by_hand(),
        downloading(),
        installing(),
        failed(),
        needs_restart(),
    ];
    for state in offered {
        assert_eq!(
            state.release_page(),
            "https://github.com/Che4ter/easy_harvest/releases/tag/v9.0.0",
            "{state:?}"
        );
    }
}

/// Brings the number `version` into the folder `seconds` after the start and has the app look at
/// it; returns whether a check started.
async fn sees_folder_of(app: &mut EasyHarvest, version: u8, seconds: i64) -> bool {
    let now = Timestamp::from_unix_seconds(1_736_942_400 + seconds).unwrap();
    app.clock = Clock::Fixed(now);
    let number = format!(r#"{{"version":{version}}}"#);
    std::fs::write(app.settings.data_dir.join(FILE_NAME), number).unwrap();
    let is_open = app.setup.schema.problem().is_some();
    let task = app.update(if is_open {
        Message::Schema(SchemaMsg::TryAgain)
    } else {
        Message::Nav(NavMsg::PageChanged(Page::Vacation))
    });
    let mut is_started = app.update_schedule.checked_at == now;
    if is_started {
        assert!(task.units() > 0, "the request is sent");
    } else if is_open {
        for answer in messages(task).await {
            drop(app.update(answer));
        }
        is_started = app.update_schedule.checked_at == now;
    }
    assert_eq!(app.is_too_old(), version > 1);
    is_started
}

/// The last check may have been a day ago, and the page needs its button now.
#[tokio::test]
async fn the_page_of_a_newer_folder_asks_for_a_version_at_once() {
    for has_test_versions in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        drop(app.update(Message::TestVersionsToggled(has_test_versions)));
        assert!(sees_folder_of(&mut app, 2, 60).await, "{has_test_versions}");
        assert!(!tick(&mut app, 120), "once");
        let newer = UpdateCheck::Newer {
            tag: BETA.into(),
            assets: Some(assets()),
        };
        drop(app.update(Message::UpdateCheckResult(Channel::Test, newer)));
        let texts = shown(&app).await;
        assert!(texts.iter().any(|text| text == "Update now"), "{texts:?}");
    }
}

/// Two computers can bring the number back and forth.
#[tokio::test]
async fn a_page_that_comes_again_and_again_asks_once_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    drop(app.update(Message::TestVersionsToggled(true)));
    assert!(sees_folder_of(&mut app, 2, 60).await);
    for minute in 2..5 {
        assert!(!sees_folder_of(&mut app, 1, 60 * minute).await);
        assert!(!sees_folder_of(&mut app, 2, 60 * minute + 30).await);
    }
    assert!(!sees_folder_of(&mut app, 1, HOUR).await);
    assert!(sees_folder_of(&mut app, 2, HOUR + 60).await);
}

/// The version it waits for may come out at any time, and without it the app does nothing.
#[tokio::test]
async fn an_app_that_is_too_old_asks_every_hour() {
    for has_test_versions in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        drop(app.update(Message::TestVersionsToggled(has_test_versions)));
        assert!(sees_folder_of(&mut app, 2, 60).await);
        let results = [UpdateCheck::NoNewer, UpdateCheck::Failed];
        for (hours, result) in (1..).zip(results) {
            drop(app.update(Message::UpdateCheckResult(Channel::Test, result.clone())));
            let next = 60 + hours * HOUR;
            assert!(!tick(&mut app, next - 1), "{result:?}");
            assert!(tick(&mut app, next), "{result:?}");
        }
    }
}
