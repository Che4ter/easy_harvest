//! A start day that is not known any more. Without it a year is calculated from 1 January, which for
//! someone who began in July would be half a year without work.

use super::any_order::edit_file;
use super::late_files::started;
use super::two_computers::{adjust, carried, reduce, two_computers};
use super::typed_days::save_in_form;
use super::*;

const JULY: (i32, u32, u32) = (2021, 7, 1);

/// Everyone began in July 2021, works one hour too much a year and takes no vacation.
fn harvest() -> String {
    let full_time = Pensum::constant(pct(100.0));
    let years = (2021..=2025).map(|year| {
        let mut list = worked(&full_time, year, 0.0, 0);
        if year == JULY.0 {
            let is_before =
                |entry: &String| (1..JULY.1).any(|m| entry.contains(&format!("2021-{m:02}-")));
            list.retain(|entry| !is_before(entry));
        }
        list.push(entry_json(1, &format!("{year}-12-20"), 1.0, 1, false));
        (year, entry_list(&list))
    });
    let answers: BTreeMap<_, _> = years.collect();
    stub(move |request, _| answers[&asked(request).1].clone()).0
}

/// v1.13.0 had read the files before the start day was entered here, and saves them.
pub(super) fn lose_the_start_day(dir: &Path) {
    edit_file(dir, "settings.json", |settings| {
        settings["first_work_day"] = serde_json::Value::Null;
    });
    edit_file(dir, "team_settings.json", |team| {
        team["members"][0]["first_work_day"] = serde_json::Value::Null;
    });
}

/// Everyone since July 2021 with all years calculated and saved.
async fn since_july(dir: &Path, url: &str) -> EasyHarvest {
    let mut app = app(dir, url, JULY.0);
    let first = Some(d(JULY.0, JULY.1, JULY.2));
    app.settings.first_work_day = first;
    app.team_settings.members[0].first_work_day = first;
    for who in BOTH {
        calculate(&mut app, who).await;
    }
    assert!(app.save_team_or_warn() && app.save_settings_or_warn());
    for who in BOTH {
        assert_figures(&app, who, SINCE_JULY);
    }
    app
}

/// 25 days a year, and in the first one 184 of 365 of them.
const SINCE_JULY: [(f64, f64); 4] = [
    (12.60274, 1.0),
    (37.60274, 2.0),
    (62.60274, 3.0),
    (87.60274, 4.0),
];

#[track_caller]
fn assert_figures(app: &EasyHarvest, who: Person, expected: [(f64, f64); 4]) {
    let found = carried(app, who);
    let is_near = |a: f64, b: f64| (a - b).abs() < 1e-4;
    let mut pairs = found.iter().zip(&expected);
    let is_right = pairs.all(|(a, b)| is_near(a.0, b.0) && is_near(a.1, b.1));
    assert!(is_right, "{who:?}: {found:?} instead of {expected:?}");
    assert_eq!(app.carryover_note(who), None, "{who:?}");
}

async fn look(app: &mut EasyHarvest) {
    let look = app.follow_other_computers_on_page();
    finish(app, look).await;
}

#[tokio::test]
async fn the_figures_of_a_member_stay_when_the_lead_empties_the_start_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path(), &harvest()).await;
    app.team.first_work_day_inputs.insert(9, String::new());
    run(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9))).await;
    assert_eq!(app.team_settings.members[0].first_work_day, None);
    assert_figures(&app, SAM, SINCE_JULY);
    look(&mut app).await;
    assert_figures(&app, SAM, SINCE_JULY);
}

#[tokio::test]
async fn the_figures_stay_when_an_older_version_writes_files_without_the_start_day() {
    let dir = tempfile::tempdir().unwrap();
    let url = harvest();
    let mut app = since_july(dir.path(), &url).await;
    lose_the_start_day(dir.path());
    look(&mut app).await;
    let app_after_start = started(dir.path(), &url, d(2025, 1, 16)).await;
    for app in [app, app_after_start] {
        for who in BOTH {
            assert_eq!(app.first_work_day(who), None);
            assert_figures(&app, who, SINCE_JULY);
        }
    }
}

/// The entry says what Chell brought along on the day she began.
#[tokio::test]
async fn the_figures_stay_when_the_entry_typed_for_the_start_year_is_lost_with_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let url = harvest();
    let mut app = since_july(dir.path(), &url).await;
    let job = save_in_form(&mut app, 2021, 2.0);
    finish(&mut app, job).await;
    let more = SINCE_JULY.map(|(days, hours)| (days + 2.0, hours + 9.0));
    assert_figures(&app, Person::Own, more);
    lose_the_start_day(dir.path());
    edit_file(dir.path(), "settings.json", |settings| {
        settings["carryover"] = serde_json::json!({});
    });
    look(&mut app).await;
    let after_start = started(dir.path(), &url, d(2025, 1, 16)).await;
    for app in [app, after_start] {
        assert_figures(&app, Person::Own, more);
    }
}

/// Last year is calculated at every start.
#[tokio::test]
async fn the_figure_of_someone_who_began_last_year_stays() {
    let dir = tempfile::tempdir().unwrap();
    let url = harvest();
    let mut app = since_july(dir.path(), &url).await;
    let first = Some(d(2024, 7, 1));
    app.settings.first_work_day = first;
    app.save_settings().unwrap();
    let job = app.set_member_first_work_day(9, first);
    finish(&mut app, job).await;
    calculate(&mut app, Person::Own).await;
    let before = BOTH.map(|who| carried(&app, who)[3]);
    lose_the_start_day(dir.path());
    look(&mut app).await;
    let after_start = started(dir.path(), &url, d(2025, 1, 16)).await;
    for app in [app, after_start] {
        assert_eq!(BOTH.map(|who| carried(&app, who)[3]), before);
    }
}

/// What changed in the first year waits for the start day; the years after it are calculated.
#[tokio::test]
async fn changes_without_the_start_day_leave_its_year_until_it_is_back() {
    type Change = fn(&mut EasyHarvest, &Path, Person);
    let changes: [(Change, f64); 3] = [
        (|app, dir, who| adjust(app, dir, who, 2021), 200.0),
        (
            |app, _, who| change(app, who, |person| reduce(person, 2021)),
            0.0,
        ),
        (|app, _, who| drop(app.on_carryover_reset(who)), 0.0),
    ];
    let url = harvest();
    for who in BOTH {
        for (n, (change, added)) in changes.into_iter().enumerate() {
            let dir = tempfile::tempdir().unwrap();
            let mut app = since_july(dir.path(), &url).await;
            lose_the_start_day(dir.path());
            look(&mut app).await;
            change(&mut app, dir.path(), who);
            calculate(&mut app, who).await;
            assert_eq!(carried(&app, who)[0].1.round(), 1.0, "{who:?} {n}");

            let first = Some(d(JULY.0, JULY.1, JULY.2));
            app.settings.first_work_day = first;
            app.save_settings().unwrap();
            let job = app.set_member_first_work_day(9, first);
            finish(&mut app, job).await;
            calculate(&mut app, who).await;
            let end = carried(&app, who);
            let job = app.on_carryover_reset(who);
            finish(&mut app, job).await;
            assert_figures(&app, who, end);
            // At 80 % the hours of 2021 are more than expected.
            let hours = end[0].1 - added;
            assert!(
                if n == 1 {
                    hours > 100.0
                } else {
                    is_same(hours, 1.0)
                },
                "{who:?} {n}: {hours}"
            );
        }
    }
}

/// From 1 January is what such a year is calculated from anyway.
#[tokio::test]
async fn a_year_that_began_on_1_january_is_calculated_without_the_start_day_too() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut app, _] = two_computers(dir.path(), &super::two_computers::harvest()).await;
        app.save_settings().unwrap();
        lose_the_start_day(dir.path());
        look(&mut app).await;
        adjust(&mut app, dir.path(), who, 2021);
        calculate(&mut app, who).await;
        assert_figures(
            &app,
            who,
            [1.0, 2.0, 3.0, 4.0].map(|hours| (0.0, hours + 200.0)),
        );
    }
}
