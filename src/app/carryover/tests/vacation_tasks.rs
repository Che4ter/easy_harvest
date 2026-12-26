//! The tasks that count as vacation are chosen or changed when the past years are known already. A
//! member without vacation tasks of their own has those of the team lead.

use super::two_computers::{another, files};
use super::typed::type_in_form;
use super::*;
use crate::app::drawn::shown;

/// 25 days are booked on `VACATION` each year; with the wrong task all of them are left.
const NONE_TAKEN: [f64; 4] = [25.0, 50.0, 75.0, 100.0];
const ALL_TAKEN: [f64; 4] = [0.0; 4];
const OTHER: i64 = 7;

/// `who` has only `tasks` as vacation tasks, also in the file.
pub(super) fn set_tasks(app: &mut EasyHarvest, who: Person, tasks: &[i64]) {
    match who {
        Person::Own => {
            app.settings.holiday_task_ids = tasks.to_vec();
            app.save_settings().unwrap();
        }
        Person::Member(id) => {
            let member = app.team_settings.member_mut(id).unwrap();
            member.holiday_task_ids = tasks.to_vec();
            assert!(app.save_team_or_warn());
        }
    }
}

/// Everyone since 2021 with `tasks` and all years loaded.
async fn with_tasks(dir: &Path, tasks: &[i64]) -> EasyHarvest {
    let (url, _) = one_hour_more(25);
    let mut app = app(dir, &url, 2021);
    app.change_history(|_| {}).unwrap();
    for who in BOTH {
        set_tasks(&mut app, who, tasks);
    }
    load_years(&mut app).await;
    app
}

#[track_caller]
fn assert_left(app: &EasyHarvest, who: Person, expected: [f64; 4]) {
    let found = carried(app, who).map(|(days, _)| days);
    let mut pairs = found.iter().zip(&expected);
    assert!(pairs.all(|(a, b)| is_same(*a, *b)), "{who:?}: {found:?}");
}

pub(super) fn toggle(app: &mut EasyHarvest, task: i64) {
    drop(app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(task))));
}

#[tokio::test]
async fn choosing_the_task_counts_in_the_past_years() {
    for tasks_of_sam in [&[][..], &[OTHER]] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_tasks(dir.path(), &[]).await;
        set_tasks(&mut app, SAM, tasks_of_sam);
        for expected in [ALL_TAKEN, NONE_TAKEN, ALL_TAKEN] {
            toggle(&mut app, VACATION);
            assert_left(&app, Person::Own, expected);
            let of_sam = if tasks_of_sam.is_empty() {
                expected
            } else {
                NONE_TAKEN
            };
            assert_left(&app, SAM, of_sam);
        }
    }
}

#[tokio::test]
async fn choosing_the_task_leaves_a_typed_carryover_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_tasks(dir.path(), &[]).await;
    type_in_form(&mut app, 2024, "1", "0");
    toggle(&mut app, VACATION);
    assert_left(&app, Person::Own, [0.0, 0.0, 1.0, 1.0]);
}

/// Also from v1.13.0, at the next look and at the start.
#[tokio::test]
async fn tasks_changed_on_another_computer_count_when_their_file_arrives() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut here = with_tasks(dir.path(), &[OTHER]).await;
        let mut there = another(&here).await;
        for (tasks, expected) in [
            (&[OTHER, VACATION][..], ALL_TAKEN),
            (&[OTHER], NONE_TAKEN),
            (&[VACATION], ALL_TAKEN),
        ] {
            set_tasks(&mut there, who, tasks);
            let before = files(dir.path());
            look(&mut here).await;
            for app in [&here, &another(&there).await] {
                assert_left(app, who, expected);
            }
            assert_eq!(files(dir.path()), before, "nothing is written");
        }
    }
}

#[tokio::test]
async fn past_years_follow_when_the_member_gets_own_tasks_and_loses_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut here = with_tasks(dir.path(), &[VACATION]).await;
    let mut there = another(&here).await;
    for (tasks, expected) in [
        (&[][..], ALL_TAKEN),
        (&[OTHER][..], NONE_TAKEN),
        (&[][..], ALL_TAKEN),
    ] {
        set_tasks(&mut there, SAM, tasks);
        look(&mut here).await;
        assert_left(&here, SAM, expected);
        assert_left(&here, Person::Own, ALL_TAKEN);
    }
}

// ── A member without own tasks ───────────────────────────────────────────────

/// On the Team page and on the vacation page of the lead who views them.
#[tokio::test]
async fn vacation_of_this_year_counts_for_a_member_without_own_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[entry_json(1, "2025-01-10", 8.2, VACATION, false)]));
    let mut app = app(dir.path(), &url, 2025);
    app.team_settings.members[0].holiday_task_ids.clear();
    app.vacation.year = 2025;
    run(&mut app, Message::Team(TeamMsg::Refresh)).await;
    let Load::Loaded(card) = app.member_figures(9) else {
        panic!("not loaded");
    };
    let taken = card.vacation.days_taken;
    assert!((taken - 1.0).abs() < 1e-9, "{taken}");

    run(&mut app, Message::Team(TeamMsg::ImpersonationStart(9))).await;
    app.page = Page::Vacation;
    let Load::Loaded(page) = app.vacation_summary() else {
        panic!("not loaded");
    };
    assert!((page.used_days - 1.0).abs() < 1e-9, "{page:?}");
    let texts = shown(&app).await;
    assert!(texts.iter().any(|text| text == "10 Jan"), "{texts:?}");
}

#[test]
fn a_member_with_own_tasks_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2021);
    set_tasks(&mut app, SAM, &[OTHER]);
    let inputs = app.year_inputs(SAM, 2021).unwrap();
    assert_eq!(inputs.vacation_tasks, [OTHER]);
}

/// As a real start does it: with every file read. Only "Recalculate All" replaces them.
#[tokio::test]
async fn figures_of_an_older_version_stay_bit_for_bit_whatever_the_tasks() {
    let url = late_files::harvest();
    let dir = late_files::old_folder_without_tasks_of_sam(&url);
    let assert_kept = |app: &EasyHarvest, what: &str| {
        for year in 2022..=2025 {
            let entry = &old_field(app, SAM)[&year];
            let found = (entry.holiday_hours, entry.overtime_hours);
            let expected = (6.56_f64 * 3.0, f64::from(year - 2000));
            assert_eq!(found.0.to_bits(), expected.0.to_bits(), "{what} {year}");
            assert_eq!(found.1.to_bits(), expected.1.to_bits(), "{what} {year}");
        }
        assert_left(app, SAM, [3.0; 4]);
    };
    drop(late_files::started(dir.path(), &url, d(2025, 1, 15)).await);
    let mut app = late_files::started(dir.path(), &url, d(2025, 1, 15)).await;
    assert_kept(&app, "second start");
    toggle(&mut app, VACATION);
    assert_kept(&app, "another task");
    toggle(&mut app, VACATION);
    run(&mut app, Message::Team(TeamMsg::CarryoverReset(9))).await;
    // 20 of the 25 days are taken each year, until 2022 with the hours of 100 %, which are 25 days at
    // the 80 % that count here.
    assert_left(&app, SAM, [0.0, 0.0, 5.0, 10.0]);
}
