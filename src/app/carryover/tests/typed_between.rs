//! A typed carryover between an older year and a figure that was taken over, also one that only the
//! history still has.

use super::any_order::edit_file;
use super::late_bookings::{Late, book, harvest, started_in_2026};
use super::late_files::look;
use super::start_day_lost::lose_the_start_day;
use super::*;

/// The user started in 2023 and typed the carryover into 2025; the one into 2026 was taken over.
async fn typed_between(url: &str) -> (tempfile::TempDir, EasyHarvest) {
    let (dir, mut app) = started_in_2026(url).await;
    app.settings.first_work_day = Some(d(2023, 1, 1));
    let typed = YearCarryover {
        overtime_hours: 5.0,
        is_user_defined: true,
        ..YearCarryover::default()
    };
    app.settings.carryover.insert(2025, typed);
    app.save_settings_or_warn();
    let known = [(2024, result(1.0, 2.0)), (2026, adopted(4.0, 50.0))];
    know(&mut app, Person::Own, &known);
    (dir, app)
}

/// A typed carryover ends what an older year has to do with the years after it, whatever changed.
#[tokio::test]
async fn a_year_behind_a_typed_carryover_is_not_calculated_again_with_an_older_one() {
    type Change = fn(&mut EasyHarvest);
    let causes: [(&str, Change); 5] = [
        ("extra days", |app| {
            change(app, Person::Own, |own| {
                own.extra_vacation.add(2023, 1.0, String::new());
            });
        }),
        ("adjustment", |app| {
            assert!(app.stale_adjusted_year(Person::Own, 2023).is_some());
        }),
        ("deleted", |app| {
            drop(app.on_carryover_delete(Person::Own, 2024));
        }),
        ("typed", |app| {
            app.settings_form.carryover_year_input = "2024".into();
            app.settings_form.carryover_holiday_input = "3".into();
            app.settings_form.carryover_overtime_input = "7".into();
            app.settings_form.carryover_overwrite_confirm = Some(2024);
            drop(app.update(Message::Settings(SettingsMsg::CarryoverSave)));
            assert_eq!(app.settings_form.carryover_error, None);
            assert!(app.typed_before(2024).is_some());
        }),
        ("pensum of half a year", |app| {
            change(app, Person::Own, |own| {
                let before = own.pensum.initial;
                for (month, percentage) in [(3, pct(50.0)), (9, before)] {
                    let new = PensumChange { percentage };
                    own.pensum.changes.insert(d(2023, month, 1), new);
                }
            });
        }),
    ];
    for (cause, make) in causes {
        let (url, _) = harvest(&Late::default());
        let (_dir, mut app) = typed_between(&url).await;
        make(&mut app);
        calculate(&mut app, Person::Own).await;
        assert_eq!(outdated_from(&app, Person::Own), None, "{cause}");
        let into_2026 = &app.person_pensum(Person::Own).unwrap().carryover[&2026];
        assert!(into_2026.adopted, "{cause}: {into_2026:?}");
        assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
    }
}

/// That an older year waits for its calculation says nothing about the one behind the typed figure.
#[tokio::test]
async fn a_change_is_named_although_a_year_before_the_typed_carryover_is_outdated() {
    let (url, _) = harvest(&Late::default());
    let (_dir, mut app) = typed_between(&url).await;
    change(&mut app, Person::Own, |own| {
        own.extra_vacation.add(2023, 1.0, String::new());
    });
    assert_eq!(outdated_from(&app, Person::Own), Some(2023));
    drop(app.follow_own_booking(d(2025, 12, 30)));
    let line = "Your change in 2025 is not in the carryover into 2026, which was taken over";
    assert!(
        app.notices
            .text()
            .is_some_and(|text| text.starts_with(line))
    );
    calculate(&mut app, Person::Own).await;
    assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
}

/// An older version writes the settings without the start day and the typed carryover, which only the
/// history has from then on. Whatever changes until the same day is entered again and after that, the
/// figure stays, until its delete button is pressed.
#[tokio::test]
async fn a_typed_figure_stays_whatever_changes_while_the_start_day_is_lost() {
    for cause in [
        "nothing",
        "booking in 2024",
        "booking in 2023",
        "adjustment",
        "pensum",
        "all again",
    ] {
        let (url, _) = harvest(&Late::default());
        let (dir, mut app) = started_in_2026(&url).await;
        let first = Some(d(2023, 1, 1));
        app.settings.first_work_day = first;
        app.save_settings_or_warn();
        calculate(&mut app, Person::Own).await;
        app.settings_form.carryover_year_input = "2025".into();
        app.settings_form.carryover_holiday_input = "2".into();
        app.settings_form.carryover_overtime_input = "77".into();
        app.settings_form.carryover_overwrite_confirm = Some(2025);
        run(&mut app, Message::Settings(SettingsMsg::CarryoverSave)).await;
        assert_eq!(app.settings_form.carryover_error, None);

        lose_the_start_day(dir.path());
        edit_file(dir.path(), "settings.json", |settings| {
            settings["carryover"] = serde_json::json!({});
        });
        look(&mut app).await;
        assert_eq!(app.settings.first_work_day, None);
        assert_carried(&app, Person::Own, 2025, 2.0, 77.0);
        match cause {
            "booking in 2024" => book(&mut app, d(2024, 3, 1), "4").await,
            "booking in 2023" => book(&mut app, d(2023, 3, 1), "4").await,
            "adjustment" => {
                assert!(app.stale_adjusted_year(Person::Own, 2024).is_some());
            }
            "pensum" => change(&mut app, Person::Own, |own| {
                let before = own.pensum.initial;
                for (month, percentage) in [(3, pct(50.0)), (9, before)] {
                    let new = PensumChange { percentage };
                    own.pensum.changes.insert(d(2024, month, 1), new);
                }
            }),
            "all again" => run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await,
            _ => {}
        }
        calculate(&mut app, Person::Own).await;
        assert_carried(&app, Person::Own, 2025, 2.0, 77.0);

        app.settings.first_work_day = first;
        app.save_settings_or_warn();
        calculate(&mut app, Person::Own).await;
        assert_carried(&app, Person::Own, 2025, 2.0, 77.0);
        assert_eq!(outdated_from(&app, Person::Own), None, "{cause}");
        run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
        assert_carried(&app, Person::Own, 2025, 2.0, 77.0);

        // Deleted it is gone for good: the next loss does not bring it back.
        run(
            &mut app,
            Message::Settings(SettingsMsg::CarryoverDelete(2025)),
        )
        .await;
        for _ in 0..2 {
            calculate(&mut app, Person::Own).await;
            let into_2025 = &app.person_pensum(Person::Own).unwrap().carryover[&2025];
            let is_kept = is_same(into_2025.overtime_hours, 77.0);
            assert!(!is_kept && !into_2025.adopted, "{cause}: {into_2025:?}");
            lose_the_start_day(dir.path());
            look(&mut app).await;
        }
    }
}

/// A pensum that differs only before the first work day, or before the year that led to the first
/// known figure, changes no figure.
#[tokio::test]
async fn a_pensum_before_the_known_years_leaves_the_figures() {
    for (first, into, changed) in [(Some(d(2022, 1, 1)), 2023, 2021), (None, 2024, 2022)] {
        let (url, _) = harvest(&Late::default());
        let (_dir, mut app) = started_in_2026(&url).await;
        app.settings.first_work_day = first;
        app.save_settings_or_warn();
        change(&mut app, Person::Own, |own| own.carryover.clear());
        know(&mut app, Person::Own, &[(into, adopted(4.0, 50.0))]);
        change(&mut app, Person::Own, |own| {
            let before = own.pensum.initial;
            for (month, percentage) in [(3, pct(50.0)), (9, before)] {
                let new = PensumChange { percentage };
                own.pensum.changes.insert(d(changed, month, 1), new);
            }
        });
        let result = &app.person_pensum(Person::Own).unwrap().carryover[&into];
        assert!(!result.stale, "{first:?}");
    }
}
