//! The last button writes two files, and something can happen between them.

use super::second_computer::{arrive, first_computer};
use super::*;
use crate::app::pensum::tests::save_extra_days;
use easy_harvest_core::state::employment::CarriedVacation;

const FACTS: &str = "employment.json";

/// Chell at 80 % on the last page, with 12.5 h and 3 days from before.
#[cfg(unix)]
async fn last_page() -> (Computer, std::path::PathBuf, EasyHarvest) {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    for msg in [
        SetupMsg::Change,
        SetupMsg::PensumChanged("80".into()),
        SetupMsg::FitsMe,
    ] {
        send(&mut app, msg).await;
    }
    say_before(&mut app, "12.5", "3").await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    (computer, dir, app)
}

/// The settings can be saved and the facts cannot: they come with the number of the folder, for
/// which there is no place. A link that leads nowhere is no number.
#[cfg(unix)]
fn fail_at_the_facts(app: &mut EasyHarvest, dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let number = dir.join("schema.json");
    std::os::unix::fs::symlink("/portal/schema.json", &number).unwrap();
    drop(app.save_setup());
    assert!(app.setup.error.is_some());
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    std::fs::remove_file(&number).unwrap();
    assert!(dir.join("settings.json").exists());
    assert!(!dir.join(FACTS).exists());
}

#[cfg(unix)]
fn assert_chell(dir: &Path) {
    let own = own_in(dir);
    assert_eq!(own.first_work_day, Some(d(2026, 1, 1)));
    assert_eq!(own.pensum.at(d(2026, 12, 23)).share(), 0.8);
    assert_eq!(own.vacation_days_per_year.of_year(2026), 25);
    let [(year, figure)] = own.figures.iter().collect::<Vec<_>>()[..] else {
        panic!("{:?}", own.figures);
    };
    assert_eq!((*year, figure.origin), (2026, FigureOrigin::Typed));
    assert_eq!(figure.overtime_hours, 12.5);
}

#[cfg(unix)]
#[tokio::test]
async fn a_setup_that_ends_between_the_two_files_starts_again_with_the_same_person() {
    let (computer, dir, mut app) = last_page().await;
    fail_at_the_facts(&mut app, &dir);
    drop(app);
    let app = computer.start(&dir, true).await;
    assert_eq!(step(&app).0, None);
    assert_chell(&dir);
    let start = app.year_inputs(Person::Own, 2026).unwrap().start;
    assert!((start.vacation_days - 3.0).abs() < 1e-9, "{start:?}");
    assert_eq!(start.overtime_hours, 12.5);
}

/// The first try has saved one of the files. What was typed is in the fields and counts once.
#[cfg(unix)]
#[tokio::test]
async fn after_an_error_start_works_with_both_fields_filled() {
    let (_computer, dir, mut app) = last_page().await;
    fail_at_the_facts(&mut app, &dir);
    let start = &app.setup.start;
    let fields = [&start.overtime_input, &start.vacation_input];
    assert_eq!(fields, ["12.5", "3"]);
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), step(&app).0), (None, None));
    assert_chell(&dir);
    let figure = own_in(&dir).figures[&2026];
    assert_eq!(figure.vacation, CarriedVacation::Days(3.0));
}

/// The pensum and the extra days are confirmed with it; what is asked for is new.
#[tokio::test]
async fn set_up_anew_over_an_entry_replaces_it() {
    let first = first_computer().await;
    let theirs = Computer::new().connected();
    let mut app = theirs.begin(first.path(), true);
    save_extra_days(&mut app, Person::Own, 2026, "2");
    app.write_facts_with(|facts| {
        let own = facts.own.as_mut().unwrap();
        let typed = easy_harvest_core::state::employment::Figure {
            origin: FigureOrigin::Typed,
            vacation: CarriedVacation::Days(9.0),
            overtime_hours: 99.0,
        };
        own.figures.insert(2025, typed);
    })
    .unwrap();
    drop(app);
    let before = own_in(first.path());

    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    arrive(&first, &dir, &[FACTS]);
    let copied = std::fs::read(dir.join(FACTS)).unwrap();
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "12.5", "3").await;
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), step(&app).0), (None, None));

    let own = own_in(&dir);
    assert_eq!(own.first_work_day, Some(d(2026, 1, 1)));
    assert_eq!(own.figures.keys().copied().collect::<Vec<_>>(), [2026]);
    assert_eq!(own.figures[&2026].overtime_hours, 12.5);
    assert_eq!(own.pensum, before.pensum);
    assert_eq!(own.extra_vacation, before.extra_vacation);
    let copy = std::fs::read(dir.join("employment.json.before-setup")).unwrap();
    assert_eq!(copy, copied);
}
