//! What someone changed in Harvest after a correction counts, not what the app remembers.

use super::*;

/// Sets the hours of entry `id` in Harvest.
fn by_hand(entries: &Entries, id: i64, hours: f64) {
    let mut entries = entries.lock().unwrap();
    entries.iter_mut().find(|e| e.id == id).unwrap().hours = hours;
}

/// Of two days in the group one was a full day.
#[tokio::test]
async fn a_day_put_back_after_the_correction_of_its_group_is_asked_for_again() {
    let dir = tempfile::tempdir().unwrap();
    let three = [
        held(1, "2025-03-03", 4.1),
        held(2, "2025-03-04", 4.1),
        held(3, "2025-03-10", 8.2),
    ];
    let (url, log, entries) = harvest(&three, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press_group(&mut app, 0).await;
    by_hand(&entries, 2, 4.1);
    press(&mut app).await;
    let all = [patch(1, 2.05), patch(2, 2.05), patch(3, 4.1)];
    assert_eq!(sent(&log), all);
    assert_eq!(lines(&app, OWN), Vec::<String>::new());
    let asked = unsure(&app, OWN);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1, ["04.03.2025"]);
    press(&mut app).await;
    assert_eq!(sent(&log), all, "not with the common button");
}

#[tokio::test]
async fn a_full_day_made_half_a_day_by_hand_is_listed_as_half_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, entries) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press(&mut app).await;
    edited(&mut app, OWN, d(2025, 2, 1), "100").await;
    press(&mut app).await;
    assert_eq!(sent(&log), [patch(1, 4.1), patch(1, 8.2)]);
    // As long as the full day at 50 % that the app sent before.
    by_hand(&entries, 1, 4.1);
    edited(&mut app, OWN, d(2025, 2, 1), "80").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 4.10 h, now 3.28 h"]);
}

/// The first change was refused and the second never sent, so neither has the hours the button
/// was for because of the app.
#[tokio::test]
async fn hours_that_were_never_sent_are_not_taken_for_a_correction() {
    let dir = tempfile::tempdir().unwrap();
    let two = [held(1, "2025-03-03", 8.2), held(2, "2025-03-10", 8.2)];
    let (url, log, entries) = harvest(&two, Some((1, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press(&mut app).await;
    assert_eq!(sent(&log), [patch(1, 4.1)]);
    edited(&mut app, OWN, d(2025, 2, 1), "100").await;
    by_hand(&entries, 1, 4.1);
    by_hand(&entries, 2, 4.1);
    edited(&mut app, OWN, d(2025, 2, 1), "80").await;
    let half_days = [
        "03.03.2025: 4.10 h, now 3.28 h",
        "10.03.2025: 4.10 h, now 3.28 h",
    ];
    assert_eq!(lines(&app, OWN), half_days);
}
