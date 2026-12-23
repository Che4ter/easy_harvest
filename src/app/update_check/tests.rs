use super::*;
use crate::app::Clock;
use crate::app::WorkDayMsg;
use crate::app::harvest_stub::{NOBODY, stub};
use crate::logging::capture::capture_log;

const DAY: i64 = 24 * 60 * 60;
/// The spread of the computer in these tests.
const SPREAD: i64 = 1200;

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

fn failed() -> UpdateState {
    UpdateState::Failed {
        reason: "disk full".into(),
        assets: assets(),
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
        .map(|_| UpdateSchedule::new(&settings, now).spread_secs)
        .collect();
    assert!(spreads.len() > 10, "{spreads:?}");
    let within = |s: &i64| (0..=3600).contains(s);
    assert!(spreads.iter().all(within), "{spreads:?}");
}

#[test]
fn no_check_runs_while_an_update_is_under_way() {
    let dir = tempfile::tempdir().unwrap();
    for state in [
        UpdateState::Downloading { assets: assets() },
        UpdateState::Installing { assets: assets() },
        UpdateState::InstalledNeedsManualRestart("no".into()),
    ] {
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
    for state in [UpdateState::Idle, available(), failed()] {
        let before = format!("{state:?}");
        app.update_state = state;
        apply(&mut app, UpdateCheck::Failed);
        assert_eq!(format!("{:?}", app.update_state), before);
        assert_eq!(app.error_banner, None);
        apply(&mut app, UpdateCheck::NoNewer);
        assert!(matches!(app.update_state, UpdateState::Idle), "{before}");
    }
}

/// The result of a check at `url` and what it wrote to the log.
fn checked(url: &str) -> (UpdateCheck, String) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut result = None;
    let log = capture_log(|| {
        result = Some(runtime.block_on(check(Ok(url.to_owned()), Channel::Stable)));
    });
    (result.unwrap(), log)
}

#[test]
fn a_failed_check_is_logged_once_with_its_reason() {
    let (limited, _) = stub(|_, _| (403, "{}".into()));
    for (url, reason) in [
        (NOBODY, "onnection refused"),
        (&limited, "GitHub answered with an error (403)."),
    ] {
        let (result, log) = checked(url);
        assert_eq!(result, UpdateCheck::Failed, "{url}");
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains("the update check failed"), "{log}");
        assert!(log.contains(reason), "{log}");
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
    here.update_state = available();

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
    app.update_state = UpdateState::Downloading { assets: assets() };
    drop(app.update(Message::TestVersionsToggled(false)));
    assert!(matches!(app.update_state, UpdateState::Downloading { .. }));
    let task = app.update(Message::UpdateDownloaded(Err("no".into())));
    assert!(matches!(app.update_state, UpdateState::Idle));
    assert!(task.units() > 0, "a check on the stable channel starts");
}

#[test]
fn an_offer_of_the_stable_channel_stays_when_test_versions_are_switched_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.update_state = available();
    drop(app.update(Message::TestVersionsToggled(true)));
    assert!(matches!(app.update_state, UpdateState::Available { .. }));
}
