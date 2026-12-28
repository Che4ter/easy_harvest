//! The adjustments of the overtime, of the user and of the members of the team.

use super::super::harvest_stub::{
    NOBODY, connected, numbers_of, show_overtime_of, type_adjustment,
};
use super::super::pensum::tests::{FACTS, d, json, old_folder, read, started_on, state_of};
use super::super::setup::SetupReason;
use super::super::tests::team_member;
use super::super::{AccountRequest, Clock, Message, NavMsg, Page, PensumMsg, SetupStep};
use super::*;
use easy_harvest_core::time::{Time, Zone};
use std::path::Path;

const OWN_FILE: &str = "overtime_adjustments.json";
const TEAM_FILE: &str = "team_settings.json";
const SAM: Person = Person::Member(9);

const fn save(who: Person) -> Message {
    Message::Adjustment(who, AdjustmentMsg::Save)
}

const fn delete(who: Person, id: u64) -> Message {
    Message::Adjustment(who, AdjustmentMsg::Delete(id))
}

fn typed(form: &OvertimeAdjustmentForm) -> [&str; 3] {
    [&form.date_input, &form.hours_input, &form.reason_input].map(String::as_str)
}

fn stored(app: &EasyHarvest, who: Person) -> &OvertimeAdjustmentStore {
    match who {
        Person::Own => &app.overtime_adjustments,
        Person::Member(id) => &app.team_settings.member(id).unwrap().overtime_adjustments,
    }
}

/// The reasons of the adjustments of `year`.
fn reasons(store: &OvertimeAdjustmentStore, year: i32) -> Vec<&str> {
    let all = store.adjustments_for(year).iter();
    all.map(|one| one.reason.as_str()).collect()
}

/// 15 January 2025: the user and Sam have the adjustment 0 of 2024 and 1 of 2025, and both forms
/// are open. The Overtime page shows `year`.
fn both_with_cake(dir: &Path, year: i32) -> EasyHarvest {
    let cake = serde_json::json!({ "next_id": 2, "years": {
        "2024": [{ "id": 0, "date": "2024-12-10", "hours": 2.0, "reason": "cake" }],
        "2025": [{ "id": 1, "date": "2025-01-10", "hours": 2.0, "reason": "cake" }],
    } });
    std::fs::write(dir.join(OWN_FILE), cake.to_string()).unwrap();
    let mut team = json(dir, TEAM_FILE);
    team["members"][0]["overtime_adjustments"] = cake;
    std::fs::write(dir.join(TEAM_FILE), team.to_string()).unwrap();
    // The first start brings the facts up to date.
    drop(started_on(dir, d(2025, 1, 15)));
    let mut app = started_on(dir, d(2025, 1, 15));
    app.overtime_adjustments = easy_harvest_store::Tracked::load(dir).0;
    show_overtime_of(&mut app, year);
    for who in [Person::Own, SAM] {
        type_adjustment(&mut app, who, new_in(year));
    }
    app
}

fn cake_of(year: i32) -> u64 {
    u64::from(year == 2025)
}

const fn new_in(year: i32) -> [&'static str; 3] {
    if year == 2024 {
        ["11.12.2024", "3", "moon"]
    } else {
        ["11.01.2025", "3", "moon"]
    }
}

/// What an action leaves behind.
#[derive(Clone, Copy)]
struct Outcome {
    /// Whether the store is changed, in its file and in memory.
    is_saved: bool,
    /// What the banner says.
    line: Option<&'static str>,
}

const NOTHING: Outcome = Outcome {
    is_saved: false,
    line: None,
};
const DONE: Outcome = Outcome {
    is_saved: true,
    ..NOTHING
};
/// The figure into 2025 was taken over from an older version and does not count it.
const DONE_BEFORE: Outcome = Outcome {
    is_saved: true,
    line: Some("Your change"),
};

const fn failed(line: &'static str) -> Outcome {
    Outcome {
        line: Some(line),
        ..NOTHING
    }
}

const NOT_OWN: Outcome = failed("Failed to save adjustments");
const NOT_TEAM: Outcome = failed("Failed to save team settings");

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Save,
    Delete,
}

/// The file of the person or the facts cannot be written: a folder has its name. For a
/// member only an adjustment of this year can be saved.
#[test]
fn an_adjustment_is_saved_with_all_that_follows_or_nothing_is() {
    use Action::{Delete, Save};
    let cases = [
        // With all files, without that of the person, without the facts.
        (Person::Own, Save, 2025, [DONE, NOT_OWN, DONE]),
        (Person::Own, Save, 2024, [DONE_BEFORE, NOT_OWN, DONE_BEFORE]),
        (Person::Own, Delete, 2025, [DONE, NOT_OWN, DONE]),
        (
            Person::Own,
            Delete,
            2024,
            [DONE_BEFORE, NOT_OWN, DONE_BEFORE],
        ),
        (SAM, Save, 2025, [DONE, NOT_TEAM, DONE]),
        (SAM, Save, 2024, [NOTHING; 3]),
        (SAM, Delete, 2025, [DONE, NOT_TEAM, DONE]),
        (SAM, Delete, 2024, [DONE_BEFORE, NOT_TEAM, DONE_BEFORE]),
    ];
    for (who, action, year, outcomes) in cases {
        let file = if who == SAM { TEAM_FILE } else { OWN_FILE };
        for (locked, outcome) in [None, Some(file), Some(FACTS)].into_iter().zip(outcomes) {
            let what = format!("{who:?} {action:?} {year}, locked: {locked:?}");
            assert_outcome((who, action, year), locked, outcome, &what);
        }
    }
}

fn assert_outcome(
    (who, action, year): (Person, Action, i32),
    locked: Option<&str>,
    outcome: Outcome,
    what: &str,
) {
    let dir = old_folder();
    let dir = dir.path();
    let mut app = both_with_cake(dir, year);
    let history = read(dir, FACTS);
    let entry = ListEntry::Adjustment(cake_of(year));
    if action == Action::Delete {
        let ask = PensumMsg::DeleteAsk(who, entry);
        drop(app.handle(Message::Pensum(ask)));
        assert!(app.is_asking_to_delete(who, entry), "{what}");
    }
    let requests = [AccountRequest::Overtime, AccountRequest::Member(9)];
    let before = numbers_of(&app, requests);

    let contents = locked.map(|name| {
        let contents = read(dir, name);
        std::fs::remove_file(dir.join(name)).unwrap();
        std::fs::create_dir(dir.join(name)).unwrap();
        (dir.join(name), contents)
    });
    // `update` would look for the team first and find a folder.
    drop(app.handle(match action {
        Action::Save => save(who),
        Action::Delete => delete(who, cake_of(year)),
    }));
    if let Some((file, contents)) = contents {
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, contents).unwrap();
    }

    assert!(!app.is_asking_to_delete(who, entry), "{what}");
    let told = app.notices.text();
    match outcome.line {
        Some(line) => assert!(told.unwrap().starts_with(line), "{what}"),
        None => assert_eq!(told, None, "{what}"),
    }

    let mut after = vec!["cake"];
    match action {
        Action::Save if outcome.is_saved => after.push("moon"),
        Action::Delete if outcome.is_saved => after.clear(),
        Action::Save | Action::Delete => {}
    }
    let mut other_start = started_on(dir, d(2025, 1, 15));
    other_start.overtime_adjustments = easy_harvest_store::Tracked::load(dir).0;
    for app in [&app, &other_start] {
        for person in [Person::Own, SAM] {
            for y in [2024, 2025] {
                let is_changed = (person, y) == (who, year);
                let expected = if is_changed { &*after } else { &["cake"] };
                assert_eq!(reasons(stored(app, person), y), expected, "{what}");
            }
        }
    }

    assert_eq!(read(dir, FACTS), history, "{what}");

    for person in [Person::Own, SAM] {
        let closes = person == who && action == Action::Save && outcome.is_saved;
        let open = app.adjustment_forms.get(&person);
        let expected = (!closes).then_some(new_in(year));
        assert_eq!(open.map(typed), expected, "{what}: {person:?}");
        // Only the wrong date is said in the form.
        let error = open.and_then(|form| form.error.as_deref());
        let is_refused = (person, action, year) == (SAM, Action::Save, 2024) && person == who;
        let expected = is_refused.then_some("Date must be in year 2025.");
        assert_eq!(error, expected, "{what}: {person:?}");
    }

    assert_eq!(
        numbers_of(&app, requests),
        before,
        "{what}: nothing is read"
    );
}

/// Another computer deleted it meanwhile; the question about it closes by itself.
#[test]
fn deleting_an_adjustment_that_is_gone_changes_nothing() {
    for who in [Person::Own, SAM] {
        let dir = old_folder();
        let dir = dir.path();
        let mut app = both_with_cake(dir, 2025);
        let files = state_of(dir);
        drop(app.update(delete(who, 7)));
        assert_eq!(state_of(dir), files, "{who:?}");
        assert_eq!(app.notices.text(), None, "{who:?}");
    }
}

/// The page shows one year; an entry of another one may have the same number.
#[test]
fn the_adjustment_in_the_year_of_the_page_is_deleted() {
    let dir = old_folder();
    let mut app = both_with_cake(dir.path(), 2024);
    app.overtime_adjustments.adjustments_for_mut(2025)[0].id = 0;
    drop(app.update(delete(Person::Own, 0)));
    let left = [2024, 2025].map(|year| reasons(stored(&app, Person::Own), year));
    assert_eq!(left, [vec![], vec!["cake"]]);
}

/// Another computer gave the number of the asked entry to one of another year. The file is taken
/// over before the click, which is the first message of a new day, is handled.
#[test]
fn a_number_that_another_year_has_now_deletes_nothing() {
    let dir = old_folder();
    let dir = dir.path();
    let mut app = both_with_cake(dir, 2025);
    let asked = PensumMsg::DeleteAsk(Person::Own, ListEntry::Adjustment(1));
    drop(app.update(Message::Pensum(asked)));
    let other = serde_json::json!({ "next_id": 2, "years": {
        "2024": [{ "id": 1, "date": "2024-12-10", "hours": 2.0, "reason": "cake" }],
    } });
    std::fs::write(dir.join(OWN_FILE), other.to_string()).unwrap();
    let noon = Time::new(12, 0, 0).unwrap();
    let next_day = Zone::utc().instant(d(2025, 1, 16), noon, None).unwrap();
    app.clock = Clock::Fixed(next_day);
    drop(app.update(delete(Person::Own, 1)));
    assert_eq!(app.now.date(), d(2025, 1, 16));
    // The other computer's file is what is in memory.
    let numbers = [2024, 2025].map(|year| {
        let entries = stored(&app, Person::Own).adjustments_for(year);
        entries.iter().map(|entry| entry.id).collect::<Vec<_>>()
    });
    assert_eq!(numbers, [vec![1], vec![]]);
    assert_eq!(reasons(stored(&app, Person::Own), 2024), ["cake"]);
    assert_eq!(json(dir, OWN_FILE)["years"]["2024"][0]["id"], 1);
}

/// Another computer's file gives the number of the asked entry to another one, of the same year or
/// of another, also before the first click of a new day.
#[test]
fn a_number_that_means_another_entry_now_deletes_nothing() {
    for (who, year, day) in [Person::Own, SAM].into_iter().flat_map(|who| {
        [
            (who, 2025, 15),
            (who, 2024, 15),
            (who, 2025, 16),
            (who, 2024, 16),
        ]
    }) {
        let what = format!("{who:?} {year} on the {day}th");
        let dir = old_folder();
        let dir = dir.path();
        let mut app = both_with_cake(dir, 2025);
        let asked = PensumMsg::DeleteAsk(who, ListEntry::Adjustment(1));
        drop(app.update(Message::Pensum(asked)));
        let date = format!("{year}-01-10");
        let other = serde_json::json!({ "next_id": 2, "years": {
            (year.to_string()): [{ "id": 1, "date": date, "hours": 2.0, "reason": "portal gun" }],
        } });
        let name = match who {
            Person::Own => {
                std::fs::write(dir.join(OWN_FILE), other.to_string()).unwrap();
                OWN_FILE
            }
            Person::Member(_) => {
                let mut team = json(dir, TEAM_FILE);
                team["members"][0]["overtime_adjustments"] = other;
                std::fs::write(dir.join(TEAM_FILE), team.to_string()).unwrap();
                TEAM_FILE
            }
        };
        let noon = Time::new(12, 0, 0).unwrap();
        let now = Zone::utc().instant(d(2025, 1, day), noon, None).unwrap();
        app.clock = Clock::Fixed(now);
        drop(app.update(delete(who, 1)));
        assert_eq!(reasons(stored(&app, who), year), ["portal gun"], "{what}");
        let file = String::from_utf8(read(dir, name)).unwrap();
        assert!(file.contains("portal gun"), "{what}: {file}");
        assert_eq!(app.pensum.question, None, "{what}");
    }
}

fn form_with([date, hours, reason]: [&str; 3]) -> OvertimeAdjustmentForm {
    OvertimeAdjustmentForm {
        date_input: date.into(),
        hours_input: hours.into(),
        reason_input: reason.into(),
        error: None,
    }
}

#[test]
fn a_form_for_2025_is_accepted() {
    for (inputs, date, hours, reason) in [
        (
            ["15.06.2025", "-8,5", " Hours payout "],
            d(2025, 6, 15),
            -8.5,
            "Hours payout",
        ),
        (["2025-03-01", "4", "Bonus"], d(2025, 3, 1), 4.0, "Bonus"),
        (["01.01.2025", "4", "Test"], d(2025, 1, 1), 4.0, "Test"),
        (["31.12.2025", "4", "Test"], d(2025, 12, 31), 4.0, "Test"),
        (["15.01.2025", "1,5", "x"], d(2025, 1, 15), 1.5, "x"),
    ] {
        let valid = form_with(inputs).validate(2025).unwrap();
        assert_eq!((valid.date, valid.hours), (date, hours), "{inputs:?}");
        assert_eq!(valid.reason, reason);
    }
}

#[test]
fn a_form_for_2025_is_refused_with_the_reason() {
    const DATE: &str = "Enter a valid date (DD.MM.YYYY).";
    const YEAR: &str = "Date must be in year 2025.";
    const HOURS: &str = "Enter a non-zero number of hours (negative to subtract).";
    const RANGE: &str = "Enter -1000 to 1000 hours.";
    const REASON: &str = "Enter a reason for the adjustment.";
    for (inputs, error) in [
        (["not-a-date", "4", "Test"], DATE),
        (["x", "1", "r"], DATE),
        (["15.06.2024", "4", "Test"], YEAR),
        (["01.01.2024", "1", "r"], YEAR),
        (["15.06.2025", "0", "Test"], HOURS),
        (["01.01.2025", "0", "r"], HOURS),
        (["15.01.2025", "nan", "x"], HOURS),
        (["15.01.2025", "inf", "x"], HOURS),
        (["15.01.2025", "-inf", "x"], HOURS),
        (["15.01.2025", "1000.5", "x"], RANGE),
        (["15.01.2025", "-1e9", "x"], RANGE),
        (["15.06.2025", "4", "  "], REASON),
        (["01.01.2025", "1", " "], REASON),
    ] {
        let refused = form_with(inputs).validate(2025).unwrap_err();
        assert_eq!(refused.to_string(), error, "{inputs:?}");
    }
}

/// It is about what was there before.
#[test]
fn typing_in_a_field_takes_the_error_away() {
    for msg in [
        AdjustmentMsg::DateChanged("10.01.2025".into()),
        AdjustmentMsg::HoursChanged("4.5".into()),
        AdjustmentMsg::ReasonChanged("neurotoxin".into()),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        type_adjustment(&mut app, Person::Own, ["", "", ""]);
        drop(app.update(save(Person::Own)));
        assert!(app.adjustment_forms[&Person::Own].error.is_some());
        drop(app.update(Message::Adjustment(Person::Own, msg)));
        assert_eq!(app.adjustment_forms[&Person::Own].error, None);
    }
}

/// Nothing of the user is on the page of a member, and nothing they can press there.
#[test]
fn no_message_about_the_own_adjustments_does_anything_while_a_member_is_viewed() {
    let dir = old_folder();
    let dir = dir.path();
    let messages = [
        AdjustmentMsg::Open,
        AdjustmentMsg::Cancel,
        AdjustmentMsg::DateChanged("10.01.2025".into()),
        AdjustmentMsg::HoursChanged("5".into()),
        AdjustmentMsg::ReasonChanged("neurotoxin".into()),
        AdjustmentMsg::Save,
        AdjustmentMsg::Delete(1),
    ];
    for (nr, message) in messages.into_iter().enumerate() {
        let what = format!("message {nr}");
        let mut app = both_with_cake(dir, 2025);
        app.impersonating = Some(9);
        let files = state_of(dir);
        drop(app.handle(Message::Adjustment(Person::Own, message)));
        assert_eq!(reasons(stored(&app, Person::Own), 2025), ["cake"], "{what}");
        let own = app.adjustment_forms.get(&Person::Own).map(typed);
        assert_eq!(own, Some(new_in(2025)), "{what}");
        assert_eq!(app.notices.text(), None, "{what}");
        assert_eq!(state_of(dir), files, "{what}");
    }
}

/// The card asks for a date in this year, also when the form was opened last year.
#[test]
fn a_form_of_a_member_that_is_open_at_new_year_is_for_the_new_year() {
    let dir = old_folder();
    let dir = dir.path();
    let mut app = both_with_cake(dir, 2025);
    let new_year = started_on(dir, d(2026, 1, 2));
    app.clock = new_year.clock;
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    drop(app.update(save(SAM)));
    let error = app.adjustment_forms.get(&SAM).unwrap().error.as_deref();
    assert_eq!(error, Some("Date must be in year 2026."));
    type_adjustment(&mut app, SAM, ["02.01.2026", "1", "potato"]);
    drop(app.update(save(SAM)));
    assert_eq!(reasons(stored(&app, SAM), 2026), ["potato"]);
}

/// Nothing is written for somebody who is not in the team here either.
#[test]
fn a_member_who_is_unknown_here_gets_no_adjustment() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.team_settings.members.push(team_member(9, "Wheatley"));
    let glados = Person::Member(11);
    type_adjustment(&mut app, glados, new_in(2025));
    drop(app.update(save(glados)));
    assert!(app.adjustment_forms.contains_key(&glados));
    drop(app.update(delete(glados, 0)));
    assert_eq!(state_of(dir.path()), []);
}

/// The pages are not there, and nothing is written into the data folder.
#[test]
fn nobody_gets_an_adjustment_while_the_setup_is_open() {
    let dir = old_folder();
    let dir = dir.path();
    let mut app = both_with_cake(dir, 2025);
    app.adjustment_forms.clear();
    app.setup.step = Some(SetupStep::Work);
    app.setup.reason = SetupReason::First;
    assert!(app.is_setup_open());
    let files = state_of(dir);
    for who in [Person::Own, SAM] {
        type_adjustment(&mut app, who, new_in(2025));
        assert!(!app.adjustment_forms.contains_key(&who), "{who:?}");
        drop(app.update(save(who)));
        drop(app.update(delete(who, cake_of(2025))));
    }
    assert_eq!(state_of(dir), files);
}

/// The hours that the adjustments of 2025 add to the balance.
fn counted(app: &EasyHarvest, who: Person) -> Option<f64> {
    app.with_facts(who, |facts| {
        facts.adjustments.get(&2025).copied().unwrap_or_default()
    })
}

/// Something else has the file open. Save works as soon as it can be written, and only once.
#[test]
fn a_correction_that_is_not_saved_is_not_counted_and_not_doubled() {
    for (who, file) in [(Person::Own, OWN_FILE), (SAM, TEAM_FILE)] {
        let dir = old_folder();
        let dir = dir.path();
        let mut app = both_with_cake(dir, 2025);
        assert_eq!(counted(&app, who), Some(2.0));
        let contents = read(dir, file);
        std::fs::remove_file(dir.join(file)).unwrap();
        std::fs::create_dir(dir.join(file)).unwrap();
        for _ in 0..2 {
            drop(app.handle(save(who)));
            assert_eq!(counted(&app, who), Some(2.0), "{who:?}");
            assert_eq!(
                app.adjustment_forms.get(&who).map(typed),
                Some(new_in(2025))
            );
        }
        std::fs::remove_dir(dir.join(file)).unwrap();
        std::fs::write(dir.join(file), contents).unwrap();
        drop(app.handle(save(who)));
        assert_eq!(app.adjustment_forms.get(&who).map(typed), None);
        assert_eq!(counted(&app, who), Some(5.0), "{who:?}");
        let mut next = started_on(dir, d(2025, 1, 15));
        next.overtime_adjustments = easy_harvest_store::Tracked::load(dir).0;
        assert_eq!(counted(&next, who), Some(5.0), "{who:?}");
    }
}

/// A balance without the corrections would look right. Most people have no such file.
#[test]
fn an_unreadable_corrections_file_gives_no_balance() {
    for is_damaged in [true, false] {
        let dir = old_folder();
        let dir = dir.path();
        drop(both_with_cake(dir, 2025));
        let contents = read(dir, OWN_FILE);
        let facts = read(dir, FACTS);
        let file = dir.join(OWN_FILE);
        std::fs::remove_file(&file).unwrap();
        if is_damaged {
            std::fs::write(&file, "{").unwrap();
        } else {
            std::fs::create_dir(&file).unwrap();
        }
        let mut app = started_on(dir, d(2025, 1, 15));
        for who in [Person::Own, SAM] {
            assert!(app.year_inputs(who, 2025).is_none(), "{who:?}");
        }
        let told = app.notices.text().unwrap();
        assert!(told.contains(OWN_FILE), "{told}");
        // Nothing is written over it.
        show_overtime_of(&mut app, 2025);
        type_adjustment(&mut app, Person::Own, new_in(2025));
        drop(app.handle(save(Person::Own)));
        assert_eq!(
            app.adjustment_forms.get(&Person::Own).map(typed),
            Some(new_in(2025))
        );
        assert_eq!(read(dir, FACTS), facts);
        if is_damaged {
            assert_eq!(read(dir, OWN_FILE), b"{");
            std::fs::remove_file(&file).unwrap();
        } else {
            std::fs::remove_dir(&file).unwrap();
        }
        std::fs::write(&file, contents).unwrap();
        drop(app.update(Message::Pensum(PensumMsg::TryAgain)));
        for who in [Person::Own, SAM] {
            assert_eq!(counted(&app, who), Some(2.0), "{who:?}");
            assert!(app.year_inputs(who, 2025).is_some(), "{who:?}");
        }
    }
    let dir = old_folder();
    let app = started_on(dir.path(), d(2025, 1, 15));
    assert_eq!(counted(&app, Person::Own), Some(0.0));
}
