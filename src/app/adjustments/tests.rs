//! The adjustments of the overtime, of the user and of the members of the team.

use super::super::harvest_stub::{
    NOBODY, connected, messages, numbers_of, show_overtime_of, type_adjustment,
};
use super::super::pensum::tests::{HISTORY, d, json, old_folder, read, started_on, state_of};
use super::super::setup::SetupReason;
use super::super::tests::team_member;
use super::super::{
    AccountRequest, ListEntry, NavMsg, OvertimeAdjustmentForm, OvertimeAdjustmentStore, Page,
    PensumMsg, SetupStep,
};
use super::*;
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

/// The open form of `who`.
fn form(app: &EasyHarvest, who: Person) -> Option<&OvertimeAdjustmentForm> {
    match who {
        Person::Own => app.overtime_adj_form.as_ref(),
        Person::Member(id) => app.team.adjustment_forms.get(&id),
    }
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
    // The first start brings the history up to date.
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
    /// Whether the overtime of the person is read again.
    is_read_again: bool,
    /// Whether the history says that the years after it are to be calculated again, and they are.
    follows: bool,
}

const NOTHING: Outcome = Outcome {
    is_saved: false,
    line: None,
    is_read_again: false,
    follows: false,
};
const DONE: Outcome = Outcome {
    is_saved: true,
    is_read_again: true,
    ..NOTHING
};
const DONE_WITH_YEARS: Outcome = Outcome {
    follows: true,
    ..DONE
};

const fn failed(line: &'static str) -> Outcome {
    Outcome {
        line: Some(line),
        ..NOTHING
    }
}

const NOT_OWN: Outcome = failed("Failed to save adjustments");
const NOT_TEAM: Outcome = failed("Failed to save team settings");
const NOT_HISTORY: Outcome = failed("Failed to save the pensum history");

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Save,
    Delete,
}

/// The file of the person or the pensum history cannot be written: a folder has its name. For a
/// member only an adjustment of this year can be saved.
#[tokio::test]
async fn an_adjustment_is_saved_with_all_that_follows_or_nothing_is() {
    use Action::{Delete, Save};
    let cases = [
        // With all files, without that of the person, without the history.
        (Person::Own, Save, 2025, [DONE, NOT_OWN, DONE]),
        (
            Person::Own,
            Save,
            2024,
            [DONE_WITH_YEARS, NOT_OWN, NOT_HISTORY],
        ),
        (Person::Own, Delete, 2025, [DONE, NOT_OWN, DONE]),
        (
            Person::Own,
            Delete,
            2024,
            [DONE_WITH_YEARS, NOT_OWN, NOT_HISTORY],
        ),
        (SAM, Save, 2025, [DONE, NOT_TEAM, DONE]),
        (SAM, Save, 2024, [NOTHING; 3]),
        (SAM, Delete, 2025, [DONE, NOT_TEAM, DONE]),
        (SAM, Delete, 2024, [DONE_WITH_YEARS, NOT_TEAM, NOT_HISTORY]),
    ];
    for (who, action, year, outcomes) in cases {
        let file = if who == SAM { TEAM_FILE } else { OWN_FILE };
        for (locked, outcome) in [None, Some(file), Some(HISTORY)].into_iter().zip(outcomes) {
            let what = format!("{who:?} {action:?} {year}, locked: {locked:?}");
            assert_outcome((who, action, year), locked, outcome, &what).await;
        }
    }
}

async fn assert_outcome(
    (who, action, year): (Person, Action, i32),
    locked: Option<&str>,
    outcome: Outcome,
    what: &str,
) {
    let dir = old_folder();
    let dir = dir.path();
    let mut app = both_with_cake(dir, year);
    let history = read(dir, HISTORY);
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
    let task = app.handle(match action {
        Action::Save => save(who),
        Action::Delete => delete(who, cake_of(year)),
    });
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

    assert_eq!(app.is_carryover_updating(who), outcome.follows, "{what}");
    let is_same = read(dir, HISTORY) == history;
    assert_eq!(is_same, !outcome.follows, "{what}");

    for person in [Person::Own, SAM] {
        let closes = person == who && action == Action::Save && outcome.is_saved;
        let open = form(&app, person);
        let expected = (!closes).then_some(new_in(year));
        assert_eq!(open.map(typed), expected, "{what}: {person:?}");
        // Only the wrong date is said in the form.
        let error = open.and_then(|form| form.error.as_deref());
        let is_refused = (person, action, year) == (SAM, Action::Save, 2024) && person == who;
        let expected = is_refused.then_some("Date must be in year 2025.");
        assert_eq!(error, expected, "{what}: {person:?}");
    }

    for message in messages(task).await {
        if matches!(message, Message::Stats(_) | Message::Team(_)) {
            drop(app.handle(message));
        }
    }
    let after = numbers_of(&app, requests);
    let is_read_again = [0, 1].map(|request| after[request] > before[request]);
    let expected = [Person::Own, SAM].map(|person| person == who && outcome.is_read_again);
    assert_eq!(is_read_again, expected, "{what}");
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
        let own = form(&app, Person::Own).map(typed);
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
    let error = form(&app, SAM).unwrap().error.as_deref();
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
    assert!(form(&app, glados).is_some());
    drop(app.update(delete(glados, 0)));
    assert_eq!(state_of(dir.path()), []);
}

/// The pages are not there, and nothing is written into the data folder.
#[test]
fn nobody_gets_an_adjustment_while_the_setup_is_open() {
    let dir = old_folder();
    let dir = dir.path();
    let mut app = started_on(dir, d(2025, 1, 15));
    app.setup.step = Some(SetupStep::Work);
    app.setup.reason = SetupReason::First;
    assert!(app.is_setup_open());
    let files = state_of(dir);
    for who in [Person::Own, SAM] {
        type_adjustment(&mut app, who, new_in(2025));
        assert!(form(&app, who).is_none(), "{who:?}");
        drop(app.update(save(who)));
    }
    assert_eq!(state_of(dir), files);
}
