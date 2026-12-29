//! Where vacation is booked: the project of the task, and the tasks the form offers.

use super::*;
use crate::app::drawn::shown;
use easy_harvest_core::models::{ClientRef, ProjectRef, ProjectTaskAssignment, TaskRef};

mod any_order;

/// Builds a project assignment carrying a single holiday-task assignment with
/// the given billable flag.
fn holiday_assignment(
    assignment_id: i64,
    project_id: i64,
    project_name: &str,
    task_id: i64,
    billable: bool,
) -> ProjectAssignment {
    ProjectAssignment {
        id: assignment_id,
        project: ProjectRef {
            id: project_id,
            name: project_name.into(),
            code: None,
        },
        client: ClientRef {
            id: 1,
            name: "Client".into(),
        },
        is_active: true,
        is_project_manager: false,
        budget: None,
        task_assignments: vec![ProjectTaskAssignment {
            id: assignment_id,
            task: TaskRef {
                id: task_id,
                name: "Holiday".into(),
            },
            is_active: true,
            billable: Some(billable),
        }],
    }
}

/// When the holiday task appears in multiple project assignments, the
/// non-billable one must be chosen so vacation entries don't appear on a client
/// invoice.  The billable assignment is placed first to prove first-match is
/// NOT used.
///
/// The selection logic is extracted into `vacation::select_holiday_project_id`
/// so it can be tested without an Iced runtime or a Harvest client.
#[test]
fn vacation_submit_prefers_non_billable_project() {
    let task_id: i64 = 42;

    // Billable project — placed first to verify first-match is not used.
    let billable_pa = holiday_assignment(1, 100, "Billable Project", task_id, true);
    // Non-billable project — placed second; must win the selection.
    let non_billable_pa = holiday_assignment(2, 200, "Internal Project", task_id, false);

    // Drive the real production selection function (called by FormSubmit handler).
    let assignments = vec![billable_pa, non_billable_pa];
    let project_id = select_holiday_project_id(&assignments, task_id);

    assert_eq!(
        project_id,
        Some(200),
        "non-billable project (id=200) must be preferred over the billable one (id=100)"
    );

    // Additional: when ALL assignments are billable, fall back to the first one.
    let billable_pa2 = holiday_assignment(3, 300, "Billable 2", task_id, true);
    let all_billable = vec![
        holiday_assignment(4, 400, "First Billable", task_id, true),
        billable_pa2,
    ];
    let fallback_id = select_holiday_project_id(&all_billable, task_id);
    assert_eq!(
        fallback_id,
        Some(400),
        "when all projects are billable, first match (id=400) must be selected"
    );
}

/// Harvest takes no more hours on a closed task or project, so vacation goes where it can.
#[tokio::test]
async fn vacation_is_booked_only_where_harvest_takes_hours() {
    let mut closed_project = holiday_assignment(1, 100, "Test Chamber 17", 42, false);
    closed_project.is_active = false;
    let mut closed_task = holiday_assignment(2, 200, "Test Chamber 18", 42, false);
    closed_task.task_assignments[0].is_active = false;
    let open = holiday_assignment(3, 300, "Test Chamber 19", 42, true);
    let all = [closed_project.clone(), closed_task.clone(), open.clone()];
    assert_eq!(select_holiday_project_id(&all, 42), Some(300));
    assert_eq!(select_holiday_project_id(&all[..2], 42), None);

    // Task 41 is closed: the form neither offers nor chooses it.
    closed_task.task_assignments[0].task = TaskRef {
        id: 41,
        name: "Cake".into(),
    };
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.page = Page::Vacation;
    app.settings.holiday_task_ids = vec![41, 42];
    app.assignments = vec![closed_task, open];
    drop(app.update_vacation(VacationMsg::ShowForm));
    let form = app.vacation.form.as_ref().unwrap();
    assert_eq!(form.selected_task_id, Some(42));
    let texts = shown(&app).await;
    assert!(texts.iter().any(|t| t == "Holiday"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Cake"), "{texts:?}");
}
