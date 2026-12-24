//! What a page says while it has no answer of Harvest.

use crate::app::drawn::shown;
use crate::app::harvest_stub::{NOBODY, connected, entry_msg};
use crate::app::tests::team_member;
use crate::app::{
    BillableMsg, EasyHarvest, EntryMsg, Message, NavMsg, Page, Person, StatsMsg, TeamMsg,
    TimeEntry, VacationMsg,
};

type Entries = Result<Vec<TimeEntry>, String>;

/// A page, its answer, and what it says when that has no entries.
type Case = (Page, fn(&EasyHarvest, Entries) -> Message, &'static str);

const PAGES: [Case; 3] = [
    (Page::Day, day, "No entries yet"),
    (Page::Vacation, vacation, "0.00"),
    (Page::Billable, billable, "No entries for this period."),
];

pub(super) fn day(app: &EasyHarvest, entries: Entries) -> Message {
    entry_msg(EntryMsg::Loaded(app.entries_gen, entries))
}

pub(super) fn vacation(app: &EasyHarvest, entries: Entries) -> Message {
    Message::Vacation(VacationMsg::EntriesLoaded(app.vacation_gen, entries))
}

pub(super) fn billable(app: &EasyHarvest, entries: Entries) -> Message {
    Message::Billable(BillableMsg::EntriesLoaded(app.billable_gen, entries))
}

fn overtime(app: &EasyHarvest) -> Message {
    let who = app.shown_person();
    let inputs = app.year_inputs(who, 2025).unwrap();
    let (balance, holidays) =
        crate::app::tasks::year_balance_and_holidays(&[], 2025, app.now.date(), &inputs);
    let answer = Ok((balance, holidays, Vec::new()));
    Message::Stats(StatsMsg::Loaded(app.stats_gen, answer))
}

fn says(texts: &[String], wanted: &str) -> bool {
    texts.iter().any(|text| text == wanted)
}

pub(super) fn opened(dir: &std::path::Path, page: &Page) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.holiday_task_ids = vec![1];
    app.settings.total_holiday_days_per_year = 25;
    let open = NavMsg::PageChanged(page.clone());
    drop(app.update(Message::Nav(open)));
    app
}

/// A failure is not an empty day or year.
#[tokio::test]
async fn a_failed_load_does_not_look_empty() {
    for (page, answer, empty) in PAGES {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path(), &page);
        let texts = shown(&app).await;
        assert!(says(&texts, "Loading\u{2026}"), "{page:?}: {texts:?}");
        let failed = answer(&app, Err("The lift is stuck.".into()));
        drop(app.update(failed));
        let texts = shown(&app).await;
        assert!(says(&texts, "Not loaded."), "{page:?}: {texts:?}");
        let is_empty = says(&texts, empty) || texts.iter().any(|t| t.contains("entitlement"));
        assert!(!is_empty, "{page:?}: {texts:?}");

        let loaded = answer(&app, Ok(Vec::new()));
        drop(app.update(loaded));
        let texts = shown(&app).await;
        assert!(!says(&texts, "Not loaded."), "{page:?}: {texts:?}");
        assert!(says(&texts, empty), "{page:?}: {texts:?}");
    }
}

#[tokio::test]
async fn an_overtime_year_that_did_not_load_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Stats);
    let failed = StatsMsg::Loaded(app.stats_gen, Err("The lift is stuck.".into()));
    drop(app.update(Message::Stats(failed)));
    let texts = shown(&app).await;
    assert!(says(&texts, "Not loaded."), "{texts:?}");
    let loaded = overtime(&app);
    drop(app.update(loaded));
    let texts = shown(&app).await;
    assert!(!says(&texts, "Not loaded."), "{texts:?}");
}

/// Then no page asks for its entries at all.
#[tokio::test]
async fn a_page_without_a_user_does_not_look_empty() {
    for (page, _, empty) in PAGES {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.settings.holiday_task_ids = vec![1];
        app.harvest_user_id = None;
        drop(app.update(Message::Nav(NavMsg::PageChanged(page.clone()))));
        let failed = Message::CurrentUserLoaded(Err("The lift is stuck.".into()));
        drop(app.update(failed));
        let texts = shown(&app).await;
        assert!(says(&texts, "Not loaded."), "{page:?}: {texts:?}");
        assert!(!says(&texts, empty), "{page:?}: {texts:?}");
    }
}

/// A form that is open when the page is loaded again in vain stays, with what is typed in it.
#[tokio::test]
async fn a_failed_refresh_keeps_the_vacation_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Vacation);
    drop(app.update(Message::Vacation(VacationMsg::ShowForm)));
    let failed = vacation(&app, Err("The lift is stuck.".into()));
    drop(app.update(failed));
    let texts = shown(&app).await;
    assert!(says(&texts, "Add vacation"), "{texts:?}");
}

/// The day, the overtime and the vacation of a member load at once. Whichever answer comes first,
/// the open page loads until its own is there.
#[tokio::test]
async fn a_member_who_is_opened_loads_until_the_page_has_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Team);
    app.team_settings.members = vec![team_member(9, "Wheatley")];
    drop(app.update(Message::Team(TeamMsg::ImpersonationStart(9))));
    assert_eq!(app.shown_person(), Person::Member(9));
    for other in [vacation(&app, Ok(Vec::new())), overtime(&app)] {
        drop(app.update(other));
        let texts = shown(&app).await;
        assert!(says(&texts, "Loading\u{2026}"), "{texts:?}");
        assert!(!says(&texts, "No entries yet"), "{texts:?}");
    }
    let own = day(&app, Ok(Vec::new()));
    drop(app.update(own));
    let texts = shown(&app).await;
    assert!(says(&texts, "No entries yet"), "{texts:?}");

    // Back to the own figures, on the page of the vacation.
    let open = Message::Nav(NavMsg::PageChanged(Page::Vacation));
    drop(app.update(open));
    drop(app.update(Message::Team(TeamMsg::ImpersonationExit)));
    for other in [day(&app, Ok(Vec::new())), overtime(&app)] {
        drop(app.update(other));
        let texts = shown(&app).await;
        assert!(says(&texts, "Loading\u{2026}"), "{texts:?}");
    }
    let own = vacation(&app, Ok(Vec::new()));
    drop(app.update(own));
    let texts = shown(&app).await;
    assert!(says(&texts, "0.00"), "{texts:?}");
}

/// The day still loads when a page is opened that has its entries already.
#[tokio::test]
async fn a_page_with_entries_does_not_wait_for_the_page_before() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Vacation);
    let booked = crate::app::harvest_stub::entry(1, "2025-01-10", 8.0, 1, false);
    let own = vacation(&app, Ok(vec![booked]));
    drop(app.update(own));
    for page in [Page::Day, Page::Vacation] {
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
    }
    let texts = shown(&app).await;
    assert!(!says(&texts, "Loading\u{2026}"), "{texts:?}");
}
