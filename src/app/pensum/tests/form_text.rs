//! What the pensum list and its form say.

use super::form::{act, add, error, fill};
use super::*;
use crate::app::drawn::texts_in;

fn rows(app: &EasyHarvest, who: Person) -> Vec<String> {
    let rows = app.pensum_rows(who).into_iter();
    rows.map(|row| {
        let mark = row.mark.map_or_default(|mark| format!(" ({mark})"));
        format!("{}: {}, {}{mark}", row.row, row.percentage, row.hours)
    })
    .collect()
}

/// What the open form says about the days; past days are named in front of it.
fn effect(app: &EasyHarvest) -> Option<String> {
    app.pensum_effect().as_ref().map(with_past)
}

fn with_past(effect: &PensumEffect) -> String {
    let past = if effect.is_past { "past: " } else { "" };
    format!("{past}{}", effect.text)
}

/// Opens `row` of the user's list, enters date and pensum, and says what saving would do.
fn effect_of(app: &mut EasyHarvest, row: Row, date: &str, percent: &str) -> String {
    act(app, PensumMsg::EditOpen(Person::Own, row));
    fill(app, date, percent);
    effect(app).expect("the inputs are right")
}

// ── The list ─────────────────────────────────────────────────────────────────

/// The columns line up in every window: beside "planned" is less room than beside "now".
#[tokio::test]
async fn the_rows_of_a_list_line_up() {
    let dir = old_folder();
    let mut app = started(dir.path());
    app.page = Page::Settings;
    let smallest = crate::app::window_settings().min_size.unwrap().width;
    // The pensum before, now and planned; with the longest texts a list can have.
    let lists = [
        (Person::Own, ["80 %", "66.67 %", "62.5 %"]),
        (SAM, ["50 %", "33.33 %", "87.5 %"]),
    ];
    for (who, [_, now, planned]) in lists {
        add(&mut app, who, "06.01.2025", now.trim_end_matches(" %"));
        add(&mut app, who, "28.08.2028", planned.trim_end_matches(" %"));
    }
    for width in [smallest, 520.0] {
        let texts = texts_in(app.view(iced::window::Id::unique()), width).await;
        for (who, percentages) in &lists {
            let listed: Vec<_> = app.pensum_rows(*who).into_iter().collect();
            assert_eq!(listed.len(), 3);
            let column = |parts: Vec<&str>| {
                let places = parts.iter().map(|part| {
                    let found = texts.iter().find(|(text, _)| text == part);
                    found.unwrap_or_else(|| panic!("{part} is not shown")).1
                });
                let places: Vec<_> = places.collect();
                let first = places[0];
                for place in &places {
                    assert_eq!(place.x, first.x, "{who:?} at {width}: {parts:?} {places:?}");
                    assert_eq!(place.height, first.height, "{parts:?} is on two lines");
                }
            };
            column(percentages.to_vec());
            column(listed.iter().map(|row| row.hours.as_str()).collect());
        }
    }
}

#[test]
fn the_list_marks_the_row_in_force_and_the_planned_ones() {
    let dir = old_folder();
    let mut app = started(dir.path());
    assert_eq!(
        rows(&app, Person::Own),
        ["since start: 80 %, 6.56 h/day (now)"]
    );
    plan(&mut app, Person::Own, d(2025, 1, 15), 60.0);
    plan(&mut app, Person::Own, d(2024, 7, 1), 100.0);
    plan(&mut app, Person::Own, d(2025, 1, 16), 33.3);
    assert_eq!(
        rows(&app, Person::Own),
        [
            "since start: 80 %, 6.56 h/day",
            "from 01.07.2024: 100 %, 8.20 h/day",
            "from 15.01.2025: 60 %, 4.92 h/day (now)",
            "from 16.01.2025: 33.3 %, 2.73 h/day (planned)",
        ]
    );
    assert_eq!(rows(&app, SAM), ["since start: 50 %, 4.10 h/day (now)"]);
    read_clock_on(&mut app, d(2025, 1, 16));
    assert!(rows(&app, Person::Own)[3].ends_with("(now)"));
}

#[test]
fn only_a_change_replaced_before_the_first_work_day_is_inactive() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2023, 6, 1), 60.0);
    plan(&mut app, Person::Own, d(2023, 9, 1), 70.0);
    plan(&mut app, Person::Own, d(2024, 9, 1), 100.0);
    let marks = |app: &EasyHarvest| {
        let rows = app.pensum_rows(Person::Own).into_iter();
        rows.map(|row| row.mark.map_or_default(|mark| mark.to_string()))
            .collect::<Vec<_>>()
    };
    app.own_mut().first_work_day = Some(d(2024, 1, 1));
    assert_eq!(marks(&app), ["", "inactive", "", "now"]);
    // A change on the first work day itself decides it.
    app.own_mut().first_work_day = Some(d(2023, 9, 1));
    assert_eq!(marks(&app), ["", "inactive", "", "now"]);
    app.own_mut().first_work_day = Some(d(2024, 10, 1));
    assert_eq!(marks(&app), ["", "inactive", "inactive", "now"]);
    // Nothing is in force before a first work day that is still to come.
    app.own_mut().first_work_day = Some(d(2025, 6, 1));
    assert_eq!(marks(&app), ["", "inactive", "inactive", "planned"]);
    plan(&mut app, Person::Own, d(2025, 5, 1), 50.0);
    plan(&mut app, Person::Own, d(2025, 7, 1), 60.0);
    assert_eq!(
        marks(&app),
        ["", "inactive", "inactive", "inactive", "planned", "planned"]
    );
}

// ── What the form says ───────────────────────────────────────────────────────

#[test]
fn a_new_change_is_proposed_for_the_first_of_next_month() {
    for (today, proposed) in [
        (d(2025, 1, 15), "01.02.2025"),
        (d(2025, 12, 31), "01.01.2026"),
    ] {
        let dir = old_folder();
        let mut app = started_on(dir.path(), today);
        act(&mut app, PensumMsg::AddOpen(Person::Own));
        let form = app.pensum_form(Person::Own).unwrap();
        assert_eq!(form.date_input, proposed);
        assert_eq!(form.percentage_input, "");
        assert_eq!(form.error, None);
    }
}

#[test]
fn a_new_change_says_which_days_get_other_hours() {
    let dir = old_folder();
    let mut app = started(dir.path());
    assert_eq!(app.pensum_effect(), None);
    act(&mut app, PensumMsg::AddOpen(Person::Own));
    assert_eq!(effect(&app), None, "no pensum typed");
    fill(&mut app, "01.07.26", "50");
    assert_eq!(effect(&app), None);
    fill(&mut app, "01.07.2026", "50");
    assert_eq!(
        effect(&app).unwrap(),
        "From 1 July 2026 you work 4.10 h per day instead of 6.56 h. All other days stay as they are."
    );
    fill(&mut app, "01.07.2026", "80.04");
    assert_eq!(
        effect(&app).unwrap(),
        "From 1 July 2026 you work 6.56 h (80.04 %) per day instead of 6.56 h (80 %). All other days stay as they are."
    );

    act(&mut app, PensumMsg::AddOpen(SAM));
    fill(&mut app, "01.07.2026", "80");
    assert_eq!(
        effect(&app).unwrap(),
        "From 1 July 2026 Sam works 6.56 h per day instead of 4.10 h. All other days stay as they are."
    );
}

/// Someone who went from 100 to 80 % before the first start only finds 80 %.
#[test]
fn a_new_change_to_the_pensum_that_holds_already_says_where_the_days_before_are_edited() {
    let dir = old_folder();
    let mut app = started(dir.path());
    for who in [Person::Own, SAM] {
        let percent = if who == SAM { "50" } else { "80" };
        act(&mut app, PensumMsg::AddOpen(who));
        fill(&mut app, "01.11.2024", percent);
        let start = format!(
            "No work day changes: the days before 1 November 2024 are at {percent} % too. If they were different, save this change first, then edit \"since start\"."
        );
        assert_eq!(effect(&app).unwrap(), start);
    }
    plan(&mut app, Person::Own, d(2024, 8, 1), 60.0);
    act(&mut app, PensumMsg::AddOpen(Person::Own));
    fill(&mut app, "01.11.2024", "60");
    let text = effect(&app).unwrap();
    assert!(text.ends_with("then edit \"from 01.08.2024\"."), "{text}");
}

#[test]
fn a_new_change_between_two_others_ends_before_the_next() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2024, 6, 1), 100.0);
    plan(&mut app, Person::Own, d(2026, 7, 1), 60.0);
    act(&mut app, PensumMsg::AddOpen(Person::Own));
    fill(&mut app, "01.03.2026", "50");
    assert_eq!(
        effect(&app).unwrap(),
        "From 1 March 2026 to 30 June 2026 you work 4.10 h per day instead of 8.20 h. All other days stay as they are."
    );
}

#[test]
fn a_moved_change_names_every_period_that_changes() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2024, 3, 1), 100.0);
    plan(&mut app, Person::Own, d(2024, 6, 1), 60.0);
    assert_eq!(
        effect_of(&mut app, Row::From(d(2024, 6, 1)), "01.02.2024", "60"),
        "past: From 1 February 2024 to 29 February 2024 you work 4.92 h per day instead of 6.56 h.\n\
         From 1 June 2024 you work 8.20 h per day instead of 4.92 h. All other days stay as they are."
    );
    assert_eq!(
        effect_of(&mut app, Row::From(d(2024, 3, 1)), "01.09.2024", "100"),
        "past: From 1 March 2024 to 31 May 2024 you work 6.56 h per day instead of 8.20 h.\n\
         From 1 September 2024 you work 8.20 h per day instead of 4.92 h. All other days stay as they are."
    );
}

/// It sounds as if the change that is there did nothing.
#[test]
fn a_form_that_still_shows_its_row_says_nothing_about_the_days() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let date = d(2024, 9, 1);
    plan(&mut app, Person::Own, date, 60.0);
    for row in [Row::Start, Row::From(date)] {
        act(&mut app, PensumMsg::EditOpen(Person::Own, row));
        let shown = app
            .pensum_form(Person::Own)
            .unwrap()
            .percentage_input
            .clone();
        assert_eq!(effect(&app), None, "{row:?}");
        act(&mut app, PensumMsg::PercentageChanged("50".into()));
        assert!(effect(&app).is_some(), "{row:?}");
        act(&mut app, PensumMsg::PercentageChanged(shown));
        assert_eq!(effect(&app), None, "{row:?}");
    }
}

#[test]
fn the_days_before_the_first_work_day_do_not_count() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2023, 6, 1), 60.0);
    plan(&mut app, Person::Own, d(2024, 9, 1), 100.0);
    app.own_mut().first_work_day = Some(d(2024, 1, 1));
    assert_eq!(
        effect_of(&mut app, Row::From(d(2023, 6, 1)), "01.06.2023", "70"),
        "past: From 1 January 2024 to 31 August 2024 you work 5.74 h per day instead of 4.92 h. All other days stay as they are."
    );
    assert_eq!(
        effect_of(&mut app, Row::Start, "", "50"),
        "No work day changes."
    );
    // With no first work day the start counts from the beginning.
    app.own_mut().first_work_day = None;
    assert_eq!(
        effect_of(&mut app, Row::Start, "", "50"),
        "past: Until 31 May 2023 you work 4.10 h per day instead of 6.56 h. All other days stay as they are."
    );
}

#[test]
fn another_start_can_change_every_day() {
    let dir = old_folder();
    let mut app = started(dir.path());
    assert_eq!(
        effect_of(&mut app, Row::Start, "", "50"),
        "past: From 1 March 2023 you work 4.10 h per day instead of 6.56 h."
    );
    app.own_mut().first_work_day = None;
    assert_eq!(
        effect_of(&mut app, Row::Start, "", "50"),
        "past: You work 4.10 h per day instead of 6.56 h on all days."
    );
    app.own_mut().first_work_day = Some(d(2023, 3, 1));
    plan(&mut app, Person::Own, d(2026, 7, 1), 60.0);
    assert_eq!(
        effect_of(&mut app, Row::Start, "", "50"),
        "past: From 1 March 2023 to 30 June 2026 you work 4.10 h per day instead of 6.56 h. All other days stay as they are."
    );
    // Only the first work day stays.
    assert_eq!(
        effect_of(&mut app, Row::From(d(2026, 7, 1)), "02.03.2023", "60"),
        "past: From 2 March 2023 to 30 June 2026 you work 4.92 h per day instead of 6.56 h. All other days stay as they are."
    );
}

#[test]
fn a_change_warns_only_when_days_before_today_change() {
    let dir = old_folder();
    let mut app = started(dir.path());
    act(&mut app, PensumMsg::AddOpen(Person::Own));
    for (date, is_past) in [("15.01.2025", false), ("14.01.2025", true)] {
        fill(&mut app, date, "50");
        assert_eq!(app.pensum_effect().unwrap().is_past, is_past, "{date}");
    }
}

#[test]
fn the_delete_question_says_which_days_change() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, SAM, d(2024, 9, 1), 60.0);
    assert_eq!(
        with_past(&app.deletion_effect(SAM, d(2024, 9, 1)).unwrap()),
        "past: From 1 September 2024 Sam works 4.10 h per day instead of 4.92 h. All other days stay as they are."
    );
}

#[test]
fn a_date_before_the_first_work_day_names_the_row_that_decides_it() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2023, 6, 1), 60.0);
    for (first, row) in [
        (d(2023, 5, 1), "since start"),
        (d(2024, 1, 1), "from 01.06.2023"),
        (d(2023, 6, 1), "from 01.06.2023"),
    ] {
        app.own_mut().first_work_day = Some(first);
        add(&mut app, Person::Own, &first.swiss(), "50");
        assert_eq!(
            error(&app, Person::Own).unwrap(),
            format!(
                "The date must be after the start day. For the pensum from the first day on, edit \"{row}\"."
            )
        );
    }
}

#[test]
fn a_wrong_input_is_refused_with_its_text() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2024, 7, 1), 60.0);
    let before = state_of(dir.path());
    let year = "Write the year with four digits, for example 01.07.2026";
    let start = "The date must be after the start day. For the pensum from the first day on, edit \"since start\".";
    let pensum = "Invalid pensum (1\u{2013}100)";
    for (date, percent, text) in [
        ("", "50", "Invalid date \u{2014} use DD.MM.YYYY"),
        ("31.02.2025", "50", "Invalid date \u{2014} use DD.MM.YYYY"),
        ("1.7.25", "50", year),
        ("01.07.2101", "50", year),
        ("28.02.2023", "50", start),
        ("01.03.2023", "50", start),
        (
            "01.07.2024",
            "50",
            "There is already a change on this date. Edit that one.",
        ),
        ("01.08.2024", "", pensum),
        ("01.08.2024", "0", pensum),
        ("01.08.2024", "0.9", pensum),
        ("01.08.2024", "100.1", pensum),
        ("01.08.2024", "nan", pensum),
        ("01.08.2024", "80 %", pensum),
    ] {
        add(&mut app, Person::Own, date, percent);
        assert_eq!(
            error(&app, Person::Own).as_deref(),
            Some(text),
            "{date} {percent}"
        );
        act(&mut app, PensumMsg::PercentageChanged("70".into()));
        assert_eq!(error(&app, Person::Own), None, "typing clears it");
    }
    assert_eq!(state_of(dir.path()), before);
}
