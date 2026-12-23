//! Adjustments of past years, which the years after them build on.

use super::typed::{assert_years, one_hour_a_year};
use super::*;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;

pub(super) fn adjustments(app: &mut EasyHarvest, who: Person) -> &mut OvertimeAdjustmentStore {
    match who {
        Person::Own => &mut app.overtime_adjustments,
        Person::Member(id) => {
            &mut app
                .team_settings
                .member_mut(id)
                .unwrap()
                .overtime_adjustments
        }
    }
}

/// Everyone since 2020 with one hour of overtime a year and 200 hours entered for 2022, as a
/// workaround for a missing history. The statistics show that year.
async fn adjusted_in_2022(dir: &Path) -> EasyHarvest {
    let mut app = one_hour_a_year(dir).await;
    app.overtime_year = 2022;
    for who in BOTH {
        let store = adjustments(&mut app, who);
        store.next_id = 1;
        store.adjustments_for_mut(2022).push(OvertimeAdjustment {
            id: 0,
            date: "2022-12-31".into(),
            hours: 200.0,
            reason: "80 % since July".into(),
        });
    }
    app.overtime_adjustments.save(dir).unwrap();
    app.team_settings.save(dir).unwrap();
    for who in BOTH {
        change(&mut app, who, |person| person.recalculate_from = Some(2022));
        calculate(&mut app, who).await;
        assert_years(&app, who, [1.0, 2.0, 203.0, 204.0, 205.0]);
    }
    app
}

fn delete(who: Person) -> Message {
    match who {
        Person::Own => Message::Stats(StatsMsg::AdjDelete(0)),
        Person::Member(id) => Message::Team(TeamMsg::AdjDelete(id, 0)),
    }
}

/// The card of a member shows the adjustments of this year; after midnight on 31 December one of
/// last year can still be there.
#[tokio::test]
async fn deleting_one_calculates_the_years_after_it() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = adjusted_in_2022(dir.path()).await;
        let job = app.update(delete(who));
        assert!(app.is_carryover_updating(who), "{who:?}");
        finish(&mut app, job).await;
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
}

fn add(app: &mut EasyHarvest, date: &str) -> Task<Message> {
    for msg in [
        StatsMsg::ShowAdjForm,
        StatsMsg::AdjDateChanged(date.into()),
        StatsMsg::AdjHoursChanged("-3".into()),
        StatsMsg::AdjReasonChanged("Paid out".into()),
    ] {
        drop(app.update(Message::Stats(msg)));
    }
    app.update(Message::Stats(StatsMsg::AdjSubmit))
}

#[tokio::test]
async fn adding_one_calculates_the_years_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    app.overtime_year = 2023;
    let job = add(&mut app, "31.12.2023");
    finish(&mut app, job).await;
    assert_years(&app, Person::Own, [1.0, 2.0, 3.0, 1.0, 2.0]);
}

#[tokio::test]
async fn one_of_this_year_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    let number = app.carryover_jobs.last_number;
    drop(add(&mut app, "10.01.2025"));
    assert_eq!(app.overtime_adjustments.adjustments_for(2025).len(), 1);
    assert_eq!(app.carryover_jobs.last_number, number);
    assert_eq!(stored(&app, Person::Own).recalculate_from, None);
}

/// Without a mark nobody would calculate the years again, so nothing is changed.
#[tokio::test]
async fn without_a_history_that_can_be_saved_it_stays() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = adjusted_in_2022(dir.path()).await;
        let file = dir.path().join("pensum_history.json");
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        drop(app.update(delete(who)));
        assert_eq!(adjustments(&mut app, who).adjustments_for(2022).len(), 1);
        assert!(app.error_banner.is_some(), "{who:?}");
    }
}

/// The other computer deleted the adjustment; a job here must not calculate with it again.
#[tokio::test]
async fn a_job_counts_the_adjustments_of_another_computer() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = adjusted_in_2022(dir.path()).await;
        let mut own = app.overtime_adjustments.clone();
        own.adjustments_for_mut(2022).clear();
        own.save(dir.path()).unwrap();
        let mut team = app.team_settings.clone();
        let sam = team.member_mut(9).unwrap();
        sam.overtime_adjustments.adjustments_for_mut(2022).clear();
        team.save(dir.path()).unwrap();
        change(&mut app, who, |person| person.recalculate_from = Some(2022));
        calculate(&mut app, who).await;
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
}
