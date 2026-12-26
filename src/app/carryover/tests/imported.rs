//! Figures that an older version calculated: what removes them, and the line about a change that
//! does not count in them.

use super::adjusted::{adjustments, push_adjustment};
use super::typed::{delete, type_in_form};
use super::vacation_tasks::toggle;
use super::*;
use crate::app::ExtraVacationMsg;
use crate::app::pensum::{PensumMsg, Row};

const RECALCULATE: &str =
    "\u{201c}Recalculate All\u{201d} in the settings counts it and calculates all years again.";
const ENTER: &str = "Enter the right figure in the settings, under Carryover.";
const ENTER_DAY: &str =
    "Enter the day they started in the settings, then \u{201c}Recalculate All\u{201d} counts it.";

const KEPT: (f64, f64) = (4.0, 50.0);

/// Everyone since 2021 with one hour too much a year. The figures into 2024 and 2025 were taken
/// over.
async fn with_figures(dir: &Path) -> EasyHarvest {
    let (url, _) = one_hour_more(25);
    let mut app = app(dir, &url, 2021);
    for who in BOTH {
        take_over(&mut app, who, &[(2024, KEPT), (2025, KEPT)]);
    }
    load_years(&mut app).await;
    app
}

fn save_profile(app: &mut EasyHarvest, fill: impl FnOnce(&mut crate::app::SettingsFormState)) {
    app.fill_profile_form();
    fill(&mut app.settings_form);
    drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    assert_eq!(app.settings_form.profile_error, None);
}

fn reduce_since(app: &mut EasyHarvest, who: Person, date: &str) {
    crate::app::pensum::tests::save_change(app, who, "80", date);
}

fn give_in_form(app: &mut EasyHarvest, who: Person, year: i32) {
    crate::app::pensum::tests::save_extra_days(app, who, year, "5");
}

fn act(app: &mut EasyHarvest, msg: PensumMsg) {
    drop(app.update(Message::Pensum(msg)));
}

fn correct_2022(app: &mut EasyHarvest) {
    show_overtime_of(app, 2022);
    type_adjustment(app, Person::Own, ["31.12.2022", "-3", "Paid out"]);
    drop(app.update(Message::Adjustment(Person::Own, AdjustmentMsg::Save)));
}

/// Moves the pensum change of July 2022 to 1 October.
fn move_change(app: &mut EasyHarvest, who: Person) {
    act(app, PensumMsg::EditOpen(who, Row::From(d(2022, 7, 1))));
    act(app, PensumMsg::DateChanged("01.10.2022".into()));
    act(app, PensumMsg::Save);
}

fn delete_extra_days(app: &mut EasyHarvest, who: Person, year: i32) {
    let id = app.extra_vacation(who).unwrap().of_year(year)[0].id;
    drop(app.update(Message::ExtraVacation(ExtraVacationMsg::Delete(who, id))));
}

/// Which years a change reaches: a typed figure stops one of a single year only.
#[derive(Clone, Copy, PartialEq)]
enum Reach {
    OneYear,
    Lasts,
}
use Reach::{Lasts, OneYear};

/// Changes something of 2022, or something that counts for more years.
struct Change {
    what: &'static str,
    /// Made before, and not looked at.
    first: fn(&mut EasyHarvest),
    make: fn(&mut EasyHarvest),
    line: &'static str,
    reach: Reach,
}

const fn change(
    what: &'static str,
    first: fn(&mut EasyHarvest),
    make: fn(&mut EasyHarvest),
    line: &'static str,
    reach: Reach,
) -> Change {
    Change {
        what,
        first,
        make,
        line,
        reach,
    }
}

const IN_2022: &str = "Your change in 2022 is not in the carryover into 2024, which was taken over from an older version.";

const CHANGES: [Change; 15] = [
    change(
        "a booking",
        |_| {},
        |app| app.follow_own_booking(d(2022, 3, 1)),
        IN_2022,
        OneYear,
    ),
    change("a correction", |_| {}, correct_2022, IN_2022, OneYear),
    change(
        "a deleted correction",
        correct_2022,
        |app| {
            let id = adjustments(app, Person::Own).adjustments_for(2022)[0].id;
            let delete = AdjustmentMsg::Delete(id);
            drop(app.update(Message::Adjustment(Person::Own, delete)));
        },
        IN_2022,
        OneYear,
    ),
    change(
        "a pensum",
        |_| {},
        |app| reduce_since(app, Person::Own, "01.07.2022"),
        IN_2022,
        Lasts,
    ),
    change(
        "a deleted pensum",
        |app| reduce_since(app, Person::Own, "01.07.2022"),
        |app| act(app, PensumMsg::Delete(Person::Own, d(2022, 7, 1))),
        IN_2022,
        Lasts,
    ),
    change(
        "a pensum that was moved within the year",
        |app| reduce_since(app, Person::Own, "01.07.2022"),
        |app| move_change(app, Person::Own),
        IN_2022,
        OneYear,
    ),
    change(
        "the pensum of the start",
        |_| {},
        |app| {
            act(app, PensumMsg::EditOpen(Person::Own, Row::Start));
            act(app, PensumMsg::PercentageChanged("60".into()));
            act(app, PensumMsg::Save);
        },
        "Your change in 2021 is not in the carryover into 2024, which was taken over from an older version.",
        Lasts,
    ),
    change(
        "extra days",
        |_| {},
        |app| give_in_form(app, Person::Own, 2022),
        IN_2022,
        OneYear,
    ),
    change(
        "deleted extra days",
        |app| give_in_form(app, Person::Own, 2022),
        |app| delete_extra_days(app, Person::Own, 2022),
        IN_2022,
        OneYear,
    ),
    change(
        "a typed figure",
        |_| {},
        |app| type_in_form(app, 2022, "1", "2"),
        IN_2022,
        OneYear,
    ),
    change(
        "a deleted figure",
        |app| type_in_form(app, 2022, "1", "2"),
        |app| delete(app, Person::Own, 2022),
        IN_2022,
        OneYear,
    ),
    change(
        "a start day",
        |_| {},
        |app| save_profile(app, |form| form.first_work_day_input = "01.03.2022".into()),
        IN_2022,
        OneYear,
    ),
    change(
        "the full-time week",
        |_| {},
        |app| save_profile(app, |form| form.weekly_hours_input = "40".into()),
        "The new full-time week does not count in your carryover and that of Sam that was taken over from an older version.",
        Lasts,
    ),
    change(
        "a vacation task that Sam does not use",
        |_| {},
        |app| toggle(app, 7),
        "Your change of the vacation tasks does not count in your carryover that was taken over from an older version.",
        Lasts,
    ),
    change(
        "a vacation task that Sam uses too",
        |_| {},
        |app| {
            app.team_settings.members[0].holiday_task_ids.clear();
            toggle(app, 7);
        },
        "Your change of the vacation tasks does not count in your carryover and that of Sam that was taken over from an older version.",
        Lasts,
    ),
];

#[tokio::test]
async fn a_change_before_an_imported_figure_is_named() {
    for Change {
        what,
        first,
        make,
        line,
        ..
    } in CHANGES
    {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_figures(dir.path()).await;
        first(&mut app);
        app.notices.clear();
        make(&mut app);
        let expected = format!("{line} {RECALCULATE}");
        assert_eq!(app.notices.text().as_deref(), Some(&*expected), "{what}");
        for year in [2024, 2025] {
            assert_carried(&app, Person::Own, year, KEPT.0, KEPT.1);
        }
        run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
        run(&mut app, Message::Team(TeamMsg::CarryoverReset(9))).await;
        assert_eq!(app.notices.text(), None, "{what}");
        assert_ne!(into(&app, Person::Own, 2025), KEPT, "{what}");
    }
}

/// The figure into 2023 is typed: a change of 2022 ends there, but one that lasts reaches the year
/// that the figure into 2024 was made from.
#[tokio::test]
async fn behind_a_typed_figure_only_a_change_that_lasts_is_named() {
    for change in CHANGES {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_figures(dir.path()).await;
        for who in BOTH {
            let mut known = app.facts_of(who).unwrap().clone();
            let mut figure = known.figures[&2024];
            figure.origin = FigureOrigin::Typed;
            known.figures.insert(2023, figure);
            assert!(app.store_known(who, &known));
        }
        (change.first)(&mut app);
        app.notices.clear();
        (change.make)(&mut app);
        let line = format!("{} {RECALCULATE}", change.line);
        let expected = (change.reach == Lasts).then_some(line);
        assert_eq!(app.notices.text(), expected, "{}", change.what);
    }
}

#[tokio::test]
async fn without_a_figure_that_was_taken_over_no_change_is_named() {
    for change in CHANGES {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_figures(dir.path()).await;
        for who in BOTH {
            take_over(&mut app, who, &[]);
        }
        (change.first)(&mut app);
        (change.make)(&mut app);
        assert_eq!(app.notices.text(), None, "{}", change.what);
    }
}

/// The percentage of the first year and all later ones stays the same.
#[tokio::test]
async fn a_pensum_that_ends_before_the_start_day_is_not_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_figures(dir.path()).await;
    let mut known = app.facts_of(Person::Own).unwrap().clone();
    let now = known.pensum.at(d(2021, 1, 1));
    for (date, percentage) in [(d(2020, 3, 1), pct(30.0)), (d(2020, 9, 1), now)] {
        known
            .pensum
            .changes
            .insert(date, PensumChange { percentage });
    }
    assert!(app.store_known(Person::Own, &known));
    act(&mut app, PensumMsg::Delete(Person::Own, d(2020, 3, 1)));
    let left = app.facts_of(Person::Own).unwrap().pensum.changes.len();
    assert_eq!((left, app.notices.text()), (1, None));
}

/// Whoever has calculated all years anew has nothing to do any more.
#[tokio::test]
async fn the_line_about_the_full_time_week_names_only_those_who_are_left() {
    let own = Message::Settings(SettingsMsg::CarryoverReset);
    let of_sam = Message::Team(TeamMsg::CarryoverReset(9));
    for (first, left) in [(own, "the carryover of Sam"), (of_sam, "your carryover")] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_figures(dir.path()).await;
        save_profile(&mut app, |form| form.weekly_hours_input = "40".into());
        run(&mut app, first).await;
        let line = format!(
            "The new full-time week does not count in {left} that was taken over from an older version. {RECALCULATE}"
        );
        assert_eq!(app.notices.text(), Some(line));
    }
}

/// Then nothing is calculated, and the button would change nothing.
#[tokio::test]
async fn without_a_start_day_the_line_asks_for_the_right_figure() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_figures(dir.path()).await;
    app.own_mut().first_work_day = None;
    app.member_facts(0).first_work_day = None;
    assert!(app.save_settings_or_warn() && app.save_team_or_warn());
    app.follow_own_booking(d(2023, 3, 1));
    let own = format!(
        "Your change in 2023 is not in the carryover into 2024, which was taken over from an older version. {ENTER}"
    );
    assert_eq!(app.notices.text().as_deref(), Some(&*own));
    app.notices.clear();
    save_profile(&mut app, |form| form.weekly_hours_input = "40".into());
    let both = format!(
        "The new full-time week does not count in your carryover and that of Sam that was taken over from an older version. {ENTER} {ENTER_DAY}"
    );
    assert_eq!(app.notices.text().as_deref(), Some(&*both));
    for reset in [
        Message::Settings(SettingsMsg::CarryoverReset),
        Message::Team(TeamMsg::CarryoverReset(9)),
    ] {
        run(&mut app, reset).await;
    }
    assert_eq!(app.notices.text().as_deref(), Some(&*both), "still true");
    for who in BOTH {
        for year in [2024, 2025] {
            assert_carried(&app, who, year, KEPT.0, KEPT.1);
        }
    }
}

type NamedChange = (&'static str, fn(&mut EasyHarvest));

#[tokio::test]
async fn a_change_of_a_member_is_named_with_their_name() {
    let of_sam =
        "Your change for Sam in 2022 is not in the carryover into 2024, which was taken over";
    let changes: [NamedChange; 4] = [
        ("a pensum", |app| reduce_since(app, SAM, "01.07.2022")),
        ("extra days", |app| give_in_form(app, SAM, 2022)),
        ("a start day", |app| {
            app.team
                .first_work_day_inputs
                .insert(9, "01.03.2022".into());
            drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(9))));
        }),
        ("a correction", |app| {
            let dir = app.settings.data_dir.clone();
            push_adjustment(app, &dir, SAM, 2022);
            app.team_settings.save(&dir).unwrap();
            let id = adjustments(app, SAM).adjustments_for(2022)[0].id;
            drop(app.update(Message::Adjustment(SAM, AdjustmentMsg::Delete(id))));
        }),
    ];
    for (what, make) in changes {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_figures(dir.path()).await;
        make(&mut app);
        let said = app.notices.text().unwrap_or_default();
        assert!(said.starts_with(of_sam), "{what}: {said}");
        assert!(said.ends_with(RECALCULATE), "{what}: {said}");
        assert_eq!(said.lines().count(), 1, "{what}: {said}");
        assert_carried(&app, SAM, 2024, KEPT.0, KEPT.1);
    }
}

/// A change before the start day counts nowhere, so nothing misses it.
#[tokio::test]
async fn a_booking_and_a_correction_before_the_start_day_are_not_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_figures(dir.path()).await;
    app.follow_own_booking(d(2020, 3, 1));
    app.note_not_counted_from_start(SAM, 2020);
    assert_eq!(app.notices.text(), None);
}

/// Typed values stay. What the first year begins with has no year before it to calculate it from.
#[tokio::test]
async fn recalculating_all_replaces_every_one_but_that_of_the_first_year() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = one_hour_more(25);
    let mut app = app(dir.path(), &url, 2022);
    for (who, reset) in [
        (Person::Own, Message::Settings(SettingsMsg::CarryoverReset)),
        (SAM, Message::Team(TeamMsg::CarryoverReset(9))),
    ] {
        take_over(
            &mut app,
            who,
            &[2022, 2023, 2025].map(|year| (year, (9.0, 9.0))),
        );
        let mut known = app.facts_of(who).unwrap().clone();
        let typed = Figure {
            origin: FigureOrigin::Typed,
            vacation: CarriedVacation::Days(2.0),
            overtime_hours: 4.0,
        };
        known.figures.insert(2024, typed);
        assert!(app.store_known(who, &known));
        run(&mut app, reset).await;
        assert_carried_into_all(&app, who, [(9.0, 9.0), (9.0, 10.0), (2.0, 4.0), (2.0, 5.0)]);
        let kept = app.facts_of(who).unwrap().figures[&2024];
        assert_eq!(kept.origin, FigureOrigin::Typed);
    }
}

#[tokio::test]
async fn its_delete_button_removes_one_and_names_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_figures(dir.path()).await;
    for who in BOTH {
        delete(&mut app, who, 2024);
        assert_carried_into_all(&app, who, [(0.0, 1.0), (0.0, 2.0), (0.0, 3.0), KEPT]);
        let said = app.notices.text().unwrap_or_default();
        assert!(said.contains("into 2025"), "{said}");
        delete(&mut app, who, 2025);
        assert_carried(&app, who, 2025, 0.0, 4.0);
        assert_eq!(app.notices.text(), None);
    }
}

/// Nothing is carried into a year that begins with a day after 1 January.
#[tokio::test]
async fn a_start_day_after_1_january_removes_the_one_into_its_year() {
    for (day, into_2024) in [("01.03.2024", (0.0, 0.0)), ("01.01.2024", KEPT)] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = with_figures(dir.path()).await;
        app.own_mut().first_work_day = None;
        app.member_facts(0).first_work_day = None;
        assert!(app.save_settings_or_warn() && app.save_team_or_warn());
        save_profile(&mut app, |form| form.first_work_day_input = day.into());
        app.team.first_work_day_inputs.insert(9, day.into());
        drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(9))));
        for who in BOTH {
            assert_carried(&app, who, 2024, into_2024.0, into_2024.1);
            assert_carried(&app, who, 2025, KEPT.0, KEPT.1);
            // One that is carried into a 1 January entered for the first time counts as entered.
            let known = app.facts_of(who).unwrap().clone();
            let origin = known.figures.get(&2024).map(|figure| figure.origin);
            let is_kept = into_2024 == KEPT;
            assert_eq!(origin, is_kept.then_some(FigureOrigin::Typed), "{who:?}");
        }
    }
}

/// Only another figure: the same one typed again changes nothing, so nothing misses it.
#[tokio::test]
async fn the_same_figure_typed_again_is_no_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_figures(dir.path()).await;
    type_in_form(&mut app, 2022, "3", "9");
    assert!(app.notices.text().is_some());
    app.notices.clear();
    type_in_form(&mut app, 2022, "3", "9");
    assert_eq!(app.notices.text(), None);
    type_in_form(&mut app, 2022, "-2", "9");
    assert!(app.notices.text().is_some());
}

/// This computer has not looked at the folder since the other one entered it.
#[tokio::test]
async fn recalculating_all_leaves_a_figure_that_was_typed_elsewhere_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = one_hour_more(25);
    let [mut here, mut there] = super::two_computers::two_computers(dir.path(), &url).await;
    take_over(&mut here, Person::Own, &[(2024, KEPT), (2025, KEPT)]);
    look(&mut there).await;
    type_in_form(&mut there, 2024, "2", "77");
    here.on_carryover_reset(Person::Own);
    for app in [&mut here, &mut there] {
        look(app).await;
        assert_carried(app, Person::Own, 2024, 2.0, 77.0);
        assert_carried(app, Person::Own, 2025, 2.0, 78.0);
    }
}

/// It counts in its own year only, so no later figure misses it.
#[tokio::test]
async fn deleting_one_before_the_start_day_names_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_figures(dir.path()).await;
    for who in BOTH {
        take_over(&mut app, who, &[(2020, KEPT), (2022, KEPT), (2024, KEPT)]);
        delete(&mut app, who, 2020);
        assert!(!app.facts_of(who).unwrap().figures.contains_key(&2020));
        assert_eq!(app.notices.text(), None, "{who:?}");
        delete(&mut app, who, 2022);
        assert!(app.notices.text().is_some(), "{who:?}");
        app.notices.clear();
    }
}

/// The user and two members, all with what v1.13.0 had: the figures of [`super::late_files`], and
/// for Wheatley a zero that it wrote after a failed request.
#[tokio::test]
async fn everybody_is_taken_over_at_the_first_start_without_a_question() {
    let url = super::late_files::harvest();
    let dir = super::late_files::old_folder(&url);
    edit_file(dir.path(), "team_settings.json", |team| {
        let mut wheatley = team["members"][0].clone();
        wheatley["harvest_user_id"] = 7.into();
        wheatley["display_name"] = "Wheatley".into();
        wheatley["carryover"]["2024"] = serde_json::json!({
            "holiday_hours": 0.0, "overtime_hours": 0.0, "is_user_defined": false
        });
        team["members"].as_array_mut().unwrap().push(wheatley);
    });
    let app = super::late_files::started(dir.path(), &url, d(2025, 1, 15)).await;
    assert_eq!((app.setup.step, app.notices.text()), (None, None));
    let wheatley = Person::Member(7);
    for who in [Person::Own, SAM, wheatley] {
        for year in [2022, 2023, 2024, 2025] {
            if (who, year) != (wheatley, 2024) {
                assert_carried(&app, who, year, 3.0, f64::from(year - 2000));
            }
        }
        // v1.13.0: the vacation days of a year and what is carried into this one.
        let days = app.year_inputs(who, 2025).unwrap().entitlement;
        assert!((days - 28.0).abs() < 1e-9, "{who:?}: {days}");
    }
    // 25 days with 20 taken, and an hour too much.
    assert_carried(&app, wheatley, 2024, 8.0, 24.0);
}
