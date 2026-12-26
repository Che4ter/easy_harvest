//! Extra vacation days count in their year, and what is left of them is carried over.

use super::vacation_days::{all_days_taken, assert_days, raise};
use super::*;

pub(super) fn give(app: &mut EasyHarvest, who: Person, year: i32, days: f64) {
    change(app, who, |person| {
        let note = "cake for ten years of testing";
        person.extra_vacation.add(year, days, note.into());
    });
}

#[tokio::test]
async fn days_added_or_removed_in_a_past_year_reach_the_years_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    for who in BOTH {
        give(&mut app, who, 2022, 5.0);
        assert_days(&app, who, [0.0, 5.0, 5.0, 5.0], [25; 5]);
        change(&mut app, who, |person| {
            assert!(person.extra_vacation.remove(0));
        });
        assert_days(&app, who, [0.0; 4], [25; 5]);
    }
}

#[tokio::test]
async fn recalculating_all_keeps_and_counts_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    for who in BOTH {
        give(&mut app, who, 2022, 5.0);
        app.on_carryover_reset(who);
        assert_days(&app, who, [2.0, 9.0, 11.0, 13.0], [27; 5]);
    }
    let file = easy_harvest_store::pensum_history::load(dir.path()).0;
    for person in [file.own.as_ref().unwrap(), &file.members[&9]] {
        assert_eq!(person.extra_vacation.total(2022), 5.0);
    }
}

#[tokio::test]
async fn a_typed_carryover_wins_until_it_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    type_for_both(&mut app, 2023, &typed_entry(0.0, 0.0));
    assert!(app.save_settings_or_warn() && app.save_team_or_warn());
    for who in BOTH {
        give(&mut app, who, 2022, 5.0);
        assert_days(&app, who, [0.0; 4], [25; 5]);
        app.on_carryover_delete(who, 2023);
        assert_days(&app, who, [0.0, 5.0, 5.0, 5.0], [25; 5]);
    }
}

/// Also when a save of something else brings them in.
#[tokio::test]
async fn days_another_computer_adds_are_carried_over_at_the_next_look() {
    for (who, other) in [(Person::Own, SAM), (SAM, Person::Own)] {
        for is_saved_before in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = all_days_taken(dir.path()).await;
            assert!(app.save_settings_or_warn() && app.save_team_or_warn());
            give(&mut app, other, 2025, 1.0);
            let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
            let person = entry_mut(&mut there, who).unwrap();
            person.extra_vacation.add(2022, 5.0, "gift".into());
            there.save(dir.path()).unwrap();
            if is_saved_before {
                give(&mut app, other, 2025, 1.0);
            } else {
                look(&mut app).await;
            }
            assert_days(&app, who, [0.0, 5.0, 5.0, 5.0], [25; 5]);
        }
    }
}

#[tokio::test]
async fn what_is_left_at_new_year_is_carried_over() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2025);
    for who in BOTH {
        give(&mut app, who, 2025, 5.0);
        give(&mut app, who, 2026, 2.0);
    }
    let noon = Time::new(12, 0, 0).unwrap();
    let new_year = Zone::utc().instant(d(2026, 1, 2), noon, None).unwrap();
    app.clock = Clock::Fixed(new_year);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    for who in BOTH {
        let this_year = app.year_inputs(who, 2026).unwrap();
        let carried = this_year.start.vacation_days;
        assert!((carried - 30.0).abs() < 1e-6, "{who:?}: {carried}");
        let total = this_year.entitlement;
        assert!((total - 57.0).abs() < 1e-6, "{who:?}: {total}");
    }
}
