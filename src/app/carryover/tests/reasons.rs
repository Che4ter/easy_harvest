//! The reasons why a carryover is calculated again, by the figures it ends with.

use super::adjusted::adjustments;
use super::extra_vacation::known_by_an_older_version;
use super::late_files::{harvest, old_folder, started};
use super::two_computers::{adjust, carried, give, push_adjustment, reduce};
use super::typed_days::save_in_form;
use super::vacation_tasks::{another, set_tasks};
use super::*;

const TODAY: (i32, u32, u32) = (2025, 1, 15);

async fn started_today(dir: &Path, url: &str) -> EasyHarvest {
    started(dir, url, d(TODAY.0, TODAY.1, TODAY.2)).await
}

async fn look(app: &mut EasyHarvest) {
    let look = app.follow_other_computers_on_page();
    finish(app, look).await;
}

/// The hours carried into 2022 to 2025.
fn hours(app: &EasyHarvest, who: Person) -> [f64; 4] {
    carried(app, who).map(|(_, hours)| hours)
}

#[track_caller]
fn assert_hours(app: &EasyHarvest, who: Person, expected: [f64; 4]) {
    let found = hours(app, who);
    let is_right = found.iter().zip(&expected).all(|(a, b)| is_same(*a, *b));
    assert!(is_right, "{who:?}: {found:?} instead of {expected:?}");
    assert_eq!(app.carryover_note(who), None, "{who:?}");
}

/// Settings of 40 hours a week, saved in the form.
fn shorten_the_week(app: &mut EasyHarvest) -> Task<Message> {
    app.fill_profile_form();
    app.settings_form.weekly_hours_input = "40".into();
    app.update(Message::Settings(SettingsMsg::SaveProfile))
}

fn start_on(app: &mut EasyHarvest, date: Date) -> Task<Message> {
    app.fill_profile_form();
    app.settings_form.first_work_day_input = date.swiss();
    app.update(Message::Settings(SettingsMsg::SaveProfile))
}

/// 40 hours paid out in cake, entered on the overtime page.
fn pay_out(app: &mut EasyHarvest, year: i32) -> Task<Message> {
    app.overtime_year = year;
    for message in [
        StatsMsg::ShowAdjForm,
        StatsMsg::AdjDateChanged(format!("31.12.{year}")),
        StatsMsg::AdjHoursChanged("-40".into()),
        StatsMsg::AdjReasonChanged("Paid out in cake".into()),
    ] {
        drop(app.update(Message::Stats(message)));
    }
    app.update(Message::Stats(StatsMsg::AdjSubmit))
}

/// Nobody can tell yet whether a file with adjustments is still on its way.
#[tokio::test]
async fn the_first_adjustment_soon_after_the_first_start_changes_what_was_taken_over() {
    let url = harvest();
    for who in BOTH {
        let dir = old_folder(&url);
        std::fs::remove_file(dir.path().join("overtime_adjustments.json")).unwrap();
        let mut app = started_today(dir.path(), &url).await;
        assert_hours(&app, who, [22.0, 23.0, 24.0, 25.0]);
        adjust(&mut app, dir.path(), who, 2023);
        calculate(&mut app, who).await;
        let expected = [22.0, 23.0, 224.0, 225.0];
        assert_hours(&app, who, expected);
        look(&mut app).await;
        assert_hours(&app, who, expected);
        for day in [15, 25] {
            let mut app = started(dir.path(), &url, d(2025, 1, day)).await;
            look(&mut app).await;
            assert_hours(&app, who, expected);
        }
    }
}

/// Everyone without a first work day, with 500 hours carried into each year since 2022, as `known`.
fn without_a_start_day(dir: &Path, known: &ComputedCarryover) -> EasyHarvest {
    let mut app = app(dir, &harvest(), 2021);
    app.settings.first_work_day = None;
    app.team_settings.members[0].first_work_day = None;
    app.team_settings.save(dir).unwrap();
    let years = [2022, 2023, 2024, 2025].map(|year| (year, known.clone()));
    for who in BOTH {
        know(&mut app, who, &years);
    }
    app
}

/// Nobody knows what the first known year began with.
#[tokio::test]
async fn another_week_without_a_start_day_leaves_the_first_known_figure() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = without_a_start_day(dir.path(), &adopted(0.0, 500.0));
    let job = shorten_the_week(&mut app);
    finish(&mut app, job).await;
    for who in BOTH {
        let [first, second, ..] = hours(&app, who);
        assert!(is_same(first, 500.0), "{who:?}: {first}");
        assert!(second > 540.0, "{who:?}: {second}");
        assert_eq!(app.carryover_note(who), None, "{who:?}");
    }
}

#[tokio::test]
async fn other_vacation_tasks_without_a_start_day_leave_the_first_known_figure() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = without_a_start_day(dir.path(), &adopted(0.0, 500.0));
    look(&mut app).await;
    let toggle = Message::Settings(SettingsMsg::HolidayTaskToggle(VACATION));
    run(&mut app, toggle).await;
    let [first, second, ..] = hours(&app, Person::Own);
    assert!(is_same(first, 500.0), "{first}");
    assert!(!is_same(second, 500.0), "{second}");
    assert_eq!(app.carryover_note(Person::Own), None);
}

/// What is known to have come before the first figure counts again, and before some there was nothing.
#[tokio::test]
async fn another_week_without_a_start_day_reaches_a_first_figure_that_was_calculated() {
    let after = async |typed: f64| {
        let dir = tempfile::tempdir().unwrap();
        let mut app = without_a_start_day(dir.path(), &result(0.0, 500.0));
        let entry = YearCarryover {
            is_user_defined: true,
            overtime_hours: typed,
            ..YearCarryover::default()
        };
        let old = (typed > 0.0).then_some((2021, entry));
        app.settings.carryover.extend(old.clone());
        app.team_settings.members[0].carryover.extend(old);
        app.team_settings.save(dir.path()).unwrap();
        for who in BOTH {
            change(&mut app, who, |person| {
                let first = person.carryover.get_mut(&2022).unwrap();
                first.calculated_with.as_mut().unwrap().carried = Some(Carried {
                    vacation_days: 0.0,
                    overtime_hours: typed,
                });
            });
        }
        let job = shorten_the_week(&mut app);
        finish(&mut app, job).await;
        BOTH.map(|who| hours(&app, who)[0])
    };
    let (from_nothing, from_typed) = (after(0.0).await, after(200.0).await);
    for (nothing, typed) in from_nothing.into_iter().zip(from_typed) {
        // 40 hours a week instead of 41 leave more than 40 hours a year.
        assert!((41.0..60.0).contains(&nothing), "{nothing}");
        assert!(is_same(typed, nothing + 200.0), "{typed}");
    }
}

/// Harvest may not have the bookings behind a figure that was taken over.
#[tokio::test]
async fn a_change_taken_back_before_its_job_leaves_what_was_taken_over() {
    let tasks = |app: &mut EasyHarvest| {
        app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(VACATION)))
    };
    let weekly_hours = |app: &mut EasyHarvest| {
        let is_changed = is_same(app.settings.total_weekly_hours, 40.0);
        app.fill_profile_form();
        app.settings_form.weekly_hours_input = if is_changed { "41" } else { "40" }.into();
        app.update(Message::Settings(SettingsMsg::SaveProfile))
    };
    let edits: [fn(&mut EasyHarvest) -> Task<Message>; 2] = [tasks, weekly_hours];
    for edit in edits {
        let dir = tempfile::tempdir().unwrap();
        let mut app = without_a_start_day(dir.path(), &adopted(0.0, 500.0));
        drop(edit(&mut app));
        assert!(app.is_carryover_updating(Person::Own));
        let back = edit(&mut app);
        finish(&mut app, back).await;
        for who in BOTH {
            assert_hours(&app, who, [500.0; 4]);
        }
    }
}

/// Last year is calculated at the start without the 200 hours of its adjustment.
#[tokio::test]
async fn a_year_calculated_without_the_late_adjustments_gets_them_when_they_arrive() {
    let url = harvest();
    let dir = old_folder(&url);
    let mut app = started_today(dir.path(), &url).await;
    push_adjustment(&mut app, dir.path(), Person::Own, 2024);
    let reset = app.on_carryover_reset(Person::Own);
    finish(&mut app, reset).await;
    let right = hours(&app, Person::Own);

    let file = dir.path().join("overtime_adjustments.json");
    let adjustments = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let mut app = started_today(dir.path(), &url).await;
    let without = hours(&app, Person::Own)[3];
    assert!(is_same(without, right[3] - 200.0), "{without}");
    std::fs::write(&file, adjustments).unwrap();
    look(&mut app).await;
    assert_hours(&app, Person::Own, right);
}

#[tokio::test]
async fn a_start_day_given_after_a_start_without_one_calculates_the_years_since() {
    let url = harvest();
    let dir = old_folder(&url);
    super::any_order::edit_file(dir.path(), "settings.json", |settings| {
        settings["first_work_day"] = serde_json::Value::Null;
    });
    for _ in 0..2 {
        let app = started_today(dir.path(), &url).await;
        assert_hours(&app, Person::Own, [22.0, 23.0, 24.0, 25.0]);
    }
    let mut app = started_today(dir.path(), &url).await;
    let job = start_on(&mut app, d(2023, 3, 1));
    finish(&mut app, job).await;
    let found = hours(&app, Person::Own);
    assert!(is_same(found[0], 0.0) && is_same(found[1], 0.0));
    let reset = app.on_carryover_reset(Person::Own);
    finish(&mut app, reset).await;
    assert_hours(&app, Person::Own, found);
}

/// v1.13.0 only stored the years somebody opened.
#[tokio::test]
async fn years_missing_before_a_figure_taken_over_are_calculated_and_it_stays() {
    let url = harvest();
    let dir = old_folder(&url);
    let only_2025 = |person: &mut serde_json::Value| {
        let years = person["carryover"].as_object_mut().unwrap();
        years.retain(|year, _| year == "2025");
    };
    super::any_order::edit_file(dir.path(), "settings.json", only_2025);
    super::any_order::edit_file(dir.path(), "team_settings.json", |team| {
        only_2025(&mut team["members"][0]);
    });
    for _ in 0..2 {
        let mut app = started_today(dir.path(), &url).await;
        look(&mut app).await;
        for who in BOTH {
            let [first, .., last] = hours(&app, who);
            assert!(first > 200.0, "{who:?}: {first}");
            assert!(is_same(last, 25.0), "{who:?}: {last}");
            assert_eq!(app.carryover_note(who), None, "{who:?}");
        }
    }
}

/// The save that takes their figures over is the one of the change.
#[tokio::test]
async fn the_first_pensum_change_of_somebody_calculates_the_years_since() {
    let url = super::two_computers::harvest();
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = known_by_an_older_version(dir.path(), &url);
        change(&mut app, who, |person| reduce(person, 2023));
        calculate(&mut app, who).await;
        let [first, second, third, fourth] = hours(&app, who);
        assert!(is_same(first, 1.0) && is_same(second, 1.0), "{who:?}");
        assert!(third > 150.0 && fourth > third + 300.0, "{who:?}: {third}");
    }
}

/// The change was made without a connection: the year before the figure was never calculated.
#[tokio::test]
async fn a_pensum_changed_in_a_missing_year_replaces_the_figure_taken_over_after_it() {
    let url = super::two_computers::harvest();
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = known_by_an_older_version(dir.path(), &url);
        app.settings.carryover.retain(|&year, _| year == 2025);
        let sam = &mut app.team_settings.members[0].carryover;
        sam.retain(|&year, _| year == 2025);
        change(&mut app, who, |_| {});
        // Full time again from 2023 on, so the note of the figure is right for its own year.
        change(&mut app, who, |person| {
            reduce(person, 2022);
            let percentage = pct(100.0);
            let back = PensumChange { percentage };
            person.pensum.changes.insert(d(2023, 1, 1), back);
        });
        calculate(&mut app, who).await;
        let [first, .., last] = hours(&app, who);
        assert!(is_same(first, 1.0), "{who:?}: {first}");
        assert!((150.0..250.0).contains(&last), "{who:?}: {last}");
    }
}

/// One that is made in the app, or a booking in Harvest by which `is_booked` is set.
type Change = fn(&mut EasyHarvest, &AtomicBool) -> Task<Message>;

const REASONS: [(&str, Change); 11] = [
    ("pensum", |app, _| {
        change(app, Person::Own, |own| reduce(own, 2022));
        app.start_carryover_job(Person::Own)
    }),
    ("extra vacation", |app, _| {
        give(app, Person::Own, 2022, 5.0);
        app.start_carryover_job(Person::Own)
    }),
    ("a new adjustment", |app, _| pay_out(app, 2022)),
    ("a deleted adjustment", |app, _| {
        let id = adjustments(app, Person::Own).adjustments_for(2021)[0].id;
        app.overtime_year = 2021;
        app.update(Message::Stats(StatsMsg::AdjDelete(id)))
    }),
    ("vacation tasks", |app, _| {
        let dir = app.settings.data_dir.clone();
        set_tasks(app, &dir, Person::Own, &[]);
        app.start_carryover_job(Person::Own)
    }),
    ("full-time week", |app, _| shorten_the_week(app)),
    ("start day", |app, _| start_on(app, d(2022, 3, 1))),
    ("a typed carryover", |app, _| save_in_form(app, 2023, 7.0)),
    ("a deleted carryover", |app, is_booked| {
        is_booked.store(true, Ordering::SeqCst);
        app.on_carryover_delete(Person::Own, 2023)
    }),
    ("Recalculate All", |app, is_booked| {
        is_booked.store(true, Ordering::SeqCst);
        app.on_carryover_reset(Person::Own)
    }),
    ("a booking", |app, is_booked| {
        is_booked.store(true, Ordering::SeqCst);
        app.follow_own_booking(d(2022, 12, 30))
    }),
];

/// The job that follows the change fails, and the app is closed.
#[tokio::test]
async fn whatever_changed_without_a_connection_is_calculated_after_a_restart() {
    for (reason, make) in REASONS {
        let is_offline = Arc::new(AtomicBool::new(false));
        let is_booked = Arc::new(AtomicBool::new(false));
        let (url, _) = stub({
            let (is_offline, is_booked) = (Arc::clone(&is_offline), Arc::clone(&is_booked));
            let full_time = Pensum::constant(pct(100.0));
            move |request, _| {
                if is_offline.load(Ordering::SeqCst) {
                    return (500, String::new());
                }
                let year = asked(request).1;
                let is_more = year == 2022 && is_booked.load(Ordering::SeqCst);
                let extra = if is_more { 9.0 } else { 1.0 };
                entry_list(&worked(&full_time, year, extra, 25))
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &url, 2021);
        push_adjustment(&mut app, dir.path(), Person::Own, 2021);
        for who in BOTH {
            calculate(&mut app, who).await;
        }
        assert!(app.save_team_or_warn() && app.save_settings_or_warn());
        let before = carried(&app, Person::Own);

        is_offline.store(true, Ordering::SeqCst);
        let job = make(&mut app, &is_booked);
        finish(&mut app, job).await;
        let note = app.carryover_note(Person::Own);
        assert_eq!(note, Some("Carryover is not up to date"), "{reason}");
        assert_eq!(another(&app).carryover_note(Person::Own), note, "{reason}");
        drop(app);

        is_offline.store(false, Ordering::SeqCst);
        let mut app = started_today(dir.path(), &url).await;
        let found = carried(&app, Person::Own);
        assert_ne!(found, before, "{reason}");
        assert_eq!(app.carryover_note(Person::Own), None, "{reason}");
        let reset = app.on_carryover_reset(Person::Own);
        finish(&mut app, reset).await;
        assert_eq!(found, carried(&app, Person::Own), "{reason}");
    }
}
