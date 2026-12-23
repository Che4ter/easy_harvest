//! The banner line about a failed carryover: when it comes, what replaces it and when it goes.

use std::sync::atomic::AtomicU16;

use super::*;
use crate::app::drawn::click;

const OTHER: &str = "Something else is wrong";
const AGAIN: &str = "It is tried again tomorrow and at the next start.";

/// A stub that answers the carryover requests for `user` with the returned status and everything
/// else with no entries.
fn answering(user: i64) -> (String, Log, Arc<AtomicU16>) {
    let status = Arc::new(AtomicU16::new(500));
    let current = Arc::clone(&status);
    let (url, log) = stub(move |request, _| {
        let is_theirs = request.path.contains("-12-31") && asked(request).0 == user;
        match current.load(Ordering::SeqCst) {
            200 => entry_list(&[]),
            status if is_theirs => (status, String::new()),
            _ => entry_list(&[]),
        }
    });
    (url, log, status)
}

fn lines(app: &EasyHarvest) -> Vec<&str> {
    app.error_banner
        .as_deref()
        .unwrap_or_default()
        .lines()
        .collect()
}

#[tokio::test]
async fn another_cause_replaces_the_line_and_a_success_removes_only_it() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, status) = answering(1);
    let mut app = app(dir.path(), &url, 2023);
    app.error_banner = Some(OTHER.into());
    calculate(&mut app, Person::Own).await;
    assert!(
        lines(&app)[1].contains("(Harvest reports a problem on its side: error 500), so"),
        "{:?}",
        lines(&app)
    );

    status.store(401, Ordering::SeqCst);
    read_clock(&mut app, 16).await;
    let shown = lines(&app);
    assert_eq!((shown.len(), shown[0]), (2, OTHER), "{shown:?}");
    assert!(shown[1].contains("Authentication failed"), "{shown:?}");

    status.store(200, Ordering::SeqCst);
    read_clock(&mut app, 17).await;
    assert_eq!(lines(&app), [OTHER]);
}

/// One line stands for all members.
#[tokio::test]
async fn the_line_of_the_team_stays_until_no_member_is_left_with_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    let mut kim = app.team_settings.members[0].clone();
    kim.harvest_user_id = 10;
    app.team_settings.members.push(kim);
    let kim = Person::Member(10);
    let answer = |app: &mut EasyHarvest, who, result| {
        drop(app.start_carryover_job(who));
        let number = app.carryover_jobs.last_number;
        drop(app.update(Message::CarryoverComputed(who, number, result)));
    };
    let years = || Ok(BTreeMap::from([(2025, result(1.0, 1.0))]));
    for who in [Person::Own, SAM, kim] {
        answer(&mut app, who, Err("No network".into()));
    }
    let own = format!("No network, so your balance is not complete. {AGAIN}");
    assert_eq!(lines(&app), [own.as_str(), TEAM_CARRYOVER_FAILED]);
    answer(&mut app, SAM, years());
    assert_eq!(lines(&app), [own.as_str(), TEAM_CARRYOVER_FAILED]);
    answer(&mut app, Person::Own, years());
    assert_eq!(lines(&app), [TEAM_CARRYOVER_FAILED]);
    // The last one leaves the team instead.
    drop(app.update(Message::Team(TeamMsg::RemoveMember(10))));
    assert_eq!(app.error_banner, None);
}

/// The second try after five minutes and the next days are the clock's; "Recalculate All" is not.
#[tokio::test]
async fn a_closed_line_stays_closed_until_the_user_calculates_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| (500, String::new()));
    let mut app = app(dir.path(), &url, 2023);
    for who in [Person::Own, SAM] {
        calculate(&mut app, who).await;
    }
    assert_eq!(lines(&app).len(), 2);
    let own = lines(&app)[0].to_owned();
    click(&mut app, "\u{d7}").await;
    assert_eq!(app.error_banner, None);
    let of_carryovers = |app: &EasyHarvest| {
        let shown = lines(app).into_iter();
        let found = shown.filter(|line| line.contains("carryover"));
        found.map(ToOwned::to_owned).collect::<Vec<_>>()
    };
    for day in [16, 17] {
        read_clock(&mut app, day).await;
        assert_eq!(of_carryovers(&app), [String::new(); 0], "{day}");
    }
    run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
    assert_eq!(of_carryovers(&app), [own]);
}

/// Harvest answered, but the file cannot be written on that day.
#[tokio::test]
async fn an_answer_that_was_not_saved_is_asked_for_again_the_next_day() {
    for (who, id, other) in [(Person::Own, 1, SAM), (SAM, 9, Person::Own)] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = stub(|_, _| entry_list(&[]));
        let mut app = app(dir.path(), &url, 2024);
        know(&mut app, who, &[]);
        know(&mut app, other, &[(2025, adopted(0.0, 0.0))]);
        let task = app.start_carryover_job(who);
        let file = dir.path().join("pensum_history.json");
        let history = std::fs::read(&file).unwrap();
        // A folder in its place can be neither read nor written.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        finish(&mut app, task).await;
        assert!(stored(&app, who).carryover.is_empty());
        let shown = lines(&app);
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(shown[0].ends_with(AGAIN), "{shown:?}");
        if who == Person::Own {
            let start = "The carryover could not be saved (";
            assert!(shown[0].starts_with(start), "{shown:?}");
        }

        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, history).unwrap();
        let before = log.all().len();
        read_clock(&mut app, 16).await;
        assert_eq!(years_asked(&log, before), [(id, 2024)]);
        assert!(stored(&app, who).carryover.contains_key(&2025));
        assert_eq!(app.error_banner, None);
    }
}
