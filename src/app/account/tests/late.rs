//! Answers that come late, in any order and without success: afterwards nothing is said to load.

use super::*;
use crate::app::drawn::shown;
use crate::app::harvest_stub::{connected, entry_json, entry_list, entry_msg, messages, stub};
use crate::app::tests::team_member;
use crate::app::{BillableMsg, NavMsg, ProjectTrackingMsg, StatsMsg, TeamMsg, WorkDayMsg};
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

const PAGES: [Page; 8] = [
    Page::Day,
    Page::Stats,
    Page::Vacation,
    Page::Billable,
    Page::ProjectTracking,
    Page::Bookings,
    Page::Team,
    Page::Settings,
];

/// What the user does, and what the app does by itself.
fn steps() -> Vec<Message> {
    let mut steps: Vec<Message> = PAGES
        .map(|page| Message::Nav(NavMsg::PageChanged(page)))
        .into();
    steps.extend([
        Message::Nav(NavMsg::DatePrev),
        Message::Nav(NavMsg::DateNext),
        Message::Stats(StatsMsg::YearPrev),
        Message::Stats(StatsMsg::Refresh),
        Message::Vacation(VacationMsg::YearPrev),
        Message::Vacation(VacationMsg::Refresh),
        Message::Billable(BillableMsg::YearPrev),
        Message::Billable(BillableMsg::Refresh),
        Message::ProjectTracking(ProjectTrackingMsg::YearPrev),
        Message::ProjectTracking(ProjectTrackingMsg::YearNext),
        Message::ProjectTracking(ProjectTrackingMsg::Refresh),
        Message::Team(TeamMsg::Refresh),
        Message::Team(TeamMsg::ImpersonationStart(9)),
        Message::Team(TeamMsg::ImpersonationExit),
        Message::WorkDay(WorkDayMsg::Tick),
        Message::LoadProfile,
        entry_msg(EntryMsg::SyncAssignments),
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
        Message::Settings(SettingsMsg::Disconnect),
    ]);
    steps
}

const USER: &str = r#"{"id":1,"first_name":"Chell","last_name":"Johnson","access_roles":[]}"#;
const ASSIGNED: &str = r#"{"project_assignments":[{"id":10,"project":{"id":10,"name":"Test Chamber","code":null},"client":{"id":1,"name":"GLaDOS"},"is_active":true,"is_project_manager":true,"task_assignments":[]}],"total_pages":1}"#;
const BUDGETS: &str = r#"{"results":[{"project_id":10,"project_name":"Test Chamber","client_name":"GLaDOS","budget_is_monthly":false,"budget_by":"project","is_active":true,"budget":400.0,"budget_spent":312.0,"budget_remaining":88.0}],"total_pages":1}"#;

/// Harvest, of whose answers every fourth is a failure.
fn harvest() -> String {
    let (url, _) = stub(|request, count| match request.path.as_str() {
        _ if count % 4 == 0 => (500, String::new()),
        "/users/me" => (200, USER.to_owned()),
        path if path.starts_with("/users/me/project_assignments") => (200, ASSIGNED.to_owned()),
        path if path.starts_with("/reports/project_budget") => (200, BUDGETS.to_owned()),
        _ => entry_list(&[entry_json(1, "2025-01-10", 8.0, 1, false)]),
    });
    url
}

/// The same numbers for the same `seed`.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from((self.0 >> 33) % end as u64).unwrap()
    }
}

#[tokio::test]
async fn after_all_answers_nothing_is_loading() {
    let steps = steps();
    let url = harvest();
    for seed in 1..=24 {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), &url);
        let budgets = app.project_tracking.budgets.budgets_for_mut(2025);
        budgets.push(ProjectBudget {
            id: 1,
            name: "Cake".into(),
            budget_hours: 50.0,
            project_ids: vec![10],
            task_ids: Vec::new(),
            scope: BudgetScope::Me,
        });
        app.team_settings.members.push(team_member(9, "Wheatley"));
        let client = app.client.clone();
        let mut dice = Dice(seed);
        let mut path = Vec::new();
        let mut tasks = Vec::new();
        let mut answers = Vec::new();
        for _ in 0..60 {
            if app.client.is_none() {
                app.client.clone_from(&client);
                tasks.push(app.update(Message::LoadProfile));
            }
            match dice.below(4) {
                0 | 1 => {
                    let step = steps[dice.below(steps.len())].clone();
                    path.push(format!("{step:?}"));
                    tasks.push(app.update(step));
                }
                2 if !tasks.is_empty() => {
                    let task = tasks.swap_remove(dice.below(tasks.len()));
                    answers.extend(messages(task).await);
                }
                _ if !answers.is_empty() => {
                    let answer = answers.swap_remove(dice.below(answers.len()));
                    tasks.push(app.update(answer));
                }
                _ => {}
            }
        }
        while !tasks.is_empty() || !answers.is_empty() {
            for task in std::mem::take(&mut tasks) {
                answers.extend(messages(task).await);
            }
            if !answers.is_empty() {
                let answer = answers.swap_remove(dice.below(answers.len()));
                tasks.push(app.update(answer));
            }
        }
        let reads = &app.account_requests.reads;
        assert!(reads.is_idle(), "{seed}: {reads:?} after {path:#?}");
        for page in &PAGES {
            assert!(!app.is_loading(page), "{seed}: {page:?} after {path:#?}");
        }
        let texts = shown(&app).await;
        let is_loading = texts.iter().any(|text| text.contains("oading"));
        assert!(!is_loading, "{seed}: {texts:?} after {path:#?}");
    }
}
