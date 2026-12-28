//! What a page says while it has no answer of Harvest.

use super::projects::manual_budget;
use crate::app::drawn::{fields, shown};
use crate::app::harvest_stub::{
    NOBODY, answer_to, connected, entry_msg, overtime_answer, overtime_arrives, type_adjustment,
};
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, BillableMsg, EasyHarvest, EntryMsg, Message, NavMsg, Page, Person,
    ProjectTrackingMsg, StatsMsg, TeamMsg, TimeEntry, VacationMsg, WorkDayMsg,
};
use easy_harvest_core::time::Date;

type Entries = Result<Vec<TimeEntry>, String>;

/// A page, its answer, and what it says when that has no entries.
type Case = (Page, fn(&EasyHarvest, Entries) -> Message, &'static str);

const PAGES: [Case; 3] = [
    (Page::Day, day, "No entries yet"),
    (Page::Vacation, vacation, "0.00"),
    (Page::Billable, billable, "No entries for this period."),
];

pub(super) fn day(app: &EasyHarvest, entries: Entries) -> Message {
    answer_to(
        app,
        AccountRequest::Day,
        entry_msg(EntryMsg::Loaded(entries)),
    )
}

pub(super) fn vacation(app: &EasyHarvest, entries: Entries) -> Message {
    let answer = Message::Vacation(VacationMsg::EntriesLoaded(entries));
    answer_to(app, AccountRequest::Vacation, answer)
}

pub(super) fn billable(app: &EasyHarvest, entries: Entries) -> Message {
    let answer = Message::Billable(BillableMsg::EntriesLoaded(entries));
    answer_to(app, AccountRequest::Billable, answer)
}

pub(super) fn overtime(app: &EasyHarvest) -> Message {
    answer_to(app, AccountRequest::Overtime, overtime_answer(app, &[]))
}

fn says(texts: &[String], wanted: &str) -> bool {
    texts.iter().any(|text| text == wanted)
}

pub(super) fn opened(dir: &std::path::Path, page: &Page) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.holiday_task_ids = vec![1];
    app.set_days(Person::Own, 25);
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

        // The page loads again when it is opened again.
        drop(app.update(Message::Nav(NavMsg::PageChanged(page.clone()))));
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
    let failed = Message::Stats(StatsMsg::Loaded(Err("The lift is stuck.".into())));
    let failed = answer_to(&app, AccountRequest::Overtime, failed);
    drop(app.update(failed));
    let texts = shown(&app).await;
    assert!(says(&texts, "Not loaded."), "{texts:?}");
    drop(app.update(Message::Stats(StatsMsg::Refresh)));
    let loaded = overtime(&app);
    drop(app.update(loaded));
    let texts = shown(&app).await;
    assert!(!says(&texts, "Not loaded."), "{texts:?}");
}

/// Opening the page asks again. When that fails, what was there is shown, beside the reason.
#[tokio::test]
async fn an_overtime_page_that_is_opened_again_in_vain_keeps_its_figures() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Stats);
    let loaded = overtime(&app);
    drop(app.update(loaded));
    let before = shown(&app).await;
    assert!(says(&before, "2025 Overtime Balance"), "{before:?}");
    for page in [Page::Day, Page::Stats] {
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
    }
    let texts = shown(&app).await;
    assert!(says(&texts, "Loading overtime\u{2026}"), "{texts:?}");
    let failed = StatsMsg::Loaded(Err("The lift is stuck.".into()));
    let failed = answer_to(&app, AccountRequest::Overtime, Message::Stats(failed));
    drop(app.update(failed));
    let texts = shown(&app).await;
    let reason = "Could not load the overtime: The lift is stuck.";
    assert!(says(&texts, reason), "{texts:?}");
    let page = |texts: &[String]| {
        let from = texts
            .iter()
            .position(|text| text == "2025 Overtime Balance");
        texts[from.unwrap()..].to_vec()
    };
    assert_eq!(page(&texts), page(&before));
}

/// "Refresh" and another year begin without the figures before, so a failure cannot show them
/// under the new year. The form is about the year: it stays only with it.
#[tokio::test]
async fn a_refresh_and_another_year_begin_without_the_figures_before() {
    let typed = ["10.01.2025", "2", "cake"];
    for (action, is_open) in [
        (StatsMsg::Refresh, true),
        (StatsMsg::YearPrev, false),
        (StatsMsg::YearNext, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path(), &Page::Stats);
        overtime_arrives(&mut app, &[]);
        type_adjustment(&mut app, Person::Own, typed);
        assert_eq!(fields(&app).await, typed);
        let what = format!("{action:?}");
        drop(app.update(Message::Stats(action)));
        let failed = StatsMsg::Loaded(Err("The lift is stuck.".into()));
        let failed = answer_to(&app, AccountRequest::Overtime, Message::Stats(failed));
        drop(app.update(failed));
        let texts = shown(&app).await;
        assert!(says(&texts, "Not loaded."), "{what}: {texts:?}");
        let fields = fields(&app).await;
        assert_eq!(fields == typed, is_open, "{what}: {fields:?}");
    }
}

/// While the overtime is read, the adjustments of the shown year stand below the line that says so.
#[tokio::test]
async fn the_adjustments_stay_below_the_line_that_the_overtime_loads() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Stats);
    for (year, reason) in [(2024, "cake"), (2025, "moon")] {
        let date = Date::new(year, 1, 10).unwrap();
        app.overtime_adjustments.add(date, 2.0, reason.into());
    }
    let is_loading_above = |texts: &[String], reason: &str| {
        let at = |wanted: &str| texts.iter().position(|text| text == wanted);
        let loading = at("Loading overtime\u{2026}");
        loading.is_some() && at(reason) > loading
    };

    let first = shown(&app).await;
    assert!(is_loading_above(&first, "moon"), "{first:?}");
    assert!(!says(&first, "cake"), "{first:?}");
    let loaded = overtime(&app);
    drop(app.update(loaded));

    drop(app.update(Message::Stats(StatsMsg::YearPrev)));
    let texts = shown(&app).await;
    assert!(is_loading_above(&texts, "cake"), "{texts:?}");
    assert!(!says(&texts, "moon"), "{texts:?}");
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
        let failed = answer_to(&app, AccountRequest::User, failed);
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

fn projects(app: &EasyHarvest, entries: Entries) -> Message {
    let answer = Message::ProjectTracking(ProjectTrackingMsg::EntriesLoaded(entries));
    answer_to(app, AccountRequest::Projects, answer)
}

/// The page whose answer comes while another one is open and waits.
type Late = (Message, fn(&EasyHarvest, Entries) -> Message);

/// What each of `pages` shows after `late` has answered, and did not show while it was loading.
async fn shown_too_early(late: Late, pages: [Page; 4]) -> Vec<(Page, Vec<String>)> {
    let mut wrong = Vec::new();
    for page in pages {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        manual_budget(&mut app);
        app.settings.holiday_task_ids = vec![1];
        drop(app.update(late.0.clone()));
        drop(app.update(Message::Nav(NavMsg::PageChanged(page.clone()))));
        let before = shown(&app).await;
        let is_loading = before.iter().any(|text| text.contains("oading"));
        assert!(is_loading, "{page:?}: {before:?}");
        let answer = late.1(&app, Ok(Vec::new()));
        drop(app.update(answer));
        let after = shown(&app).await;
        if after != before {
            let new = after.into_iter().filter(|text| !before.contains(text));
            wrong.push((page, new.collect()));
        }
    }
    wrong
}

/// The day is asked for, another page is opened, and the day answers first.
#[tokio::test]
async fn the_answer_of_the_day_does_not_end_the_wait_of_another_page() {
    let pages = [
        Page::Billable,
        Page::ProjectTracking,
        Page::Stats,
        Page::Vacation,
    ];
    let wrong = shown_too_early((Message::Nav(NavMsg::DatePrev), day), pages).await;
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The other way: Billable is asked for and left again before it answers.
#[tokio::test]
async fn the_answer_of_billable_does_not_end_the_wait_of_another_page() {
    let pages = [
        Page::Day,
        Page::ProjectTracking,
        Page::Stats,
        Page::Vacation,
    ];
    let open = Message::Nav(NavMsg::PageChanged(Page::Billable));
    let wrong = shown_too_early((open, billable), pages).await;
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[tokio::test]
async fn the_answer_of_the_projects_does_not_end_the_wait_of_another_page() {
    let pages = [Page::Day, Page::Billable, Page::Stats, Page::Vacation];
    let open = Message::Nav(NavMsg::PageChanged(Page::ProjectTracking));
    let wrong = shown_too_early((open, projects), pages).await;
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Sends messages of the work-day strip.
fn work_day(app: &mut EasyHarvest, messages: impl IntoIterator<Item = WorkDayMsg>) {
    for message in messages {
        drop(app.update(Message::WorkDay(message)));
    }
}

/// Without the bookings nobody knows what is left to book: "8:00 to book" and "Fill 8:00" would
/// have the day booked twice.
#[tokio::test]
async fn a_day_that_is_not_loaded_says_nothing_about_what_is_left_to_book() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Day);
    let times = [
        WorkDayMsg::EditStart,
        WorkDayMsg::StartInputChanged("08:00".into()),
        WorkDayMsg::EndInputChanged("10:00".into()),
        WorkDayMsg::EditSave,
    ];
    work_day(&mut app, times);
    let tells = |texts: &[String]| {
        let is_told = |text: &String| text.ends_with(" to book") || text.starts_with("Fill ");
        texts.iter().filter(|text| is_told(text)).count()
    };
    for (answer, told) in [
        (None, 0),
        (Some(Err("The lift is stuck.".into())), 0),
        (Some(Ok(Vec::new())), 2),
    ] {
        if let Some(answer) = answer {
            drop(app.reload_day());
            let answer = day(&app, answer);
            drop(app.update(answer));
        }
        drop(app.update(entry_msg(EntryMsg::ShowForm)));
        let texts = shown(&app).await;
        assert!(says(&texts, "2:00 worked"), "{texts:?}");
        assert_eq!(tells(&texts), told, "{texts:?}");
        drop(app.update(entry_msg(EntryMsg::FillRemaining)));
        let filled = if told == 0 { "" } else { "2:00" };
        assert_eq!(app.entry_form.as_ref().unwrap().hours_input, filled);
    }
}

/// Back on a day before the answer about the one between: its entries are gone, so it is unknown.
#[test]
fn a_day_that_is_opened_again_is_not_known_before_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Day);
    let loaded = day(&app, Ok(Vec::new()));
    drop(app.update(loaded));
    assert!(app.is_day_known());
    for step in [NavMsg::DatePrev, NavMsg::DateNext] {
        drop(app.update(Message::Nav(step)));
        assert!(!app.is_day_known());
    }
}

/// The list below the form is there to see whether the entry was saved, so the one from before the
/// save must not stand in for it.
#[tokio::test]
async fn the_list_to_check_shows_only_a_day_that_was_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Day);
    let loaded = day(&app, Ok(Vec::new()));
    drop(app.update(loaded));
    drop(app.update(entry_msg(EntryMsg::ShowForm)));
    app.entry_form.as_mut().unwrap().check_day = true;
    drop(app.reload_day());
    let texts = shown(&app).await;
    assert!(says(&texts, "Loading\u{2026}"), "{texts:?}");
    assert!(!says(&texts, "No entries"), "{texts:?}");

    let failed = day(&app, Err("The lift is stuck.".into()));
    drop(app.update(failed));
    let texts = shown(&app).await;
    assert!(says(&texts, "Not loaded."), "{texts:?}");
    assert!(!says(&texts, "No entries"), "{texts:?}");

    drop(app.reload_day());
    let loaded = day(&app, Ok(Vec::new()));
    drop(app.update(loaded));
    let texts = shown(&app).await;
    assert!(says(&texts, "No entries"), "{texts:?}");
}
