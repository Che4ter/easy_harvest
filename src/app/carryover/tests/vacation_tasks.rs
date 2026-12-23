//! The tasks that count as vacation are chosen or changed after the past years were calculated.

use super::extra_vacation::known_by_an_older_version;
use super::two_computers::push_adjustment;
use super::*;
use crate::app::carryover_form::BroughtAlong;

/// 25 days are booked on `VACATION` each year; with the wrong task all of them are left.
pub(super) const NONE_TAKEN: [f64; 4] = [25.0, 50.0, 75.0, 100.0];
pub(super) const OTHER: i64 = 7;

/// `who` has only `tasks` as vacation tasks, also in the file.
pub(super) fn set_tasks(app: &mut EasyHarvest, dir: &Path, who: Person, tasks: &[i64]) {
    match who {
        Person::Own => {
            app.settings.holiday_task_ids = tasks.to_vec();
            app.save_settings().unwrap();
        }
        Person::Member(id) => {
            let member = app.team_settings.member_mut(id).unwrap();
            member.holiday_task_ids = tasks.to_vec();
            app.team_settings.save(dir).unwrap();
        }
    }
}

pub(super) async fn calculated(dir: &Path, tasks: &[i64]) -> EasyHarvest {
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    let mut app = app(dir, &url, 2021);
    for who in BOTH {
        set_tasks(&mut app, dir, who, tasks);
        calculate(&mut app, who).await;
    }
    app
}

/// A second app on the folder of `app`.
pub(super) fn another(app: &EasyHarvest) -> EasyHarvest {
    let mut other = EasyHarvest::test_instance(&app.settings.data_dir);
    other.client = app.client.clone();
    other.harvest_user_id = app.harvest_user_id;
    other.settings = app.settings.clone();
    other.settings_seen = app.settings_seen.clone();
    other.reload_history();
    other
}

#[track_caller]
pub(super) fn assert_left(app: &EasyHarvest, who: Person, expected: [f64; 4]) {
    let found = [2022, 2023, 2024, 2025]
        .map(|year| app.year_inputs(who, year).unwrap().carried.vacation_days);
    let mut pairs = found.iter().zip(&expected);
    assert!(pairs.all(|(a, b)| is_same(*a, *b)), "{who:?}: {found:?}");
    assert_eq!(stored(app, who).recalculate_from, None, "{who:?}");
}

pub(super) fn toggle(app: &mut EasyHarvest, task: i64) -> Task<Message> {
    app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(task)))
}

#[tokio::test]
async fn choosing_the_task_calculates_the_past_years_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = calculated(dir.path(), &[]).await;
    set_tasks(&mut app, dir.path(), SAM, &[OTHER]);
    assert_left(&app, Person::Own, NONE_TAKEN);
    let job = toggle(&mut app, VACATION);
    assert!(app.is_carryover_updating(Person::Own));
    finish(&mut app, job).await;
    assert_left(&app, Person::Own, [0.0; 4]);
    // Sam has tasks of his own.
    assert_left(&app, SAM, NONE_TAKEN);

    let job = toggle(&mut app, VACATION);
    finish(&mut app, job).await;
    assert_left(&app, Person::Own, NONE_TAKEN);
}

/// Without a result there is nothing to correct, and a typed one stays.
#[tokio::test]
async fn choosing_the_task_leaves_a_typed_carryover_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = calculated(dir.path(), &[]).await;
    let typed = BroughtAlong {
        year: 2024,
        vacation_days: 1.0,
        overtime_hours: 0.0,
    };
    drop(app.save_typed_carryover(&typed));
    calculate(&mut app, Person::Own).await;
    let job = toggle(&mut app, VACATION);
    finish(&mut app, job).await;
    assert_left(&app, Person::Own, [0.0, 0.0, 1.0, 1.0]);
}

/// The other computer has v1.13.0, or was closed before it set the mark.
#[tokio::test]
async fn tasks_changed_on_another_computer_are_found_at_the_next_look() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut here = calculated(dir.path(), &[OTHER]).await;
        let mut there = another(&here);
        set_tasks(&mut there, dir.path(), who, &[OTHER, VACATION]);
        let look = here.follow_other_computers_on_page();
        finish(&mut here, look).await;
        assert_left(&here, who, [0.0; 4]);

        // The one that made the change does not calculate them once more.
        let number = there.carryover_jobs.last_number;
        let look = there.follow_other_computers_on_page();
        finish(&mut there, look).await;
        assert_left(&there, who, [0.0; 4]);
        assert_eq!(there.carryover_jobs.last_number, number, "{who:?}");
    }
}

#[tokio::test]
async fn tasks_changed_by_another_version_are_found_at_the_start() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let app = calculated(dir.path(), &[]).await;
        let mut there = another(&app);
        set_tasks(&mut there, dir.path(), who, &[VACATION]);
        let mut restarted = another(&there);
        assert_eq!(stored(&restarted, who).recalculate_from, Some(2021));
        calculate(&mut restarted, who).await;
        assert_left(&restarted, who, [0.0; 4]);
    }
}

#[tokio::test]
async fn tasks_changed_there_during_a_job_are_counted() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut here = calculated(dir.path(), &[]).await;
        let mut there = another(&here);
        change(&mut here, who, |person| {
            person.recalculate_from = Some(2021);
        });
        let job = here.start_carryover_job(who);
        let answers = messages(job).await;
        set_tasks(&mut there, dir.path(), who, &[VACATION]);
        for answer in answers {
            run(&mut here, answer).await;
        }
        assert_left(&here, who, [0.0; 4]);
    }
}

/// The mark arrives with the history; the settings are only read for the job.
#[tokio::test]
async fn a_job_for_the_mark_of_another_computer_counts_its_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let mut here = calculated(dir.path(), &[]).await;
    let mut there = another(&here);
    drop(toggle(&mut there, VACATION));
    assert_eq!(stored(&there, Person::Own).recalculate_from, Some(2021));
    here.take_over_history().unwrap();
    calculate(&mut here, Person::Own).await;
    assert_left(&here, Person::Own, [0.0; 4]);
}

/// v1.13.0 calculated them with the tasks and adjustments of its files.
#[tokio::test]
async fn adopted_figures_stay_until_the_tasks_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = known_by_an_older_version(dir.path(), NOBODY);
    app.save_settings().unwrap();
    for who in BOTH {
        push_adjustment(&mut app, dir.path(), who, 2022);
    }
    app.reload_history();
    for start in ["first", "second"] {
        for who in BOTH {
            assert_left(&app, who, [1.0; 4]);
            assert!(stored(&app, who).carryover[&2023].adopted);
        }
        let number = app.carryover_jobs.last_number;
        drop(app.follow_other_computers_on_page());
        assert_eq!(app.carryover_jobs.last_number, number, "{start}");
        app = another(&app);
    }
    for who in BOTH {
        set_tasks(&mut app, dir.path(), who, &[]);
        drop(app.start_carryover_job(who));
        assert_eq!(stored(&app, who).recalculate_from, Some(2021), "{who:?}");
    }
}
