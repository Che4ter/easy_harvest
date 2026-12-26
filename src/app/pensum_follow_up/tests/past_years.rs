//! What a correction changes in a past year, for the years after it. However it ends, the years are
//! read again.

use super::interrupted::until_sent;
use super::*;
use crate::app::pensum::tests::{FACTS, json};

/// The app with the past years loaded and a list of two bookings to correct.
async fn listed(dir: &Path) -> (EasyHarvest, Log) {
    let entries = [held(1, "2024-07-08", 8.2), held(2, "2024-07-09", 8.2)];
    let (url, log, _) = harvest(&entries, None);
    let mut app = app(dir, &url);
    app.settings.team_lead_mode = false;
    assert!(app.save_settings_or_warn());
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let task = app.load_missing_years();
    finish(&mut app, task).await;
    assert!(!asks(&mut app));
    (app, log)
}

/// Whether the past years of the user are asked for now.
fn asks(app: &mut EasyHarvest) -> bool {
    drop(app.load_missing_years());
    app.is_running(AccountRequest::PastYears(OWN))
}

#[tokio::test]
async fn the_past_years_are_read_again_at_the_end_of_a_correction() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = listed(dir.path()).await;
    let is_2024 = |r: &Request| {
        r.method == "GET" && r.path.contains("from=2024-01-01") && r.path.contains("to=2024-12-31")
    };
    let reads = || log.all().iter().filter(|r| is_2024(r)).count();
    let before = reads();
    press(&mut app).await;
    assert_eq!(log.count("PATCH"), 2);
    assert_eq!(reads(), before + 1);
}

/// [`listed`], after the first booking was corrected; the second one is on its way.
async fn half_way(dir: &Path) -> EasyHarvest {
    let (mut app, log) = listed(dir).await;
    let correction = app.update(Message::Pensum(CORRECT));
    until_sent(&mut app, correction, &log, 1).await;
    assert!(app.is_correcting_bookings());
    assert!(!asks(&mut app), "half of it");
    app
}

#[tokio::test]
async fn another_pensum_that_ends_a_correction_has_the_past_years_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = half_way(dir.path()).await;
    drop(change(&mut app, OWN, "01.09.2024", "60"));
    assert!(!app.is_correcting_bookings());
    assert!(asks(&mut app));
}

#[tokio::test]
async fn another_full_time_week_that_ends_a_correction_has_the_past_years_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = half_way(dir.path()).await;
    app.fill_profile_form();
    app.settings_form.weekly_hours_input = "40".into();
    drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    assert_eq!(app.settings.total_weekly_hours, 40.0);
    assert!(!app.is_correcting_bookings());
    assert!(asks(&mut app));
}

#[tokio::test]
async fn a_pensum_of_the_other_computer_that_ends_a_correction_has_the_past_years_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = half_way(dir.path()).await;
    let mut history = json(dir.path(), FACTS);
    history["own"]["pensum"]["changes"]["2024-09-01"] = serde_json::json!({ "percentage": 0.5 });
    std::fs::write(dir.path().join(FACTS), history.to_string()).unwrap();
    drop(app.update(Message::TrayToggle));
    assert!(!app.is_correcting_bookings());
    assert!(asks(&mut app));
}

#[tokio::test]
async fn facts_that_are_read_again_during_a_correction_have_the_past_years_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = half_way(dir.path()).await;
    drop(app.update(Message::Pensum(PensumMsg::TryAgain)));
    assert!(!app.is_correcting_bookings());
    assert!(asks(&mut app));
}

/// Another computer changed the hours, and a save here changes them back before that was noticed.
#[tokio::test]
async fn a_new_list_in_the_place_of_a_correction_has_the_past_years_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = half_way(dir.path()).await;
    let mut theirs = app.known_hours(OWN);
    theirs.pensum = Pensum::constant(Percentage::new(0.5).unwrap());
    drop(app.start_follow_up(OWN, theirs));
    assert!(!app.is_correcting_bookings());
    assert!(asks(&mut app));
}
