//! The question before an entry of a list is deleted: extra vacation days and overtime adjustments,
//! of the user and of a member.

use super::form::{act, fill};
use super::*;
use crate::app::NavMsg;

/// A list with two entries, 0 and 1, on the page where they are shown.
struct List {
    name: &'static str,
    page: Page,
    who: Person,
    entry: fn(u64) -> ListEntry,
    delete: fn(u64) -> Message,
    left: fn(&EasyHarvest) -> usize,
}

fn lists() -> [List; 3] {
    [
        List {
            name: "extra vacation days",
            page: Page::Vacation,
            who: Person::Own,
            entry: ListEntry::ExtraVacation,
            delete: |id| Message::ExtraVacation(ExtraVacationMsg::Delete(Person::Own, id)),
            left: |app| app.extra_vacation(Person::Own).unwrap().of_year(2025).len(),
        },
        List {
            name: "own adjustments",
            page: Page::Stats,
            who: Person::Own,
            entry: ListEntry::Adjustment,
            delete: |id| Message::Stats(StatsMsg::AdjDelete(id)),
            left: |app| app.overtime_adjustments.adjustments_for(2025).len(),
        },
        List {
            name: "adjustments of a member",
            page: Page::Settings,
            who: SAM,
            entry: ListEntry::Adjustment,
            delete: |id| Message::Team(TeamMsg::AdjDelete(9, id)),
            left: |app| {
                let sam = app.team_settings.member(9).unwrap();
                sam.overtime_adjustments.adjustments_for(2025).len()
            },
        },
    ]
}

/// The page of `list` in a folder where every list has two entries in 2025.
fn opened(dir: &Path, list: &List) -> EasyHarvest {
    let adjustment =
        |id| serde_json::json!({ "id": id, "date": "2025-01-10", "hours": 1.0, "reason": "cake" });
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
    let mut app = started(dir);
    app.overtime_adjustments = easy_harvest_store::overtime_adjustments::load(dir).0;
    app.change_history(|history| {
        let extra = &mut entry_mut(history, Person::Own).unwrap().extra_vacation;
        extra.add(2025, 5.0, "ten years of testing".into());
        extra.add(2025, 1.0, "cake".into());
    })
    .unwrap();
    app.page = list.page.clone();
    (app.vacation.year, app.overtime_year) = (2025, 2025);
    app
}

fn ask(app: &mut EasyHarvest, list: &List, id: u64) {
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
        ask(&mut app, &list, 0);
        let asked = [0, 1].map(|id| is_asked(&app, &list, id));
        assert_eq!(asked, [true, false], "{}", list.name);
        assert_eq!((list.left)(&app), 2, "{}", list.name);
        send(&mut app, Message::Pensum(PensumMsg::DeleteCancel));
        assert!(!is_asked(&app, &list, 0), "{}", list.name);

        ask(&mut app, &list, 0);
        send(&mut app, (list.delete)(0));
        assert_eq!((list.left)(&app), 1, "{}", list.name);
        assert!(app.pensum.question.is_none(), "{}", list.name);
    }
}

/// Where the button was there is "Confirm" after the first click, and the next row after the
/// second one.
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
        let button = if list.who == SAM { "\u{d7}" } else { "Delete" };
        let gone = texts(&before, button) - texts(&asked, button);
        assert_eq!(gone, 1, "{}: {asked:?}", list.name);
        send(&mut app, (list.delete)(0));
        assert_eq!(texts(&shown(&app).await, "Delete?"), 0, "{}", list.name);
    }
}

#[test]
fn it_closes_when_the_year_or_the_page_is_left() {
    for list in lists() {
        let leave = match list.page {
            Page::Vacation => Message::Vacation(VacationMsg::YearNext),
            Page::Stats => Message::Stats(StatsMsg::YearNext),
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

/// The user's entry 0 and the member's entry 0 are different rows.
#[tokio::test]
async fn it_is_not_asked_about_the_row_of_somebody_else() {
    let [_, own, sam] = lists();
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
    let [_, own, sam] = lists();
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
