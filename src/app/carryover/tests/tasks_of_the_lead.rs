//! A member without vacation tasks of their own: those of the team lead count for them.

use super::extra_vacation::known_by_an_older_version;
use super::vacation_tasks::{
    NONE_TAKEN, OTHER, another, assert_left, calculated, set_tasks, toggle,
};
use super::*;
use crate::app::drawn::shown;
use crate::app::harvest_stub::client;

/// v1.13.0 calculated one day left of each year for Sam, who has no task; 25 are booked.
fn from_an_older_version(dir: &Path) -> EasyHarvest {
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    let mut app = known_by_an_older_version(dir, &url);
    app.save_settings().unwrap();
    set_tasks(&mut app, dir, SAM, &[]);
    app.reload_history();
    app
}

fn left(app: &EasyHarvest) -> [f64; 4] {
    let left = |year| app.year_inputs(SAM, year).unwrap().carried.vacation_days;
    [2022, 2023, 2024, 2025].map(|year| (left(year) * 1e6).round() / 1e6)
}

/// The figures taken over stay as they are until the user presses "Recalculate All".
#[tokio::test]
async fn figures_taken_over_stay_until_they_are_calculated_from_scratch() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = from_an_older_version(dir.path());
    assert_eq!(left(&app), [1.0; 4]);
    assert_eq!(stored(&app, SAM).recalculate_from, None);
    calculate(&mut app, SAM).await;
    assert_eq!(left(&app), [1.0; 4]);

    run(&mut app, Message::Team(TeamMsg::CarryoverReset(9))).await;
    assert_eq!(left(&app), [0.0; 4]);
    assert_eq!(stored(&app, SAM).recalculate_from, None);
}

/// On the Team page and on the vacation page of the lead who views them.
#[tokio::test]
async fn vacation_of_this_year_counts_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[entry_json(1, "2025-01-10", 8.2, VACATION, false)]));
    let mut app = from_an_older_version(dir.path());
    app.client = Some(client(&url));
    app.vacation.year = 2025;
    run(&mut app, Message::Team(TeamMsg::Refresh)).await;
    let card = app.team.stats[&9].holiday_stats.clone().unwrap();
    assert!((card.days_taken - 1.0).abs() < 1e-9, "{card:?}");

    app.page = Page::Vacation;
    run(&mut app, Message::Team(TeamMsg::ImpersonationStart(9))).await;
    app.page = Page::Vacation;
    let page = app.vacation.summary.clone().unwrap();
    assert!((page.used_days - 1.0).abs() < 1e-9, "{page:?}");
    let texts = shown(&app).await;
    assert!(texts.iter().any(|text| text == "10 Jan"), "{texts:?}");
}

#[tokio::test]
async fn a_member_with_own_tasks_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = from_an_older_version(dir.path());
    set_tasks(&mut app, dir.path(), SAM, &[7]);
    let inputs = app.year_inputs(SAM, 2025).unwrap();
    assert_eq!(inputs.holiday_task_ids, [7]);
}

/// Another task of the lead concerns the members without own ones, in team lead mode.
#[tokio::test]
async fn another_task_of_the_lead_starts_the_jobs_of_those_who_use_it() {
    for (own_tasks, is_lead, expected) in [
        (&[][..], true, vec![Person::Own, SAM]),
        (&[7][..], true, vec![Person::Own]),
        (&[][..], false, vec![Person::Own]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        // Nothing is calculated yet, so every job that is started has years to read.
        let mut app = app(dir.path(), NOBODY, 2021);
        app.settings.team_lead_mode = is_lead;
        app.save_settings().unwrap();
        set_tasks(&mut app, dir.path(), SAM, own_tasks);
        app.reload_history();
        drop(app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(7))));
        let running = [Person::Own, SAM].into_iter();
        let running: Vec<_> = running
            .filter(|who| app.carryover_jobs.running.contains_key(who))
            .collect();
        assert_eq!(running, expected, "{own_tasks:?} {is_lead}");
    }
}

const ALL_TAKEN: [f64; 4] = [0.0; 4];

/// Both have no task at first.
#[tokio::test]
async fn past_years_follow_when_the_lead_changes_the_task_here() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = calculated(dir.path(), &[]).await;
    for expected in [ALL_TAKEN, NONE_TAKEN, ALL_TAKEN] {
        let jobs = toggle(&mut app, VACATION);
        finish(&mut app, jobs).await;
        for who in BOTH {
            assert_left(&app, who, expected);
        }
    }
}

#[tokio::test]
async fn past_years_follow_when_the_lead_changes_the_task_on_another_computer() {
    let dir = tempfile::tempdir().unwrap();
    let mut here = calculated(dir.path(), &[]).await;
    let mut there = another(&here);
    for (tasks, expected) in [(&[VACATION][..], ALL_TAKEN), (&[OTHER][..], NONE_TAKEN)] {
        set_tasks(&mut there, dir.path(), Person::Own, tasks);
        let look = here.follow_other_computers_on_page();
        finish(&mut here, look).await;
        // The other one takes over what was calculated here.
        let number = there.carryover_jobs.last_number;
        let look = there.follow_other_computers_on_page();
        finish(&mut there, look).await;
        assert_eq!(there.carryover_jobs.last_number, number, "{tasks:?}");
        for who in BOTH {
            assert_left(&here, who, expected);
            assert_left(&there, who, expected);
        }
    }
}

/// The results of the other computer are here before the task they were calculated with.
#[tokio::test]
async fn results_stay_while_the_settings_of_the_lead_are_still_syncing() {
    let dir = tempfile::tempdir().unwrap();
    let mut here = calculated(dir.path(), &[]).await;
    let mut there = another(&here);
    let jobs = toggle(&mut there, VACATION);
    finish(&mut there, jobs).await;
    let path = dir.path().join("settings.json");
    let synced = std::fs::read(&path).unwrap();
    let number = here.carryover_jobs.last_number;
    for bytes in [&synced[..synced.len() / 2], &synced[..]] {
        std::fs::write(&path, bytes).unwrap();
        let look = here.follow_other_computers_on_page();
        finish(&mut here, look).await;
        assert_eq!(here.carryover_jobs.last_number, number);
        for who in BOTH {
            assert_left(&here, who, ALL_TAKEN);
        }
    }
}

#[tokio::test]
async fn past_years_follow_when_the_member_gets_own_tasks_and_loses_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut here = calculated(dir.path(), &[VACATION]).await;
    let mut there = another(&here);
    for (tasks, expected) in [
        (&[][..], ALL_TAKEN),
        (&[OTHER][..], NONE_TAKEN),
        (&[][..], ALL_TAKEN),
    ] {
        set_tasks(&mut there, dir.path(), SAM, tasks);
        let look = here.follow_other_computers_on_page();
        finish(&mut here, look).await;
        assert_left(&here, SAM, expected);
        assert_left(&here, Person::Own, ALL_TAKEN);
    }
}

/// As a real start does it: with every file read and all jobs run.
#[tokio::test]
async fn figures_of_an_older_version_stay_bit_for_bit_until_the_lead_changes_the_task() {
    let url = late_files::harvest();
    let dir = late_files::old_folder_without_tasks_of_sam(&url);
    let kept = |year: i32| (6.56_f64 * 3.0, f64::from(year - 2000));
    let mut last = None;
    for start in ["first", "second"] {
        let app = late_files::started(dir.path(), &url, d(2025, 1, 15)).await;
        for year in 2022..=2025 {
            let carried = &old_field(&app, SAM)[&year];
            let found = (carried.holiday_hours, carried.overtime_hours);
            let expected = kept(year);
            assert_eq!(found.0.to_bits(), expected.0.to_bits(), "{start} {year}");
            assert_eq!(found.1.to_bits(), expected.1.to_bits(), "{start} {year}");
        }
        assert_eq!(stored(&app, SAM).recalculate_from, None, "{start}");
        assert!(app.carryover_jobs.last_number <= 2, "{start}");
        last = Some(app);
    }

    let mut app = last.unwrap();
    let before = left(&app);
    let jobs = toggle(&mut app, VACATION);
    finish(&mut app, jobs).await;
    assert_ne!(left(&app), before);
    assert!(stored(&app, SAM).carryover.values().all(|r| !r.adopted));
}
