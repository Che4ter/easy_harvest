//! The order in which the first start writes, and what the next one makes of a crash in between.

use super::*;

const NUMBER: &str = "schema.json";
const MARKED: [&str; 2] = ["settings.json", "team_settings.json"];

/// The files that say something about the import, as a start leaves them.
fn taken_over() -> (tempfile::TempDir, serde_json::Value) {
    let dir = old_folder();
    drop(started(dir.path()));
    let facts = json(dir.path(), FACTS);
    assert_eq!(json(dir.path(), NUMBER)["version"], 1);
    (dir, facts)
}

fn drop_marks(dir: &Path) {
    for name in MARKED {
        edit(dir, name, |file| {
            file.as_object_mut().unwrap().remove("employment_since");
        });
    }
}

/// Whether one of the two files says that `employment.json` holds the facts.
fn is_marked(dir: &Path) -> bool {
    let mut files = MARKED.iter().map(|name| json(dir, name));
    files.any(|file| !file["employment_since"].is_null())
}

/// One mark is enough: the other file may be of an older version, and the number still on its way.
#[test]
fn a_missing_file_that_is_expected_gives_no_balance() {
    for marked in MARKED {
        let (dir, _) = taken_over();
        std::fs::remove_file(dir.path().join(FACTS)).unwrap();
        std::fs::remove_file(dir.path().join(NUMBER)).unwrap();
        for other in MARKED.iter().filter(|&&name| name != marked) {
            edit(dir.path(), other, |file| {
                file.as_object_mut().unwrap().remove("employment_since");
            });
        }
        let before = state_of(dir.path());
        let mut app = started(dir.path());
        read_clock_on(&mut app, d(2025, 1, 16));
        assert!(!app.has_usable_facts(), "{marked}");
        for who in [Person::Own, SAM] {
            assert!(app.year_inputs(who, 2025).is_none(), "{marked} {who:?}");
        }
        let told = app.notices.text().unwrap();
        assert!(told.contains("not in the data folder yet"), "{told}");
        assert_eq!(state_of(dir.path()), before, "{marked}: nobody is imported");
    }
}

/// v1.13.0 takes "01.02.25" for a day of the year 25. Now it counts as unknown, so the app asks.
#[test]
fn a_start_day_in_an_impossible_year_is_not_taken_over() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings["first_work_day"] = "0025-02-01".into();
    });
    edit(dir.path(), "team_settings.json", |team| {
        team["members"][0]["first_work_day"] = "0025-02-01".into();
    });
    let app = started(dir.path());
    assert!(app.has_usable_facts());
    for who in [Person::Own, SAM] {
        assert_eq!(app.first_work_day(who), None, "{who:?}");
        assert!(app.year_inputs(who, 2025).is_some(), "{who:?}");
    }
    assert!(app.asks_for_start());
}

/// A mark without the file would mean that the file is missing, and nobody would be imported.
#[test]
fn employment_since_is_written_only_after_the_file() {
    let dir = old_folder();
    let mut app = loaded_on(dir.path(), d(2025, 1, 15));
    // Only the facts cannot be saved.
    std::fs::create_dir(dir.path().join(FACTS)).unwrap();
    app.start_with_loaded_facts();
    app.follow_other_computers();
    assert!(!is_marked(dir.path()));

    std::fs::remove_dir(dir.path().join(FACTS)).unwrap();
    let app = started(dir.path());
    assert!(dir.path().join(FACTS).exists());
    for name in MARKED {
        assert_eq!(json(dir.path(), name)["employment_since"], "2025-01-15");
    }
    assert!(app.year_inputs(Person::Own, 2025).is_some());
}

/// Another computer has taken over the user meanwhile and changed the pensum, and not yet Sam.
#[test]
fn the_import_reads_the_file_again_and_replaces_no_entry() {
    let there = old_folder();
    let mut app = started(there.path());
    drop(set_in_force(&mut app, Person::Own, "60"));
    edit(there.path(), FACTS, |facts| {
        facts["members"] = serde_json::json!({});
    });
    let own = json(there.path(), FACTS)["own"].clone();

    let dir = old_folder();
    let mut app = loaded_on(dir.path(), d(2025, 1, 15));
    assert_eq!(app.facts_of(Person::Own), None);
    for name in [NUMBER, FACTS] {
        std::fs::copy(there.path().join(name), dir.path().join(name)).unwrap();
    }
    app.start_with_loaded_facts();

    let facts = json(dir.path(), FACTS);
    assert_eq!(facts["own"], own);
    assert_eq!(app.known_pensum(Person::Own), pct(60.0));
    assert_eq!(facts["members"]["9"]["pensum"]["initial"], 0.5);
    assert_eq!(app.known_pensum(SAM), pct(50.0));
}

#[test]
fn a_number_without_the_file_means_that_it_is_missing() {
    let dir = old_folder();
    std::fs::write(dir.path().join(NUMBER), r#"{"version":1}"#).unwrap();
    let before = state_of(dir.path());
    let mut app = started(dir.path());
    read_clock_on(&mut app, d(2025, 1, 16));
    assert!(!app.has_usable_facts());
    assert!(app.year_inputs(Person::Own, 2025).is_none());
    let told = app.notices.text().unwrap();
    assert!(told.contains("not in the data folder yet"), "{told}");
    assert_eq!(state_of(dir.path()), before, "nobody is imported");
}

/// Each start after a crash finds the same people, and nobody is imported twice.
#[test]
fn the_import_writes_number_file_and_mark_in_this_order() {
    let facts = taken_over().1;
    // Without the number nothing else is written.
    let dir = old_folder();
    std::fs::create_dir(dir.path().join(NUMBER)).unwrap();
    drop(started(dir.path()));
    assert!(!dir.path().join(FACTS).exists());
    assert!(!is_marked(dir.path()));

    // After the number: the user says that no file is on its way.
    let dir = old_folder();
    std::fs::write(dir.path().join(NUMBER), r#"{"version":1}"#).unwrap();
    let mut app = started(dir.path());
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    assert_eq!(json(dir.path(), FACTS), facts);

    // After the file: it stays, also with something that an older version has changed since.
    let (dir, facts) = taken_over();
    drop_marks(dir.path());
    edit(dir.path(), "settings.json", |settings| {
        settings["work_percentage"] = 0.2.into();
    });
    let app = started(dir.path());
    assert_eq!(json(dir.path(), FACTS), facts);
    assert_eq!(app.known_pensum(Person::Own), pct(80.0));
}

/// The app stopped after it had written the file. The next start cannot know that and blames an older
/// version once; no fact changes, and the line does not come back.
#[test]
fn a_stop_before_the_marks_costs_a_line_and_no_fact() {
    let cases: [&[&str]; 2] = [&MARKED, &MARKED[1..]];
    for unmarked in cases {
        let (dir, facts) = taken_over();
        for name in unmarked {
            edit(dir.path(), name, |file| {
                file.as_object_mut().unwrap().remove("employment_since");
            });
        }
        let mut app = started(dir.path());
        let told = app.notices.text().unwrap();
        assert!(told.starts_with("An older version"), "{told}");
        assert_eq!(told.lines().count(), 1, "{told}");
        assert_eq!(json(dir.path(), FACTS), facts, "{unmarked:?}");
        app.close_older_version();
        for name in MARKED {
            assert!(
                !json(dir.path(), name)["employment_since"].is_null(),
                "{name}"
            );
        }
        assert_eq!(started(dir.path()).notices.text(), None);
        assert_eq!(json(dir.path(), FACTS), facts, "{unmarked:?}");
    }
}

/// Nobody enters such years, but the file can have them.
#[test]
fn figures_of_impossible_years_harm_nothing() {
    let (dir, _) = taken_over();
    let figure = serde_json::json!({
        "origin": "imported", "vacation_days": 1.0, "overtime_hours": 1.0
    });
    edit(dir.path(), FACTS, |file| {
        for person in ["/own/figures", "/members/9/figures"] {
            let figures = file.pointer_mut(person).unwrap().as_object_mut().unwrap();
            for year in [i32::MIN, i32::MAX] {
                figures.insert(year.to_string(), figure.clone());
            }
        }
    });
    let mut app = started(dir.path());
    for who in [Person::Own, SAM] {
        assert!(app.year_inputs(who, 2025).is_some(), "{who:?}");
        drop(set_in_force(&mut app, who, "60"));
        app.on_carryover_delete(who, i32::MAX);
        app.on_carryover_reset(who);
    }
    app.follow_other_computers();
    let own = &json(dir.path(), FACTS)["own"];
    assert!(own["figures"].get(i32::MAX.to_string()).is_none());
}
