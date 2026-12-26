//! An older version had read the files before the start day was entered, and saves them without it.
//! The start day and everything that is calculated from it stay.

use super::adjusted::push_adjustment;
use super::late_files::started;
use super::start_day::{JULY, SINCE_JULY, assert_figures, harvest, since_july, write_start_day};
use super::two_computers::{reduce, two_computers};
use super::typed::type_in_form;
use super::*;

fn lose_the_start_day(dir: &Path) {
    write_start_day(dir, None);
}

/// 200 hours in 2021 for `who`.
fn adjust(app: &mut EasyHarvest, dir: &Path, who: Person) {
    push_adjustment(app, dir, who, 2021);
}

#[tokio::test]
async fn the_figures_stay_when_an_older_version_writes_files_without_the_start_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path()).await;
    lose_the_start_day(dir.path());
    look(&mut app).await;
    let mut after_start = started(dir.path(), &harvest(), d(2025, 1, 16)).await;
    look(&mut after_start).await;
    for app in [app, after_start] {
        for who in BOTH {
            assert_eq!(app.first_work_day(who), Date::parse_iso(JULY));
            assert_figures(&app, who, SINCE_JULY);
        }
    }
}

/// The old fields lose what Chell brought along on the day she began too.
#[tokio::test]
async fn the_figures_stay_when_the_entry_typed_for_the_start_year_is_lost_with_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path()).await;
    type_in_form(&mut app, 2021, "2", "9");
    let more = SINCE_JULY.map(|(days, hours)| (days + 2.0, hours + 9.0));
    lose_the_start_day(dir.path());
    edit_file(dir.path(), "settings.json", |settings| {
        settings["carryover"] = serde_json::json!({});
    });
    look(&mut app).await;
    let mut after_start = started(dir.path(), &harvest(), d(2025, 1, 16)).await;
    look(&mut after_start).await;
    for app in [app, after_start] {
        assert_figures(&app, Person::Own, more);
    }
}

/// Last year is read again at every start.
#[tokio::test]
async fn the_figure_of_someone_who_began_last_year_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path()).await;
    for who in BOTH {
        change(&mut app, who, |person| {
            person.first_work_day = Date::new(2024, 7, 1);
        });
    }
    load_years(&mut app).await;
    let before = BOTH.map(|who| into(&app, who, 2025));
    lose_the_start_day(dir.path());
    look(&mut app).await;
    let mut after_start = started(dir.path(), &harvest(), d(2025, 1, 16)).await;
    look(&mut after_start).await;
    for app in [app, after_start] {
        assert_eq!(BOTH.map(|who| into(&app, who, 2025)), before);
    }
}

/// Whatever is changed after that counts in the first year at once, and with the same day entered
/// again nothing is another figure.
#[tokio::test]
async fn changes_without_the_start_day_leave_its_year_until_it_is_back() {
    type Change = fn(&mut EasyHarvest, &Path, Person);
    let changes: [Change; 3] = [
        adjust,
        |app, _, who| change(app, who, |person| reduce(person, 2021)),
        |app, _, who| app.on_carryover_reset(who),
    ];
    for who in BOTH {
        for (n, make) in changes.into_iter().enumerate() {
            let mut found = Vec::new();
            for is_lost in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let mut app = since_july(dir.path()).await;
                if is_lost {
                    lose_the_start_day(dir.path());
                    look(&mut app).await;
                }
                make(&mut app, dir.path(), who);
                load_years(&mut app).await;
                found.push(carried(&app, who));
                change(&mut app, who, |person| {
                    person.enter_first_work_day(Date::parse_iso(JULY).unwrap(), None);
                });
                load_years(&mut app).await;
                found.push(carried(&app, who));
            }
            let first = found[0];
            assert!(
                found.iter().all(|one| *one == first),
                "{who:?} {n}: {found:?}"
            );
            assert!(first != SINCE_JULY, "{who:?} {n}");
        }
    }
}

#[tokio::test]
async fn a_year_that_began_on_1_january_is_calculated_without_the_start_day_too() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut app, _] = two_computers(dir.path(), &one_hour_more(25).0).await;
        lose_the_start_day(dir.path());
        look(&mut app).await;
        adjust(&mut app, dir.path(), who);
        load_years(&mut app).await;
        let more = [1.0, 2.0, 3.0, 4.0].map(|hours| (0.0, hours + 200.0));
        assert_figures(&app, who, more);
    }
}

/// Another start day is entered, and the old fields lose it before a year was calculated with it.
#[tokio::test]
async fn a_start_day_that_no_job_has_used_is_not_forgotten() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = since_july(dir.path()).await;
        change(&mut app, who, |person| {
            person.first_work_day = Date::new(2022, 3, 1);
        });
        lose_the_start_day(dir.path());
        let mut after_start = started(dir.path(), &harvest(), d(2025, 1, 16)).await;
        for app in [&mut app, &mut after_start] {
            look(app).await;
            assert_eq!(app.first_work_day(who), Date::new(2022, 3, 1));
            // 25 days a year, and in the first one 306 of 365 of them.
            let days = 25.0 * 306.0 / 365.0;
            let hours = into(app, who, 2023).1;
            assert!(hours > -1.0, "{who:?}: {hours}");
            let years = [0.0, 1.0, 2.0].map(|n| (days + n * 25.0, hours + n));
            assert_figures(app, who, [(0.0, 0.0), years[0], years[1], years[2]]);
        }
    }
}

/// The other computer has not seen the start day when an older version drops it.
#[tokio::test]
async fn nothing_is_carried_into_a_lost_start_year() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &one_hour_more(25).0).await;
        change(&mut here, who, |person| {
            person.first_work_day = Date::new(2022, 3, 1);
        });
        lose_the_start_day(dir.path());
        for app in [&mut there, &mut here] {
            look(app).await;
            let [into_2022, into_2023, ..] = carried(app, who);
            assert_eq!(into_2022, (0.0, 0.0), "{who:?}");
            let left = 25.0 * 306.0 / 365.0 - 25.0;
            assert!((into_2023.0 - left).abs() < 1e-4, "{who:?}: {into_2023:?}");
        }
    }
}

/// No calculation would bring back a figure that was taken over.
#[tokio::test]
async fn other_figures_before_a_lost_start_day_stay() {
    let dir = tempfile::tempdir().unwrap();
    let [mut app, _] = two_computers(dir.path(), &one_hour_more(25).0).await;
    for who in BOTH {
        take_over(&mut app, who, &[(2022, (3.0, 4.0)), (2023, (5.0, 6.0))]);
        change(&mut app, who, |person| {
            person.first_work_day = Date::new(2022, 3, 1);
        });
    }
    let before = BOTH.map(|who| carried(&app, who));
    lose_the_start_day(dir.path());
    look(&mut app).await;
    assert_eq!(BOTH.map(|who| carried(&app, who)), before);
    assert_carried(&app, SAM, 2022, 3.0, 4.0);
    assert_carried(&app, SAM, 2023, 5.0, 6.0);
}
