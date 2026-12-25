//! A start day that is not known any more. Without it a year is calculated from 1 January, which for
//! someone who began in July would be half a year without work.

use super::any_order::edit_file;
use super::late_files::{figures, look, old_folder, started};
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
    write_start_day(dir, None);
}

/// Another program writes `day` as the start day of everyone.
fn write_start_day(dir: &Path, day: Option<&str>) {
    edit_file(dir, "settings.json", |settings| {
        settings["first_work_day"] = day.into();
    });
    edit_file(dir, "team_settings.json", |team| {
        team["members"][0]["first_work_day"] = day.into();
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

/// The card of the member on the settings page: which carryover it says it cannot calculate.
async fn waiting_on_the_card(app: &mut EasyHarvest) -> Vec<String> {
    app.page = Page::Settings;
    app.settings.team_lead_mode = true;
    let texts = crate::app::drawn::shown(app).await;
    let waits = |text: &String| text.contains("cannot be calculated");
    texts.into_iter().filter(waits).collect()
}

fn waits_into(year: i32) -> Vec<String> {
    vec![format!(
        "No start day: the carryover into {year} cannot be calculated. Enter the day they started."
    )]
}

#[tokio::test]
async fn the_card_says_that_a_year_waits_for_the_lost_start_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path(), &harvest()).await;
    lose_the_start_day(dir.path());
    look(&mut app).await;
    assert_eq!(
        waiting_on_the_card(&mut app).await,
        [""; 0],
        "nothing waits"
    );

    adjust(&mut app, dir.path(), SAM, 2021);
    calculate(&mut app, SAM).await;
    assert_eq!(waiting_on_the_card(&mut app).await, waits_into(2022));

    let first = Some(d(JULY.0, JULY.1, JULY.2));
    let job = app.set_member_first_work_day(9, first);
    finish(&mut app, job).await;
    assert_eq!(waiting_on_the_card(&mut app).await, [""; 0], "it is back");
}

/// Without a start day nothing says that a removed year may be calculated.
#[tokio::test]
async fn the_card_says_that_a_deleted_year_waits_for_a_start_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = since_july(dir.path(), &harvest()).await;
    lose_the_start_day(dir.path());
    look(&mut app).await;
    let job = app.on_carryover_delete(SAM, 2023);
    finish(&mut app, job).await;
    assert_eq!(waiting_on_the_card(&mut app).await, waits_into(2023));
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

/// Another start day is entered, and lost again before a job has calculated with it.
#[tokio::test]
async fn a_start_day_that_no_job_has_used_is_not_forgotten() {
    let url = harvest();
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let mut app = since_july(dir.path(), &url).await;
        let first = Some(d(2022, 3, 1));
        app.settings.first_work_day = first;
        app.team_settings.members[0].first_work_day = first;
        assert!(app.save_team_or_warn() && app.save_settings_or_warn());
        drop(app.start_carryover_job(who));
        lose_the_start_day(dir.path());
        calculate(&mut app, who).await;
        assert_figures(
            &app,
            who,
            [(0.0, 0.0), SINCE_JULY[1], SINCE_JULY[2], SINCE_JULY[3]],
        );

        app.settings.first_work_day = first;
        app.team_settings.members[0].first_work_day = first;
        assert!(app.save_team_or_warn() && app.save_settings_or_warn());
        calculate(&mut app, who).await;
        let days = 25.0 * 306.0 / 365.0;
        let since_march =
            [0.0, 1.0, 2.0].map(|years| (days + years * 25.0, carried(&app, who)[1].1 + years));
        assert!(carried(&app, who)[1].1 > -1.0, "{who:?}");
        assert_figures(
            &app,
            who,
            [(0.0, 0.0), since_march[0], since_march[1], since_march[2]],
        );
    }
}

/// The other computer never saw the start day, and its job ends after the one that used it.
#[tokio::test]
async fn nothing_is_carried_into_a_lost_start_year() {
    let url = super::two_computers::harvest();
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &url).await;
        assert!(here.save_settings_or_warn());
        let first = Some(d(2022, 3, 1));
        here.settings.first_work_day = first;
        here.team_settings.members[0].first_work_day = first;
        assert!(here.save_team_or_warn() && here.save_settings_or_warn());
        let job = here.start_carryover_job(who);
        let answers = messages(job).await;
        lose_the_start_day(dir.path());
        calculate(&mut there, who).await;
        for answer in answers {
            run(&mut here, answer).await;
        }
        for app in [&mut here, &mut there] {
            look(app).await;
            let [into_2022, into_2023, ..] = carried(app, who);
            assert_eq!(into_2022, (0.0, 0.0), "{who:?}");
            assert!(
                (into_2023.0 - (25.0 * 306.0 / 365.0 - 25.0)).abs() < 1e-4,
                "{who:?}: {into_2023:?}"
            );
        }
    }
}

/// The job of the other computer began without the start day, and ends when the day was entered, used
/// and lost again.
#[tokio::test]
async fn an_answer_from_1_january_replaces_nothing_of_the_start_year() {
    let url = super::two_computers::harvest();
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &url).await;
        assert!(here.save_settings_or_warn());
        lose_the_start_day(dir.path());
        look(&mut there).await;
        change(&mut there, who, |person| stale_from(person, Some(2020)));
        let answers = messages(there.start_carryover_job(who)).await;

        let first = Some(d(2022, 3, 1));
        here.settings.first_work_day = first;
        here.team_settings.members[0].first_work_day = first;
        assert!(here.save_team_or_warn() && here.save_settings_or_warn());
        calculate(&mut here, who).await;
        let since_march = carried(&here, who);
        lose_the_start_day(dir.path());
        for answer in answers {
            run(&mut there, answer).await;
        }
        for app in [&mut there, &mut here] {
            look(app).await;
            assert_figures(app, who, since_march);
        }
    }
}

/// The result below a typed carryover is never calculated again, so it still has an earlier start day.
/// One of a later year tells nothing of the first work year.
#[tokio::test]
async fn an_older_note_of_another_start_day_removes_nothing() {
    let url = super::two_computers::harvest();
    for (into, is_typed) in [(2023, true), (2025, true), (2025, false)] {
        let dir = tempfile::tempdir().unwrap();
        let [mut app, _] = two_computers(dir.path(), &url).await;
        if is_typed {
            let job = save_in_form(&mut app, into, 2.0);
            finish(&mut app, job).await;
        }
        lose_the_start_day(dir.path());
        let job = app.on_carryover_reset(Person::Own);
        finish(&mut app, job).await;
        change(&mut app, Person::Own, |own| {
            let older = own.carryover.get_mut(&into).unwrap();
            let note = older.calculated_with.as_mut().unwrap();
            note.computed_for.as_mut().unwrap().first_work_day = Some(d(2022, 3, 1));
        });
        look(&mut app).await;
        let [into_2022, ..] = carried(&app, Person::Own);
        assert!(is_same(into_2022.1, 1.0), "{into}: {into_2022:?}");
    }
}

/// Two start days are noted: which one was the last nobody can tell, so both figures stay. So does
/// one that was taken over, which no calculation would bring back.
#[tokio::test]
async fn other_figures_before_a_lost_start_day_stay() {
    let url = super::two_computers::harvest();
    for taken_over in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let [mut app, _] = two_computers(dir.path(), &url).await;
        change(&mut app, Person::Own, |own| {
            let first_work_day = |own: &mut PersonPensum, into, day| {
                let result = own.carryover.get_mut(&into).unwrap();
                let note = result.calculated_with.as_mut().unwrap();
                note.computed_for.as_mut().unwrap().first_work_day = day;
            };
            first_work_day(own, 2023, Some(d(2022, 3, 1)));
            if taken_over {
                first_work_day(own, 2022, None);
                own.carryover.get_mut(&2022).unwrap().adopted = true;
            }
        });
        lose_the_start_day(dir.path());
        look(&mut app).await;
        let [into_2022, into_2023, ..] = carried(&app, Person::Own);
        assert!(is_same(into_2022.1, 1.0), "{taken_over}: {into_2022:?}");
        assert!(is_same(into_2023.1, 2.0), "{taken_over}: {into_2023:?}");
    }
}

/// What v1.13.0 had calculated or its user had corrected stays without the start day, and also when
/// the same one is entered again.
#[tokio::test]
async fn figures_taken_over_stay_when_the_start_day_is_lost_and_comes_back() {
    let url = super::late_files::harvest();
    for (start, typed) in [
        ("2021-01-01", "1.1.2021"),
        ("2021-07-01", "1.7.2021"),
        ("2022-07-01", "1.7.2022"),
    ] {
        for is_lead in [true, false] {
            let dir = old_folder(&url);
            write_start_day(dir.path(), Some(start));
            let mut app = started(dir.path(), &url, d(2025, 1, 2)).await;
            let before = figures(&app);
            for (day, text) in [(None, ""), (Some(start), typed)] {
                if is_lead {
                    app.team.first_work_day_inputs.insert(9, text.to_owned());
                    run(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9))).await;
                } else {
                    write_start_day(dir.path(), day);
                    look(&mut app).await;
                }
                assert_eq!(
                    app.team_settings.members[0].first_work_day.is_some(),
                    day.is_some()
                );
                let what = format!("{start}, lead: {is_lead}, now {day:?}");
                assert_eq!(figures(&app), before, "{what}");
                app = started(dir.path(), &url, d(2025, 1, 3)).await;
                look(&mut app).await;
                assert_eq!(figures(&app), before, "{what}, after a restart");
            }
        }
    }
}
