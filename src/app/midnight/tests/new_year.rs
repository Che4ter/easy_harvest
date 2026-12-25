//! The pages of a year when the year turns while the app runs.

use super::*;
use crate::app::account::Wait;
use crate::app::drawn::shown;
use crate::app::harvest_stub::{
    NOBODY, answer_to, client, entry, entry_json, entry_list, finish, run, show_overtime_of,
    shown_year, stub, type_adjustment,
};
use crate::app::{
    AccountRequest, AdjustmentMsg, BillableMsg, ExtraVacationMsg, ListEntry, PensumMsg,
    ProjectTrackingMsg, StatsMsg, VacationMsg,
};
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

/// The app in the last evening of 2025; `page` is open and the pages of a year show 2025.
fn on_dec31(dir: &Path, page: Page) -> EasyHarvest {
    let dec31 = d(2025, 12, 31);
    let mut app = EasyHarvest::test_instance(dir);
    app.harvest_user_id = Some(1);
    app.client = Some(client(NOBODY));
    app.settings.holiday_task_ids = vec![99];
    app.settings.first_work_day = Some(d(2025, 1, 1));
    app.clock = at_utc(dec31, 23, 0);
    app.current_date = dec31;
    tick(&mut app);
    app.page = page;
    app.vacation.year = 2025;
    assert_eq!(app.stats.year(), 2025);
    (app.billable.year, app.project_tracking.year) = (2025, 2025);
    app
}

fn years(app: &EasyHarvest) -> (i32, i32) {
    (app.vacation.year, app.stats.year())
}

fn act(app: &mut EasyHarvest, message: Message) {
    drop(app.update(message));
}

/// Right after midnight, and after days asleep in the tray.
#[test]
fn pages_on_the_current_year_go_on_to_the_new_one() {
    for wake_up in [(1, 0), (5, 8)] {
        for page in [Page::Vacation, Page::Stats, Page::Day, Page::Settings] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = on_dec31(dir.path(), page.clone());
            app.clock = at_utc(d(2026, 1, wake_up.0), wake_up.1, 1);
            tick(&mut app);
            assert_eq!(years(&app), (2026, 2026), "{wake_up:?} {page:?}");
        }
    }
}

#[test]
fn pages_on_another_year_stay() {
    for shown in [(2024, 2023), (2026, 2027)] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_dec31(dir.path(), Page::Vacation);
        app.vacation.year = shown.0;
        show_overtime_of(&mut app, shown.1);
        app.clock = at_utc(d(2026, 1, 1), 0, 1);
        tick(&mut app);
        assert_eq!(years(&app), shown);
    }
}

/// The first click after midnight counts from the year the user saw.
#[test]
fn an_arrow_clicked_first_is_one_step() {
    for (from, prev, next) in [(2025, 2024, 2026), (2026, 2025, 2027)] {
        for (page, message, want) in [
            (
                Page::Vacation,
                Message::Vacation(VacationMsg::YearPrev),
                prev,
            ),
            (
                Page::Vacation,
                Message::Vacation(VacationMsg::YearNext),
                next,
            ),
            (Page::Stats, Message::Stats(StatsMsg::YearPrev), prev),
            (Page::Stats, Message::Stats(StatsMsg::YearNext), next),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = on_dec31(dir.path(), page.clone());
            app.vacation.year = from;
            show_overtime_of(&mut app, from);
            app.clock = at_utc(d(2026, 1, 1), 8, 0);
            let case = format!("{message:?} from {from}");
            act(&mut app, message);
            let (vacation, overtime) = years(&app);
            let shown = if page == Page::Vacation {
                vacation
            } else {
                overtime
            };
            assert_eq!(shown, want, "{case}");
        }
    }
}

#[tokio::test]
async fn the_open_page_loads_the_new_year() {
    for page in [Page::Vacation, Page::Stats] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = stub(|_, _| entry_list(&[]));
        let mut app = on_dec31(dir.path(), page.clone());
        app.client = Some(client(&url));
        // No carryover job and no day page that would load something too.
        app.settings.first_work_day = None;
        app.current_date = d(2025, 12, 1);
        app.vacation.entries = vec![entry(1, "2025-12-30", 8.0, 99, false)];
        app.recompute_vacation_summary();
        app.clock = at_utc(d(2026, 1, 1), 0, 1);
        let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
        assert!(app.is_loading(&page), "{page:?}");
        finish(&mut app, task).await;
        assert!(!app.is_loading(&page), "{page:?}");
        assert!(app.vacation.entries.is_empty(), "{page:?}");
        let requests = log.all();
        let is_asked = requests.iter().any(|r| r.path.contains("from=2026-01-01"));
        assert!(is_asked, "{page:?}: {requests:?}");
        if page == Page::Stats {
            assert!(shown_year(&app).is_some());
        } else {
            assert_eq!(app.vacation.summary.unwrap().used_days, 0.0);
        }
    }
}

/// The table of the months, from its title to the adjustments; empty when there is none.
async fn months(app: &EasyHarvest) -> Vec<String> {
    let texts = shown(app).await;
    let from = texts.iter().skip_while(|t| *t != "Monthly Breakdown");
    let table = from.take_while(|t| *t != "Adjustments");
    table.cloned().collect()
}

/// With a form open the figures of December stay, with all their months. A page that goes on shows
/// the months that have begun: none on 1 January, a holiday, and one the day after. What is booked
/// for July already brings no row.
#[tokio::test]
async fn the_months_belong_to_the_year_that_is_shown() {
    let (url, _) = stub(|request, _| {
        let planned = entry_json(1, "2026-07-01", 8.2, 99, false);
        let is_new_year = request.path.contains("from=2026-01-01");
        entry_list(if is_new_year {
            std::slice::from_ref(&planned)
        } else {
            &[]
        })
    });
    for (is_open, day, begun) in [(true, 1, 12), (true, 2, 12), (false, 1, 0), (false, 2, 1)] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_dec31(dir.path(), Page::Stats);
        app.client = Some(client(&url));
        run(&mut app, Message::Stats(StatsMsg::Refresh)).await;
        let december = months(&app).await;
        if is_open {
            type_adjustment(&mut app, Person::Own, ["31.12.2025", "2", "cake"]);
        }
        app.clock = at_utc(d(2026, 1, day), 0, 1);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        let now = months(&app).await;
        let names = |table: &[String]| {
            let names = (1..=12).map(easy_harvest_core::show::month_abbr);
            names.filter(|name| table.iter().any(|t| t == name)).count()
        };
        assert_eq!(names(&december), 12, "{december:?}");
        assert_eq!(names(&now), begun, "{day} January, open {is_open}: {now:?}");
        assert!(!is_open || now == december, "{now:?} {december:?}");
    }
}

/// Another time zone, or a clock that was wrong. What is loaded stays, with the 2 February in it,
/// so its row stays too and the rows add up to the total.
#[tokio::test]
async fn a_clock_that_goes_back_to_the_month_before_takes_no_row_away() {
    let (url, _) = stub(|_, _| entry_list(&[]));
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_dec31(dir.path(), Page::Stats);
    app.client = Some(client(&url));
    app.clock = at_utc(d(2026, 2, 2), 8, 0);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    run(&mut app, Message::Stats(StatsMsg::Refresh)).await;
    app.clock = at_utc(d(2026, 1, 31), 8, 0);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.now.date(), d(2026, 1, 31));

    let texts = shown(&app).await;
    let total = texts.iter().skip_while(|t| *t != "Total balance").nth(1);
    let table = months(&app).await;
    assert_eq!(table.last(), total, "{table:?}");
    // The last row: the month, booked, expected, the change and the status.
    assert_eq!(table[table.len() - 5], "Feb", "{table:?}");
}

/// An answer of last year must not end up on the page of the new one.
#[test]
fn entries_of_last_year_that_arrive_late_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_dec31(dir.path(), Page::Day);
    drop(app.load_vacation(Wait::Quiet));
    let late = Ok(vec![entry(1, "2025-12-30", 8.0, 99, false)]);
    let late = Message::Vacation(VacationMsg::EntriesLoaded(late));
    let late = answer_to(&app, AccountRequest::Vacation, late);
    drop(app.load_stats());
    let figures = Message::Stats(StatsMsg::Loaded(Ok(crate::app::tests::zero_year())));
    let figures = answer_to(&app, AccountRequest::Overtime, figures);
    app.clock = at_utc(d(2026, 1, 1), 0, 1);
    tick(&mut app);
    act(&mut app, late);
    act(&mut app, figures);
    assert!(app.vacation.entries.is_empty());
    assert!(shown_year(&app).is_none());
}

/// Opened before midnight or by the first click after it: the page keeps the year the user saw
/// when they began to type. The other page goes on.
#[test]
fn an_open_form_keeps_its_page_on_the_year() {
    let open_extra = ExtraVacationMsg::Open(Person::Own);
    for (page, open, want) in [
        (
            Page::Vacation,
            Message::Vacation(VacationMsg::ShowForm),
            (2025, 2026),
        ),
        (
            Page::Vacation,
            Message::ExtraVacation(open_extra),
            (2025, 2026),
        ),
        (
            Page::Stats,
            Message::Adjustment(Person::Own, AdjustmentMsg::Open),
            (2026, 2025),
        ),
    ] {
        for is_first_click in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = on_dec31(dir.path(), page.clone());
            let morning = at_utc(d(2026, 1, 1), 8, 0);
            if is_first_click {
                app.clock = morning.clone();
            }
            act(&mut app, open.clone());
            app.clock = morning;
            tick(&mut app);
            let case = format!("{open:?}, first click {is_first_click}");
            let is_open = app.vacation.form.is_some()
                || app.extra_vacation_form(Person::Own).is_some()
                || app.adjustment_forms.contains_key(&Person::Own);
            assert!(is_open, "{case}");
            assert_eq!(years(&app), want, "{case}");
        }
    }
}

/// It is on their card, which shows the year of today.
#[test]
fn the_form_of_a_member_keeps_no_page_on_the_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_dec31(dir.path(), Page::Stats);
    let open = AdjustmentMsg::Open;
    act(&mut app, Message::Adjustment(Person::Member(9), open));
    app.clock = at_utc(d(2026, 1, 1), 8, 0);
    tick(&mut app);
    assert_eq!(years(&app), (2026, 2026));
}

/// The question stays in the row it is about.
#[test]
fn the_question_about_a_budget_keeps_its_page_on_the_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_dec31(dir.path(), Page::ProjectTracking);
    app.project_tracking.year = 2025;
    let budgets = app.project_tracking.budgets.budgets_for_mut(2025);
    budgets.push(ProjectBudget {
        id: 1,
        name: "Test Chamber 17".into(),
        budget_hours: 50.0,
        project_ids: vec![10],
        task_ids: Vec::new(),
        scope: BudgetScope::Me,
    });
    let question = ListEntry::Budget(1);
    let ask = PensumMsg::DeleteAsk(Person::Own, question);
    act(&mut app, Message::Pensum(ask));
    app.clock = at_utc(d(2026, 1, 1), 8, 0);
    tick(&mut app);
    assert_eq!(app.project_tracking.year, 2025);
    assert!(app.is_asking_to_delete(Person::Own, question));
}

/// The page stays where the days went, so the user sees them.
#[test]
fn days_typed_before_midnight_count_in_the_year_the_form_names() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_dec31(dir.path(), Page::Vacation);
    for msg in [
        ExtraVacationMsg::Open(Person::Own),
        ExtraVacationMsg::DaysChanged("5".into()),
        ExtraVacationMsg::NoteChanged("cake".into()),
    ] {
        act(&mut app, Message::ExtraVacation(msg));
    }
    app.clock = at_utc(d(2026, 1, 1), 8, 0);
    act(&mut app, Message::ExtraVacation(ExtraVacationMsg::Save));
    let list = app.extra_vacation(Person::Own).unwrap();
    assert_eq!((list.total(2025), list.total(2026)), (5.0, 0.0));
    assert!(app.is_carryover_updating(Person::Own));
    assert_eq!(app.vacation.year, 2025);
}

/// What is open on another page has nothing to do with the year of these two.
#[test]
fn a_form_in_the_settings_stays_open_and_keeps_no_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_dec31(dir.path(), Page::Settings);
    act(&mut app, Message::Pensum(PensumMsg::AddOpen(Person::Own)));
    app.clock = at_utc(d(2026, 1, 1), 8, 0);
    tick(&mut app);
    assert!(app.pensum_form(Person::Own).is_some());
    assert_eq!(years(&app), (2026, 2026));
}

#[test]
fn a_page_opened_by_the_first_click_shows_the_new_year() {
    for page in [Page::Vacation, Page::Stats] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_dec31(dir.path(), Page::Day);
        app.clock = at_utc(d(2026, 1, 5), 8, 0);
        act(&mut app, Message::Nav(NavMsg::PageChanged(page)));
        assert_eq!(years(&app), (2026, 2026));
    }
}

/// The years of the Billable and the Projects page.
fn project_years(app: &EasyHarvest) -> (i32, i32) {
    (app.billable.year, app.project_tracking.year)
}

#[test]
fn billable_and_projects_go_on_too_but_not_from_another_year() {
    for page in [Page::Billable, Page::ProjectTracking, Page::Day] {
        for (shown, want) in [((2025, 2025), (2026, 2026)), ((2024, 2023), (2024, 2023))] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = on_dec31(dir.path(), page.clone());
            (app.billable.year, app.project_tracking.year) = shown;
            app.billable.month = Some(12);
            app.clock = at_utc(d(2026, 1, 5), 8, 1);
            tick(&mut app);
            assert_eq!(project_years(&app), want, "{page:?}");
            // As with an arrow: December of the new year is no answer to anything.
            let month = (shown == want).then_some(12);
            assert_eq!(app.billable.month, month, "{page:?}");
        }
    }
}

#[test]
fn an_arrow_clicked_first_is_one_step_on_billable_and_projects() {
    for (page, back) in [
        (Page::Billable, Message::Billable(BillableMsg::YearPrev)),
        (
            Page::ProjectTracking,
            Message::ProjectTracking(ProjectTrackingMsg::YearPrev),
        ),
    ] {
        for (from, want) in [(2025, 2024), (2026, 2025)] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = on_dec31(dir.path(), page.clone());
            (app.billable.year, app.project_tracking.year) = (from, from);
            app.clock = at_utc(d(2026, 1, 1), 8, 0);
            act(&mut app, back.clone());
            let (billable, projects) = project_years(&app);
            let shown = if page == Page::Billable {
                billable
            } else {
                projects
            };
            assert_eq!(shown, want, "{back:?} from {from}");
        }
    }
}

/// A budget belongs to the year of the page.
#[test]
fn an_open_budget_keeps_the_projects_page_on_its_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_dec31(dir.path(), Page::ProjectTracking);
    act(
        &mut app,
        Message::ProjectTracking(ProjectTrackingMsg::ShowForm),
    );
    app.clock = at_utc(d(2026, 1, 1), 8, 0);
    tick(&mut app);
    assert!(app.project_tracking.form.is_some());
    assert_eq!(project_years(&app), (2026, 2025));
}

fn budget() -> ProjectBudget {
    ProjectBudget {
        id: 0,
        name: "Turrets".into(),
        budget_hours: 40.0,
        project_ids: vec![10],
        task_ids: Vec::new(),
        scope: BudgetScope::Me,
    }
}

#[tokio::test]
async fn billable_and_projects_load_the_new_year() {
    for page in [Page::Billable, Page::ProjectTracking] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = stub(|_, _| entry_list(&[]));
        let mut app = on_dec31(dir.path(), page.clone());
        app.client = Some(client(&url));
        app.settings.first_work_day = None;
        app.current_date = d(2025, 12, 1);
        let old = vec![entry(1, "2025-12-30", 8.0, 1, false)];
        app.billable.entries.clone_from(&old);
        app.project_tracking.entries = old;
        for year in [2025, 2026] {
            let budgets = app.project_tracking.budgets.budgets_for_mut(year);
            budgets.push(budget());
        }
        app.clock = at_utc(d(2026, 1, 1), 0, 1);
        let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
        finish(&mut app, task).await;
        assert!(app.billable.entries.is_empty(), "{page:?}");
        assert!(app.project_tracking.entries.is_empty(), "{page:?}");
        let requests = log.all();
        let is_asked = requests.iter().any(|r| r.path.contains("from=2026-01-01"));
        assert!(is_asked, "{page:?}: {requests:?}");
    }
}

/// The answer for last year is dropped, and nothing else would end "Loading…": without a budget
/// the Projects page asks for nothing.
#[test]
fn a_page_that_was_loading_in_the_background_does_not_leave_loading_on() {
    for page in [Page::Vacation, Page::Billable, Page::ProjectTracking] {
        for next in [Page::Settings, Page::Team] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = on_dec31(dir.path(), Page::Day);
            let budgets = app.project_tracking.budgets.budgets_for_mut(2025);
            budgets.push(budget());
            act(&mut app, Message::Nav(NavMsg::PageChanged(page.clone())));
            assert!(app.is_loading(&page), "{page:?}");
            act(&mut app, Message::Nav(NavMsg::PageChanged(next)));
            assert!(app.is_loading(&page), "{page:?}");
            app.clock = at_utc(d(2026, 1, 1), 0, 1);
            tick(&mut app);
            assert!(!app.is_loading(&page), "{page:?}");
            let open = NavMsg::PageChanged(Page::ProjectTracking);
            act(&mut app, Message::Nav(open));
            assert!(!app.is_loading(&Page::ProjectTracking), "{page:?}");
        }
    }
}

/// These two load whenever they are opened, so an answer is on its way.
#[test]
fn the_day_and_the_overtime_page_go_on_loading() {
    for page in [Page::Day, Page::Stats] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_dec31(dir.path(), Page::Vacation);
        show_overtime_of(&mut app, 2024);
        // What the arrows asked for is not what the opened page waits for.
        app.account_requests.reads.stop(AccountRequest::Overtime);
        act(&mut app, Message::Nav(NavMsg::PageChanged(page.clone())));
        // Keeps the day page on its day.
        app.entries = vec![entry(1, "2025-12-31", 1.0, 1, false)];
        let question = PensumMsg::DeleteAsk(Person::Own, ListEntry::DayEntry(1));
        act(&mut app, Message::Pensum(question));
        app.clock = at_utc(d(2026, 1, 1), 0, 1);
        tick(&mut app);
        assert!(app.is_loading(&page), "{page:?}");
    }
}
