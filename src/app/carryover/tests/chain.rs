//! Each year builds on the one before it, also when two computers wrote them.

use super::two_computers::{assert_carried_into_all, give, harvest, two_computers};
use super::*;
use crate::app::carryover_form::BroughtAlong;

/// Changes the results of `who` in the file, as another computer's save leaves them.
fn change_there(dir: &Path, who: Person, edit: impl FnOnce(&mut PersonPensum)) {
    let mut there = easy_harvest_store::pensum_history::load(dir).0;
    edit(entry_mut(&mut there, who).unwrap());
    there.save(dir).unwrap();
}

async fn look(app: &mut EasyHarvest) {
    let look = app.follow_other_computers_on_page();
    finish(app, look).await;
}

/// `there` has not yet seen what the last job of `here` wrote.
#[tokio::test]
async fn a_typed_carryover_deleted_after_a_job_of_the_other_computer_is_calculated() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
    let typed = BroughtAlong {
        year: 2023,
        vacation_days: 0.0,
        overtime_hours: 9.0,
    };
    let job = there.save_typed_carryover(&typed).unwrap();
    finish(&mut there, job).await;
    look(&mut here).await;
    let right = [(0.0, 1.0), (0.0, 9.0), (0.0, 10.0), (0.0, 11.0)];
    assert_carried_into_all(&here, Person::Own, right);

    give(&mut here, Person::Own, 2021, 5.0);
    there.follow_other_computers();
    let job = here.start_carryover_job(Person::Own);
    finish(&mut here, job).await;
    let job = there.on_carryover_delete(Person::Own, 2023);
    finish(&mut there, job).await;
    let right = [(5.0, 1.0), (5.0, 2.0), (5.0, 3.0), (5.0, 4.0)];
    for app in [&mut here, &mut there] {
        look(app).await;
        assert_carried_into_all(app, Person::Own, right);
    }
}

/// Two jobs that overlap leave a result that was built on one replaced meanwhile. All else in the
/// notes is right, and none is stale.
#[tokio::test]
async fn a_result_built_on_one_that_was_replaced_is_calculated_again() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
        change_there(dir.path(), who, |person| {
            let into_2023 = person.carryover.get_mut(&2023).unwrap();
            into_2023.vacation_days = 3.0;
        });
        let right = [(0.0, 1.0), (3.0, 2.0), (3.0, 3.0), (3.0, 4.0)];
        for app in [&mut here, &mut there] {
            look(app).await;
            assert_carried_into_all(app, who, right);
        }
        let numbers = [&here, &there].map(|app| app.carryover_jobs.last_number);
        for app in [&mut here, &mut there] {
            look(app).await;
        }
        let after = [&here, &there].map(|app| app.carryover_jobs.last_number);
        assert_eq!(after, numbers, "{who:?}");
    }
}

/// The job of a computer that did not know the new first work day yet wrote it once more.
#[tokio::test]
async fn a_result_into_the_first_work_year_does_not_come_back() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, _] = two_computers(dir.path(), &harvest()).await;
        let old = stored(&here, who).carryover[&2022].clone();
        let first = Some(d(2022, 1, 1));
        match who {
            Person::Own => here.settings.first_work_day = first,
            Person::Member(_) => here.team_settings.members[0].first_work_day = first,
        }
        here.save_settings().unwrap();
        assert!(here.save_team_or_warn());
        let job = here.start_carryover_job(who);
        let answers = messages(job).await;
        assert!(!stored(&here, who).carryover.contains_key(&2022));

        change_there(dir.path(), who, |person| {
            person.carryover.insert(2022, old.clone());
        });
        for answer in answers {
            run(&mut here, answer).await;
        }
        look(&mut here).await;
        let right = [(0.0, 0.0), (0.0, 1.0), (0.0, 2.0), (0.0, 3.0)];
        assert_carried_into_all(&here, who, right);
    }
}

/// The figure into the year after is typed, so nothing is due and no job removes it.
#[tokio::test]
async fn a_result_into_the_first_work_year_goes_at_the_look_that_finds_it() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = two_computers(dir.path(), &harvest()).await;
    let typed = BroughtAlong {
        year: 2022,
        vacation_days: 0.0,
        overtime_hours: 9.0,
    };
    let job = here.save_typed_carryover(&typed).unwrap();
    finish(&mut here, job).await;
    let number = here.carryover_jobs.last_number;
    change_there(dir.path(), Person::Own, |own| {
        own.carryover.insert(2021, result(3.0, 50.0));
    });
    look(&mut here).await;
    assert!(!stored(&here, Person::Own).carryover.contains_key(&2021));
    assert_eq!(here.carryover_jobs.last_number, number);
}
