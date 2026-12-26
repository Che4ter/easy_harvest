//! A member removed on another computer while something of theirs is on its way here.

use super::form::{act, fill};
use super::two_files::while_locked;
use super::*;
use crate::app::NavMsg;

const GONE: &str = "Sam was removed on another computer, so nothing was changed for them.";

/// A folder with Sam, a change of theirs, an adjustment, and two computers that opened it.
fn two_computers() -> (tempfile::TempDir, EasyHarvest, EasyHarvest) {
    let dir = old_folder();
    edit(dir.path(), "team_settings.json", |team| {
        let adjustment =
            serde_json::json!({ "id": 0, "date": "2025-01-10", "hours": 1.0, "reason": "x" });
        team["members"][0]["overtime_adjustments"] =
            serde_json::json!({ "next_id": 1, "years": { "2025": [adjustment] } });
    });
    let mut app = started(dir.path());
    plan(&mut app, SAM, d(2025, 1, 10), 60.0);
    let [here, there] = [(); 2].map(|()| started(dir.path()));
    (dir, here, there)
}

fn remove_sam(app: &mut EasyHarvest) {
    send(app, Message::Team(TeamMsg::RemoveMember(9)));
}

/// Sam is in no file, and nothing of them is left in `app`.
fn assert_gone(dir: &Path, app: &EasyHarvest, what: &str) {
    let team = json(dir, "team_settings.json");
    assert_eq!(team["members"], serde_json::json!([]), "{what}");
    let history = json(dir, FACTS);
    assert_eq!(history["members"], serde_json::json!({}), "{what}");
    assert!(app.team_settings.members.is_empty(), "{what}");
    assert!(!app.pensum.is_list_busy(), "{what}");
    assert!(app.adjustment_forms.is_empty(), "{what}");
    assert!(app.team.first_work_day_inputs.is_empty(), "{what}");
}

#[test]
fn a_planned_change_that_comes_into_force_does_not_bring_them_back() {
    let (dir, mut here, mut there) = two_computers();
    plan(&mut here, SAM, d(2025, 1, 16), 70.0);
    remove_sam(&mut there);
    read_clock_on(&mut here, d(2025, 1, 16));
    assert_gone(dir.path(), &here, "midnight");
    assert_eq!(here.notices.text(), None);
}

#[test]
fn a_detected_first_work_day_is_dropped() {
    let (dir, mut here, mut there) = two_computers();
    remove_sam(&mut there);
    let detected = TeamMsg::FirstWorkDayDetected(9, Ok(Some(d(2023, 1, 1))));
    send(&mut here, Message::Team(detected));
    assert_gone(dir.path(), &here, "detected");
    assert_eq!(here.notices.text(), None);
}

/// What is pressed on a card, and pressing it.
type Press = (&'static str, fn(&mut EasyHarvest));

/// Everything that saves on their card.
#[test]
fn nothing_saved_on_their_card_brings_them_back() {
    let actions: [Press; 10] = [
        ("add a change", |app| {
            act(app, PensumMsg::AddOpen(SAM));
            fill(app, "01.08.2025", "70");
            act(app, PensumMsg::Save);
        }),
        ("edit a change", |app| {
            act(app, PensumMsg::EditOpen(SAM, Row::From(d(2025, 1, 10))));
            act(app, PensumMsg::PercentageChanged("70".into()));
            act(app, PensumMsg::Save);
        }),
        ("delete a change", |app| {
            act(
                app,
                PensumMsg::DeleteAsk(SAM, ListEntry::PensumChange(d(2025, 1, 10))),
            );
            act(app, PensumMsg::Delete(SAM, d(2025, 1, 10)));
        }),
        ("save the first work day", |app| {
            let typed = TeamMsg::FirstWorkDayInputChanged(9, "01.02.2024".into());
            send(app, Message::Team(typed));
            send(app, Message::Team(TeamMsg::FirstWorkDaySave(9)));
        }),
        ("delete a carryover", |app| {
            send(app, Message::Team(TeamMsg::CarryoverDelete(9, 2025)));
        }),
        ("recalculate all", |app| {
            send(app, Message::Team(TeamMsg::CarryoverReset(9)));
        }),
        ("add an adjustment", |app| {
            for msg in [
                AdjustmentMsg::Open,
                AdjustmentMsg::DateChanged("10.01.2025".into()),
                AdjustmentMsg::HoursChanged("2".into()),
                AdjustmentMsg::ReasonChanged("y".into()),
                AdjustmentMsg::Save,
            ] {
                send(app, Message::Adjustment(SAM, msg));
            }
        }),
        ("add extra vacation days", |app| {
            for msg in [
                ExtraVacationMsg::Open(SAM),
                ExtraVacationMsg::YearChanged("2025".into()),
                ExtraVacationMsg::DaysChanged("5".into()),
                ExtraVacationMsg::NoteChanged("cake".into()),
                ExtraVacationMsg::Save,
            ] {
                send(app, Message::ExtraVacation(msg));
            }
        }),
        ("delete extra vacation days", |app| {
            send(
                app,
                Message::ExtraVacation(ExtraVacationMsg::Delete(SAM, 0)),
            );
        }),
        ("delete an adjustment", |app| {
            send(app, Message::Adjustment(SAM, AdjustmentMsg::Delete(0)));
        }),
    ];
    for (name, action) in actions {
        let (dir, mut here, mut there) = two_computers();
        remove_sam(&mut there);
        action(&mut here);
        assert_gone(dir.path(), &here, name);
        assert_eq!(here.notices.text().as_deref(), Some(GONE), "{name}");
    }
}

/// Another save of the team notices it while something is typed for them.
#[test]
fn an_open_form_of_theirs_is_closed_and_says_so() {
    for open in [
        Message::Pensum(PensumMsg::AddOpen(SAM)),
        Message::Adjustment(SAM, AdjustmentMsg::Open),
    ] {
        let (dir, mut here, mut there) = two_computers();
        here.settings.team_lead_mode = true;
        send(&mut here, open);
        assert!(here.must_update_wait(), "it is open");
        remove_sam(&mut there);
        here.team.add_form.id_input = "10".into();
        here.team.add_form.name_input = "Kim".into();
        send(&mut here, Message::Team(TeamMsg::AddMember));
        assert!(!here.must_update_wait());
        assert!(!here.pensum.is_list_busy());
        assert_eq!(here.notices.text().as_deref(), Some(GONE));
        let members = &json(dir.path(), "team_settings.json")["members"];
        assert_eq!(members.as_array().unwrap().len(), 1);
        assert_eq!(members[0]["display_name"], "Kim");
    }

    // The form of somebody else stays.
    let (_dir, _, mut there) = two_computers();
    remove_sam(&mut there);
    act(&mut there, PensumMsg::AddOpen(Person::Own));
    there.save_team_or_warn();
    assert!(there.pensum_form(Person::Own).is_some());
    assert_eq!(there.notices.text(), None);
}

#[test]
fn viewing_them_ends() {
    let (_dir, mut here, mut there) = two_computers();
    here.impersonating = Some(9);
    here.page = Page::Stats;
    remove_sam(&mut there);
    here.notices.add(Topic::Files, "Something else");
    send(&mut here, Message::TrayToggle);
    assert_eq!(here.impersonating, None);
    assert_eq!(here.page, Page::Stats);
    assert_eq!(here.notices.text().as_deref(), Some("Something else"));
}

/// Whether Sam has an entry in the facts file.
fn is_in_file(dir: &Path) -> bool {
    json(dir, FACTS)["members"].get("9").is_some()
}

/// The save of an own change is the first look at the files after that.
#[test]
fn a_member_removed_there_does_not_come_back_with_an_own_change() {
    let actions: [Press; 3] = [
        ("delete a carryover", |app| {
            app.on_carryover_delete(Person::Own, 2025);
        }),
        ("save the pensum", |app| {
            drop(set_in_force(app, Person::Own, "70"));
        }),
        ("save twice", |app| {
            plan(app, Person::Own, d(2025, 2, 1), 70.0);
            plan(app, Person::Own, d(2025, 3, 1), 60.0);
        }),
    ];
    for (name, action) in actions {
        for is_team_late in [false, true] {
            let (dir, mut here, mut there) = two_computers();
            let file = dir.path().join("team_settings.json");
            let old_team = std::fs::read(&file).unwrap();
            remove_sam(&mut there);
            let new_team = std::fs::read(&file).unwrap();
            if is_team_late {
                std::fs::write(&file, old_team).unwrap();
            }
            action(&mut here);
            let what = format!("{name}, {is_team_late}");
            assert!(!is_in_file(dir.path()), "{what}");
            assert_eq!(here.facts_of(SAM), None, "{what}");
            here.follow_other_computers();
            assert!(!is_in_file(dir.path()), "{what}: a look");
            std::fs::write(&file, new_team).unwrap();
            here.follow_other_computers();
            assert_gone(dir.path(), &here, &what);
        }
    }
}

/// Two saves here before the team is read again.
#[test]
fn an_entry_written_back_goes_as_soon_as_they_are_found_gone() {
    let (dir, mut here, mut there) = two_computers();
    remove_sam(&mut there);
    assert!(!is_in_file(dir.path()));
    plan(&mut here, Person::Own, d(2025, 2, 1), 70.0);
    plan(&mut here, Person::Own, d(2025, 3, 1), 60.0);
    read_clock_on(&mut here, d(2025, 1, 16));
    assert_gone(dir.path(), &here, "midnight");
    assert_eq!(here.notices.text(), None);
}

/// The team is saved and the entry cannot be deleted yet: each look tries it again.
#[test]
fn a_removal_whose_entry_could_not_be_deleted_is_tried_again() {
    let (dir, mut here, _) = two_computers();
    while_locked(dir.path(), FACTS, || remove_sam(&mut here));
    assert!(here.team_settings.members.is_empty());
    let told = here.notices.text().unwrap();
    assert!(told.starts_with("Failed to save employment.json"), "{told}");
    assert!(is_in_file(dir.path()));
    here.follow_other_computers();
    assert_gone(dir.path(), &here, "a look");
    assert_eq!(here.notices.text(), None);
}

/// Kim is added on the other computer and gets two changes. The facts are synced first, and this
/// app saves its own before the team file is there.
#[test]
fn facts_that_arrive_before_the_team_file_are_kept() {
    let kim = Person::Member(10);
    for is_restarted in [false, true] {
        let (dir, mut here, mut there) = two_computers();
        let file = dir.path().join("team_settings.json");
        let old_team = std::fs::read(&file).unwrap();
        there.team.add_form.id_input = "10".into();
        there.team.add_form.name_input = "Kim".into();
        send(&mut there, Message::Team(TeamMsg::AddMember));
        plan(&mut there, kim, d(2025, 1, 10), 80.0);
        plan(&mut there, kim, d(2025, 6, 1), 60.0);
        let new_team = std::fs::read(&file).unwrap();
        let entry = json(dir.path(), FACTS)["members"]["10"].clone();

        std::fs::write(&file, old_team).unwrap();
        if is_restarted {
            here = started(dir.path());
        }
        for month in [2, 3] {
            send(&mut here, Message::Nav(NavMsg::PageChanged(Page::Stats)));
            plan(&mut here, Person::Own, d(2025, month, 1), 70.0);
            let kept = &json(dir.path(), FACTS)["members"]["10"];
            assert_eq!(*kept, entry, "restarted {is_restarted}");
        }
        assert!(here.team_settings.member(10).is_none());

        std::fs::write(&file, new_team).unwrap();
        send(&mut here, Message::Nav(NavMsg::PageChanged(Page::Stats)));
        let changes = &here.facts_of(kim).unwrap().pensum.changes;
        let shares: Vec<_> = changes
            .iter()
            .map(|(&day, change)| (day, change.percentage.share()))
            .collect();
        assert_eq!(shares, [(d(2025, 1, 10), 0.8), (d(2025, 6, 1), 0.6)]);
    }
}

/// The team file is missing, damaged or only half synced: nobody was removed.
#[test]
fn a_team_file_that_cannot_be_read_removes_nobody() {
    for damage in [None, Some("{ \"members\": ["), Some("")] {
        for is_restarted in [false, true] {
            let (dir, mut here, _) = two_computers();
            let file = dir.path().join("team_settings.json");
            match damage {
                Some(text) => std::fs::write(&file, text).unwrap(),
                None => std::fs::remove_file(&file).unwrap(),
            }
            if is_restarted {
                here = started(dir.path());
                assert!(here.team_settings.members.is_empty());
            }
            read_clock_on(&mut here, d(2025, 1, 16));
            for percent in [70.0, 60.0] {
                let percentage = pct(percent);
                drop(
                    here.change_facts(Person::Own, |own| own.pensum = Pensum::constant(percentage)),
                );
                let sam = &json(dir.path(), FACTS)["members"]["9"];
                let share = &sam["pensum"]["changes"]["2025-01-10"]["percentage"];
                assert_eq!(*share, 0.6, "{damage:?} {is_restarted}");
            }
        }
    }
}

/// A half synced file is not written over because somebody is gone, and their entry in one that
/// arrives later stays there and counts nowhere.
#[test]
fn a_file_that_cannot_be_read_waits() {
    let (dir, mut here, mut there) = two_computers();
    let file = dir.path().join(FACTS);
    // With Sam, as a computer that did not know of the removal writes it.
    let synced = std::fs::read_to_string(&file).unwrap();
    remove_sam(&mut there);
    std::fs::write(&file, half_of(&synced)).unwrap();
    read_clock_on(&mut here, d(2025, 1, 16));
    assert!(here.team_settings.members.is_empty());
    let left = std::fs::read_to_string(&file).unwrap();
    assert_eq!(left, half_of(&synced));
    std::fs::write(&file, &synced).unwrap();
    send(&mut here, Message::Nav(NavMsg::PageChanged(Page::Stats)));
    plan(&mut here, Person::Own, d(2025, 2, 1), 70.0);
    assert!(is_in_file(dir.path()));
    assert!(here.team_settings.members.is_empty());
}

/// Removed here while the facts cannot be used: the entry goes once they can be.
#[test]
fn a_member_removed_without_usable_facts_leaves_them_later() {
    let (dir, _, _) = two_computers();
    let file = dir.path().join(FACTS);
    let synced = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, half_of(&synced)).unwrap();
    let mut here = started(dir.path());
    assert!(!here.has_usable_facts());
    remove_sam(&mut here);
    std::fs::write(&file, synced).unwrap();
    act(&mut here, PensumMsg::TryAgain);
    assert_gone(dir.path(), &here, "try again");
}
