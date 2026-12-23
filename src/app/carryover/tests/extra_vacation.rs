//! Extra vacation days count in their year, and what is left of them is carried over.

use super::vacation_days::{all_days_taken, assert_days, raise};
use super::*;

fn give(app: &mut EasyHarvest, who: Person, year: i32) {
    change(app, who, |person| {
        person.extra_vacation.add(year, 5.0, "gift".into());
    });
}

#[tokio::test]
async fn days_added_or_removed_in_a_past_year_reach_the_years_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    for who in BOTH {
        give(&mut app, who, 2022);
        assert_eq!(stored(&app, who).recalculate_from, Some(2022), "{who:?}");
        calculate(&mut app, who).await;
        assert_days(&app, who, [0.0, 5.0, 5.0, 5.0], [25; 5]);
        let copied = old_field(&app, who)[&2025].holiday_hours;
        assert!((copied - 41.0).abs() < 1e-6, "{who:?}: {copied}");

        change(&mut app, who, |person| {
            assert!(person.extra_vacation.remove(0));
        });
        assert_eq!(stored(&app, who).recalculate_from, Some(2022), "{who:?}");
        calculate(&mut app, who).await;
        assert_days(&app, who, [0.0; 4], [25; 5]);
    }
}

#[tokio::test]
async fn recalculating_all_keeps_and_counts_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    for who in BOTH {
        give(&mut app, who, 2022);
        let job = app.on_carryover_reset(who);
        finish(&mut app, job).await;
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
    let typed = YearCarryover {
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2023, typed.clone());
    app.team_settings.members[0].carryover.insert(2023, typed);
    for who in BOTH {
        give(&mut app, who, 2022);
        calculate(&mut app, who).await;
        assert_days(&app, who, [0.0; 4], [25; 5]);
        let job = app.on_carryover_delete(who, 2023);
        finish(&mut app, job).await;
        assert_days(&app, who, [0.0, 5.0, 5.0, 5.0], [25; 5]);
    }
}

#[tokio::test]
async fn days_of_this_year_or_a_later_one_set_no_mark() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2021);
    for who in BOTH {
        for year in [2025, 2026] {
            give(&mut app, who, year);
            assert_eq!(stored(&app, who).recalculate_from, None, "{who:?} {year}");
        }
        give(&mut app, who, 2024);
        assert_eq!(stored(&app, who).recalculate_from, Some(2024), "{who:?}");
    }
}

/// The job was asked for without the days, and its answer clears the mark, which is the same.
#[tokio::test]
async fn days_another_computer_adds_during_a_job_are_calculated_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    for who in BOTH {
        change(&mut app, who, |person| person.recalculate_from = Some(2022));
        let job = app.start_carryover_job(who);
        let number = app.carryover_jobs.last_number;
        let answers = messages(job).await;

        let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
        let person = entry_mut(&mut there, who).unwrap();
        person.extra_vacation.add(2022, 5.0, "gift".into());
        assert_eq!(person.recalculate_from, Some(2022));
        there.save(dir.path()).unwrap();

        for answer in answers {
            run(&mut app, answer).await;
        }
        assert_eq!(app.carryover_jobs.last_number, number + 1, "{who:?}");
        assert_days(&app, who, [0.0, 5.0, 5.0, 5.0], [25; 5]);
    }
}

#[tokio::test]
async fn what_is_left_at_new_year_is_carried_over() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[]));
    let mut app = app(dir.path(), &url, 2025);
    for who in BOTH {
        change(&mut app, who, |person| {
            person.extra_vacation.add(2025, 5.0, "gift".into());
            person.extra_vacation.add(2026, 2.0, "gift".into());
        });
    }
    let noon = Time::new(12, 0, 0).unwrap();
    let new_year = Zone::utc().instant(d(2026, 1, 2), noon, None).unwrap();
    app.clock = Clock::Fixed(new_year);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    for who in BOTH {
        let this_year = app.year_inputs(who, 2026).unwrap();
        let carried = this_year.carried.vacation_days;
        assert!((carried - 30.0).abs() < 1e-6, "{who:?}: {carried}");
        let total = this_year.total_holiday_days();
        assert!((total - 57.0).abs() < 1e-6, "{who:?}: {total}");
    }
}

/// v1.13.0 calculated the years; the entry in the history is made by the change itself.
pub(super) fn known_by_an_older_version(dir: &Path, url: &str) -> EasyHarvest {
    let mut app = app(dir, url, 2021);
    let day = YearCarryover {
        holiday_hours: 8.2,
        overtime_hours: 1.0,
        ..Default::default()
    };
    let old: BTreeMap<_, _> = (2022..=2025).map(|year| (year, day.clone())).collect();
    app.settings.carryover = old.clone();
    app.team_settings.members[0].carryover = old;
    assert!(BOTH.iter().all(|&who| app.person_pensum(who).is_none()));
    app
}

#[tokio::test]
async fn the_first_days_of_somebody_are_carried_over_too() {
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = known_by_an_older_version(dir.path(), &url);
        give(&mut app, who, 2022);
        assert_eq!(stored(&app, who).recalculate_from, Some(2022), "{who:?}");
        calculate(&mut app, who).await;
        assert_days(&app, who, [1.0, 6.0, 6.0, 6.0], [25; 5]);
    }
}

#[test]
fn the_first_pensum_change_of_somebody_marks_its_year() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = known_by_an_older_version(dir.path(), NOBODY);
        change(&mut app, who, |person| {
            let change = PensumChange {
                percentage: pct(80.0),
            };
            person.pensum.changes.insert(d(2023, 7, 1), change);
        });
        assert_eq!(stored(&app, who).recalculate_from, Some(2023), "{who:?}");
    }
}
