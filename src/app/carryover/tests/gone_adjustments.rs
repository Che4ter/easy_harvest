//! The file with the user's adjustments is gone for good: a week after the first start with a history
//! nothing in it counts any more, and the results follow as after any other change.

use super::late_files::{ADJUSTMENTS, calculate_all, figures, harvest, look, old_folder, started};
use super::two_computers::{adjust, assert_carried_into_all, carried, two_computers};
use super::*;

const WITHOUT: [(f64, f64); 4] = [(0.0, 1.0), (0.0, 2.0), (0.0, 3.0), (0.0, 4.0)];

/// [`two_computers`] a while after their first start, both with 200 hours entered for 2021.
async fn both_with_200_hours(dir: &Path, url: &str) -> [EasyHarvest; 2] {
    let [mut here, mut there] = two_computers(dir, url).await;
    for app in [&mut here, &mut there] {
        app.settings.pensum_history_since = Some(d(2025, 1, 1));
        assert!(app.save_settings_or_warn());
    }
    adjust(&mut here, dir, Person::Own, 2021);
    calculate(&mut here, Person::Own).await;
    look(&mut there).await;
    for app in [&here, &there] {
        let with = WITHOUT.map(|(days, hours)| (days, hours + 200.0));
        assert_carried_into_all(app, Person::Own, with);
    }
    [here, there]
}

/// Nobody looked there since the deletion, so the 200 hours are still in memory.
#[tokio::test]
async fn hours_deleted_on_the_other_computer_do_not_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let url = super::two_computers::harvest();
    let [mut here, mut there] = both_with_200_hours(dir.path(), &url).await;
    assert!(here.stale_adjusted_year(Person::Own, 2021).is_some());
    here.overtime_adjustments.adjustments_for_mut(2021).clear();
    here.overtime_adjustments.save(dir.path()).unwrap();
    calculate(&mut here, Person::Own).await;
    std::fs::remove_file(dir.path().join(ADJUSTMENTS)).unwrap();

    let job = there.on_carryover_reset(Person::Own);
    finish(&mut there, job).await;
    let mut apps = [here, there];
    for n in 0..4 {
        let app = &mut apps[n % 2];
        look(app).await;
        assert_carried_into_all(app, Person::Own, WITHOUT);
    }
}

/// Neither computer keeps the other one busy with what it has in memory.
#[tokio::test]
async fn hours_that_nobody_deleted_go_with_their_file() {
    let dir = tempfile::tempdir().unwrap();
    let url = super::two_computers::harvest();
    let mut apps = both_with_200_hours(dir.path(), &url).await;
    std::fs::remove_file(dir.path().join(ADJUSTMENTS)).unwrap();
    look(&mut apps[0]).await;
    look(&mut apps[1]).await;
    let numbers = apps.each_ref().map(|app| app.carryover_jobs.last_number);
    for _ in 0..2 {
        for app in &mut apps {
            look(app).await;
            assert_carried_into_all(app, Person::Own, WITHOUT);
        }
    }
    let after = apps.each_ref().map(|app| app.carryover_jobs.last_number);
    assert_eq!(after, numbers);
    for app in &apps {
        let for_older_versions = app.settings.carryover[&2022].overtime_hours;
        assert!(is_same(for_older_versions, 1.0), "{for_older_versions}");
    }
}

/// After a week a late file cannot be told from one that is gone. A calculated figure comes back with
/// it; one that was taken over never goes.
#[tokio::test]
async fn a_file_that_comes_late_after_all_leaves_every_figure() {
    let url = harvest();
    for is_taken_over in [true, false] {
        for is_restarted in [true, false] {
            let what = format!("taken over: {is_taken_over}, restarts: {is_restarted}");
            let dir = old_folder(&url);
            let mut app = started(dir.path(), &url, d(2025, 1, 1)).await;
            if !is_taken_over {
                calculate_all(&mut app).await;
            }
            let before = figures(&app);
            let file = dir.path().join(ADJUSTMENTS);
            let synced = std::fs::read(&file).unwrap();
            std::fs::remove_file(&file).unwrap();
            if is_restarted {
                app = started(dir.path(), &url, d(2025, 1, 15)).await;
            } else {
                app.settings.pensum_history_since = Some(d(2024, 12, 1));
            }
            look(&mut app).await;
            let without = figures(&app)[0][0].1;
            let gone = if is_taken_over { 0 } else { 20_000 };
            assert_eq!(before[0][0].1 - without, gone, "{what}");
            std::fs::write(&file, synced).unwrap();
            look(&mut app).await;
            assert_eq!(figures(&app), before, "{what}");
        }
    }
}

/// A drive that is not connected says nothing about the files on it.
#[tokio::test]
async fn without_the_folder_every_figure_stays() {
    let dir = tempfile::tempdir().unwrap();
    let url = super::two_computers::harvest();
    let [mut here, _] = both_with_200_hours(dir.path(), &url).await;
    let before = carried(&here, Person::Own);
    std::fs::rename(dir.path(), dir.path().with_extension("away")).unwrap();
    let job = here.start_carryover_job(Person::Own);
    finish(&mut here, job).await;
    let after = carried(&here, Person::Own);
    std::fs::rename(dir.path().with_extension("away"), dir.path()).unwrap();
    assert_eq!(after, before);
    assert_eq!(here.carryover_note(Person::Own), None);
}
