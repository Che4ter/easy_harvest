//! What the Projects page says about hours that are not known.

use crate::app::drawn::{click, shown};
use crate::app::harvest_stub::{NOBODY, answer_to, connected, entry, numbers_of};
use crate::app::project_tracking::ManagedData;
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, CurrentUserInfo, EasyHarvest, Message, NavMsg, Page, ProjectTrackingMsg,
    SettingsMsg, TeamMsg,
};
use easy_harvest_core::budget_split::ManagedBudget;
use easy_harvest_core::models::{ProjectAssignment, ProjectBudgetReport, TimeEntry};
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

const REASON: &str = "The server did not answer in time.";

/// A budget of 40 hours, `spent` of them used as far as Harvest or the app has said so far.
pub(super) fn budget(project_id: i64, spent: f64, personal: bool) -> ManagedBudget {
    ManagedBudget {
        project_id,
        project_name: format!("Test Chamber {project_id}"),
        client_name: "Aperture Science".into(),
        budget_hours: 40.0,
        spent_hours: spent,
        remaining_hours: 40.0 - spent,
        is_monthly: false,
        budget_by: "project".into(),
        personal,
    }
}

pub(super) fn projects_page(dir: &std::path::Path, managed: Vec<ManagedBudget>) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.page = Page::ProjectTracking;
    app.project_tracking.managed = managed;
    app
}

pub(super) fn manual_budget(app: &mut EasyHarvest) {
    let year = app.project_tracking.year;
    app.project_tracking
        .budgets
        .budgets_for_mut(year)
        .push(ProjectBudget {
            id: 1,
            name: "Cake".into(),
            budget_hours: 50.0,
            project_ids: vec![10],
            task_ids: Vec::new(),
            scope: BudgetScope::Me,
        });
}

fn answer(app: &mut EasyHarvest, msg: ProjectTrackingMsg) {
    drop(app.update_project_tracking(msg));
}

/// No text reads as a result: nothing used, all of it left.
fn assert_no_result(texts: &[String]) {
    let result = |t: &String| {
        t.contains("remaining") || t.starts_with("0:00") || t.contains(" / ") || t.ends_with('%')
    };
    assert!(!texts.iter().any(result), "{texts:?}");
}

fn says(texts: &[String], wanted: &str) -> bool {
    texts.iter().any(|t| t == wanted)
}

#[tokio::test]
async fn a_personal_budget_shows_no_result_until_the_hours_are_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), vec![budget(17, 0.0, true)]);
    let texts = shown(&app).await;
    assert_no_result(&texts);
    assert!(says(&texts, "Budget: 40:00"), "{texts:?}");
    assert!(says(&texts, "Loading your hours…"), "{texts:?}");

    let failed = ProjectTrackingMsg::SplitLoaded(17, Err(REASON.into()));
    answer(&mut app, failed);
    let texts = shown(&app).await;
    assert_no_result(&texts);
    assert!(says(&texts, "Budget: 40:00"), "{texts:?}");
    let told = format!("Your hours could not be loaded. {REASON} Press Refresh to try again.");
    assert!(says(&texts, &told), "{texts:?}");
}

/// The totals of a managed project come from Harvest and are right without the split.
#[tokio::test]
async fn a_managed_budget_keeps_its_totals_and_says_that_the_split_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), vec![budget(17, 10.0, false)]);
    let failed = ProjectTrackingMsg::SplitLoaded(17, Err(REASON.into()));
    answer(&mut app, failed);
    let texts = shown(&app).await;
    assert!(says(&texts, "10:00 / 40:00"), "{texts:?}");
    let told = format!("The hours by person could not be loaded. {REASON}");
    assert!(says(&texts, &told), "{texts:?}");
}

#[tokio::test]
async fn budgets_that_failed_to_load_are_not_said_to_be_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), Vec::new());
    answer(
        &mut app,
        ProjectTrackingMsg::ManagedLoaded(Err(REASON.into())),
    );
    let told = format!(
        "The budgets of your projects could not be loaded. {REASON} Press Refresh to try again."
    );
    let texts = shown(&app).await;
    assert!(says(&texts, &told), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t.starts_with("No managed")),
        "{texts:?}"
    );
    assert!(
        app.project_tracking.stale,
        "the page loads again when it is next opened"
    );

    // Beside a card, too: the list would look complete.
    manual_budget(&mut app);
    assert!(says(&shown(&app).await, &told));

    let none: (Vec<ProjectAssignment>, Vec<ProjectBudgetReport>) = (Vec::new(), Vec::new());
    answer(&mut app, ProjectTrackingMsg::ManagedLoaded(Ok(Some(none))));
    assert!(!says(&shown(&app).await, &told));
}

/// The app started without a network: nobody knows yet whose budgets to ask for.
#[tokio::test]
async fn budgets_are_not_said_to_be_none_when_the_profile_could_not_be_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), Vec::new());
    app.harvest_user_id = None;
    let none = |texts: &[String]| texts.iter().any(|t| t.starts_with("No managed"));
    let told = format!(
        "The budgets of your projects could not be loaded. {REASON} Press Refresh to try again."
    );
    for ask in [
        Message::Nav(NavMsg::PageChanged(Page::ProjectTracking)),
        Message::ProjectTracking(ProjectTrackingMsg::Refresh),
    ] {
        drop(app.update(ask));
        let texts = shown(&app).await;
        assert!(says(&texts, "Loading…") && !none(&texts), "{texts:?}");
        let failed = Message::CurrentUserLoaded(Err(REASON.into()));
        let failed = answer_to(&app, AccountRequest::User, failed);
        drop(app.update(failed));
        let texts = shown(&app).await;
        assert!(says(&texts, &told) && !none(&texts), "{texts:?}");
    }

    let user = CurrentUserInfo {
        id: 1,
        name: "Chell".into(),
        is_admin: false,
    };
    drop(app.update(Message::CurrentUserLoaded(Ok(user))));
    assert!(!none(&shown(&app).await), "the budgets are on their way");
    budgets_answer(&mut app, Ok(None));
    let texts = shown(&app).await;
    assert!(none(&texts) && !says(&texts, &told), "{texts:?}");
}

#[tokio::test]
async fn budgets_are_not_said_to_be_none_without_a_connection() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), Vec::new());
    app.client = None;
    let texts = shown(&app).await;
    let told = "Connect to Harvest in Settings to see your projects";
    assert!(says(&texts, told), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t.starts_with("No managed")),
        "{texts:?}"
    );
}

/// What Harvest answers to the request for the budgets that runs.
fn budgets_answer(app: &mut EasyHarvest, budgets: Result<Option<ManagedData>, String>) {
    let budgets = Message::ProjectTracking(ProjectTrackingMsg::ManagedLoaded(budgets));
    let budgets = answer_to(app, AccountRequest::Budgets, budgets);
    drop(app.update(budgets));
}

/// Refresh gives up the hours that are on their way.
#[tokio::test]
async fn hours_do_not_load_for_ever_after_a_failed_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), vec![budget(17, 0.0, true)]);
    drop(app.start_managed_budgets_load());
    let texts = shown(&app).await;
    assert!(says(&texts, "Loading your hours…"), "{texts:?}");
    budgets_answer(&mut app, Err(REASON.into()));
    let texts = shown(&app).await;
    assert!(!says(&texts, "Loading your hours…"), "{texts:?}");
}

/// Without the profile nobody's entries are asked for.
#[tokio::test]
async fn a_manual_budget_says_that_the_profile_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), Vec::new());
    manual_budget(&mut app);
    app.harvest_user_id = None;
    drop(app.update(Message::CurrentUserLoaded(Err(REASON.into()))));
    let told = format!("The hours could not be loaded. {REASON} Press Refresh to try again.");
    let texts = shown(&app).await;
    assert!(says(&texts, &told), "{texts:?}");
    drop(app.update(Message::ProjectTracking(ProjectTrackingMsg::Refresh)));
    assert!(!says(&shown(&app).await, &told), "it loads again");
}

/// Another year, and then the entries that do not come.
#[tokio::test]
async fn a_manual_budget_without_its_entries_shows_no_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), Vec::new());
    manual_budget(&mut app);
    let year = app.project_tracking.year;
    app.show_projects_year(year);
    assert_no_result(&shown(&app).await);

    let failed = ProjectTrackingMsg::EntriesLoaded(Err(REASON.into()));
    answer(&mut app, failed);
    // The banner goes with the next page, the reason stays with the card.
    app.notices.clear();
    let texts = shown(&app).await;
    assert_no_result(&texts);
    let told = format!("The hours could not be loaded. {REASON} Press Refresh to try again.");
    assert!(says(&texts, &told), "{texts:?}");
    assert!(says(&texts, "Budget: 50:00"), "{texts:?}");

    let none = ProjectTrackingMsg::EntriesLoaded(Ok(Vec::new()));
    answer(&mut app, none);
    let texts = shown(&app).await;
    assert!(!says(&texts, &told), "{texts:?}");
    assert!(says(&texts, "0:00 of 50:00 used"), "{texts:?}");
    assert!(says(&texts, "0%"), "{texts:?}");
}

/// Nothing is asked for in that year, so nothing would end the wait for the year before.
#[tokio::test]
async fn a_year_without_a_budget_does_not_wait_for_the_year_before() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = projects_page(dir.path(), Vec::new());
    manual_budget(&mut app);
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::ProjectTracking))));
    budgets_answer(&mut app, Ok(None));
    let texts = shown(&app).await;
    assert!(says(&texts, "Budget: 50:00 — loading…"), "{texts:?}");

    let late = ProjectTrackingMsg::EntriesLoaded(Err(REASON.into()));
    let late = answer_to(
        &app,
        AccountRequest::Projects,
        Message::ProjectTracking(late),
    );
    click(&mut app, "›").await;
    let texts = shown(&app).await;
    let told = "No managed projects with an hour budget and no manual budgets for this year.";
    assert!(says(&texts, told), "{texts:?}");
    // "Refresh" can be pressed: it asks for the budgets again.
    click(&mut app, "↻  Refresh").await;
    assert!(says(&shown(&app).await, "Loading…"));

    // The answer of the year before counts for nothing.
    drop(app.update(late));
    assert_eq!(app.notices.text(), None);
}

/// The page of a team lead, open, with a budget that counts Wheatley's hours too.
fn page_with_a_team(dir: &std::path::Path) -> EasyHarvest {
    let mut app = projects_page(dir, Vec::new());
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![team_member(9, "Wheatley")];
    app.save_team_or_warn();
    manual_budget(&mut app);
    let year = app.project_tracking.year;
    app.project_tracking.budgets.budgets_for_mut(year)[0].scope = BudgetScope::MeAndTeam;
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::ProjectTracking))));
    budgets_answer(&mut app, Ok(None));
    app
}

/// The answer to the request for the entries that runs.
fn entries_answer(app: &EasyHarvest, entries: Result<Vec<TimeEntry>, String>) -> Message {
    let entries = ProjectTrackingMsg::EntriesLoaded(entries);
    answer_to(
        app,
        AccountRequest::Projects,
        Message::ProjectTracking(entries),
    )
}

fn hours_of_the_team() -> Vec<TimeEntry> {
    vec![entry(1, "2025-01-10", 8.0, 1, false)]
}

#[tokio::test]
async fn hours_of_the_team_before_a_change_count_for_nothing() {
    for change in [
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
        Message::Team(TeamMsg::AddMember),
        Message::Team(TeamMsg::RemoveMember(9)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = page_with_a_team(dir.path());
        let late = entries_answer(&app, Ok(hours_of_the_team()));
        drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
        app.team.add_form.name_input = "GLaDOS".into();
        app.team.add_form.id_input = "10".into();
        drop(app.update(change.clone()));
        drop(app.update(late));
        assert!(app.project_tracking.entries.is_empty(), "{change:?}");

        drop(app.update(Message::Nav(NavMsg::PageChanged(Page::ProjectTracking))));
        let texts = shown(&app).await;
        let is_loading = says(&texts, "Budget: 50:00 — loading…");
        assert!(is_loading, "{change:?}: {texts:?}");
        let own = entries_answer(&app, Ok(Vec::new()));
        drop(app.update(own));
        let texts = shown(&app).await;
        assert!(says(&texts, "0:00 of 50:00 used"), "{change:?}: {texts:?}");
    }
}

/// Another computer removes the member while the page is open here and loads, or has loaded.
#[tokio::test]
async fn the_open_page_loads_again_when_the_team_changes_elsewhere() {
    for is_loaded in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = page_with_a_team(dir.path());
        let first = entries_answer(&app, Ok(hours_of_the_team()));
        if is_loaded {
            drop(app.update(first.clone()));
            let texts = shown(&app).await;
            assert!(says(&texts, "8:00 of 50:00 used"), "{texts:?}");
        }
        let mut there = EasyHarvest::test_instance(dir.path());
        drop(there.update(Message::Team(TeamMsg::RemoveMember(9))));
        drop(app.update(Message::TrayToggle));
        assert!(app.team_settings.members.is_empty());
        drop(app.update(first));
        let texts = shown(&app).await;
        let is_loading = says(&texts, "Budget: 50:00 — loading…");
        assert!(is_loading, "{is_loaded}: {texts:?}");

        // A failure is told, and not every message asks again.
        let failed = entries_answer(&app, Err(REASON.into()));
        drop(app.update(failed));
        drop(app.update(Message::TrayToggle));
        assert_eq!(numbers_of(&app, [AccountRequest::Projects]), [None]);
        let told = format!("The hours could not be loaded. {REASON} Press Refresh to try again.");
        let texts = shown(&app).await;
        assert!(says(&texts, &told), "{is_loaded}: {texts:?}");
    }
}

/// Another computer adds a member or switches team lead mode. It is found by the look at the
/// files, or by a save here that reads them first.
#[tokio::test]
async fn what_another_computer_changes_in_the_team_counts_on_the_open_page() {
    for (change, by_save) in [
        ("member", false),
        ("member", true),
        ("lead on", false),
        ("lead on", true),
        ("lead off", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = page_with_a_team(dir.path());
        app.settings.team_lead_mode = change != "lead on";
        assert!(app.save_settings_or_warn(), "{change}");
        let first = entries_answer(&app, Ok(hours_of_the_team()));
        drop(app.update(first));
        let texts = shown(&app).await;
        assert!(says(&texts, "8:00 of 50:00 used"), "{change}: {texts:?}");

        let mut there = EasyHarvest::test_instance(dir.path());
        there.settings = app.settings.clone();
        there.settings_seen = easy_harvest_store::settings::seen(&there.settings);
        let message = if change == "member" {
            there.team.add_form.name_input = "GLaDOS".into();
            there.team.add_form.id_input = "10".into();
            Message::Team(TeamMsg::AddMember)
        } else {
            Message::Settings(SettingsMsg::TeamLeadModeToggle)
        };
        drop(there.update(message));
        if by_save {
            assert!(app.save_team_or_warn() && app.save_settings_or_warn());
        }
        drop(app.update(Message::TrayToggle));
        let texts = shown(&app).await;
        let is_loading = says(&texts, "Budget: 50:00 — loading…");
        assert!(is_loading, "{change}, {by_save}: {texts:?}");
    }
}

/// A look that finds the team as it was asks for nothing again.
#[tokio::test]
async fn a_team_that_stays_is_not_loaded_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = page_with_a_team(dir.path());
    assert!(app.save_settings_or_warn());
    let first = entries_answer(&app, Ok(hours_of_the_team()));
    drop(app.update(first));
    drop(app.update(Message::TrayToggle));
    assert_eq!(numbers_of(&app, [AccountRequest::Projects]), [None]);
    let texts = shown(&app).await;
    assert!(says(&texts, "8:00 of 50:00 used"), "{texts:?}");
}
