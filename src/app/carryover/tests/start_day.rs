//! The first work day: what the year of it gives, and what stays when an older version writes the
//! files without it.

use super::late_files::{figures, old_folder, started};
use super::two_computers::reduce;
use super::typed::type_in_form;
use super::*;
use crate::app::drawn::{shown, texts_of};

pub(super) const JULY: &str = "2021-07-01";

/// Everyone began in July 2021, works one hour too much a year and takes no vacation.
pub(super) fn harvest() -> String {
    let full_time = Pensum::constant(pct(100.0));
    let of_year = move |year: i32| {
        let mut list = worked(&full_time, year, 0.0, 0);
        if year == 2021 {
            let is_before =
                |entry: &String| (1..7).any(|m| entry.contains(&format!("2021-{m:02}-")));
            list.retain(|entry| !is_before(entry));
        }
        let extra_day = if year == 2025 { "01-10" } else { "12-20" };
        list.push(booked_json(&format!("{year}-{extra_day}"), 1.0, 1));
        list
    };
    stub(move |request, _| by_year(request, &of_year)).0
}

/// v1.13.0 saves the files with `day` as the start day of everyone and without the mark.
pub(super) fn write_start_day(dir: &Path, day: Option<&str>) {
    edit_file(dir, "settings.json", |settings| {
        settings["first_work_day"] = day.into();
        settings["employment_since"].take();
    });
    edit_file(dir, "team_settings.json", |team| {
        team["members"][0]["first_work_day"] = day.into();
        team["employment_since"].take();
    });
}

/// 25 days a year, and in the first one 184 of 365 of them.
pub(super) const SINCE_JULY: [(f64, f64); 4] = [
    (12.60274, 1.0),
    (37.60274, 2.0),
    (62.60274, 3.0),
    (87.60274, 4.0),
];

#[track_caller]
pub(super) fn assert_figures(app: &EasyHarvest, who: Person, expected: [(f64, f64); 4]) {
    let found = carried(app, who);
    let is_near = |a: f64, b: f64| (a - b).abs() < 1e-4;
    let mut pairs = found.iter().zip(&expected);
    let is_right = pairs.all(|(a, b)| is_near(a.0, b.0) && is_near(a.1, b.1));
    assert!(is_right, "{who:?}: {found:?} instead of {expected:?}");
}

/// Everyone since July 2021, saved.
pub(super) async fn since_july(dir: &Path) -> EasyHarvest {
    let mut app = app(dir, &harvest(), 2021);
    app.own_mut().first_work_day = Date::parse_iso(JULY);
    app.member_facts(0).first_work_day = Date::parse_iso(JULY);
    app.write_facts();
    assert!(app.save_team_or_warn() && app.save_settings_or_warn());
    load_years(&mut app).await;
    app
}

#[tokio::test]
async fn the_first_year_begins_on_that_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path()).await;
    for who in BOTH {
        assert_figures(&app, who, SINCE_JULY);
    }
    // What Chell brought along on the day she began.
    type_in_form(&mut app, 2021, "2", "9");
    let more = SINCE_JULY.map(|(days, hours)| (days + 2.0, hours + 9.0));
    assert_figures(&app, Person::Own, more);
}

/// The lead can enter another one.
#[tokio::test]
async fn that_of_a_member_cannot_be_emptied() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path()).await;
    app.page = Page::Settings;
    app.team.first_work_day_inputs.insert(9, String::new());
    run(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9))).await;
    assert_eq!(app.first_work_day(SAM), Date::parse_iso(JULY));
    assert_figures(&app, SAM, SINCE_JULY);
    let texts = shown(&app).await;
    let error = "The day was not saved: Enter the day like 01.07.2026.";
    assert!(texts.iter().any(|text| text == error), "{texts:?}");
}

/// What v1.13.0 had calculated or its user had corrected stays, and so does the start day, which only
/// the old fields lose.
#[tokio::test]
async fn figures_taken_over_stay_when_an_older_version_drops_it() {
    let url = super::late_files::harvest();
    for start in ["2021-01-01", JULY, "2022-07-01"] {
        let dir = old_folder(&url);
        write_start_day(dir.path(), Some(start));
        let mut app = started(dir.path(), &url, d(2025, 1, 2)).await;
        let before = figures(&app);
        for day in [None, Some(start)] {
            write_start_day(dir.path(), day);
            look(&mut app).await;
            for who in BOTH {
                assert_eq!(app.first_work_day(who), Date::parse_iso(start));
            }
            assert_eq!(figures(&app), before, "{start}, now {day:?}");
            app = started(dir.path(), &url, d(2025, 1, 3)).await;
            look(&mut app).await;
            assert_eq!(figures(&app), before, "{start}, {day:?}, after a restart");
        }
    }
}

/// The card of the member on the settings page: which carryover it says it cannot calculate.
async fn waiting_on_the_card(app: &mut EasyHarvest) -> Vec<String> {
    app.page = Page::Settings;
    let texts = shown(app).await;
    let waits = |text: &String| text.contains("cannot be calculated");
    texts.into_iter().filter(waits).collect()
}

#[tokio::test]
async fn the_card_says_that_a_year_after_a_figure_waits_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path()).await;
    let into_all = [2022, 2023, 2024, 2025].map(|year| (year, (1.0, 2.0)));
    take_over(&mut app, SAM, &into_all);
    change(&mut app, SAM, |sam| sam.first_work_day = None);
    let nothing: [&str; 0] = [];
    assert_eq!(waiting_on_the_card(&mut app).await, nothing);

    app.on_carryover_delete(SAM, 2023);
    assert_eq!(
        waiting_on_the_card(&mut app).await,
        ["No start day: the carryover into 2023 cannot be calculated. Enter the day they started."]
    );
    assert!(app.set_member_first_work_day(9, d(2021, 7, 1)));
    assert_eq!(waiting_on_the_card(&mut app).await, nothing, "it is back");
}

// ── A typed figure ───────────────────────────────────────────────────────────

/// v1.13.0 had read the settings before the start day and the typed figure were entered here, and
/// saves them.
async fn lose_both(app: &mut EasyHarvest, dir: &Path) {
    write_start_day(dir, None);
    edit_file(dir, "settings.json", |settings| {
        settings["carryover"] = serde_json::json!({});
    });
    look(app).await;
    assert_eq!(app.first_work_day(SAM), Date::parse_iso(JULY));
}

/// The user typed 2 days and 77 hours into 2024, and an older version knows neither them nor the
/// start day.
async fn typed_and_lost(dir: &Path) -> EasyHarvest {
    let mut app = since_july(dir).await;
    type_in_form(&mut app, 2024, "2", "77");
    lose_both(&mut app, dir).await;
    assert_eq!(app.first_work_day(Person::Own), Date::parse_iso(JULY));
    assert_carried(&app, Person::Own, 2024, 2.0, 77.0);
    app
}

fn enter_own(app: &mut EasyHarvest, day: &str) {
    app.fill_profile_form();
    app.settings_form.first_work_day_input = day.into();
    drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    assert_eq!(app.settings_form.profile_error, None);
}

/// Whatever changes meanwhile, and whichever day is entered then, the figure stays until its delete
/// button is pressed.
#[tokio::test]
async fn a_typed_figure_stays_whatever_changes_while_the_start_day_is_lost() {
    type Change = (&'static str, fn(&mut EasyHarvest));
    let changes: [Change; 5] = [
        ("nothing", |_| {}),
        ("a booking", |app| app.follow_own_booking(d(2023, 3, 1))),
        ("an adjustment", |app| {
            app.note_not_counted_from_start(Person::Own, 2023);
        }),
        ("a pensum", |app| {
            change(app, Person::Own, |own| reduce(own, 2023));
        }),
        ("all again", |app| app.on_carryover_reset(Person::Own)),
    ];
    for (what, make) in changes {
        for day in ["01.07.2021", "01.07.2023", "01.01.2024"] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = typed_and_lost(dir.path()).await;
            make(&mut app);
            assert_carried(&app, Person::Own, 2024, 2.0, 77.0);
            enter_own(&mut app, day);
            load_years(&mut app).await;
            assert_carried(&app, Person::Own, 2024, 2.0, 77.0);
            app.on_carryover_reset(Person::Own);
            assert_carried(&app, Person::Own, 2024, 2.0, 77.0);

            // Deleted it is gone for good: the next loss does not bring it back.
            app.on_carryover_delete(Person::Own, 2024);
            for _ in 0..2 {
                let (_, hours) = into(&app, Person::Own, 2024);
                assert!(!is_same(hours, 77.0), "{what}, {day}");
                lose_both(&mut app, dir.path()).await;
            }
        }
    }
}

/// Why "Recalculate All" leaves the row as it is.
#[tokio::test]
async fn the_row_of_a_typed_figure_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = typed_and_lost(dir.path()).await;
    app.page = Page::Settings;
    let count = async |app: &EasyHarvest| {
        let texts = texts_of(app, 480.0).await;
        let typed = texts.iter().filter(|(text, _)| text == "entered by you");
        typed.count()
    };
    assert_eq!(count(&app).await, 1);
    enter_own(&mut app, "01.07.2021");
    assert_eq!(count(&app).await, 1);
    app.on_carryover_delete(Person::Own, 2024);
    assert_eq!(count(&app).await, 0);
}
