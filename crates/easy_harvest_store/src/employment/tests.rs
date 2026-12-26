use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;
use crate::migrate::{create_writable, holds_data};
use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage};
use easy_harvest_core::state::employment::{
    CarriedVacation, DaysPerYear, Employment, Figure, FigureOrigin,
};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::time::Date;

fn pct(share: f64) -> Percentage {
    Percentage::new(share).unwrap()
}

fn date(month: u32) -> Date {
    Date::new(2026, month, 1).unwrap()
}

fn full_time() -> Employment {
    Employment {
        first_work_day: Date::new(2024, 3, 1),
        pensum: Pensum::constant(Percentage::FULL),
        vacation_days_per_year: DaysPerYear::constant(25),
        extra_vacation: ExtraVacationDays::default(),
        figures: BTreeMap::new(),
    }
}

fn typed(vacation_days: f64, overtime_hours: f64) -> Figure {
    Figure {
        origin: FigureOrigin::Typed,
        vacation: CarriedVacation::Days(vacation_days),
        overtime_hours,
    }
}

fn imported(vacation_days: f64, overtime_hours: f64) -> Figure {
    Figure {
        origin: FigureOrigin::Imported,
        ..typed(vacation_days, overtime_hours)
    }
}

fn typed_hours(holiday_hours: f64, overtime_hours: f64) -> Figure {
    Figure {
        vacation: CarriedVacation::Hours(holiday_hours),
        ..typed(0.0, overtime_hours)
    }
}

/// Everybody is `person`.
fn all_are(person: &Employment) -> Employments {
    Employments {
        own: Some(person.clone()),
        members: BTreeMap::from([(7, person.clone())]),
    }
}

/// A folder whose file holds a full-time user and member 7.
fn folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    Tracked::from(all_are(&full_time()))
        .save(dir.path())
        .unwrap();
    dir
}

fn loaded(dir: &Path) -> Tracked<Employments> {
    let (facts, file) = load(dir);
    assert!(matches!(file, EmploymentFile::Found), "{file:?}");
    facts
}

/// What two computers have read.
fn two(dir: &Path) -> [Tracked<Employments>; 2] {
    [(); 2].map(|()| loaded(dir))
}

fn write(dir: &Path, text: &str) {
    std::fs::write(dir.join(Employments::FILE_NAME), text).unwrap();
}

fn json_in(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(Employments::FILE_NAME)).unwrap()).unwrap()
}

fn everyone(facts: &mut Employments) -> [&mut Employment; 2] {
    let member = facts.members.get_mut(&7).unwrap();
    [facts.own.as_mut().unwrap(), member]
}

fn change(person: &mut Employment, month: u32, share: f64) {
    let percentage = pct(share);
    let changes = &mut person.pensum.changes;
    changes.insert(date(month), PensumChange { percentage });
}

// ── The file ─────────────────────────────────────────────────────────────────

#[test]
fn a_copy_is_kept_beside_the_file() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(back_up(dir.path()).unwrap(), None);
    let file = dir.path().join("employment.json");
    for (contents, name) in [
        ("Wheatley", "employment.json.before-setup"),
        ("Wheatley", "employment.json.before-setup"),
        ("GLaDOS", "employment.json.before-setup-2"),
    ] {
        std::fs::write(&file, contents).unwrap();
        let copy = back_up(dir.path()).unwrap().unwrap();
        assert_eq!(copy, dir.path().join(name));
        assert_eq!(std::fs::read_to_string(copy).unwrap(), contents);
    }
    let first = dir.path().join("employment.json.before-setup");
    assert_eq!(std::fs::read_to_string(first).unwrap(), "Wheatley");
}

#[test]
fn found_missing_and_unusable_are_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let (facts, file) = load(dir.path());
    assert!(matches!(file, EmploymentFile::Missing), "{file:?}");
    assert_eq!(*facts, Employments::default());

    // A file that holds nobody is still a file.
    write(dir.path(), r#"{"members": {}}"#);
    assert_eq!(*loaded(dir.path()), Employments::default());

    write(dir.path(), "damaged");
    let (_, file) = load(dir.path());
    let is_corrupt = matches!(file, EmploymentFile::Unusable(LoadProblem::Corrupt(_)));
    assert!(is_corrupt, "{file:?}");

    // Not text, so it cannot be read, like a file locked by a sync.
    std::fs::write(dir.path().join(Employments::FILE_NAME), [0xff, 0xfe]).unwrap();
    let (_, file) = load(dir.path());
    let is_unreadable = matches!(file, EmploymentFile::Unusable(LoadProblem::Unreadable(_)));
    assert!(is_unreadable, "{file:?}");
}

/// This version always writes them, so without one something is lost and not "nothing entered".
#[test]
fn a_file_without_a_key_that_is_always_there_is_not_used() {
    let whole = serde_json::to_value(all_are(&full_time())).unwrap();
    for path in [
        "/members",
        "/own/figures",
        "/own/pensum/changes",
        "/own/vacation_days_per_year/changes",
        "/members/7/figures",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut damaged = whole.clone();
        let (parent, key) = path.rsplit_once('/').unwrap();
        let parent = damaged.pointer_mut(parent).unwrap();
        assert!(parent.as_object_mut().unwrap().remove(key).is_some());
        write(dir.path(), &damaged.to_string());
        let (_, file) = load(dir.path());
        let is_unusable = matches!(file, EmploymentFile::Unusable(_));
        assert!(is_unusable, "{path}: {file:?}");
        assert_eq!(json_in(dir.path()), damaged);
    }
}

/// Only the user can say that it was not a newer version.
#[test]
fn a_file_that_is_not_understood_is_replaced_only_by_a_new_start() {
    let dir = tempfile::tempdir().unwrap();
    let incomplete = r#"{"own": null}"#;
    write(dir.path(), incomplete);
    let mut facts = Tracked::from(all_are(&full_time()));
    let refused = facts.save(dir.path()).unwrap_err();
    assert!(matches!(refused, StoreError::NotUnderstood { .. }));

    // A higher number says that a newer version has written it.
    let number = dir.path().join("schema.json");
    std::fs::write(&number, r#"{"version":2}"#).unwrap();
    let refused = facts.save_anew(dir.path()).unwrap_err();
    assert!(matches!(refused, StoreError::NewerFolder { found: 2 }));
    let text = std::fs::read_to_string(dir.path().join(Employments::FILE_NAME)).unwrap();
    assert_eq!(text, incomplete);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "no copy");

    std::fs::remove_file(&number).unwrap();
    let kept = facts.save_anew(dir.path()).unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(kept.backup.unwrap()).unwrap(),
        incomplete
    );
    assert_eq!(*loaded(dir.path()), all_are(&full_time()));
    // From here on it is a file like any other.
    change(facts.own.as_mut().unwrap(), 7, 0.8);
    assert!(facts.save(dir.path()).unwrap().is_none());
    assert_eq!(*loaded(dir.path()), *facts);
}

/// The file is whole, so it stays: a later version may allow what this one does not.
#[test]
fn a_file_with_a_percentage_out_of_range_is_not_used() {
    for share in [0.0, 1.5] {
        let dir = tempfile::tempdir().unwrap();
        let mut text = serde_json::to_value(all_are(&full_time())).unwrap();
        text["own"]["pensum"]["initial"] = share.into();
        write(dir.path(), &text.to_string());
        let (_, file) = load(dir.path());
        let is_unreadable = matches!(file, EmploymentFile::Unusable(LoadProblem::Unreadable(_)));
        assert!(is_unreadable, "{share}: {file:?}");
    }
}

/// Days taken over from hours have as many digits as a number can have.
#[test]
fn every_number_is_read_back_as_it_was_saved() {
    let days: Vec<_> = (1..=2000).map(|n| f64::from(n) / 656.0).collect();
    let dir = tempfile::tempdir().unwrap();
    let mut own = full_time();
    let figures = (1..).zip(&days);
    own.figures = figures.map(|(n, &d)| (n, imported(d, d))).collect();
    Tracked::from(all_are(&own)).save(dir.path()).unwrap();
    assert_eq!(*loaded(dir.path()), all_are(&own));
}

#[test]
fn the_file_is_data_and_moves_with_the_folder() {
    let dir = folder();
    assert!(holds_data(dir.path()).unwrap());
    let target = tempfile::tempdir().unwrap();
    let _copied = create_writable(target.path())
        .unwrap()
        .add_data_files(dir.path(), target.path())
        .unwrap();
    assert_eq!(json_in(target.path()), json_in(dir.path()));
}

// ── Two computers ────────────────────────────────────────────────────────────

#[test]
fn two_computers_change_different_facts_and_both_stay() {
    let dir = folder();
    let [mut a, mut b] = two(dir.path());
    let mut days = DaysPerYear::constant(25);
    days.enter(2026, 27, Some(2024));
    for person in everyone(&mut a) {
        person.first_work_day = Date::new(2023, 1, 1);
        change(person, 7, 0.8);
        person.figures.insert(2025, typed(3.0, 12.5));
        person.extra_vacation.add(2025, 5.0, "GLaDOS".into());
    }
    a.save(dir.path()).unwrap();
    for person in everyone(&mut b) {
        change(person, 10, 0.6);
        person.figures.insert(2026, typed_hours(8.2, -4.0));
        person.vacation_days_per_year = days.clone();
        person.extra_vacation.add(2026, 2.0, "cake".into());
    }
    b.save(dir.path()).unwrap();

    let mut expected = full_time();
    expected.first_work_day = Date::new(2023, 1, 1);
    change(&mut expected, 7, 0.8);
    change(&mut expected, 10, 0.6);
    let figures = [(2025, typed(3.0, 12.5)), (2026, typed_hours(8.2, -4.0))];
    expected.figures = figures.into();
    expected.vacation_days_per_year = days;
    let extra = &mut expected.extra_vacation;
    extra.add(2025, 5.0, "GLaDOS".into());
    extra.add(2026, 2.0, "cake".into());
    assert_eq!(*loaded(dir.path()), all_are(&expected));
    assert_eq!(*b, all_are(&expected));
}

/// One is in days and the other in hours: neither key of the other one may be left.
#[test]
fn the_last_save_of_a_figure_wins_as_a_whole() {
    let there = typed(5.0, -4.0);
    let figures = [
        (typed(3.0, 12.0), there),
        (typed_hours(24.6, 12.0), there),
        (typed(3.0, 12.0), typed_hours(24.6, 12.0)),
        (imported(5.0, 12.0), there),
        (typed(3.0, -4.0), there),
    ];
    for known in [None, Some(typed(5.0, 12.0)), Some(imported(3.0, -4.0))] {
        for (first, last) in figures {
            let dir = tempfile::tempdir().unwrap();
            let mut before = full_time();
            before.figures = known.map(|figure| (2026, figure)).into_iter().collect();
            Tracked::from(all_are(&before)).save(dir.path()).unwrap();
            let [mut a, mut b] = two(dir.path());
            for (facts, figure) in [(&mut a, first), (&mut b, last)] {
                for person in everyone(facts) {
                    person.figures.insert(2026, figure);
                }
                facts.save(dir.path()).unwrap();
            }
            for person in everyone(&mut loaded(dir.path())) {
                assert_eq!(person.figures[&2026], last, "{known:?}, {first:?}");
            }
        }
    }
}

/// The second one had found no file when it started.
#[test]
fn two_computers_import_the_same_person_and_one_entry_is_left() {
    let mut first = full_time();
    change(&mut first, 7, 0.8);
    first.figures = [(2025, imported(3.0, 12.5)), (2026, typed(1.0, 2.0))].into();
    first.extra_vacation.add(2026, 5.0, "GLaDOS".into());
    // Its settings are older, or the first one has already deleted a figure.
    let mut second = full_time();
    second.pensum.initial = pct(0.5);
    second.first_work_day = Date::new(2020, 1, 1);
    second.vacation_days_per_year = DaysPerYear::constant(20);
    let figures = [2024, 2025, 2026].map(|year| (year, typed_hours(41.0, 9.0)));
    second.figures = figures.into();

    let dir = tempfile::tempdir().unwrap();
    let mut late = load(dir.path()).0;
    Tracked::from(all_are(&first)).save(dir.path()).unwrap();
    let bytes = std::fs::read(dir.path().join(Employments::FILE_NAME)).unwrap();
    *late = all_are(&second);
    // Somebody only the second one knows.
    late.members.insert(8, second.clone());
    late.save(dir.path()).unwrap();
    let mut expected = all_are(&first);
    expected.members.insert(8, second);
    assert_eq!(*late, expected);
    assert_eq!(*loaded(dir.path()), expected);

    late.members.remove(&8);
    late.save(dir.path()).unwrap();
    let left = std::fs::read(dir.path().join(Employments::FILE_NAME)).unwrap();
    assert_eq!(left, bytes);
}

/// One deletes what the other one edits: the last save wins, for a change and for a whole member.
#[test]
fn deleted_here_and_edited_there_the_last_save_wins() {
    for deletes_first in [true, false] {
        let dir = folder();
        let mut before = loaded(dir.path());
        change(before.own.as_mut().unwrap(), 7, 0.8);
        before.save(dir.path()).unwrap();
        let [mut deleting, mut editing] = two(dir.path());
        let own = deleting.own.as_mut().unwrap();
        own.pensum.changes.remove(&date(7));
        deleting.members.remove(&7);
        change(editing.own.as_mut().unwrap(), 7, 0.6);
        change(editing.members.get_mut(&7).unwrap(), 9, 0.5);
        let edited = editing.clone();
        if deletes_first {
            deleting.save(dir.path()).unwrap();
            editing.save(dir.path()).unwrap();
            assert_eq!(*loaded(dir.path()), *edited);
        } else {
            editing.save(dir.path()).unwrap();
            deleting.save(dir.path()).unwrap();
            let left = loaded(dir.path());
            assert!(left.own.as_ref().unwrap().pensum.changes.is_empty());
            assert!(left.members.is_empty());
        }
    }
}

#[test]
fn a_field_of_a_newer_version_stays() {
    let dir = folder();
    let mut text = json_in(dir.path());
    text["from_v9"] = json!([1]);
    text["own"]["note"] = "n".into();
    text["own"]["pensum"]["changes"] = json!({
        "2026-07-01": {"percentage": 0.8, "weekly_hours": 40.0}
    });
    text["own"]["vacation_days_per_year"]["changes"] = json!({"2026": {"days": 27, "by": "Cave"}});
    text["own"]["figures"] = json!({
        "2025": {"origin": "typed", "vacation_days": 3.0, "overtime_hours": 1.0, "by": "GLaDOS"}
    });
    write(dir.path(), &text.to_string());
    let mut facts = loaded(dir.path());
    let own = facts.own.as_mut().unwrap();
    change(own, 7, 0.6);
    change(own, 10, 0.5);
    own.vacation_days_per_year.enter(2026, 28, None);
    own.figures.insert(2026, typed(2.0, 0.0));
    facts.save(dir.path()).unwrap();
    let mut expected = text;
    let own = &mut expected["own"];
    own["pensum"]["changes"]["2026-07-01"]["percentage"] = 0.6.into();
    own["pensum"]["changes"]["2026-10-01"] = json!({"percentage": 0.5});
    own["vacation_days_per_year"]["changes"]["2026"]["days"] = 28.into();
    own["figures"]["2026"] =
        json!({"origin": "typed", "vacation_days": 2.0, "overtime_hours": 0.0});
    assert_eq!(json_in(dir.path()), expected);
}

// ── Extra vacation days ──────────────────────────────────────────────────────

/// The extra vacation of the user and of member 7.
fn extra_of(facts: &Employments) -> [&ExtraVacationDays; 2] {
    let own = facts.own.as_ref().unwrap();
    [&own.extra_vacation, &facts.members[&7].extra_vacation]
}

fn give(facts: &mut Employments, days: f64) {
    for person in everyone(facts) {
        person.extra_vacation.add(2027, days, "gift".into());
    }
}

#[test]
fn extra_vacation_is_left_out_of_the_file_without_any() {
    let dir = folder();
    assert_eq!(json_in(dir.path())["own"].get("extra_vacation"), None);
    let mut facts = loaded(dir.path());
    let own = facts.own.as_mut().unwrap();
    own.extra_vacation.add(2027, 5.0, "gift".into());
    facts.save(dir.path()).unwrap();
    let saved = json_in(dir.path());
    assert_eq!(
        saved["own"]["extra_vacation"],
        json!({"next_id": 1, "years": {"2027": [{"id": 0, "days": 5.0, "note": "gift"}]}})
    );
    assert_eq!(saved["members"]["7"].get("extra_vacation"), None);
    assert_eq!(*loaded(dir.path()), *facts);
}

#[test]
fn the_first_extra_days_of_two_sessions_are_both_kept() {
    let dir = folder();
    let (mut a, mut b) = (loaded(dir.path()), loaded(dir.path()));
    give(&mut a, 5.0);
    a.save(dir.path()).unwrap();
    give(&mut b, 2.0);
    b.save(dir.path()).unwrap();
    for extra in extra_of(&loaded(dir.path())) {
        let found: Vec<_> = extra.of_year(2027).iter().map(|e| (e.id, e.days)).collect();
        assert_eq!(found, [(0, 5.0), (1, 2.0)]);
        assert_eq!((extra.next_id, extra.total(2027)), (2, 7.0));
    }
}

#[test]
fn extra_days_added_there_stay_when_the_only_ones_are_deleted_here() {
    let dir = folder();
    let mut before = loaded(dir.path());
    give(&mut before, 5.0);
    before.save(dir.path()).unwrap();
    for adds_first in [true, false] {
        write(dir.path(), &serde_json::to_string(&*before).unwrap());
        let [mut deleting, mut adding] = [(); 2].map(|()| loaded(dir.path()));
        for person in everyone(&mut deleting) {
            assert!(person.extra_vacation.remove(0));
        }
        give(&mut adding, 2.0);
        let mut sessions = [deleting, adding];
        if adds_first {
            sessions.reverse();
        }
        for mut session in sessions {
            session.save(dir.path()).unwrap();
        }
        for extra in extra_of(&loaded(dir.path())) {
            let ids: Vec<_> = extra.of_year(2027).iter().map(|e| e.id).collect();
            assert_eq!((ids, extra.total(2027)), (vec![1], 2.0), "{adds_first}");
        }
    }
}

/// The third computer still shows the entry whose id the second one gave to its own.
#[test]
fn deleting_extra_days_never_hits_the_entry_of_another_session() {
    let dir = folder();
    let mut first = loaded(dir.path());
    give(&mut first, 1.0);
    first.save(dir.path()).unwrap();
    let mut second = loaded(dir.path());
    give(&mut first, 2.0);
    first.save(dir.path()).unwrap();
    let mut third = loaded(dir.path());
    for session in [&mut first, &mut third] {
        for person in everyone(session) {
            assert!(person.extra_vacation.remove(1));
        }
    }
    first.save(dir.path()).unwrap();
    give(&mut second, 4.0);
    second.save(dir.path()).unwrap();
    third.save(dir.path()).unwrap();
    for extra in extra_of(&loaded(dir.path())) {
        let found: Vec<_> = extra.of_year(2027).iter().map(|e| (e.id, e.days)).collect();
        assert_eq!(found, [(0, 1.0), (2, 4.0)]);
    }
}

/// What the running app has read is the best copy then.
#[test]
fn a_file_that_stays_away_is_written_anew_from_memory() {
    let dir = folder();
    let mut before = loaded(dir.path());
    give(&mut before, 5.0);
    before.save(dir.path()).unwrap();
    let mut here = loaded(dir.path());
    let file = dir.path().join(Employments::FILE_NAME);
    std::fs::remove_file(&file).unwrap();
    for person in everyone(&mut here) {
        change(person, 7, 0.8);
    }
    let refused = here.save(dir.path()).unwrap_err();
    assert!(matches!(refused, StoreError::Missing { .. }), "{refused:?}");
    assert!(!file.exists());

    here.wait_is_over();
    here.save(dir.path()).unwrap();
    let saved = loaded(dir.path());
    assert_eq!(*saved, *here);
    for extra in extra_of(&saved) {
        assert_eq!(extra.total(2027), 5.0, "of the file that is gone");
    }
}
