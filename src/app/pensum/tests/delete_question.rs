//! The question before an entry of a list is deleted: extra vacation days, overtime adjustments and
//! carryovers, of the user and of a member, and a planned vacation.

use super::form::{act, fill};
use super::*;
use crate::app::drawn::{Drawn, Picture, double_click, draw, drawn_on, place, room_on_the_right};
use crate::app::harvest_stub::{Request, answer_to, finish, run, stub};
use crate::app::{AccountRequest, EntryMsg, NavMsg, ProjectTrackingMsg, StatsMsg};
use easy_harvest_core::models::ApprovalStatus;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};
use easy_harvest_core::state::templates::EntryTemplate;
use iced::Rectangle;

mod other_computers;

/// A note that needs more lines beside a question than without one.
const LONG: &str = "Ten years of watching ten thousand test subjects, most of them asleep, without a single day off";

/// A list with two entries, 0 and 1, on the page where they are shown.
pub(super) struct List {
    pub(super) name: &'static str,
    page: Page,
    who: Person,
    /// What the button says that asks.
    button: &'static str,
    entry: fn(u64) -> ListEntry,
    delete: fn(u64) -> Message,
    left: fn(&EasyHarvest) -> usize,
}

pub(super) fn lists() -> [List; 8] {
    [
        List {
            name: "extra vacation days",
            page: Page::Vacation,
            who: Person::Own,
            button: "Delete",
            entry: ListEntry::ExtraVacation,
            delete: |id| Message::ExtraVacation(ExtraVacationMsg::Delete(Person::Own, id)),
            left: |app| app.extra_vacation(Person::Own).unwrap().of_year(2025).len(),
        },
        List {
            name: "own adjustments",
            page: Page::Stats,
            who: Person::Own,
            button: "Delete",
            entry: ListEntry::Adjustment,
            delete: |id| Message::Adjustment(Person::Own, AdjustmentMsg::Delete(id)),
            left: |app| app.overtime_adjustments.adjustments_for(2025).len(),
        },
        List {
            name: "adjustments of a member",
            page: Page::Settings,
            who: SAM,
            button: "\u{d7}",
            entry: ListEntry::Adjustment,
            delete: |id| Message::Adjustment(SAM, AdjustmentMsg::Delete(id)),
            left: |app| {
                let sam = app.team_settings.member(9).unwrap();
                sam.overtime_adjustments.adjustments_for(2025).len()
            },
        },
        List {
            name: "own carryovers",
            page: Page::Settings,
            who: Person::Own,
            button: "\u{d7}",
            entry: |id| ListEntry::Carryover(carried_into(id)),
            delete: |id| Message::Settings(SettingsMsg::CarryoverDelete(carried_into(id))),
            left: |app| app.facts_of(Person::Own).unwrap().figures.len(),
        },
        List {
            name: "carryovers of a member",
            page: Page::Settings,
            who: SAM,
            button: "\u{d7}",
            entry: |id| ListEntry::Carryover(carried_into(id)),
            delete: |id| Message::Team(TeamMsg::CarryoverDelete(9, carried_into(id))),
            left: |app| app.facts_of(SAM).unwrap().figures.len(),
        },
        List {
            name: "planned vacation",
            page: Page::Vacation,
            who: Person::Own,
            button: "\u{d7}",
            entry: |id| ListEntry::Booking(booked(id)),
            // As if Harvest had deleted it at once.
            delete: |id| Message::Vacation(VacationMsg::EntryDeleted(booked(id), Ok(()))),
            left: |app| app.vacation.entries.len(),
        },
        List {
            name: "manual budgets",
            page: Page::ProjectTracking,
            who: Person::Own,
            button: "Delete",
            entry: ListEntry::Budget,
            delete: |id| Message::ProjectTracking(ProjectTrackingMsg::DeleteBudget(id)),
            left: |app| app.project_tracking.budgets.budgets_for(2025).len(),
        },
        List {
            name: "templates",
            page: Page::Settings,
            who: Person::Own,
            button: "\u{d7}",
            entry: |id| ListEntry::Template(place_of(id)),
            delete: |id| Message::Settings(SettingsMsg::TemplateDelete(place_of(id))),
            left: |app| app.templates.entries.len(),
        },
    ]
}

/// The newest carryover is the first one.
fn carried_into(id: u64) -> i32 {
    if id == 0 { 2025 } else { 2024 }
}

fn booked(id: u64) -> i64 {
    if id == 0 { 1 } else { 2 }
}

fn place_of(id: u64) -> usize {
    usize::try_from(id).unwrap()
}

/// The page of `list` in a folder where every list has two entries in 2025.
pub(super) fn opened(dir: &Path, list: &List) -> EasyHarvest {
    let adjustment =
        |id| serde_json::json!({ "id": id, "date": "2025-01-10", "hours": 1.0, "reason": LONG });
    let adjustments =
        serde_json::json!({ "next_id": 2, "years": { "2025": [adjustment(0), adjustment(1)] } });
    std::fs::write(
        dir.join("overtime_adjustments.json"),
        adjustments.to_string(),
    )
    .unwrap();
    edit(dir, "team_settings.json", |team| {
        team["members"][0]["overtime_adjustments"] = adjustments;
    });
    let carryover = |days: f64| serde_json::json!({ "holiday_hours": days * 8.2, "overtime_hours": 1.0, "is_user_defined": true });
    let carryovers = serde_json::json!({ "2024": carryover(2.0), "2025": carryover(3.0) });
    edit(dir, "settings.json", |settings| {
        settings["carryover"] = carryovers.clone();
    });
    edit(dir, "team_settings.json", |team| {
        team["members"][0]["carryover"] = carryovers;
    });
    let mut app = started(dir);
    app.vacation.entries = vec![
        entry(1, "2025-10-01", 8.0, 99, false),
        entry(2, "2025-10-02", 8.0, 99, false),
    ];
    app.overtime_adjustments = Tracked::<
        easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore,
    >::load(dir)
    .0;
    app.write_facts_with(|history| {
        let extra = &mut entry_mut(history, Person::Own).unwrap().extra_vacation;
        extra.add(2025, 5.0, LONG.into());
        extra.add(2025, 1.0, "cake".into());
    })
    .unwrap();
    let budgets = [0, 1].map(|id| ProjectBudget {
        id,
        name: LONG.into(),
        budget_hours: 50.0,
        project_ids: vec![10],
        task_ids: Vec::new(),
        scope: BudgetScope::Me,
    });
    let own = app.project_tracking.budgets.budgets_for_mut(2025);
    own.extend(budgets);
    app.templates.entries.extend([0, 1].map(|_| EntryTemplate {
        label: LONG.into(),
        project_id: 10,
        task_id: 1,
        hours: "1:30".into(),
        notes: LONG.into(),
    }));
    app.page = list.page.clone();
    app.vacation.year = 2025;
    assert_eq!(app.stats.year(), 2025);
    app.project_tracking.year = 2025;
    app
}

pub(super) fn ask(app: &mut EasyHarvest, list: &List, id: u64) {
    let question = PensumMsg::DeleteAsk(list.who, (list.entry)(id));
    send(app, Message::Pensum(question));
}

fn is_asked(app: &EasyHarvest, list: &List, id: u64) -> bool {
    app.is_asking_to_delete(list.who, (list.entry)(id))
}

#[test]
fn it_stands_in_the_row_until_it_is_answered() {
    for list in lists() {
        let dir = old_folder();
        let mut app = opened(dir.path(), &list);
        let before = (list.left)(&app);
        ask(&mut app, &list, 0);
        let asked = [0, 1].map(|id| is_asked(&app, &list, id));
        assert_eq!(asked, [true, false], "{}", list.name);
        assert_eq!((list.left)(&app), before, "{}", list.name);
        send(&mut app, Message::Pensum(PensumMsg::DeleteCancel));
        assert!(!is_asked(&app, &list, 0), "{}", list.name);

        ask(&mut app, &list, 0);
        send(&mut app, (list.delete)(0));
        assert_eq!((list.left)(&app), before - 1, "{}", list.name);
        assert!(app.pensum.question.is_none(), "{}", list.name);
    }
}

#[tokio::test]
async fn clicking_on_removes_one_entry_and_asks_for_the_next() {
    for list in lists() {
        let dir = old_folder();
        let mut app = opened(dir.path(), &list);
        let before = shown(&app).await;
        let texts = |texts: &[String], wanted: &str| texts.iter().filter(|t| *t == wanted).count();
        assert_eq!(texts(&before, "Delete?"), 0, "{}", list.name);
        ask(&mut app, &list, 0);
        let asked = shown(&app).await;
        for text in ["Delete?", "Cancel", "Confirm"] {
            assert_eq!(texts(&asked, text), 1, "{} {text}: {asked:?}", list.name);
        }
        send(&mut app, (list.delete)(0));
        assert_eq!(texts(&shown(&app).await, "Delete?"), 0, "{}", list.name);
    }
}

/// The button `label` that stands in one line with `beside`: a form has a "Cancel" too.
fn button_beside(drawn: &Drawn, label: &str, beside: Rectangle) -> Rectangle {
    let mut found = drawn.buttons(label);
    found.retain(|found| (found.center_y() - beside.center_y()).abs() < 1.0);
    assert_eq!(found.len(), 1, "{label}: {:?}", drawn.texts);
    found[0]
}

/// Asks with `ask` and checks where the answers are. `button` is what was pressed. Returns the
/// texts before and after.
pub(super) async fn assert_cancel_is_under_the_pointer(
    app: &mut EasyHarvest,
    width: f32,
    button: &str,
    ask: Message,
) -> [Vec<(String, Rectangle)>; 2] {
    let id = iced::window::Id::unique();
    let size = iced::Size::new(width, 720.0);
    let before = draw(app.view(id), size).await;
    send(app, ask.clone());
    let after = draw(app.view(id), size).await;
    let pressed = before.buttons(button);
    let confirm = after.button("Confirm");
    let cancel = button_beside(&after, "Cancel", confirm);
    // As high as "Cancel" too: a box inside the button would be smaller than it.
    let is_covered = |old: &&Rectangle| {
        (old.height - cancel.height).abs() <= 1.0
            && old.x >= cancel.x - 0.5
            && old.x + old.width <= cancel.x + cancel.width + 0.5
            && (old.center_y() - cancel.center_y()).abs() < 0.5
    };
    let covered: Vec<_> = pressed.iter().filter(is_covered).collect();
    assert_eq!(
        covered.len(),
        1,
        "{ask:?} at {width}: {cancel:?} {pressed:?}"
    );
    assert!(
        !covered[0].intersects(&confirm),
        "{ask:?} at {width}: {confirm:?}"
    );
    [before.texts, after.texts]
}

/// The pixels of `picture` inside `place`, row by row.
fn pixels(picture: &Picture, place: Rectangle) -> Vec<&[[u8; 3]]> {
    let place = place.snap().unwrap();
    let [x, y, width, height] =
        [place.x, place.y, place.width, place.height].map(|n| usize::try_from(n).unwrap());
    let rows = picture[y..y + height].iter();
    rows.map(|row| &row[x..x + width]).collect()
}

/// How high the red button in `confirm` is drawn.
fn red_height(picture: &Picture, confirm: Rectangle) -> f32 {
    let and_around = Rectangle {
        y: confirm.y - 20.0,
        height: confirm.height + 40.0,
        ..confirm
    };
    let is_red = |&[red, green, _]: &[u8; 3]| red > 150 && green < 130;
    let rows = pixels(picture, and_around);
    let red = rows.iter().filter(|row| row.iter().any(is_red)).count();
    f32::from(u16::try_from(red).unwrap())
}

/// Two answers beside each other have one height, and the question has room on its left.
#[tokio::test]
async fn the_answers_are_equally_high() {
    for list in lists() {
        let dir = old_folder();
        let mut app = opened(dir.path(), &list);
        ask(&mut app, &list, 0);
        let size = iced::Size::new(480.0, 4000.0);
        let drawn = draw(app.view(iced::window::Id::unique()), size).await;
        let confirm = drawn.button("Confirm");
        let cancel = button_beside(&drawn, "Cancel", confirm);
        let height = red_height(&drawn.picture, confirm);
        assert!(
            (height - cancel.height).abs() <= 1.0,
            "{}: {height} {cancel:?}",
            list.name
        );

        let question = place(&drawn.texts, "Delete?");
        let mut around = drawn.around("Delete?").iter();
        let edge = around.find(|around| around.x < question.x - 0.5).unwrap().x;
        let before = Rectangle {
            x: edge,
            width: question.x - edge - 1.0,
            ..question
        };
        assert!(before.width >= 11.0, "{}: {before:?}", list.name);
        let mut around: Vec<_> = pixels(&drawn.picture, before).concat();
        around.dedup();
        assert_eq!(around.len(), 1, "{}: {around:?}", list.name);
    }
}

/// Half a badge beside the question looks broken. It keeps its place, so that nothing moves.
#[tokio::test]
async fn the_question_cuts_no_badge() {
    let [.., budgets, _] = lists();
    for width in [480.0, 520.0] {
        let dir = old_folder();
        let mut app = opened(dir.path(), &budgets);
        let own = app.project_tracking.budgets.budgets_for_mut(2025);
        for budget in own {
            budget.name = "Aperture Science, Test Chamber 17".into();
        }
        let size = iced::Size::new(width, 720.0);
        let id = iced::window::Id::unique();
        let has_text = |(texts, picture): &(Vec<(String, Rectangle)>, Picture)| {
            let badge = texts.iter().find(|(text, _)| text == "Manual").unwrap().1;
            let left = Rectangle {
                width: 14.0,
                ..badge
            };
            let is_muted = |[_, green, _]: &[u8; 3]| *green > 90;
            pixels(picture, left).concat().iter().any(is_muted)
        };
        assert!(has_text(&drawn_on(app.view(id), size).await));
        ask(&mut app, &budgets, 0);
        assert!(!has_text(&drawn_on(app.view(id), size).await), "{width}");
        ask(&mut app, &budgets, 1);
        assert!(has_text(&drawn_on(app.view(id), size).await), "{width}");
    }
}

/// A second click where the first one was cancels, and no text moves under the pointer.
#[tokio::test]
async fn cancel_is_where_the_button_was() {
    for list in lists() {
        for width in [480.0, 520.0] {
            let dir = old_folder();
            let mut app = opened(dir.path(), &list);
            for id in [0, 1] {
                let ask = Message::Pensum(PensumMsg::DeleteAsk(list.who, (list.entry)(id)));
                let [before, after] =
                    assert_cancel_is_under_the_pointer(&mut app, width, list.button, ask).await;
                let moved = before.iter().find(|text| !after.contains(text));
                assert_eq!(moved, None, "{} at {width}", list.name);
                send(&mut app, Message::Pensum(PensumMsg::DeleteCancel));
            }
        }
    }
}

#[tokio::test]
async fn cancel_is_where_the_button_of_a_pensum_change_was() {
    for who in [Person::Own, SAM] {
        for width in [480.0, 520.0] {
            let dir = old_folder();
            let mut app = started(dir.path());
            app.page = Page::Settings;
            let change = d(2025, 6, 1);
            plan(&mut app, who, change, 60.0);
            let ask = Message::Pensum(PensumMsg::DeleteAsk(who, ListEntry::PensumChange(change)));
            assert_cancel_is_under_the_pointer(&mut app, width, "Delete", ask).await;
        }
    }
}

#[tokio::test]
async fn cancel_is_where_the_button_of_a_booking_on_the_day_page_was() {
    for width in [480.0, 520.0] {
        let dir = old_folder();
        let mut app = started(dir.path());
        app.page = Page::Day;
        let mut booking = entry(7, "2025-01-15", 1.0, 1, false);
        booking.notes = Some(LONG.into());
        app.entries = vec![booking];
        let ask = Message::Pensum(PensumMsg::DeleteAsk(Person::Own, ListEntry::DayEntry(7)));
        assert_cancel_is_under_the_pointer(&mut app, width, "Delete", ask).await;
    }
}

/// It removes more than any other "\u{d7}", so the question says so.
#[tokio::test]
async fn removing_a_member_asks_first() {
    for name in ["Wheatley", LONG] {
        for width in [480.0, 520.0] {
            let dir = old_folder();
            let mut app = started(dir.path());
            app.page = Page::Settings;
            app.team_settings.member_mut(9).unwrap().display_name = name.into();
            let ask = Message::Pensum(PensumMsg::DeleteAsk(SAM, ListEntry::Member));
            let [_, after] =
                assert_cancel_is_under_the_pointer(&mut app, width, "\u{d7}", ask).await;
            let question = format!("Remove {name} and everything entered for them?");
            let question = place(&after, &question);
            // As much room right of it as left.
            assert!(
                room_on_the_right(question, question.x, width),
                "{question:?}"
            );
        }
    }

    let dir = old_folder();
    let mut app = started(dir.path());
    let ask = PensumMsg::DeleteAsk(SAM, ListEntry::Member);
    act(&mut app, ask);
    assert!(app.team_settings.member(9).is_some());
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert!(app.team_settings.member(9).is_none());
    assert!(app.pensum.question.is_none());
}

/// A page with tomorrow's vacation of the user, on 15 January 2025.
fn tomorrow(dir: &Path) -> EasyHarvest {
    let mut app = started(dir);
    app.page = Page::Vacation;
    app.vacation.entries = vec![entry(2, "2025-01-16", 8.2, 99, false)];
    app
}

/// They work 80 %.
const HOURS: &str = "1.25 days  (8.20h)";

/// From midnight on the vacation is used and cannot be deleted here any more.
#[tokio::test]
async fn a_row_keeps_its_hours_when_the_day_comes_meanwhile() {
    let dir = old_folder();
    let mut app = tomorrow(dir.path());
    let ask = PensumMsg::DeleteAsk(Person::Own, ListEntry::Booking(2));
    act(&mut app, ask);
    assert!(shown(&app).await.iter().any(|text| text == "Delete?"));
    read_clock_on(&mut app, d(2025, 1, 16));
    let entries = app.vacation.entries.clone();
    let answer = Message::Vacation(VacationMsg::EntriesLoaded(Ok(entries)));
    let answer = answer_to(&app, AccountRequest::Vacation, answer);
    send(&mut app, answer);
    let texts = shown(&app).await;
    assert!(texts.iter().any(|text| text == HOURS), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Delete?"), "{texts:?}");
    assert!(app.pensum.question.is_none());
}

/// Whether a row of the vacation page has a "\u{d7}".
async fn can_delete(app: &EasyHarvest) -> bool {
    shown(app).await.iter().any(|text| text == "\u{d7}")
}

#[tokio::test]
async fn a_planned_vacation_is_deleted_in_harvest_with_one_request() {
    let dir = old_folder();
    let (url, log) = stub(|_, _| (200, String::new()));
    let mut app = tomorrow(dir.path());
    app.client = Some(client(&url));
    app.vacation
        .entries
        .insert(0, entry(1, "2025-01-20", 8.2, 99, false));
    let delete = || Message::Vacation(VacationMsg::DeleteEntry(2));
    act(
        &mut app,
        PensumMsg::DeleteAsk(Person::Own, ListEntry::Booking(2)),
    );
    let request = app.update(delete());
    assert!(app.pensum.question.is_none());
    assert_eq!(app.update(delete()).units(), 0, "it is on its way");
    finish(&mut app, request).await;
    let sent: Vec<_> = log.all().iter().map(Request::line).collect();
    assert_eq!(sent, ["DELETE /time_entries/2"]);
    let left: Vec<_> = app.vacation.entries.iter().map(|e| e.id).collect();
    assert_eq!(left, [1]);
}

/// Harvest would delete the submitted one, but the app promises not to change it.
#[tokio::test]
async fn a_vacation_that_is_locked_or_submitted_has_no_button() {
    let dir = old_folder();
    let mut app = tomorrow(dir.path());
    assert!(can_delete(&app).await);
    let status = |app: &mut EasyHarvest, is_locked, status| {
        for entry in &mut app.vacation.entries {
            (entry.is_locked, entry.approval_status) = (is_locked, status);
        }
    };
    status(&mut app, true, Some(ApprovalStatus::Approved));
    assert!(!can_delete(&app).await);
    status(&mut app, false, Some(ApprovalStatus::Submitted));
    assert!(!can_delete(&app).await);
    status(&mut app, false, Some(ApprovalStatus::Unsubmitted));
    assert!(can_delete(&app).await);
}

/// Without an answer nobody knows whether it is gone; after a failure it can be tried again.
#[tokio::test]
async fn a_vacation_has_no_button_while_harvest_deletes_it() {
    let dir = old_folder();
    let (url, log) = stub(|_, _| (500, String::new()));
    let mut app = tomorrow(dir.path());
    app.client = Some(client(&url));
    assert!(can_delete(&app).await);
    let delete = || Message::Vacation(VacationMsg::DeleteEntry(2));
    let request = app.update(delete());
    assert!(!can_delete(&app).await);
    assert!(shown(&app).await.iter().any(|text| text == HOURS));
    finish(&mut app, request).await;
    assert!(can_delete(&app).await);
    assert!(app.notices.text().is_some());
    run(&mut app, delete()).await;
    assert_eq!(log.count("DELETE"), 2);
}

/// The same request on the day page.
#[tokio::test]
async fn a_booking_is_deleted_once_until_harvest_answers() {
    let dir = old_folder();
    let (url, log) = stub(|_, _| (200, String::new()));
    let mut app = started(dir.path());
    app.client = Some(client(&url));
    app.entries = vec![entry(7, "2025-01-15", 1.0, 1, false)];
    let delete = || Message::Entry(Box::new(EntryMsg::Delete(7)));
    let request = app.update(delete());
    assert_eq!(app.update(delete()).units(), 0);
    finish(&mut app, request).await;
    assert_eq!(log.count("DELETE"), 1);
    assert!(app.entries.is_empty());
}

/// Another computer deleted the entry, or it is not among the loaded ones any more.
#[test]
fn it_closes_when_its_entry_is_gone() {
    // The templates are read once, so none goes away by itself.
    for list in lists().into_iter().filter(|list| list.name != "templates") {
        let dir = old_folder();
        let mut app = opened(dir.path(), &list);
        for id in [1, 0] {
            ask(&mut app, &list, 0);
            match list.name {
                "planned vacation" => app.vacation.entries.retain(|e| e.id != booked(id)),
                _ => delete_elsewhere(&mut app, &list, id),
            }
            send(&mut app, Message::WorkDay(WorkDayMsg::Tick));
            assert_eq!(is_asked(&app, &list, 0), id == 1, "{} {id}", list.name);
        }
    }

    let dir = old_folder();
    let mut app = started(dir.path());
    let change = d(2025, 6, 1);
    plan(&mut app, SAM, change, 60.0);
    let question = PensumMsg::DeleteAsk(SAM, ListEntry::PensumChange(change));
    act(&mut app, question);
    assert!(app.pensum.question.is_some());
    app.write_facts_with(|history| {
        let changes = &mut entry_mut(history, SAM).unwrap().pensum.changes;
        changes.clear();
    })
    .unwrap();
    send(&mut app, Message::WorkDay(WorkDayMsg::Tick));
    assert!(app.pensum.question.is_none());
}

/// Removes entry `id` of `list` in memory, as when the file of another computer was taken over.
fn delete_elsewhere(app: &mut EasyHarvest, list: &List, id: u64) {
    let id_of = |a: &OvertimeAdjustment| a.id == id;
    match (list.entry)(id) {
        ListEntry::ExtraVacation(id) => {
            app.write_facts_with(|history| {
                entry_mut(history, Person::Own)
                    .unwrap()
                    .extra_vacation
                    .remove(id);
            })
            .unwrap();
        }
        ListEntry::Adjustment(_) if list.who == SAM => {
            let sam = app.team_settings.member_mut(9).unwrap();
            let theirs = sam.overtime_adjustments.adjustments_for_mut(2025);
            theirs.retain(|a| !id_of(a));
        }
        ListEntry::Adjustment(_) => {
            let own = app.overtime_adjustments.adjustments_for_mut(2025);
            own.retain(|a| !id_of(a));
        }
        ListEntry::Carryover(year) => {
            app.write_facts_with(|facts| {
                entry_mut(facts, list.who).unwrap().figures.remove(&year);
            })
            .unwrap();
        }
        ListEntry::Budget(id) => {
            let own = app.project_tracking.budgets.budgets_for_mut(2025);
            own.retain(|budget| budget.id != id);
        }
        other => panic!("{other:?} is in no list"),
    }
}

#[test]
fn it_closes_when_the_year_or_the_page_is_left() {
    for list in lists() {
        let leave = match list.page {
            Page::Vacation => Message::Vacation(VacationMsg::YearNext),
            Page::Stats => Message::Stats(StatsMsg::YearNext),
            Page::ProjectTracking => Message::ProjectTracking(ProjectTrackingMsg::YearNext),
            _ => Message::Nav(NavMsg::PageChanged(Page::Day)),
        };
        for leave in [leave, Message::Nav(NavMsg::PageChanged(Page::Team))] {
            let dir = old_folder();
            let mut app = opened(dir.path(), &list);
            ask(&mut app, &list, 0);
            send(&mut app, leave);
            assert!(app.pensum.question.is_none(), "{}", list.name);
        }
    }
}

/// Two clicks on the same point, at the speed of a double click.
#[tokio::test]
async fn a_double_click_deletes_nothing() {
    for list in lists() {
        let dir = old_folder();
        let mut app = opened(dir.path(), &list);
        let before = (list.left)(&app);
        double_click(&mut app, list.button).await;
        assert_eq!((list.left)(&app), before, "{}", list.name);
        assert!(app.pensum.question.is_none(), "{}", list.name);
    }
}

/// The question is about a place, and now another template stands there.
#[test]
fn it_closes_when_the_templates_change_places() {
    let [.., templates] = lists();
    let dir = old_folder();
    let mut app = opened(dir.path(), &templates);
    ask(&mut app, &templates, 0);
    send(&mut app, Message::Settings(SettingsMsg::TemplateMoveUp(1)));
    assert!(app.pensum.question.is_none());
}

/// The user's entry 0 and the member's entry 0 are different rows.
#[tokio::test]
async fn it_is_not_asked_about_the_row_of_somebody_else() {
    let [_, own, sam, ..] = lists();
    let dir = old_folder();
    let mut app = opened(dir.path(), &sam);
    ask(&mut app, &own, 0);
    assert!(!is_asked(&app, &sam, 0));
    let texts = shown(&app).await;
    assert!(!texts.iter().any(|text| text == "Delete?"), "{texts:?}");
}

/// What is typed anywhere stays: the question is open beside the form.
#[tokio::test]
async fn it_closes_no_form() {
    let [_, own, sam, ..] = lists();
    let change = d(2025, 6, 1);
    for who in [Person::Own, SAM] {
        let dir = old_folder();
        let mut app = opened(dir.path(), &sam);
        plan(&mut app, SAM, change, 60.0);
        act(&mut app, PensumMsg::AddOpen(who));
        fill(&mut app, "01.08.2025", "70");
        let effect = app.pensum_effect();
        assert!(effect.is_some());
        for entry in [ListEntry::Adjustment(0), ListEntry::PensumChange(change)] {
            act(&mut app, PensumMsg::DeleteAsk(SAM, entry));
            assert_eq!(app.pensum_effect(), effect, "{who:?} {entry:?}");
            let texts = shown(&app).await;
            assert_eq!(texts.iter().filter(|t| *t == "Delete?").count(), 1);
            act(&mut app, PensumMsg::DeleteCancel);
            assert_eq!(app.pensum_effect(), effect, "{who:?} {entry:?}");
        }
        ask(&mut app, &sam, 0);
        send(&mut app, (sam.delete)(0));
        act(&mut app, PensumMsg::Delete(SAM, change));
        let form = app.pensum_form(who).unwrap();
        assert_eq!(form.date_input, "01.08.2025", "{who:?}");
    }

    let dir = old_folder();
    let mut app = opened(dir.path(), &own);
    app.page = Page::Vacation;
    let open = ExtraVacationMsg::Open(Person::Own);
    send(&mut app, Message::ExtraVacation(open));
    let question = PensumMsg::DeleteAsk(Person::Own, ListEntry::ExtraVacation(0));
    act(&mut app, question);
    assert!(app.extra_vacation_form(Person::Own).is_some());
}

#[test]
fn the_form_of_a_deleted_change_closes() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let change = d(2025, 6, 1);
    plan(&mut app, SAM, change, 60.0);
    act(&mut app, PensumMsg::EditOpen(SAM, Row::From(change)));
    act(&mut app, PensumMsg::Delete(SAM, change));
    assert!(app.pensum_form(SAM).is_none());
}
