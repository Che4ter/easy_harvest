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

/// 200 hours in `year`, saved without anything else that happens in the app.
pub(super) fn push_adjustment(app: &mut EasyHarvest, dir: &Path, who: Person, year: i32) {
    let store = adjustments(app, who);
    let id = store.next_id;
    store.next_id += 1;
    store.adjustments_for_mut(year).push(OvertimeAdjustment {
        id,
        date: format!("{year}-12-31"),
        hours: 200.0,
        reason: "The cake is a lie".into(),
    });
    save_adjustments(app, dir, who);
}

pub(super) fn save_adjustments(app: &mut EasyHarvest, dir: &Path, who: Person) {
    match who {
        Person::Own => app.overtime_adjustments.save(dir).unwrap(),
        Person::Member(_) => app.team_settings.save(dir).unwrap(),
    };
}

/// Everyone since 2020 with one hour of overtime a year and 200 hours entered for 2022. The
/// statistics show that year.
async fn adjusted_in_2022(dir: &Path) -> EasyHarvest {
    let mut app = one_hour_a_year(dir).await;
    show_overtime_of(&mut app, 2022);
    for who in BOTH {
        push_adjustment(&mut app, dir, who, 2022);
        assert_years(&app, who, [1.0, 2.0, 203.0, 204.0, 205.0]);
    }
    app
}

/// The card of a member shows the adjustments of this year; after midnight on 31 December one of
/// last year can still be there.
#[tokio::test]
async fn a_deleted_one_goes_from_the_years_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = adjusted_in_2022(dir.path()).await;
    for who in BOTH {
        let id = adjustments(&mut app, who).adjustments_for(2022)[0].id;
        drop(app.update(Message::Adjustment(who, AdjustmentMsg::Delete(id))));
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
}

#[tokio::test]
async fn a_new_one_counts_in_the_years_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    show_overtime_of(&mut app, 2023);
    type_adjustment(&mut app, Person::Own, ["31.12.2023", "-3", "Paid out"]);
    let save = Message::Adjustment(Person::Own, AdjustmentMsg::Save);
    drop(app.update(save));
    assert_years(&app, Person::Own, [1.0, 2.0, 3.0, 1.0, 2.0]);
}

/// Also when an older version there entered it.
#[tokio::test]
async fn those_of_another_computer_count_at_the_next_look() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = one_hour_a_year(dir.path()).await;
        assert!(app.save_team_or_warn());
        let mut there = EasyHarvest::test_instance(dir.path());
        push_adjustment(&mut there, dir.path(), who, 2022);
        look(&mut app).await;
        assert_years(&app, who, [1.0, 2.0, 203.0, 204.0, 205.0]);
        adjustments(&mut there, who)
            .adjustments_for_mut(2022)
            .clear();
        save_adjustments(&mut there, dir.path(), who);
        look(&mut app).await;
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
}
