use super::project_tracking::visible_and_hidden_cards;
use super::tasks::{
    compute_budget_summaries, dedup_entries_by_id, load_project_cache, on_blocking_pool,
    save_project_cache,
};
use super::work_day_edit::{BreakFields, EditField};
use super::*;
use easy_harvest_core::budget_split::{ManagedBudget, PersonSplit};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::models::{ClientRef, ProjectRef, TaskRef, UserRef};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::project_budgets::BudgetScope;
use easy_harvest_core::state::settings::UpdateChannel;
use easy_harvest_core::stats::PeriodStats;

// ── validate_profile tests ──────────────────────────────────────────────────

fn profile_form(weekly: &str, holidays: &str, first_day: &str) -> SettingsFormState {
    SettingsFormState {
        weekly_hours_input: weekly.into(),
        holidays_input: holidays.into(),
        first_work_day_input: first_day.into(),
        ..Default::default()
    }
}

#[test]
fn validate_profile_valid() {
    let f = profile_form("41", "25", "01.06.2025");
    let p = f.validate_profile().unwrap();
    assert!((p.weekly_hours - 41.0).abs() < f64::EPSILON);
    assert_eq!(p.holidays, 25);
    assert_eq!(
        p.first_work_day,
        Some(easy_harvest_core::time::Date::new(2025, 6, 1).unwrap())
    );
}

#[test]
fn validate_profile_empty_first_day() {
    let f = profile_form("42", "25", "");
    let p = f.validate_profile().unwrap();
    assert!(p.first_work_day.is_none());
}

#[test]
fn validate_profile_comma_decimal() {
    let f = profile_form("41,5", "25", "");
    let p = f.validate_profile().unwrap();
    assert!((p.weekly_hours - 41.5).abs() < f64::EPSILON);
}

#[test]
fn validate_profile_bad_hours() {
    let f = profile_form("0", "25", "");
    f.validate_profile().unwrap_err();
    let f = profile_form("200", "25", "");
    f.validate_profile().unwrap_err();
    let f = profile_form("abc", "25", "");
    f.validate_profile().unwrap_err();
}

#[test]
fn validate_profile_bad_date() {
    let f = profile_form("41", "25", "2025-06-01");
    f.validate_profile().unwrap_err();
}

#[test]
fn validate_profile_max_weekly_hours() {
    // 168h/week is the maximum valid value (24h × 7 days).
    let f = profile_form("168", "0", "");
    f.validate_profile().unwrap();
    // One over the limit must be rejected.
    let f = profile_form("168.01", "0", "");
    f.validate_profile().unwrap_err();
}

// ── compute_budget_summaries tests ─────────────────────────────────────────

fn make_entry(id: i64, project_id: i64, task_id: i64, hours: f64, billable: bool) -> TimeEntry {
    TimeEntry {
        id,
        spent_date: "2025-06-01".into(),
        hours,
        hours_without_timer: None,
        rounded_hours: None,
        notes: None,
        is_locked: false,
        is_running: false,
        is_billed: false,
        approval_status: None,
        billable,
        timer_started_at: None,
        project: ProjectRef {
            id: project_id,
            name: format!("P{project_id}"),
            code: None,
        },
        task: TaskRef {
            id: task_id,
            name: format!("T{task_id}"),
        },
        client: ClientRef {
            id: 1,
            name: "Client".into(),
        },
        user: UserRef { id: 1, name: None },
        created_at: String::new(),
        updated_at: String::new(),
    }
}

#[test]
fn budget_summary_single_budget() {
    use easy_harvest_core::state::project_budgets::ProjectBudget;

    let budgets = vec![ProjectBudget {
        id: 1,
        name: "Test".into(),
        budget_hours: 100.0,
        project_ids: vec![10],
        task_ids: vec![],
        scope: BudgetScope::default(),
    }];
    let entries = vec![
        make_entry(1, 10, 1, 5.0, false),
        make_entry(2, 10, 2, 3.0, false),
        make_entry(3, 20, 1, 10.0, false), // different project, should be ignored
    ];
    let summaries = compute_budget_summaries(&budgets, &entries, Some(1));
    assert_eq!(summaries.len(), 1);
    assert!((summaries[0].used_hours - 8.0).abs() < f64::EPSILON);
    assert!((summaries[0].remaining_hours - 92.0).abs() < f64::EPSILON);
}

#[test]
fn budget_summary_no_matching_entries() {
    use easy_harvest_core::state::project_budgets::ProjectBudget;

    let budgets = vec![ProjectBudget {
        id: 1,
        name: "Empty".into(),
        budget_hours: 50.0,
        project_ids: vec![99],
        task_ids: vec![],
        scope: BudgetScope::default(),
    }];
    let entries = vec![make_entry(1, 10, 1, 5.0, false)];
    let summaries = compute_budget_summaries(&budgets, &entries, Some(1));
    assert_eq!(summaries.len(), 1);
    assert!((summaries[0].used_hours - 0.0).abs() < f64::EPSILON);
    assert!((summaries[0].remaining_hours - 50.0).abs() < f64::EPSILON);
}

#[test]
fn budget_summary_task_id_filtering() {
    use easy_harvest_core::state::project_budgets::ProjectBudget;

    let budgets = vec![ProjectBudget {
        id: 1,
        name: "Filtered".into(),
        budget_hours: 100.0,
        project_ids: vec![10],
        task_ids: vec![1], // only task 1
        scope: BudgetScope::default(),
    }];
    let entries = vec![
        make_entry(1, 10, 1, 5.0, false), // matches
        make_entry(2, 10, 2, 8.0, false), // wrong task, excluded
    ];
    let summaries = compute_budget_summaries(&budgets, &entries, Some(1));
    assert_eq!(summaries.len(), 1);
    assert!((summaries[0].used_hours - 5.0).abs() < f64::EPSILON);
}

#[test]
fn budget_summary_multiple_budgets() {
    use easy_harvest_core::state::project_budgets::ProjectBudget;

    let budgets = vec![
        ProjectBudget {
            id: 1,
            name: "A".into(),
            budget_hours: 100.0,
            project_ids: vec![10],
            task_ids: vec![],
            scope: BudgetScope::default(),
        },
        ProjectBudget {
            id: 2,
            name: "B".into(),
            budget_hours: 50.0,
            project_ids: vec![20],
            task_ids: vec![],
            scope: BudgetScope::default(),
        },
    ];
    let entries = vec![
        make_entry(1, 10, 1, 10.0, false),
        make_entry(2, 20, 1, 25.0, false),
    ];
    let summaries = compute_budget_summaries(&budgets, &entries, Some(1));
    assert_eq!(summaries.len(), 2);
    assert!((summaries[0].used_hours - 10.0).abs() < f64::EPSILON);
    assert!((summaries[1].used_hours - 25.0).abs() < f64::EPSILON);
    assert!((summaries[1].pct_used - 0.5).abs() < f64::EPSILON);
}

#[test]
fn budget_summary_running_timer_uses_hours_field() {
    // Running timer entries: Harvest returns is_running=true and hours=accumulated.
    // compute_budget_summaries uses e.hours unconditionally — this test documents
    // and locks that semantic. If the intent ever changes to exclude in-progress
    // timer time, update this test and the implementation together.
    use easy_harvest_core::state::project_budgets::ProjectBudget;

    let budget = ProjectBudget {
        id: 1,
        name: "Test Project".into(),
        project_ids: vec![10],
        task_ids: vec![],
        scope: BudgetScope::default(),
        budget_hours: 100.0,
    };

    let mut running_entry = make_entry(1, 10, 1, 3.5, true);
    running_entry.is_running = true;
    running_entry.hours_without_timer = Some(3.0); // timer has added 0.5h so far

    let summaries = compute_budget_summaries(&[budget], &[running_entry], Some(1));

    assert_eq!(summaries.len(), 1);
    // e.hours (3.5) is used, not hours_without_timer (3.0)
    assert!(
        (summaries[0].used_hours - 3.5).abs() < 1e-9,
        "expected used_hours = 3.5 (e.hours), got {}",
        summaries[0].used_hours
    );
}

#[test]
fn adj_form_validate_year_boundary_dates() {
    // Jan 1 and Dec 31 of the target year must both be accepted.
    let jan1 = OvertimeAdjustmentForm {
        date_input: "01.01.2025".into(),
        hours_input: "4".into(),
        reason_input: "Test".into(),
        ..Default::default()
    };
    jan1.validate(2025).unwrap();

    let dec31 = OvertimeAdjustmentForm {
        date_input: "31.12.2025".into(),
        hours_input: "4".into(),
        reason_input: "Test".into(),
        ..Default::default()
    };
    dec31.validate(2025).unwrap();
}

// ── BudgetForm::validate tests ─────────────────────────────────────────────

#[test]
fn budget_form_validate_valid() {
    let form = BudgetForm {
        name_input: "  Education  ".into(),
        budget_hours_input: "70,5".into(),
        selected_projects: vec![(42, "Proj".into(), "Client".into())],
        ..Default::default()
    };
    let v = form.validate().unwrap();
    assert_eq!(v.name, "Education");
    assert!((v.budget_hours - 70.5).abs() < f64::EPSILON);
    assert_eq!(v.project_ids, vec![42]);
    assert!(v.editing_id.is_none());
}

#[test]
fn budget_form_validate_empty_name() {
    let form = BudgetForm {
        name_input: "  ".into(),
        budget_hours_input: "10".into(),
        selected_projects: vec![(1, "P".into(), "C".into())],
        ..Default::default()
    };
    form.validate().unwrap_err();
}

#[test]
fn budget_form_validate_bad_hours() {
    let form = BudgetForm {
        name_input: "Test".into(),
        budget_hours_input: "abc".into(),
        selected_projects: vec![(1, "P".into(), "C".into())],
        ..Default::default()
    };
    form.validate().unwrap_err();

    let form = BudgetForm {
        name_input: "Test".into(),
        budget_hours_input: "0".into(),
        selected_projects: vec![(1, "P".into(), "C".into())],
        ..Default::default()
    };
    form.validate().unwrap_err();

    let form = BudgetForm {
        name_input: "Test".into(),
        budget_hours_input: "-5".into(),
        selected_projects: vec![(1, "P".into(), "C".into())],
        ..Default::default()
    };
    form.validate().unwrap_err();
}

#[test]
fn budget_form_validate_no_projects() {
    let form = BudgetForm {
        name_input: "Test".into(),
        budget_hours_input: "10".into(),
        selected_projects: vec![],
        ..Default::default()
    };
    form.validate().unwrap_err();
}

#[test]
fn budget_form_validate_preserves_editing_id() {
    let form = BudgetForm {
        name_input: "Test".into(),
        budget_hours_input: "10".into(),
        selected_projects: vec![(1, "P".into(), "C".into())],
        editing_id: Some(42),
        ..Default::default()
    };
    assert_eq!(form.validate().unwrap().editing_id, Some(42));
}

// ── OvertimeAdjustmentForm::validate tests ─────────────────────────────────

#[test]
fn adj_form_validate_valid() {
    let form = OvertimeAdjustmentForm {
        date_input: "15.06.2025".into(),
        hours_input: "-8,5".into(),
        reason_input: " Hours payout ".into(),
        ..Default::default()
    };
    let v = form.validate(2025).unwrap();
    assert_eq!(v.date, Date::new(2025, 6, 15).unwrap());
    assert!((v.hours - (-8.5)).abs() < f64::EPSILON);
    assert_eq!(v.reason, "Hours payout");
}

#[test]
fn adj_form_validate_iso_date() {
    let form = OvertimeAdjustmentForm {
        date_input: "2025-03-01".into(),
        hours_input: "4".into(),
        reason_input: "Bonus".into(),
        ..Default::default()
    };
    form.validate(2025).unwrap();
}

#[test]
fn adj_form_validate_bad_date() {
    let form = OvertimeAdjustmentForm {
        date_input: "not-a-date".into(),
        hours_input: "4".into(),
        reason_input: "Test".into(),
        ..Default::default()
    };
    form.validate(2025).unwrap_err();
}

#[test]
fn adj_form_validate_wrong_year() {
    let form = OvertimeAdjustmentForm {
        date_input: "15.06.2024".into(),
        hours_input: "4".into(),
        reason_input: "Test".into(),
        ..Default::default()
    };
    form.validate(2025).unwrap_err();
}

#[test]
fn adj_form_validate_zero_hours() {
    let form = OvertimeAdjustmentForm {
        date_input: "15.06.2025".into(),
        hours_input: "0".into(),
        reason_input: "Test".into(),
        ..Default::default()
    };
    form.validate(2025).unwrap_err();
}

#[test]
fn adj_form_validate_empty_reason() {
    let form = OvertimeAdjustmentForm {
        date_input: "15.06.2025".into(),
        hours_input: "4".into(),
        reason_input: "  ".into(),
        ..Default::default()
    };
    form.validate(2025).unwrap_err();
}

// ── BudgetForm::validate must reject infinity ─────────────────────────

#[test]
fn budget_form_validate_rejects_infinity() {
    let form = BudgetForm {
        name_input: "Test".into(),
        budget_hours_input: "inf".into(),
        selected_projects: vec![(1, "Proj".into(), "Client".into())],
        ..Default::default()
    };
    assert!(
        form.validate().is_err(),
        "infinite budget_hours must be rejected"
    );
}

// ── the vacation entitlement is 0 for pre-employment years ────

#[test]
fn effective_holiday_days_before_employment_returns_zero() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.total_holiday_days_per_year = 25;
    app.settings.first_work_day = Date::new(2025, 6, 1);
    let entitlement = |year| app.vacation_entitlement(Person::Own, year).unwrap();
    // 2024 is entirely before employment started — must be 0.
    assert_eq!(
        entitlement(2024),
        0.0,
        "year before first_work_day must return 0 entitlement"
    );
    // 2023 also 0.
    assert_eq!(entitlement(2023), 0.0);
    // 2025 is the employment year — proration applies (non-zero).
    assert!(entitlement(2025) > 0.0);
    // 2026 is a full year — full entitlement.
    assert_eq!(entitlement(2026), 25.0);
}

// ── store::settings::load preserves valid fields even when numeric fields are out of range ──

#[test]
fn settings_load_invalid_hours_preserves_account_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Write a settings.json where total_weekly_hours is out of range (200.0 > 168.0)
    // but all other fields (account_id, holiday_task_ids, etc.) are valid.
    let json = r#"{
        "account_id": "preserve-me",
        "default_break_minutes": 45,
        "total_weekly_hours": 200.0,
        "work_percentage": 1.0,
        "total_holiday_days_per_year": 25,
        "holiday_task_ids": [42]
    }"#;
    std::fs::write(dir.path().join("settings.json"), json).unwrap();

    let loaded = easy_harvest_store::settings::load(dir.path()).0;
    // account_id must be preserved even though total_weekly_hours was invalid.
    assert_eq!(
        loaded.account_id, "preserve-me",
        "account_id must be preserved when only numeric fields are invalid"
    );
    assert_eq!(
        loaded.holiday_task_ids,
        vec![42],
        "holiday_task_ids must be preserved"
    );
    // The invalid weekly hours must be clamped to the default.
    assert_eq!(
        loaded.total_weekly_hours, 41.0,
        "invalid total_weekly_hours must be reset to default"
    );
}

// ── State-machine tests ─────────────────────────────
//
// These tests construct a minimal EasyHarvest via `test_instance`, manipulate
// its settings, dispatch a message, and assert on the resulting state.  The
// Harvest client is None so any background tasks short-circuit to Task::none().

pub(super) fn zero_balance() -> YearBalance {
    YearBalance {
        period: PeriodStats {
            total_hours: 0.0,
            expected_hours: 0.0,
            balance_hours: 0.0,
            working_days_expected: 0,
            days_with_entries: 0,
        },
        carryover_hours: 0.0,
        manual_adjustments_hours: 0.0,
        total_balance: 10.0,
    }
}

pub(super) fn zero_holiday_stats() -> HolidayStats {
    HolidayStats {
        days_taken: 0.0,
        days_remaining: 5.0,
        total_days: 25.0,
    }
}

// ── vacation prefers non-billable project ──────────────────────────────

/// Builds a project assignment carrying a single holiday-task assignment with
/// the given billable flag.
fn holiday_assignment(
    assignment_id: i64,
    project_id: i64,
    project_name: &str,
    task_id: i64,
    billable: bool,
) -> ProjectAssignment {
    use easy_harvest_core::models::ProjectTaskAssignment;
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
    use super::vacation::select_holiday_project_id;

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

// ── recompute_vacation_summary without weekly hours ─────────────

/// Without weekly hours a day has no hours.
/// Division by them must be guarded so `used_days` / `booked_days` are
/// 0.0, not NaN or ∞.
#[test]
fn vacation_summary_zero_epd_no_nan() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    app.settings.total_weekly_hours = 0.0;
    app.settings.holiday_task_ids = vec![99];

    // A holiday entry in the past (before test_instance's current_date 2025-01-15).
    let mut entry = make_entry(1, 1, 99, 8.0, false);
    entry.spent_date = "2025-01-10".into();
    app.vacation.entries = vec![entry];
    app.vacation.year = 2025;

    app.recompute_vacation_summary();

    let summary = app.vacation.summary.expect("summary must be computed");
    assert!(!summary.used_days.is_nan(), "used_days must not be NaN");
    assert!(
        !summary.used_days.is_infinite(),
        "used_days must not be Infinite"
    );
    assert!(!summary.booked_days.is_nan(), "booked_days must not be NaN");
    assert!(
        !summary.booked_days.is_infinite(),
        "booked_days must not be Infinite"
    );
    assert_eq!(
        summary.used_days, 0.0,
        "used_days must be 0.0 when a day has no hours (guard against division by zero)"
    );
    assert_eq!(
        summary.booked_days, 0.0,
        "booked_days must be 0.0 when a day has no hours"
    );
}

// ── month_summaries uses YTD-capped entries ───────────────────────────

/// `month_summaries_ytd` must only reflect entries up to `balance_end`.
/// An entry dated in the future must not inflate any month's `total_hours`.
///
/// The filtering is done inside the extracted `tasks::month_summaries_ytd`
/// helper (which `load_stats_task` calls) rather than in the caller.  Passing
/// `all_entries` (with the future entry) exercises the fix directly: if the
/// ytd filter were removed from `month_summaries_ytd`, July would get 8 h and
/// the assertion below would fail.
#[test]
fn month_summaries_excludes_future_entries() {
    use super::tasks::month_summaries_ytd;
    use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};

    // balance_end = 2025-01-15 (matches test_instance's current_date).
    let balance_end = Date::new(2025, 1, 15).unwrap();

    // Past entry: falls within YTD range — must appear in January totals.
    let mut past = make_entry(1, 1, 1, 5.0, false);
    past.spent_date = "2025-01-10".into();

    // Future entry: beyond balance_end — must be excluded from monthly totals.
    let mut future = make_entry(2, 1, 1, 8.0, false);
    future.spent_date = "2025-07-01".into();

    // Pass all_entries (unfiltered) — the helper must apply the ytd cap itself.
    let all_entries = vec![past, future];
    let hours = WorkHours {
        weekly: 40.0,
        pensum: Pensum::constant(Percentage::FULL),
    };
    let summaries = month_summaries_ytd(&all_entries, 2025, None, &hours, &[], balance_end);

    // July must have zero hours — the future entry must be excluded.
    let july = summaries
        .iter()
        .find(|m| m.month == 7)
        .expect("July summary must exist");
    assert_eq!(
        july.total_hours, 0.0,
        "future entry in July must not appear when month_summaries_ytd applies the ytd cap"
    );

    // January must still reflect the past entry.
    let jan = summaries
        .iter()
        .find(|m| m.month == 1)
        .expect("January summary must exist");
    assert!(
        jan.total_hours > 0.0,
        "past entry in January must be reflected"
    );
}

// ── TimerStarted clears is_running on other entries ───────────────────

/// When a timer is successfully started on one entry, all other entries
/// in `self.entries` must have `is_running` set to false.
#[test]
fn timer_started_clears_other_running_entries() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    // test_instance uses current_date = 2025-01-15.
    let today = "2025-01-15";

    // Entry A — currently running.
    let mut entry_a = make_entry(1, 1, 1, 2.0, false);
    entry_a.spent_date = today.into();
    entry_a.is_running = true;

    // Entry B — idle; timer will be started on this one.
    let mut entry_b = make_entry(2, 1, 1, 3.0, false);
    entry_b.spent_date = today.into();
    entry_b.is_running = false;

    app.entries = vec![entry_a, entry_b];

    // Simulate the API response that starts entry B's timer.
    let mut updated_b = make_entry(2, 1, 1, 3.0, false);
    updated_b.spent_date = today.into();
    updated_b.is_running = true;

    drop(app.update_entries(EntryMsg::TimerStarted(Ok(updated_b))));

    // Entry A must now have is_running = false.
    let a = app
        .entries
        .iter()
        .find(|e| e.id == 1)
        .expect("entry A must exist");
    assert!(
        !a.is_running,
        "entry A must have is_running cleared after another entry's timer is started"
    );

    // Entry B must have is_running = true (the started one).
    let b = app
        .entries
        .iter()
        .find(|e| e.id == 2)
        .expect("entry B must exist");
    assert!(
        b.is_running,
        "entry B must remain is_running = true after its timer is started"
    );
}

// ── AssignmentsLoaded generation guard ────────────────────────────────

/// A stale `AssignmentsLoaded` response (generation < current) must be
/// silently discarded without overwriting self.assignments.
#[test]
fn assignments_loaded_discards_stale_generation() {
    use easy_harvest_core::models::ProjectAssignment;

    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    // Simulate having made two load requests; generation is now 2.
    app.assignments_gen = 2;
    // No assignments yet.
    assert!(app.assignments.is_empty());

    // A response arrives from the first (stale) request.
    let stale_assignment = ProjectAssignment {
        id: 99,
        project: ProjectRef {
            id: 999,
            name: "Stale Project".into(),
            code: None,
        },
        client: ClientRef {
            id: 1,
            name: "Client".into(),
        },
        is_active: true,
        is_project_manager: false,
        budget: None,
        task_assignments: vec![],
    };
    drop(app.update_entries(EntryMsg::AssignmentsLoaded(1, Ok(vec![stale_assignment]))));

    assert!(
        app.assignments.is_empty(),
        "stale AssignmentsLoaded (gen=1) must not update assignments when current gen=2"
    );
}

// ── EditSave rejects break outside work-day envelope ──────────────────

/// `EditSave` must reject a break whose start time falls before the work
/// day's `start_time` and set `error_banner` instead of saving.
#[test]
fn work_day_break_outside_envelope_rejected() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    // Set up edit inputs: work day 09:00–17:00, break at 07:00 (before start).
    app.work_day_edit.start = EditField::typed("09:00");
    app.work_day_edit.end = EditField::typed("17:00");
    app.work_day_edit.breaks = vec![BreakFields {
        start: EditField::typed("07:00"),
        end: EditField::typed("08:00"),
        ..BreakFields::default()
    }];

    drop(app.update_work_day(WorkDayMsg::EditSave));

    assert!(
        app.error_banner.is_some(),
        "EditSave must set error_banner when a break starts before the work day start_time"
    );
}

// ── Work-day transitions and edits keep offsets and the 24:00 flag right ──

/// `Start` records the clock zone's offset beside the start time.
#[test]
fn work_day_start_records_the_offset() {
    use easy_harvest_core::state::work_day::Stamp;
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(app.update_work_day(WorkDayMsg::Start));
    let day = app.work_day_store.get_or_default(app.now.date());
    let offset = app.zone.offset_at(app.now_stamp);
    assert_eq!(
        day.start_stamp(),
        Some(Stamp::new(app.now.time(), Some(offset)))
    );
}

/// `Resume` after a 24:00 end clears the end with its flag and records no
/// gap break; after an earlier end the gap break keeps the end's offset.
#[test]
fn work_day_resume_clears_the_midnight_flag() {
    use easy_harvest_core::state::work_day::{DayEnd, Stamp, WorkDay};
    use easy_harvest_core::time::Time;
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let offset = Some(app.zone.offset_at(app.now_stamp));
    let mut day = WorkDay::new(app.now.date());
    day.set_start(Some(Stamp::new(Time::new(9, 0, 0).unwrap(), offset)));
    day.set_end(Some(Stamp::new(DayEnd::Midnight, offset)));
    app.work_day_store.set(day.clone());
    app.work_day_store.save(dir.path()).unwrap();

    drop(app.update_work_day(WorkDayMsg::Resume));
    let resumed = app.work_day_store.get_or_default(app.now.date());
    assert_eq!(resumed.end_stamp(), None);
    assert!(!resumed.ends_at_midnight);
    assert!(resumed.breaks.is_empty());

    let ended_at = Time::new(10, 0, 0).unwrap();
    day.set_end(Some(Stamp::new(DayEnd::At(ended_at), offset)));
    app.work_day_store.set(day);
    app.work_day_store.save(dir.path()).unwrap();
    drop(app.update_work_day(WorkDayMsg::Resume));
    let resumed = app.work_day_store.get_or_default(app.now.date());
    assert_eq!(resumed.breaks.len(), 1);
    assert_eq!(
        resumed.breaks[0].start_stamp(),
        Stamp::new(ended_at, offset)
    );
    assert_eq!(
        resumed.breaks[0].end_stamp(),
        Some(Stamp::new(DayEnd::At(app.now.time()), offset))
    );
}

/// `EditSave` keeps an unchanged start as stored; a changed 24:00 end and a
/// new break get the offset of the other time zone the day was recorded in,
/// and the end loses the 24:00 flag.
#[test]
fn work_day_edit_save_keeps_unchanged_fields_and_resolves_typed_ones() {
    use easy_harvest_core::state::work_day::{DayEnd, Stamp, WorkDay};
    use easy_harvest_core::time::{Time, UtcOffset};
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let stored = UtcOffset::from_seconds(5 * 3600);
    let mut day = WorkDay::new(app.current_date);
    day.set_start(Some(Stamp::new(Time::new(9, 0, 7).unwrap(), stored)));
    day.set_end(Some(Stamp::new(DayEnd::Midnight, stored)));
    app.work_day_store.set(day.clone());

    for msg in [
        WorkDayMsg::EditStart,
        WorkDayMsg::EndInputChanged("17:00".into()),
        WorkDayMsg::BreakAdd,
        WorkDayMsg::BreakStartChanged(0, "12:00".into()),
        WorkDayMsg::BreakEndChanged(0, "13:00".into()),
        WorkDayMsg::EditSave,
    ] {
        drop(app.update_work_day(msg));
    }

    let saved = app.work_day_store.get_or_default(app.current_date);
    assert!(!app.work_day_edit.edit_mode);
    assert_eq!(saved.start_stamp(), day.start_stamp());
    assert_eq!(
        saved.end_stamp(),
        Some(Stamp::new(DayEnd::At(Time::new(17, 0, 0).unwrap()), stored))
    );
    assert!(!saved.ends_at_midnight);
    assert_eq!(saved.breaks[0].start_offset, stored);
}

/// `Resume` compares instants: an end recorded in the first pass of the
/// repeated October hour is in the past during the second pass, though its
/// wall time is later.
#[test]
fn work_day_resume_compares_instants_in_the_repeated_hour() {
    use easy_harvest_core::state::work_day::{DayEnd, Stamp, WorkDay};
    use easy_harvest_core::time::{Time, UtcOffset};
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let oct25 = Date::new(2026, 10, 25).unwrap();
    let zone = Zone::named("Europe/Zurich").unwrap();
    // 02:10 +01:00, the second pass through 02:10.
    let now = zone
        .instant(
            oct25,
            Time::new(2, 10, 0).unwrap(),
            UtcOffset::from_seconds(3600),
        )
        .unwrap();
    app.clock = super::Clock::FixedIn(now, zone);
    app.current_date = oct25;
    let _: Option<Date> = app.refresh_now();
    let summer = UtcOffset::from_seconds(2 * 3600);
    let mut day = WorkDay::new(oct25);
    day.set_start(Some(Stamp::new(Time::new(1, 0, 0).unwrap(), summer)));
    day.set_end(Some(Stamp::new(
        DayEnd::At(Time::new(2, 30, 0).unwrap()),
        summer,
    )));
    let (mut store, _) = easy_harvest_store::persistence::WorkDayStore::load(dir.path(), 2026, 10);
    store.set(day);
    app.work_day_store = store;

    drop(app.update(Message::WorkDay(WorkDayMsg::Resume)));

    let resumed = app.work_day_store.get_or_default(oct25);
    assert_eq!(resumed.end_stamp(), None);
    assert_eq!(resumed.breaks.len(), 1, "the gap is recorded as a break");
    assert_eq!(resumed.breaks[0].start_offset, summer);
}

// ── PageChanged clears date_picker.open ───────────────────────────────

/// Navigating to any page must close the date-picker popup so it does
/// not remain open on pages where it is not rendered.
#[test]
fn page_changed_clears_date_picker() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    app.date_picker.open = true;

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));

    assert!(
        !app.date_picker.open,
        "date_picker.open must be false after PageChanged"
    );
}

// ── PageChanged must clear work_day_edit ────────────────────────────────

#[test]
fn page_changed_clears_work_day_edit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    app.work_day_edit.edit_mode = true;
    app.work_day_edit.start = EditField::typed("08:00");

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));

    assert!(
        !app.work_day_edit.edit_mode,
        "edit_mode must be cleared on PageChanged"
    );
    assert!(
        app.work_day_edit.start.input.is_empty(),
        "start_input must be cleared on PageChanged"
    );
}

// ── WizardProfileContinue must reject holidays > 365 ───────────────────

#[test]
fn wizard_profile_continue_rejects_holidays_above_365() {
    use crate::app::settings::SettingsMsg;
    use tempfile::TempDir;
    let tmp = TempDir::new().unwrap();
    let mut app = EasyHarvest::test_instance(tmp.path());

    // Set up a valid profile in the form except for holidays
    app.settings_form.weekly_hours_input = "40".into();
    app.settings_form.percentage_input = "100".into();
    app.settings_form.first_work_day_input = "01.01.2020".into();
    app.settings_form.holidays_input = "366".into(); // one above maximum

    drop(app.update_settings(SettingsMsg::WizardProfileContinue));

    assert!(
        app.settings_form.profile_error.is_some(),
        "expected profile_error to be set for holidays > 365"
    );
    assert_ne!(
        app.settings.total_holiday_days_per_year, 366,
        "settings must not have been updated with the invalid value"
    );
}

// ── WizardBack from step 2 navigates forward into the app ──────────────

/// Regression test: dispatching `WizardBack` while `wizard_step == 2` must
/// navigate to `Page::Day` (skip forward), not back to the credentials screen.
/// The bug was that `WizardBack` decremented `wizard_step` without setting page.
#[test]
fn wizard_back_from_step2_navigates_to_day() {
    let tmp = tempfile::TempDir::new().unwrap();
    let mut app = EasyHarvest::test_instance(tmp.path());

    // Simulate the state after successful credential entry: client is set and
    // the wizard has advanced to step 2 (profile configuration).
    // test_instance sets client = None; stub it so the wizard_step == 2 path
    // matches real conditions (client present, profile step open).
    app.wizard_step = 2;
    app.page = Page::Settings;

    drop(app.update_settings(SettingsMsg::WizardBack));

    // Skip must navigate into the app, not back to credentials.
    assert_eq!(
        app.page,
        Page::Day,
        "WizardBack from step 2 must set page = Day (skip forward into app)"
    );
    // wizard_step must be != 2 so the profile wizard is no longer rendered.
    assert_ne!(
        app.wizard_step, 2,
        "WizardBack from step 2 must leave wizard_step != 2 to hide the wizard overlay"
    );
}

// ── ProjectSelected (project_tracking) ─────────

#[test]
fn a_budget_form_takes_an_active_project_once() {
    use easy_harvest_core::models::ProjectAssignment;

    let dir = tempfile::TempDir::new().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());

    let inactive_b = ProjectAssignment {
        id: 10,
        project: ProjectRef {
            id: 1000,
            name: "Inactive B".into(),
            code: None,
        },
        client: ClientRef {
            id: 1,
            name: "Client".into(),
        },
        is_active: false,
        is_project_manager: false,
        budget: None,
        task_assignments: vec![],
    };
    let active_a = ProjectAssignment {
        id: 20,
        project: ProjectRef {
            id: 2000,
            name: "Active A".into(),
            code: None,
        },
        client: ClientRef {
            id: 1,
            name: "Client".into(),
        },
        is_active: true,
        is_project_manager: false,
        budget: None,
        task_assignments: vec![],
    };
    let active_c = ProjectAssignment {
        id: 30,
        project: ProjectRef {
            id: 3000,
            name: "Active C".into(),
            code: None,
        },
        client: ClientRef {
            id: 1,
            name: "Client".into(),
        },
        is_active: true,
        is_project_manager: false,
        budget: None,
        task_assignments: vec![],
    };
    app.assignments = vec![inactive_b, active_a, active_c];

    // Open the budget form
    drop(app.update_project_tracking(ProjectTrackingMsg::ShowForm));
    assert!(app.project_tracking.form.is_some());

    // The inactive project is not offered, so it cannot be selected either.
    for id in [1000, 3000, 3000] {
        drop(app.update_project_tracking(ProjectTrackingMsg::ProjectSelected(id)));
    }

    let selected = &app
        .project_tracking
        .form
        .as_ref()
        .unwrap()
        .selected_projects;
    let active_c = (3000, "Active C".to_owned(), "Client".to_owned());
    assert_eq!(*selected, [active_c]);
}

// ── EntryForm.submitting is cleared on Created/Updated error ───────────

/// The request of a form that was opened as sent, without a submit.
fn first_request(app: &EasyHarvest) -> SaveRequest {
    SaveRequest {
        number: 0,
        date: app.current_date,
    }
}

fn created(app: &EasyHarvest, entry: TimeEntry) -> EntryMsg {
    let entry = CreatedEntry {
        entry,
        timer_error: None,
    };
    EntryMsg::Created(first_request(app), Ok(entry))
}

/// When an API response arrives with an error, the submitting flag must
/// be cleared so the user can retry without dismissing the form.
#[test]
fn entry_form_submitting_cleared_on_created_error() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());

    // Manually set up a form with submitting = true (as if a request is in flight).
    let mut form = EntryForm::new();
    form.submitting = true;
    app.entry_form = Some(form);

    // Simulate a refused create attempt.
    let refused = Err(SaveError::Refused("API error (422)".into()));
    drop(app.update_entries(EntryMsg::Created(first_request(&app), refused)));

    let f = app
        .entry_form
        .as_ref()
        .expect("form must still be present after a create error");
    assert!(
        !f.submitting,
        "submitting must be reset to false after Created(Err(...)) so the user can retry"
    );
    assert!(
        f.error.is_some(),
        "error message must be set for the user to see"
    );
}

/// Same as above for the update path.
#[test]
fn entry_form_submitting_cleared_on_updated_error() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());

    let mut form = EntryForm::new();
    form.editing_id = Some(42);
    form.submitting = true;
    app.entry_form = Some(form);

    let refused = Err(SaveError::Refused("server error".into()));
    drop(app.update_entries(EntryMsg::Updated(first_request(&app), refused)));

    let f = app
        .entry_form
        .as_ref()
        .expect("form must still be present after an update error");
    assert!(
        !f.submitting,
        "submitting must be reset to false after Updated(Err(...)) so the user can retry"
    );
    assert!(f.error.is_some());
}

// ── FillRemaining targets worked time, not the expected daily-hours setting ──

/// Regression test: `FillRemaining` must propose the gap between the work-day
/// timer's clocked hours and what's booked, not `max(worked, expected)`.
/// The latter meant that early in the day — before worked hours reached the
/// expected daily target — Fill proposed the full daily target instead of
/// actual worked time, leading to overbooking.
#[test]
fn fill_remaining_targets_worked_time_not_expected_daily_hours() {
    let dir = tempfile::TempDir::new().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());

    // Default settings (41h/week, 100%) give an 8.2h expected daily target,
    // comfortably larger than the ~1h17m worked so far.
    assert!((app.cached_expected_hours - 8.2).abs() < 1e-9);

    // The test clock reads 12:00, so 77 minutes earlier is the same day.
    let now = app.now.time();
    let start = now.minus_minutes(77).unwrap();
    // Round the same way production does (seconds/3600 hours, then *60
    // rounded) rather than truncating, so this matches exactly.
    let worked_secs = start.duration_until(now).seconds();
    let worked_hours = f64::from(i32::try_from(worked_secs).unwrap()) / 3600.0;
    let worked_mins = i64::from(easy_harvest_core::state::work_day::hours_to_minutes(
        worked_hours,
    ));

    let mut work_day = easy_harvest_core::state::work_day::WorkDay::new(app.current_date);
    work_day.start(start, app.zone.offset_at(app.now_stamp));
    app.work_day_store.set(work_day);

    app.entry_form = Some(EntryForm::new());
    drop(app.update_entries(EntryMsg::FillRemaining));

    let hours_input = app.entry_form.as_ref().unwrap().hours_input.clone();
    let expected = format!("{}:{:02}", worked_mins / 60, worked_mins % 60);
    assert_eq!(
        hours_input, expected,
        "Fill must propose the worked time, not the larger expected daily target (8:12)"
    );
}

// ── vacation_row division guard when a day has no hours ──────────
//
// vacation_row is a view function (fn(&EasyHarvest) -> Element) that requires
// a full Iced runtime and cannot be called in unit tests.  The state-level
// guard (`WorkHours::days` gives 0) is
// already exercised by `vacation_summary_zero_epd_no_nan` above.  The per-row
// guard in vacation_view.rs is verified by code inspection.
// Spec reference: docs/superpowers/specs — 06-ui.md F4.

// ── Task 3: TeamSettings wired into app struct/startup ───────────────────────

#[test]
fn test_instance_has_empty_team_roster() {
    let dir = tempfile::tempdir().unwrap();
    let app = EasyHarvest::test_instance(dir.path());
    assert!(app.team_settings.members.is_empty());
    assert!(!app.settings.team_lead_mode);
}

// ── Task 4: TeamMsg / update_team ─────────────────────────────────────────────

use easy_harvest_core::state::team::TeamMember;

pub(super) fn team_member(id: i64, name: &str) -> TeamMember {
    TeamMember {
        harvest_user_id: id,
        display_name: name.into(),
        work_percentage: 1.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![],
        first_work_day: None,
        carryover: std::collections::BTreeMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    }
}

#[test]
fn add_member_rejects_empty_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.add_form.id_input = "12345".into();
    drop(app.update_team(TeamMsg::AddMember));
    assert!(app.team.add_form.error.is_some());
    assert!(app.team_settings.members.is_empty());
}

#[test]
fn add_member_rejects_non_numeric_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.add_form.name_input = "Alex".into();
    app.team.add_form.id_input = "not-a-number".into();
    drop(app.update_team(TeamMsg::AddMember));
    assert!(app.team.add_form.error.is_some());
    assert!(app.team_settings.members.is_empty());
}

#[test]
fn add_member_rejects_duplicate_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(99, "Existing"));
    app.team.add_form.name_input = "Alex".into();
    app.team.add_form.id_input = "99".into();
    drop(app.update_team(TeamMsg::AddMember));
    assert!(app.team.add_form.error.is_some());
    assert_eq!(app.team_settings.members.len(), 1);
}

#[test]
fn add_member_succeeds_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team.add_form.name_input = "Alex".into();
    app.team.add_form.id_input = "555".into();
    drop(app.update_team(TeamMsg::AddMember));
    assert!(app.team.add_form.error.is_none());
    assert_eq!(app.team_settings.members.len(), 1);
    assert_eq!(app.team_settings.members[0].harvest_user_id, 555);
    assert_eq!(app.team_settings.members[0].display_name, "Alex");
    // The form proposes 100 %, whatever the team lead's own pensum is.
    assert_eq!(app.team_settings.members[0].work_percentage, 1.0);

    let reloaded = easy_harvest_store::team::load(dir.path()).0;
    assert_eq!(reloaded.members.len(), 1, "AddMember must persist to disk");
}

#[test]
fn remove_member_clears_stats_and_forms() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(7, "Bye"));
    app.team
        .stats
        .insert(7, crate::app::TeamMemberStats::default());
    app.team
        .adjustment_forms
        .insert(7, crate::app::OvertimeAdjustmentForm::default());

    drop(app.update_team(TeamMsg::RemoveMember(7)));

    assert!(app.team_settings.members.is_empty());
    assert!(!app.team.stats.contains_key(&7));
    assert!(!app.team.adjustment_forms.contains_key(&7));
    let reloaded = easy_harvest_store::team::load(dir.path()).0;
    assert!(
        reloaded.members.is_empty(),
        "RemoveMember must persist to disk"
    );
}

#[test]
fn first_work_day_detected_sets_member_and_seeds_carryover() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(7, "Alex"));
    let detected = Date::new(2026, 3, 17).unwrap();

    drop(app.update_team(TeamMsg::FirstWorkDayDetected(7, Ok(Some(detected)))));

    assert_eq!(
        app.team_settings.member(7).unwrap().first_work_day,
        Some(detected)
    );
    assert!(
        app.team_settings
            .member(7)
            .unwrap()
            .carryover
            .contains_key(&2026)
    );
    let reloaded = easy_harvest_store::team::load(dir.path()).0;
    assert_eq!(reloaded.member(7).unwrap().first_work_day, Some(detected));
}

/// Typed while the detection was running, or from the data folder that was chosen meanwhile.
#[test]
fn a_detected_first_work_day_does_not_replace_a_known_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(7, "Chell"));
    let typed = TeamMsg::FirstWorkDayInputChanged(7, "01.02.2024".into());
    let detected = || TeamMsg::FirstWorkDayDetected(7, Ok(Date::new(2026, 3, 17)));
    for msg in [typed, TeamMsg::FirstWorkDaySave(7), detected()] {
        drop(app.update_team(msg));
    }
    let known = Date::new(2024, 2, 1);
    assert_eq!(app.team_settings.member(7).unwrap().first_work_day, known);
    let saved = easy_harvest_store::team::load(dir.path()).0;
    assert_eq!(saved.member(7).unwrap().first_work_day, known);
}

/// The day is stored, but what the user is typing is not taken from them.
#[test]
fn a_detected_first_work_day_leaves_the_field_that_is_being_typed_in() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(7, "Chell"));
    let typed = TeamMsg::FirstWorkDayInputChanged(7, "01.02.20".into());
    let day = Date::new(2025, 1, 6);
    for msg in [typed, TeamMsg::FirstWorkDayDetected(7, Ok(day))] {
        drop(app.update_team(msg));
    }
    assert_eq!(app.team_settings.member(7).unwrap().first_work_day, day);
    let field = app.team.first_work_day_inputs.get(&7);
    assert_eq!(field.map(String::as_str), Some("01.02.20"));
}

#[test]
fn first_work_day_detected_none_leaves_member_unset_without_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(7, "Alex"));

    drop(app.update_team(TeamMsg::FirstWorkDayDetected(7, Ok(None))));

    assert_eq!(app.team_settings.member(7).unwrap().first_work_day, None);
    assert!(
        app.error_banner.is_none(),
        "no entries yet is expected, not an error"
    );
}

#[test]
fn first_work_day_detected_err_sets_error_banner() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(7, "Alex"));

    drop(app.update_team(TeamMsg::FirstWorkDayDetected(7, Err("boom".into()))));

    assert_eq!(app.team_settings.member(7).unwrap().first_work_day, None);
    assert!(app.error_banner.is_some());
}

#[test]
fn member_stats_loaded_ignores_an_earlier_request_and_an_unknown_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(1, "Alex"));
    for _ in 0..2 {
        drop(app.load_member_card(1));
    }
    let earlier = app.team.last_card_request - 1;
    for (request, id) in [(earlier, 1), (earlier + 1, 2)] {
        let ignored = Err("should be ignored".into());
        drop(app.update_team(TeamMsg::MemberStatsLoaded(request, id, ignored)));
    }
    assert!(app.team.stats[&1].loading);
    assert_eq!(app.team.stats[&1].error, None);
    assert!(!app.team.stats.contains_key(&2));
}

#[test]
fn member_stats_loaded_stores_the_result_of_the_newest_request() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(app.load_member_card(1));
    let request = app.team.last_card_request;
    let failed = TeamMsg::MemberStatsLoaded(request, 1, Err("boom".into()));
    drop(app.update_team(failed));
    let s = app.team.stats.get(&1).expect("entry must be created");
    assert_eq!(s.error.as_deref(), Some("boom"));
    assert!(!s.loading);
}

#[test]
fn impersonation_start_sets_id_navigates_to_day_and_bumps_gens() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.page = Page::Stats;
    let before_entries = app.entries_gen;
    let before_stats = app.stats_gen;
    let before_vacation = app.vacation_gen;
    let before_assignments = app.assignments_gen;
    let before_billable = app.billable_gen;
    let before_project_tracking = app.project_tracking_gen;

    drop(app.update_team(TeamMsg::ImpersonationStart(9)));

    assert_eq!(app.impersonating, Some(9));
    assert_eq!(app.page, Page::Day);
    assert_eq!(app.entries_gen, before_entries + 1);
    assert_eq!(app.stats_gen, before_stats + 1);
    assert_eq!(app.vacation_gen, before_vacation + 1);
    assert_eq!(
        app.assignments_gen, before_assignments,
        "assignments_gen must not be bumped"
    );
    assert_eq!(
        app.billable_gen, before_billable,
        "billable_gen must not be bumped"
    );
    assert_eq!(
        app.project_tracking_gen, before_project_tracking,
        "project_tracking_gen must not be bumped"
    );
}

#[test]
fn impersonation_start_clears_open_forms_and_pending_delete() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.entry_form = Some(EntryForm::new());
    app.pending_delete = Some(1);
    app.overtime_adj_form = Some(OvertimeAdjustmentForm::default());
    app.vacation.form = Some(VacationForm::new());

    drop(app.update_team(TeamMsg::ImpersonationStart(9)));

    assert!(app.entry_form.is_none());
    assert!(app.pending_delete.is_none());
    assert!(app.overtime_adj_form.is_none());
    assert!(app.vacation.form.is_none());
}

#[test]
fn impersonation_exit_clears_id_keeps_page_and_bumps_gens() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);
    app.page = Page::Stats;
    let before_entries = app.entries_gen;
    let before_stats = app.stats_gen;
    let before_vacation = app.vacation_gen;

    drop(app.update_team(TeamMsg::ImpersonationExit));

    assert_eq!(app.impersonating, None);
    assert_eq!(app.page, Page::Stats, "exit must not force navigation");
    assert_eq!(app.entries_gen, before_entries + 1);
    assert_eq!(app.stats_gen, before_stats + 1);
    assert_eq!(app.vacation_gen, before_vacation + 1);
}

#[test]
fn remove_member_clears_impersonation_of_removed_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);

    drop(app.update_team(TeamMsg::RemoveMember(9)));

    assert_eq!(app.impersonating, None);
}

#[test]
fn remove_member_leaves_other_impersonation_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.team_settings.members.push(team_member(10, "Alex"));
    app.impersonating = Some(9);

    drop(app.update_team(TeamMsg::RemoveMember(10)));

    assert_eq!(app.impersonating, Some(9));
}

// Removing the member currently being impersonated must run the *full*
// exit path, not just clear the flag: otherwise the app keeps rendering the
// removed member's cached entries/vacation/stats with `impersonating == None`
// — no read-only banner, every mutation control re-enabled, against data that
// belongs to somebody else.
#[test]
fn remove_member_of_impersonated_member_performs_full_impersonation_exit() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);

    // Seed the cached state that belongs to the impersonated member.
    app.entries = vec![make_entry(1, 10, 1, 5.0, false)];
    app.vacation.entries = vec![make_entry(2, 10, 1, 8.0, false)];
    app.vacation.summary = Some(crate::app::VacationSummary {
        used_days: 1.0,
        booked_days: 1.0,
        days_remaining: 24.0,
        total_days: 25.0,
        ..Default::default()
    });
    app.year_balance = Some(zero_balance());
    app.holiday_stats = Some(zero_holiday_stats());
    app.month_summaries = Some(Vec::new());
    app.entry_form = Some(EntryForm::new());
    app.pending_delete = Some(1);
    app.overtime_adj_form = Some(OvertimeAdjustmentForm::default());
    app.vacation.form = Some(VacationForm::new());

    let before_entries = app.entries_gen;
    let before_stats = app.stats_gen;
    let before_vacation = app.vacation_gen;

    drop(app.update_team(TeamMsg::RemoveMember(9)));

    assert_eq!(app.impersonating, None);
    assert!(app.team_settings.member(9).is_none());
    // Everything ImpersonationExit clears must actually be cleared.
    assert!(
        app.entries.is_empty(),
        "cached entries of the removed member must be dropped"
    );
    assert!(app.vacation.entries.is_empty());
    assert!(app.vacation.summary.is_none());
    assert!(app.year_balance.is_none());
    assert!(app.holiday_stats.is_none());
    assert!(app.month_summaries.is_none());
    assert!(app.entry_form.is_none());
    assert!(app.pending_delete.is_none());
    assert!(app.overtime_adj_form.is_none());
    assert!(app.vacation.form.is_none());
    assert_eq!(app.entries_gen, before_entries + 1);
    assert_eq!(app.stats_gen, before_stats + 1);
    assert_eq!(app.vacation_gen, before_vacation + 1);
}

// `ImpersonationExit` clears `error_banner`, so the delegation must happen
// *before* `save_team_or_warn()` — otherwise removing the impersonated member
// while the team file cannot be written silently swallows the save error.
#[test]
fn remove_impersonated_member_keeps_save_failure_banner() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // A folder where the team file should be ⇒ its save fails, the pensum history's does not.
    std::fs::create_dir(dir.path().join("team_settings.json")).unwrap();
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);

    drop(app.update_team(TeamMsg::RemoveMember(9)));

    assert_eq!(app.impersonating, None, "the exit still runs");
    assert!(
        app.error_banner.is_some(),
        "a failed team-settings save must stay visible, not be wiped by the impersonation exit"
    );
}

// ── effective_user_id: the branch's most safety-critical resolution ──────────
//
// `effective_user_id()` decides *whose* Harvest data every fetch targets.
// Both call sites (`load_entries_task`, `load_vacation_task`) sit behind a
// `self.client.is_none()` early return, so no state-machine test can reach
// them; these test the resolution directly instead.

#[test]
fn effective_user_id_prefers_impersonated_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.harvest_user_id = Some(1);
    app.impersonating = Some(9);

    assert_eq!(
        app.effective_user_id(),
        Some(9),
        "while impersonating, fetches must target the member, not the lead"
    );

    // Also true when the lead's own id was never resolved.
    app.harvest_user_id = None;
    assert_eq!(app.effective_user_id(), Some(9));
}

#[test]
fn effective_user_id_falls_back_to_own_id_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;
    app.harvest_user_id = Some(1);

    assert_eq!(app.effective_user_id(), Some(1));

    app.harvest_user_id = None;
    assert_eq!(app.effective_user_id(), None);
}

#[test]
fn impersonated_member_looks_up_by_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));

    assert!(app.impersonated_member().is_none());
    app.impersonating = Some(9);
    assert_eq!(app.impersonated_member().unwrap().display_name, "Sam");
    app.impersonating = Some(404);
    assert!(app.impersonated_member().is_none());
}

#[test]
fn page_changed_to_billable_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.page = Page::Day;
    let before_gen = app.billable_gen;

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Billable))));

    assert_eq!(
        app.page,
        Page::Day,
        "navigation to Billable must be rejected while impersonating"
    );
    assert_eq!(app.billable_gen, before_gen);
}

#[test]
fn page_changed_to_project_tracking_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.page = Page::Day;
    let before_gen = app.project_tracking_gen;

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::ProjectTracking))));

    assert_eq!(app.page, Page::Day);
    assert_eq!(app.project_tracking_gen, before_gen);
}

#[test]
fn page_changed_to_billable_still_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;
    app.page = Page::Day;

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Billable))));

    assert_eq!(app.page, Page::Billable);
}

// ── Task 3: Day page re-scoping + entry-mutation guards ──────────────────────

#[test]
fn entry_show_form_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    drop(app.update_entries(EntryMsg::ShowForm));

    assert!(app.entry_form.is_none());
}

#[test]
fn entry_edit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entries = vec![make_entry(1, 10, 1, 5.0, false)];

    drop(app.update_entries(EntryMsg::Edit(1)));

    assert!(app.entry_form.is_none());
}

#[test]
fn entry_submit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entry_form = Some(EntryForm::new());
    let before = app.entries.clone();

    drop(app.update_entries(EntryMsg::Submit));

    assert_eq!(app.entries.len(), before.len());
    assert!(
        app.entry_form.is_some(),
        "guard must return before touching the form"
    );
}

#[test]
fn entry_delete_request_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    drop(app.update_entries(EntryMsg::DeleteRequest(1)));

    assert!(app.pending_delete.is_none());
}

// A lead-initiated Submit can still be in flight (Created not yet delivered)
// when the lead clicks Impersonate. Without a guard on the *response* arm the
// lead's own new entry is pushed into what is now the impersonated member's
// entry list, indistinguishable from the member's own data. Same race class as
// `vacation_entries_created_no_ops_while_impersonating`.
#[test]
fn entry_created_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    let msg = created(&app, make_entry(77, 10, 1, 3.0, false));
    drop(app.update_entries(msg));

    assert!(
        app.entries.is_empty(),
        "an in-flight create response must not land in the impersonated member's list"
    );
}

// Symmetric to the above: an in-flight Delete response must not retain() over
// the impersonated member's displayed entries.
#[test]
fn entry_deleted_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.entries = vec![make_entry(1, 10, 1, 5.0, false)];
    app.impersonating = Some(9);

    drop(app.update_entries(EntryMsg::Deleted(1, Ok(()))));

    assert_eq!(
        app.entries.len(),
        1,
        "an in-flight delete response must not remove an impersonated member's entry"
    );
}

#[test]
fn entry_fill_remaining_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.entry_form = Some(EntryForm::new());

    drop(app.update_entries(EntryMsg::FillRemaining));

    assert!(app.entry_form.as_ref().unwrap().hours_input.is_empty());
}

#[test]
fn entry_show_form_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;

    drop(app.update_entries(EntryMsg::ShowForm));

    assert!(app.entry_form.is_some());
}

// ── Task 4: Stats page re-scoping / overtime-adjustment guards ────────────────

#[test]
fn stats_show_adj_form_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    drop(app.update_stats(StatsMsg::ShowAdjForm));

    assert!(app.overtime_adj_form.is_none());
}

#[test]
fn stats_adj_submit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.overtime_adj_form = Some(OvertimeAdjustmentForm {
        date_input: format!("01.06.{}", app.overtime_year),
        hours_input: "2".into(),
        reason_input: "test".into(),
        error: None,
    });
    let before = app
        .overtime_adjustments
        .adjustments_for(app.overtime_year)
        .len();

    drop(app.update_stats(StatsMsg::AdjSubmit));

    assert_eq!(
        app.overtime_adjustments
            .adjustments_for(app.overtime_year)
            .len(),
        before
    );
}

#[test]
fn stats_adj_delete_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let year = app.overtime_year;
    let id = app.overtime_adjustments.next_id;
    app.overtime_adjustments.next_id += 1;
    app.overtime_adjustments.adjustments_for_mut(year).push(
        easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment {
            id,
            date: format!("{year}-06-01"),
            hours: 2.0,
            reason: "test".into(),
        },
    );
    app.impersonating = Some(9);

    drop(app.update_stats(StatsMsg::AdjDelete(id)));

    assert_eq!(app.overtime_adjustments.adjustments_for(year).len(), 1);
}

#[test]
fn stats_show_adj_form_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;

    drop(app.update_stats(StatsMsg::ShowAdjForm));

    assert!(app.overtime_adj_form.is_some());
}

#[test]
fn carryover_delete_removes_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut m = team_member(3, "Carry");
    m.carryover
        .insert(2026, easy_harvest_core::holidays::YearCarryover::default());
    app.team_settings.members.push(m);

    drop(app.update_team(TeamMsg::CarryoverDelete(3, 2026)));

    assert!(
        !app.team_settings
            .member(3)
            .unwrap()
            .carryover
            .contains_key(&2026)
    );
}

#[test]
fn adj_submit_rejects_invalid_form_without_mutating_store() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Adj"));
    app.team.adjustment_forms.insert(
        9,
        crate::app::OvertimeAdjustmentForm {
            date_input: "not-a-date".into(),
            hours_input: "4".into(),
            reason_input: "test".into(),
            error: None,
        },
    );

    drop(app.update_team(TeamMsg::AdjSubmit(9)));

    assert!(app.team.adjustment_forms.get(&9).unwrap().error.is_some());
    assert!(
        app.team_settings
            .member(9)
            .unwrap()
            .overtime_adjustments
            .adjustments_for(app.now.date().year())
            .is_empty()
    );
}

#[test]
fn adj_delete_removes_entry_by_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut m = team_member(9, "Adj");
    let year = app.now.date().year();
    m.overtime_adjustments.adjustments_for_mut(year).push(
        easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment {
            id: 1,
            date: format!("{year}-03-01"),
            hours: 2.0,
            reason: "Bonus".into(),
        },
    );
    app.team_settings.members.push(m);

    drop(app.update_team(TeamMsg::AdjDelete(9, 1)));

    assert!(
        app.team_settings
            .member(9)
            .unwrap()
            .overtime_adjustments
            .adjustments_for(year)
            .is_empty()
    );
}

/// If the team-settings save fails, `AdjSubmit` must roll back the in-memory
/// push so the lead doesn't see an adjustment applied that wasn't persisted,
/// and must leave the form open (not silently dismissed) so they can retry.
#[test]
fn adj_submit_rolls_back_on_save_failure() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, b"not a directory").unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.data_dir = blocked;
    app.team_settings.members.push(team_member(9, "Adj"));
    let year = app.now.date().year();
    app.team.adjustment_forms.insert(
        9,
        crate::app::OvertimeAdjustmentForm {
            date_input: format!("01.03.{year}"),
            hours_input: "4".into(),
            reason_input: "test".into(),
            error: None,
        },
    );

    drop(app.update_team(TeamMsg::AdjSubmit(9)));

    assert!(
        app.team_settings
            .member(9)
            .unwrap()
            .overtime_adjustments
            .adjustments_for(year)
            .is_empty(),
        "the pushed adjustment must be rolled back when the save fails"
    );
    assert!(
        app.team.adjustment_forms.contains_key(&9),
        "the form must stay open on a failed save instead of silently closing"
    );
    assert!(app.error_banner.is_some());
}

/// Same rollback guarantee for `AdjDelete`: a failed save must restore the
/// removed adjustment rather than leave it silently gone from disk-truth.
#[test]
fn adj_delete_rolls_back_on_save_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut m = team_member(9, "Adj");
    let year = app.now.date().year();
    m.overtime_adjustments.adjustments_for_mut(year).push(
        easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment {
            id: 1,
            date: format!("{year}-03-01"),
            hours: 2.0,
            reason: "Bonus".into(),
        },
    );
    app.team_settings.members.push(m);
    // Save the initial state successfully first, then block the data dir so
    // only the delete's save fails.
    app.team_settings.save(&app.settings.data_dir).unwrap();
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, b"not a directory").unwrap();
    app.settings.data_dir = blocked;

    drop(app.update_team(TeamMsg::AdjDelete(9, 1)));

    assert_eq!(
        app.team_settings
            .member(9)
            .unwrap()
            .overtime_adjustments
            .adjustments_for(year)
            .len(),
        1,
        "the removed adjustment must be restored when the save fails"
    );
    assert!(app.error_banner.is_some());
}

// ── Task 6: Page::Team / Message::Team routing, dispatch, startup sync ───────

#[test]
fn dispatch_page_load_team_does_not_panic_without_client() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(1, "X"));
    // client is None in test_instance, so TeamMsg::Refresh must no-op entirely
    // rather than marking members as loading — otherwise the cards would be
    // stuck on "Loading…" forever with no fetch task ever able to clear the
    // flag. That no-op (and not panicking) is the observable effect we pin here.
    drop(app.dispatch_page_load(&Page::Team));
    assert!(!app.team.stats.get(&1).is_some_and(|s| s.loading));
}

#[test]
fn vacation_show_form_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);

    drop(app.update_vacation(VacationMsg::ShowForm));

    assert!(app.vacation.form.is_none());
}

#[test]
fn vacation_form_submit_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let mut form = VacationForm::new();
    form.from_input = "01.06.2025".into();
    form.selected_task_id = Some(1);
    app.vacation.form = Some(form);

    drop(app.update_vacation(VacationMsg::FormSubmit));

    assert!(!app.vacation.form.as_ref().unwrap().submitting);
    // Without the guard, FormSubmit would still run (assignments are empty in
    // test_instance, so it fails to resolve a project id and sets `error`
    // rather than `submitting`) — assert `error` stays None too so this test
    // actually discriminates on the guard rather than passing vacuously.
    assert!(app.vacation.form.as_ref().unwrap().error.is_none());
}

#[test]
fn vacation_show_form_works_when_not_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = None;

    drop(app.update_vacation(VacationMsg::ShowForm));

    assert!(app.vacation.form.is_some());
}

// A lead-initiated FormSubmit can still be in flight (EntriesCreated not yet
// delivered) when the lead starts impersonating a team member. Without a
// guard here, the lead's own newly-created entries would land in the
// impersonated member's displayed vacation.entries/summary once the response
// arrives -- the same "wrong person's data" shape as Task 4's Bug 2, just
// race-gated instead of unconditional.
#[test]
fn vacation_entries_created_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    app.vacation.year = 2025;

    let entry = make_entry(1, 1, 1, 8.0, false);
    drop(app.update_vacation(VacationMsg::EntriesCreated(Ok(vec![entry]))));

    assert!(app.vacation.entries.is_empty());
}

// Symmetric to vacation_entries_created_no_ops_while_impersonating: a
// lead-initiated DeleteEntry can still be in flight (EntryDeleted not yet
// delivered) when the lead starts impersonating a team member. Without a
// guard here, the response would run retain()/recompute_vacation_summary()
// against the impersonated member's displayed vacation.entries.
#[test]
fn vacation_entry_deleted_no_ops_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.vacation.year = 2025;
    let entry = make_entry(1, 1, 1, 8.0, false);
    app.vacation.entries = vec![entry];
    app.impersonating = Some(9);

    drop(app.update_vacation(VacationMsg::EntryDeleted(1, Ok(()))));

    assert_eq!(app.vacation.entries.len(), 1);
}

#[test]
fn settings_save_profile_unaffected_by_impersonation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);
    app.settings_form.weekly_hours_input = "42".into();
    app.settings_form.holidays_input = "25".into();
    app.settings_form.first_work_day_input = String::new();

    drop(app.update_settings(SettingsMsg::SaveProfile));

    assert_eq!(
        app.settings.total_weekly_hours, 42.0,
        "Settings must remain editable while impersonating"
    );
}

#[test]
fn team_add_member_unaffected_by_impersonation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.team_settings.members.push(team_member(9, "Sam"));
    app.impersonating = Some(9);
    app.team.add_form.name_input = "Jamie".into();
    app.team.add_form.id_input = "42".into();

    drop(app.update_team(TeamMsg::AddMember));

    assert!(
        app.team_settings.member(42).is_some(),
        "Team tab must remain editable while impersonating"
    );
}

#[test]
fn nav_date_next_still_works_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let before = app.current_date;

    drop(app.update(Message::Nav(NavMsg::DateNext)));

    assert_eq!(app.current_date, before.add_days(1).unwrap());
}

#[test]
fn stats_year_next_still_works_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let before = app.overtime_year;

    drop(app.update_stats(StatsMsg::YearNext));

    assert_eq!(app.overtime_year, before + 1);
}

#[test]
fn vacation_year_next_still_works_while_impersonating() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.impersonating = Some(9);
    let before = app.vacation.year;

    drop(app.update_vacation(VacationMsg::YearNext));

    assert_eq!(app.vacation.year, before + 1);
}

// ── Unsubmitted-weeks warning ──────────────────────────────────────────────

use super::unsubmitted_warning::CHECK_INTERVAL;
use easy_harvest_core::unsubmitted::UnsubmittedWeek;

pub(super) fn one_week() -> Vec<UnsubmittedWeek> {
    vec![UnsubmittedWeek {
        monday: easy_harvest_core::time::Date::new(2026, 7, 6).unwrap(),
        through: easy_harvest_core::time::Date::new(2026, 7, 12).unwrap(),
        hours: 8.0,
    }]
}

#[test]
fn loaded_weeks_show_banner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    assert!(!app.show_unsubmitted_banner());

    drop(app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week()))));

    assert_eq!(app.unsubmitted_weeks, one_week());
    assert!(app.show_unsubmitted_banner());
}

#[test]
fn dismiss_survives_later_results() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week()))));

    drop(app.update_unsubmitted(UnsubmittedMsg::Dismiss));
    assert!(!app.show_unsubmitted_banner());

    drop(app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week()))));
    assert!(
        !app.show_unsubmitted_banner(),
        "dismiss lasts until restart"
    );
}

#[test]
fn failed_check_keeps_previous_result_and_error_banner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week()))));

    drop(app.update_unsubmitted(UnsubmittedMsg::Loaded(Err("boom".into()))));

    assert_eq!(app.unsubmitted_weeks, one_week());
    assert_eq!(app.error_banner, None);
}

#[test]
fn check_throttle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let now = std::time::Instant::now();

    assert!(
        app.should_check_unsubmitted(false, now),
        "never checked → check"
    );
    app.unsubmitted_checked_at = Some(now);
    assert!(
        !app.should_check_unsubmitted(false, now),
        "just checked → skip"
    );
    assert!(
        app.should_check_unsubmitted(true, now),
        "force bypasses throttle"
    );
    assert!(app.should_check_unsubmitted(false, now + CHECK_INTERVAL));
}

#[test]
fn company_address_fills_empty_setting_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    drop(app.update_unsubmitted(UnsubmittedMsg::CompanyLoaded(Ok(
        "https://acme.harvestapp.com/".into(),
    ))));
    assert_eq!(
        app.settings.harvest_web_address.as_deref(),
        Some("https://acme.harvestapp.com")
    );
    assert_eq!(
        app.settings_form.web_address_input,
        "https://acme.harvestapp.com"
    );

    drop(app.update_unsubmitted(UnsubmittedMsg::CompanyLoaded(Ok(
        "https://other.harvestapp.com".into(),
    ))));
    assert_eq!(
        app.settings.harvest_web_address.as_deref(),
        Some("https://acme.harvestapp.com")
    );
}

#[test]
fn save_web_address_normalizes_and_clears() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());

    drop(app.update_settings(SettingsMsg::WebAddressChanged(
        " acme.harvestapp.com/ ".into(),
    )));
    drop(app.update_settings(SettingsMsg::SaveWebAddress));
    assert_eq!(
        app.settings.harvest_web_address.as_deref(),
        Some("https://acme.harvestapp.com")
    );
    assert_eq!(
        app.settings_form.web_address_input,
        "https://acme.harvestapp.com"
    );

    drop(app.update_settings(SettingsMsg::WebAddressChanged(String::new())));
    drop(app.update_settings(SettingsMsg::SaveWebAddress));
    assert_eq!(app.settings.harvest_web_address, None);
}

#[test]
fn the_weeks_and_the_web_address_of_an_account_are_forgotten() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    app.unsubmitted_weeks = one_week();
    app.unsubmitted_checked_at = Some(std::time::Instant::now());
    app.unsubmitted_dismissed = true;
    app.settings.harvest_web_address = Some("https://acme.harvestapp.com".into());
    app.settings_form.web_address_input = "https://acme.harvestapp.com".into();

    app.forget_unsubmitted_weeks();
    app.forget_web_address();

    assert!(app.unsubmitted_weeks.is_empty());
    assert!(app.unsubmitted_checked_at.is_none());
    assert!(!app.unsubmitted_dismissed);
    assert_eq!(app.settings.harvest_web_address, None);
    assert!(app.settings_form.web_address_input.is_empty());
}

fn timer_test_app(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.current_date = app.now.date();
    app.cached_project_options = vec![easy_harvest_core::state::favorites::ProjectOption {
        project_id: 10,
        task_id: 1,
        client_name: "C".into(),
        project_name: "P".into(),
        task_name: "T".into(),
        is_pinned: false,
        use_count: 0,
        search_text: "C > P — T".into(),
        search_text_lower: "c > p — t".into(),
    }];
    let mut form = EntryForm::new();
    form.selected_project_key = Some((10, 1));
    app.entry_form = Some(form);
    app
}

#[test]
fn start_timer_needs_no_hours() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = timer_test_app(dir.path());
    drop(app.update_entries(EntryMsg::Submit));
    assert_eq!(
        app.entry_form.as_ref().unwrap().error.as_deref(),
        Some("Enter a valid number of hours"),
        "control: a plain save still requires hours",
    );

    let mut app = timer_test_app(dir.path());
    drop(app.update_entries(EntryMsg::StartTimer));
    assert_eq!(app.entry_form.as_ref().unwrap().error, None);
}

#[test]
fn start_timer_refused_on_other_days() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = timer_test_app(dir.path());
    app.current_date = app.current_date.add_days(-1).unwrap();
    drop(app.update_entries(EntryMsg::StartTimer));
    assert_eq!(
        app.entry_form.as_ref().unwrap().error.as_deref(),
        Some("A timer can only be started today"),
    );
}

#[test]
fn created_running_entry_stops_other_timers() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut old = make_entry(1, 10, 1, 2.0, false);
    old.is_running = true;
    app.entries = vec![old];
    let mut new = make_entry(2, 10, 1, 0.0, false);
    new.is_running = true;
    new.spent_date = app.current_date.iso();

    let msg = created(&app, new);
    drop(app.update_entries(msg));

    assert!(
        !app.entries[0].is_running,
        "Harvest runs one timer at a time"
    );
    assert!(app.entries[1].is_running);
}

#[test]
fn entry_hours_keeps_typed_time_when_starting_a_timer() {
    use super::entries::entry_hours;
    assert_eq!(
        entry_hours("", true),
        Ok(None),
        "blank: timer starts at zero"
    );
    assert_eq!(
        entry_hours("2:30", true),
        Ok(Some(2.5)),
        "typed: timer continues from it"
    );
    entry_hours("abc", true).unwrap_err();
    assert_eq!(entry_hours("1.5", false), Ok(Some(1.5)));
    assert_eq!(entry_hours("", false), Err("Enter a valid number of hours"));
}

#[test]
fn submit_ignored_while_request_in_flight() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = timer_test_app(dir.path());
    app.entry_form.as_mut().unwrap().submitting = true;
    drop(app.update_entries(EntryMsg::Submit));
    assert_eq!(
        app.entry_form.as_ref().unwrap().error,
        None,
        "second press must not re-validate or re-send"
    );
}

#[test]
fn created_entry_for_another_day_is_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut form = EntryForm::new();
    form.submitting = true;
    app.entry_form = Some(form);
    let mut other_day = make_entry(2, 10, 1, 1.0, false);
    other_day.spent_date = "2025-01-14".into(); // test_instance shows 2025-01-15

    let msg = created(&app, other_day);
    drop(app.update_entries(msg));

    assert!(
        app.entries.is_empty(),
        "user navigated away while the create was in flight"
    );
    assert!(app.entry_form.is_none());
}

#[test]
fn open_in_harvest_without_address_goes_to_settings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.harvest_web_address = None;
    drop(app.update_unsubmitted(UnsubmittedMsg::Loaded(Ok(one_week()))));

    let task = app.update_unsubmitted(UnsubmittedMsg::OpenInHarvest);
    // The field can only be found once the page is there.
    assert_eq!(app.page, Page::Settings);
    assert!(task.units() > 0, "nothing puts the cursor into the field");
}

#[test]
fn wizard_profile_continue_saves_web_address() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings_form.weekly_hours_input = "41".into();
    app.settings_form.percentage_input = "100".into();
    app.settings_form.holidays_input = "25".into();
    app.settings_form.first_work_day_input = String::new();
    app.settings_form.web_address_input = "acme.harvestapp.com/".into();

    drop(app.update_settings(SettingsMsg::WizardProfileContinue));

    assert_eq!(
        app.settings.harvest_web_address.as_deref(),
        Some("https://acme.harvestapp.com")
    );
}

#[test]
fn budget_summary_team_scope_counts_members() {
    use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

    let mut other = make_entry(2, 10, 1, 3.0, false);
    other.user = UserRef {
        id: 2,
        name: Some("Bob".into()),
    };
    let entries = vec![make_entry(1, 10, 1, 5.0, false), other];
    let mut budget = ProjectBudget {
        id: 1,
        name: "Edu".into(),
        budget_hours: 100.0,
        project_ids: vec![10],
        task_ids: vec![],
        scope: BudgetScope::MeAndTeam,
    };
    let team = compute_budget_summaries(&[budget.clone()], &entries, Some(1));
    assert!((team[0].used_hours - 8.0).abs() < 1e-9);
    assert_eq!(team[0].split.segments.len(), 2);

    budget.scope = BudgetScope::Me;
    let me = compute_budget_summaries(&[budget], &entries, Some(1));
    assert!((me[0].used_hours - 5.0).abs() < 1e-9);
    assert_eq!(me[0].split.segments.len(), 1);
}

#[test]
fn dedup_entries_by_id_removes_duplicates_for_team_scope() {
    use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

    // User 1 is also a team member, so their entry is fetched twice.
    let entries = vec![
        make_entry(1, 10, 1, 5.0, false),
        make_entry(1, 10, 1, 5.0, false),
    ];
    let deduped = dedup_entries_by_id(entries);
    assert_eq!(deduped.len(), 1);
    let budget = ProjectBudget {
        id: 1,
        name: "Edu".into(),
        budget_hours: 100.0,
        project_ids: vec![10],
        task_ids: vec![],
        scope: BudgetScope::MeAndTeam,
    };
    let s = compute_budget_summaries(&[budget], &deduped, Some(1));
    assert!((s[0].used_hours - 5.0).abs() < 1e-9);
}

// ── Managed (Harvest) project budgets ───────────────────────────────────────

fn managed_budget(project_id: i64) -> ManagedBudget {
    ManagedBudget {
        project_id,
        project_name: format!("Project {project_id}"),
        client_name: "Client".into(),
        budget_hours: 100.0,
        spent_hours: 40.0,
        remaining_hours: 60.0,
        is_monthly: false,
        budget_by: "project".into(),
        personal: false,
    }
}

#[test]
fn failed_layout_save_rolls_back_and_raises_the_banner() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // A data dir below a regular file cannot be created, so the save fails.
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"x").unwrap();
    app.settings.data_dir = blocker.join("data");
    let key = easy_harvest_core::state::project_tracking_layout::CardKey::Manual(1);

    drop(app.update_project_tracking(ProjectTrackingMsg::HideCard(key)));

    assert!(!app.project_tracking.layout.is_hidden(key));
    let banner = app.error_banner.as_deref().unwrap_or_default();
    assert!(
        banner.starts_with("Failed to save project layout"),
        "{banner}"
    );
}

#[test]
fn managed_loaded_403_shows_manual_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.project_tracking.managed_load = ManagedLoad::Loading;
    let r#gen = app.managed_budgets_gen;

    drop(app.update_project_tracking(ProjectTrackingMsg::ManagedLoaded(r#gen, Ok(None))));

    assert!(app.project_tracking.managed.is_empty());
    assert!(app.project_tracking.managed_splits.is_empty());
    assert_ne!(app.project_tracking.managed_load, ManagedLoad::Loading);
    assert_eq!(app.error_banner, None);
}

#[test]
fn managed_loaded_computes_budgets_and_marks_splits_loading() {
    use easy_harvest_core::models::{ProjectAssignment, ProjectBudgetReport};
    use easy_harvest_core::state::project_tracking_layout::CardKey;

    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // A stale managed key gets pruned; a manual key of another year survives.
    app.project_tracking.layout.order = vec![CardKey::Harvest(999), CardKey::Manual(7)];
    app.project_tracking.budgets.budgets_for_mut(2020).push(
        easy_harvest_core::state::project_budgets::ProjectBudget {
            id: 7,
            name: "Old".into(),
            budget_hours: 10.0,
            project_ids: vec![1],
            task_ids: vec![],
            scope: BudgetScope::default(),
        },
    );
    let assignment = ProjectAssignment {
        id: 1,
        project: ProjectRef {
            id: 42,
            name: "Managed".into(),
            code: None,
        },
        client: ClientRef {
            id: 1,
            name: "Client".into(),
        },
        is_active: true,
        is_project_manager: true,
        budget: None,
        task_assignments: vec![],
    };
    let report = ProjectBudgetReport {
        project_id: 42,
        project_name: "Managed".into(),
        client_name: Some("Client".into()),
        budget_is_monthly: false,
        budget_by: "project".into(),
        is_active: true,
        budget: Some(100.0),
        budget_spent: 30.0,
        budget_remaining: Some(70.0),
    };
    app.project_tracking.managed_load = ManagedLoad::Loading;
    let r#gen = app.managed_budgets_gen;

    drop(
        app.update_project_tracking(ProjectTrackingMsg::ManagedLoaded(
            r#gen,
            Ok(Some((vec![assignment], vec![report]))),
        )),
    );

    assert_ne!(app.project_tracking.managed_load, ManagedLoad::Loading);
    assert_eq!(app.project_tracking.managed.len(), 1);
    assert_eq!(app.project_tracking.managed[0].project_id, 42);
    assert!(matches!(
        app.project_tracking.managed_splits.get(&42),
        Some(SplitState::Loading)
    ));
    assert_eq!(app.project_tracking.layout.order, vec![CardKey::Manual(7)]);
}

#[test]
fn stale_managed_loaded_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.managed_budgets_gen = 2;
    app.project_tracking.managed_load = ManagedLoad::Loading;

    drop(app.update_project_tracking(ProjectTrackingMsg::ManagedLoaded(1, Err("boom".into()))));

    assert_eq!(app.project_tracking.managed_load, ManagedLoad::Loading);
    assert_eq!(app.error_banner, None);
}

#[test]
fn managed_gen_survives_projects_state_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // A managed load with generation 3 is in flight when the page state is
    // rebuilt (disconnect, data folder change); the generation must not
    // restart, or that stale result could match a later load.
    app.managed_budgets_gen = 3;
    app.project_tracking = ProjectTrackingPageState::new(
        dir.path(),
        2026,
        easy_harvest_core::time::Date::new(2026, 6, 15).unwrap(),
    )
    .0;
    assert_eq!(app.managed_budgets_gen, 3);

    app.managed_budgets_gen += 1;
    app.project_tracking.managed_load = ManagedLoad::Loading;
    drop(app.update_project_tracking(ProjectTrackingMsg::ManagedLoaded(3, Err("stale".into()))));
    assert_eq!(app.project_tracking.managed_load, ManagedLoad::Loading);
    assert_eq!(app.error_banner, None);
}

#[test]
fn managed_loaded_error_sets_banner() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.project_tracking.managed_load = ManagedLoad::Loading;
    let r#gen = app.managed_budgets_gen;

    drop(app.update_project_tracking(ProjectTrackingMsg::ManagedLoaded(r#gen, Err("boom".into()))));

    assert_ne!(app.project_tracking.managed_load, ManagedLoad::Loading);
    assert_eq!(app.error_banner.as_deref(), Some("boom"));
}

#[test]
fn stale_split_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.managed_budgets_gen = 2;
    app.project_tracking.managed = vec![managed_budget(42)];
    app.project_tracking
        .managed_splits
        .insert(42, SplitState::Loading);
    let split = PersonSplit {
        segments: vec![],
        approximate: false,
    };

    drop(app.update_project_tracking(ProjectTrackingMsg::SplitLoaded(1, 42, Ok(split))));

    assert!(matches!(
        app.project_tracking.managed_splits.get(&42),
        Some(SplitState::Loading)
    ));
}

#[test]
fn split_loaded_sets_ready() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.project_tracking.managed = vec![managed_budget(42)];
    app.project_tracking
        .managed_splits
        .insert(42, SplitState::Loading);
    let r#gen = app.managed_budgets_gen;
    let split = PersonSplit {
        segments: vec![],
        approximate: true,
    };

    drop(app.update_project_tracking(ProjectTrackingMsg::SplitLoaded(
        r#gen,
        42,
        Ok(split.clone()),
    )));

    assert!(matches!(
        app.project_tracking.managed_splits.get(&42),
        Some(SplitState::Ready(s)) if *s == split
    ));
}

#[test]
fn failed_split_keeps_totals() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.project_tracking.managed = vec![managed_budget(42)];
    app.project_tracking
        .managed_splits
        .insert(42, SplitState::Loading);
    let r#gen = app.managed_budgets_gen;

    drop(app.update_project_tracking(ProjectTrackingMsg::SplitLoaded(
        r#gen,
        42,
        Err("nope".into()),
    )));

    assert!(matches!(
        app.project_tracking.managed_splits.get(&42),
        Some(SplitState::Failed(e)) if e == "nope"
    ));
    assert!(
        app.project_tracking
            .managed
            .iter()
            .any(|m| m.project_id == 42)
    );
    assert_eq!(app.error_banner, None);
}

#[test]
fn personal_split_sets_own_spent_and_remaining() {
    use easy_harvest_core::budget_split::{PersonSplit, Segment};
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let mut edu = managed_budget(7);
    edu.personal = true;
    edu.budget_hours = 56.0;
    edu.spent_hours = 0.0;
    edu.remaining_hours = 56.0;
    app.project_tracking.managed = vec![edu, managed_budget(42)];
    let r#gen = app.managed_budgets_gen;
    let split = PersonSplit {
        segments: vec![Segment {
            user_id: Some(1),
            label: "You".into(),
            hours: 14.5,
        }],
        approximate: false,
    };

    drop(app.update_project_tracking(ProjectTrackingMsg::SplitLoaded(r#gen, 7, Ok(split.clone()))));
    drop(app.update_project_tracking(ProjectTrackingMsg::SplitLoaded(r#gen, 42, Ok(split))));

    let edu = app
        .project_tracking
        .managed
        .iter()
        .find(|m| m.project_id == 7)
        .unwrap();
    assert_eq!(edu.spent_hours, 14.5);
    assert_eq!(edu.remaining_hours, 41.5);
    // Managed (non-personal) totals stay as Harvest reported them.
    let managed = app
        .project_tracking
        .managed
        .iter()
        .find(|m| m.project_id == 42)
        .unwrap();
    assert_eq!(managed.spent_hours, 40.0);
}

#[test]
fn hide_card_persists() {
    use easy_harvest_core::state::project_tracking_layout::CardKey;

    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());

    drop(app.update_project_tracking(ProjectTrackingMsg::HideCard(CardKey::Harvest(1))));

    assert!(app.project_tracking.layout.is_hidden(CardKey::Harvest(1)));
    assert!(dir.path().join("project_tracking_layout.json").exists());
    assert!(
        easy_harvest_store::project_tracking_layout::load(dir.path())
            .0
            .is_hidden(CardKey::Harvest(1))
    );

    drop(app.update_project_tracking(ProjectTrackingMsg::UnhideCard(CardKey::Harvest(1))));

    assert!(!app.project_tracking.layout.is_hidden(CardKey::Harvest(1)));
    assert!(
        !easy_harvest_store::project_tracking_layout::load(dir.path())
            .0
            .is_hidden(CardKey::Harvest(1))
    );
}

#[test]
fn toggle_show_hidden_flips_flag() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    assert!(!app.project_tracking.show_hidden);
    drop(app.update_project_tracking(ProjectTrackingMsg::ToggleShowHidden));
    assert!(app.project_tracking.show_hidden);
}

#[test]
fn year_switch_keeps_managed_data() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.project_tracking.managed = vec![managed_budget(42)];
    let before = app.managed_budgets_gen;

    drop(app.update_project_tracking(ProjectTrackingMsg::YearPrev));

    assert_eq!(app.project_tracking.managed.len(), 1);
    assert_eq!(app.managed_budgets_gen, before);
}

/// App with three managed cards, displayed as Project 1, Project 2, Project 3.
fn drag_test_app(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.project_tracking.managed = vec![managed_budget(1), managed_budget(2), managed_budget(3)];
    app
}

#[test]
fn drag_drop_reorders_and_saves() {
    use easy_harvest_core::state::project_tracking_layout::CardKey;

    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());

    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(CardKey::Harvest(3))));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragOver(0)));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragDrop));

    let expected = vec![
        CardKey::Harvest(3),
        CardKey::Harvest(1),
        CardKey::Harvest(2),
    ];
    assert!(app.project_tracking.drag.is_none());
    assert_eq!(visible_and_hidden_cards(&app.project_tracking).0, expected);
    assert_eq!(
        easy_harvest_store::project_tracking_layout::load(dir.path())
            .0
            .order,
        expected
    );
    assert_eq!(app.error_banner, None);
}

#[test]
fn drag_cancel_no_change() {
    use easy_harvest_core::state::project_tracking_layout::CardKey;

    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());

    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(CardKey::Harvest(1))));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragOver(3)));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragCancel));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragDrop));

    assert!(app.project_tracking.drag.is_none());
    assert!(app.project_tracking.layout.order.is_empty());
    assert!(!dir.path().join("project_tracking_layout.json").exists());
}

#[test]
fn drag_drop_without_over_is_cancel() {
    use easy_harvest_core::state::project_tracking_layout::CardKey;

    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());

    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(CardKey::Harvest(1))));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragOver(3)));
    // Cursor left the list before release.
    drop(app.update_project_tracking(ProjectTrackingMsg::DragLeave));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragDrop));

    assert!(app.project_tracking.drag.is_none());
    assert!(app.project_tracking.layout.order.is_empty());
    assert!(!dir.path().join("project_tracking_layout.json").exists());
}

#[test]
fn drag_moves_dragged_card_when_cards_load_mid_drag() {
    use easy_harvest_core::state::project_tracking_layout::CardKey::Harvest as H;

    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());

    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(H(3))));
    // A reload adds "Project 0", which sorts first and shifts every index.
    app.project_tracking.managed.insert(0, managed_budget(0));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragOver(0)));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragDrop));

    assert_eq!(
        visible_and_hidden_cards(&app.project_tracking).0,
        vec![H(3), H(0), H(1), H(2)]
    );
}

#[test]
fn drag_of_card_gone_mid_drag_is_cancelled() {
    use easy_harvest_core::state::project_tracking_layout::CardKey::Harvest as H;

    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());

    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(H(3))));
    app.project_tracking.managed.retain(|m| m.project_id != 3);
    drop(app.update_project_tracking(ProjectTrackingMsg::DragOver(0)));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragDrop));

    assert!(app.project_tracking.drag.is_none());
    assert!(app.project_tracking.layout.order.is_empty());
    assert!(!dir.path().join("project_tracking_layout.json").exists());
}

#[test]
fn page_change_clears_drag() {
    use easy_harvest_core::state::project_tracking_layout::CardKey::Harvest as H;

    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());
    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(H(1))));

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));

    assert!(app.project_tracking.drag.is_none());
}

#[test]
fn drag_drop_preserves_hidden_positions() {
    use super::project_tracking::full_list_move;
    use easy_harvest_core::state::project_tracking_layout::CardKey::Harvest as H;

    // Full order A, X(hidden), B, C, Y(hidden); visible A, B, C.
    let full = [H(1), H(9), H(2), H(3), H(8)];
    let visible = [H(1), H(2), H(3)];
    assert_eq!(full_list_move(&full, &visible, 2, 0), Some((3, 0)));
    // Slot == visible.len(): right after the last visible card, before Y.
    assert_eq!(full_list_move(&full, &visible, 0, 3), Some((0, 4)));
    assert_eq!(full_list_move(&full, &visible, 3, 0), None);
    assert_eq!(full_list_move(&full, &visible, 0, 4), None);

    // Through the app: hide Project 2, move Project 3 to the top.
    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());
    app.project_tracking.layout.set_hidden(H(2), true);

    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(H(3))));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragOver(0)));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragDrop));

    assert_eq!(app.project_tracking.layout.order, vec![H(3), H(1), H(2)]);
    let (visible, hidden) = visible_and_hidden_cards(&app.project_tracking);
    assert_eq!(visible, vec![H(3), H(1)]);
    assert_eq!(hidden, vec![H(2)]);
}

#[test]
fn drag_drop_keeps_positions_of_unloaded_cards() {
    use easy_harvest_core::state::project_tracking_layout::{
        CardKey::Harvest as H, CardKey::Manual as M,
    };

    let dir = tempfile::tempdir().unwrap();
    let mut app = drag_test_app(dir.path());
    // M(7): manual budget of another year; H(99): managed card not loaded.
    app.project_tracking.layout.order = vec![M(7), H(1), H(99), H(2), H(3)];

    drop(app.update_project_tracking(ProjectTrackingMsg::DragStart(H(3))));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragOver(0)));
    drop(app.update_project_tracking(ProjectTrackingMsg::DragDrop));

    // M(7) stays first; H(99) stays right after H(1).
    let expected = vec![M(7), H(3), H(1), H(99), H(2)];
    assert_eq!(app.project_tracking.layout.order, expected);
    assert_eq!(
        easy_harvest_store::project_tracking_layout::load(dir.path())
            .0
            .order,
        expected
    );
}

/// Seeds loaded manual-budget entries and a summary on the Projects page.
fn seed_project_tracking_entries(app: &mut EasyHarvest) {
    use easy_harvest_core::state::project_budgets::ProjectBudget;

    let year = app.project_tracking.year;
    *app.project_tracking.budgets.budgets_for_mut(year) = vec![ProjectBudget {
        id: 1,
        name: "Edu".into(),
        budget_hours: 100.0,
        project_ids: vec![10],
        task_ids: vec![],
        scope: BudgetScope::MeAndTeam,
    }];
    app.project_tracking.entries = vec![make_entry(1, 10, 1, 5.0, false)];
    app.recompute_project_tracking_summaries();
    assert_eq!(app.project_tracking.summaries.len(), 1);
}

#[test]
fn team_settings_changes_invalidate_project_tracking_entries() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());

    seed_project_tracking_entries(&mut app);
    drop(app.update_settings(SettingsMsg::TeamLeadModeToggle));
    assert!(app.project_tracking.entries.is_empty());
    assert!(app.project_tracking.summaries.is_empty());

    seed_project_tracking_entries(&mut app);
    app.team.add_form.name_input = "Alex".into();
    app.team.add_form.id_input = "555".into();
    drop(app.update_team(TeamMsg::AddMember));
    assert_eq!(app.team_settings.members.len(), 1);
    assert!(app.project_tracking.entries.is_empty());
    assert!(app.project_tracking.summaries.is_empty());

    seed_project_tracking_entries(&mut app);
    drop(app.update_team(TeamMsg::RemoveMember(555)));
    assert!(app.team_settings.members.is_empty());
    assert!(app.project_tracking.entries.is_empty());
    assert!(app.project_tracking.summaries.is_empty());
}

#[test]
fn rejected_add_member_keeps_project_tracking_entries() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    seed_project_tracking_entries(&mut app);
    app.team.add_form.id_input = "555".into();

    drop(app.update_team(TeamMsg::AddMember));

    assert_eq!(app.project_tracking.entries.len(), 1);
    assert_eq!(app.project_tracking.summaries.len(), 1);
}

// ── Entry-form budget preview ──────────────────────────────────────────────

#[test]
fn budget_preview_picks_tightest_budget_and_flags_overrun() {
    use crate::app::budget_preview;
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // Managed: 100 budget, 40 used → 60 left.
    app.project_tracking.managed = vec![managed_budget(42)];
    // Personal card on 7 not yet loaded → ignored.
    let mut edu = managed_budget(7);
    edu.personal = true;
    app.project_tracking.managed.push(edu);

    let p = budget_preview(&app.project_tracking, 42, 1, 70.0).unwrap();
    assert_eq!(p.remaining_after, -10.0);
    assert!(budget_preview(&app.project_tracking, 7, 1, 1.0).is_none());
    assert!(budget_preview(&app.project_tracking, 99, 1, 1.0).is_none());
}

#[test]
fn booking_moves_managed_totals() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.project_tracking.managed = vec![managed_budget(42)];
    let mut e = make_entry(5, 42, 1, 2.5, true);
    e.spent_date = "2026-11-25".into();

    app.apply_booking_to_budgets(None, Some(&e));
    let m = &app.project_tracking.managed[0];
    assert_eq!(m.spent_hours, 42.5);
    assert_eq!(m.remaining_hours, 57.5);

    // Editing 2.5h → 1h moves it back by 1.5h.
    let mut edited = e.clone();
    edited.hours = 1.0;
    app.apply_booking_to_budgets(Some(&e), Some(&edited));
    assert_eq!(app.project_tracking.managed[0].spent_hours, 41.0);
}

// ── API token storage ─────────────────────────────────────────────────────────

mod token_storage {
    use super::*;
    use crate::app::startup::{is_unused, load_token};
    use easy_harvest_store::StoreError;
    use easy_harvest_store::io::LoadProblem;
    use easy_harvest_store::token::fake::MemoryStore;
    use easy_harvest_store::token::{CredentialStore, legacy_file_path};

    fn connect(app: &mut EasyHarvest) {
        app.connect.token_input = ApiToken::new("secret-token");
        drop(app.update(crate::app::connect::tests::accepted(app, 12345)));
    }

    #[test]
    fn connect_with_failing_store_keeps_session_and_shows_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.credentials = Box::new(MemoryStore::broken());

        connect(&mut app);

        assert!(
            app.client.is_some(),
            "token must stay usable for this session"
        );
        let banner = app.token_notice.as_deref().unwrap_or_default();
        assert!(
            banner.starts_with("The API token could not be stored securely ("),
            "banner: {banner:?}"
        );
        assert!(
            banner.contains("It is only valid until the app is closed."),
            "banner: {banner:?}"
        );
        assert!(
            !legacy_file_path(dir.path()).exists(),
            "no plaintext token file"
        );
    }

    #[test]
    fn connect_with_working_store_shows_no_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        let store = MemoryStore::default();
        app.credentials = Box::new(store.clone());

        connect(&mut app);

        assert_eq!(app.error_banner, None);
        assert_eq!(app.token_notice, None);
        assert_eq!(store.stored().as_deref(), Some("secret-token"));
        assert!(app.client.is_some());
    }

    #[test]
    fn disconnect_removes_entry_and_legacy_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        let store = MemoryStore::with_token("secret-token");
        app.credentials = Box::new(store.clone());
        std::fs::write(legacy_file_path(dir.path()), "secret-token").unwrap();

        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));

        assert_eq!(store.stored(), None);
        assert!(!legacy_file_path(dir.path()).exists());
        assert_eq!(app.error_banner, None);
    }

    #[test]
    fn disconnect_with_failing_store_shows_reason() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.credentials = Box::new(MemoryStore::broken());

        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));

        let notice = app.token_notice.as_deref().unwrap_or_default();
        assert!(
            notice.contains("could not be removed"),
            "notice: {notice:?}"
        );
        assert!(notice.contains("store locked"), "notice: {notice:?}");
        assert_eq!(app.error_banner, None);
    }

    #[test]
    fn token_notice_survives_page_change_and_clears_on_successful_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.credentials = Box::new(MemoryStore::broken());
        connect(&mut app);

        drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Day))));

        let notice = app.token_notice.as_deref().unwrap_or_default();
        assert!(
            notice.contains("only valid until the app is closed"),
            "notice: {notice:?}"
        );

        app.credentials = Box::new(MemoryStore::default());
        connect(&mut app);

        assert_eq!(app.token_notice, None);
    }

    #[test]
    fn disconnect_clears_token_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.token_notice = Some("The API token could not be stored securely.".into());

        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));

        assert_eq!(app.token_notice, None);
    }

    #[test]
    fn apply_token_load_with_unreadable_store_sets_notice_and_opens_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.settings.account_id = "12345".into();
        let loaded = easy_harvest_store::token::load(&MemoryStore::broken(), dir.path());

        app.apply_token_load(loaded);

        let notice = app.token_notice.as_deref().unwrap_or_default();
        assert!(notice.contains("store locked"), "notice: {notice:?}");
        assert!(app.client.is_none());
        assert_eq!(app.page, Page::Settings);
    }

    /// The credential store of a Linux without a keyring.
    #[derive(Debug)]
    struct NoKeyring;

    impl CredentialStore for NoKeyring {
        fn get(&self) -> keyring::Result<ApiToken> {
            Err(keyring::Error::NoDefaultStore)
        }

        fn set(&self, _: &ApiToken) -> keyring::Result<()> {
            Err(keyring::Error::NoDefaultStore)
        }

        fn delete(&self) -> keyring::Result<()> {
            Err(keyring::Error::NoDefaultStore)
        }
    }

    /// What the token notice says after a start with `store` in `dir`, and the log. `default` is
    /// the folder of somebody who chose none.
    fn notice_after_start(
        store: &dyn CredentialStore,
        (dir, default): (&std::path::Path, &std::path::Path),
        pointer_problem: Option<LoadProblem>,
    ) -> (Option<String>, String) {
        let mut notice = None;
        let log = crate::logging::capture::capture_log(|| {
            let bootstrap = BootstrapConfig {
                data_dir: dir.to_path_buf(),
            };
            let now = Timestamp::from_unix_seconds(1_775_822_400).unwrap();
            let at = (now, &Zone::utc());
            let is_known = pointer_problem.is_none();
            let stores = load_startup_stores(&bootstrap, pointer_problem, at, false);
            assert!(
                !stores.is_first_start,
                "no test runs in the real default folder"
            );
            let is_first_start = is_known && is_unused(dir, default);
            let mut app = EasyHarvest::test_instance(dir);
            app.apply_token_load(load_token(store, dir, is_first_start));
            assert!(app.client.is_none());
            assert_eq!(app.page, Page::Settings);
            notice = app.token_notice;
        });
        (notice, log)
    }

    #[test]
    fn a_store_that_cannot_be_read_is_no_problem_at_the_first_start() {
        let locked = MemoryStore::broken();
        for (store, cause) in [
            (&locked as &dyn CredentialStore, "store locked"),
            (&NoKeyring, "default"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (notice, log) = notice_after_start(store, (dir.path(), dir.path()), None);
            assert_eq!(notice, None);
            assert!(log.contains("INFO") && log.contains(cause), "{log}");
        }
    }

    /// Whoever has data had a token too, and need not make a new one.
    #[test]
    fn a_store_that_cannot_be_read_is_told_to_everybody_else() {
        let unreadable = || {
            LoadProblem::Unreadable(StoreError::Read {
                path: "bootstrap.json".into(),
                source: std::io::ErrorKind::PermissionDenied.into(),
            })
        };
        let with = |file: &str| {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "{}").unwrap();
            dir
        };
        let connected = tempfile::tempdir().unwrap();
        let settings = Settings::new(connected.path().to_path_buf());
        easy_harvest_store::settings::save(&settings).unwrap();
        let empty = tempfile::tempdir().unwrap();
        let (months, history) = (with("work_days/2026-01.json"), with("pensum_history.json"));
        let still_syncing = tempfile::tempdir().unwrap();
        std::fs::create_dir(still_syncing.path().join("work_days")).unwrap();
        for (case, dir, problem) in [
            ("settings", connected.path().to_path_buf(), None),
            ("months without settings", months.path().into(), None),
            ("history without settings", history.path().into(), None),
            ("only an empty work_days", still_syncing.path().into(), None),
            ("missing folder", empty.path().join("missing"), None),
            ("unusable pointer", empty.path().into(), Some(unreadable())),
        ] {
            let (notice, _) = notice_after_start(&MemoryStore::broken(), (&dir, &dir), problem);
            let notice = notice.unwrap_or_default();
            assert!(notice.contains("store locked"), "{case}: {notice:?}");
        }
        let default = tempfile::tempdir().unwrap();
        let chosen = (empty.path(), default.path());
        let (notice, _) = notice_after_start(&MemoryStore::broken(), chosen, None);
        let notice = notice.unwrap_or_default();
        assert!(
            notice.contains("store locked"),
            "an empty chosen folder: {notice:?}"
        );
    }

    /// The old file is gone after it was read, so this is the only time the user is told.
    #[test]
    fn the_notice_about_an_old_plaintext_token_stays_until_it_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.credentials = Box::new(MemoryStore::default());
        app.settings.account_id = "12345".into();
        std::fs::write(legacy_file_path(dir.path()), "old-secret").unwrap();
        let log = crate::logging::capture::capture_log(|| {
            let loaded = easy_harvest_store::token::load(&*app.credentials, dir.path());
            app.apply_token_load(loaded);
        });
        assert_eq!(log, "");
        assert!(app.client.is_some());
        assert_eq!(app.token_notice, None);

        drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
        connect(&mut app);
        let notice = app.old_token_notice.clone().unwrap_or_default();
        assert!(notice.contains("create a new token in Harvest"), "{notice}");

        drop(app.update(Message::OldTokenNoticeClosed));
        assert_eq!(app.old_token_notice, None);
    }

    /// Its copies are the same risk as those of a token that was taken over.
    #[test]
    fn an_old_token_file_that_was_only_deleted_is_announced_too() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        std::fs::write(legacy_file_path(dir.path()), "old-secret").unwrap();
        let log = crate::logging::capture::capture_log(|| {
            let store = MemoryStore::with_token("current");
            app.apply_token_load(easy_harvest_store::token::load(&store, dir.path()));
        });
        assert_eq!(log, "");
        assert_eq!(app.token_notice, None);
        let notice = app.old_token_notice.clone().unwrap_or_default();
        assert!(notice.contains("The file has been deleted."), "{notice}");
        drop(app.update(Message::OldTokenNoticeClosed));
        assert_eq!(app.old_token_notice, None);
    }

    #[test]
    fn a_start_without_a_guard_or_a_zone_is_in_the_log() {
        let log = |no_guard, zone: Zone| {
            crate::logging::capture::capture_log(|| startup::log_degraded_start(no_guard, &zone))
        };
        assert_eq!(log(None, Zone::utc()), "");
        let told = log(Some("Permission denied"), Zone::unknown());
        assert!(told.contains("second running copy"), "{told}");
        assert!(told.contains("Permission denied"), "{told}");
        assert!(told.contains("time zone"), "{told}");
    }

    /// Names the folder in which [`a_start_child`] starts the log.
    #[cfg(target_os = "linux")]
    const START_IN: &str = "EASY_HARVEST_TEST_START_IN";

    /// The child half of [`the_log_starts_before_anything_is_noted_in_it`]: there is one log for
    /// each process.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "child process of the_log_starts_before_anything_is_noted_in_it"]
    fn a_start_child() {
        // Run by hand with `--ignored` and no parent: nothing to do.
        if let Some(dir) = std::env::var_os(START_IN) {
            let data_dir = std::path::Path::new(&dir).join("data");
            drop(startup::start_log(
                &data_dir,
                Some("Permission denied"),
                &Zone::utc(),
            ));
        }
    }

    /// Linux only: elsewhere no variable moves the folders of the user to a temporary one.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_log_starts_before_anything_is_noted_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        for folder in [
            "HOME",
            "XDG_STATE_HOME",
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            START_IN,
        ] {
            child.env(folder, dir.path());
        }
        let name = "app::tests::token_storage::a_start_child";
        let args = ["--exact", name, "--ignored", "--test-threads=1"];
        let out = child.args(args).output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("1 passed"), "{stdout}");
        let logs = std::fs::read_dir(dir.path().join("easy_harvest/logs")).unwrap();
        let log: String = logs
            .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
            .collect();
        assert!(log.contains("Permission denied"), "{log}");
    }

    #[test]
    fn the_settings_are_told_when_there_is_no_log() {
        let dir = tempfile::tempdir().unwrap();
        let app = EasyHarvest::test_instance(dir.path());
        let logging = crate::logging::Logging::start_in(None, dir.path());
        let form = startup::initial_settings_form(&app.settings, app.now.date(), &logging);
        let told = form.log_problem.unwrap_or_default();
        assert!(told.starts_with("There is no log file"), "{told}");
    }

    /// The settings file can be edited by hand, and the token can come from an older version.
    #[test]
    fn a_stored_connection_that_cannot_be_set_up_is_told_without_the_token() {
        let dir = tempfile::tempdir().unwrap();
        for (token, account) in [("cake-is-a-lie\n", "1234567"), ("cake-is-a-lie", "12\n34")] {
            let mut app = EasyHarvest::test_instance(dir.path());
            app.settings.account_id = account.into();
            let store = MemoryStore::with_token(token);
            app.apply_token_load(easy_harvest_store::token::load(&store, dir.path()));
            assert!(app.client.is_none());
            assert_eq!(app.page, Page::Settings);
            let notice = app.token_notice.unwrap();
            assert!(
                notice.starts_with("The connection to Harvest could not be set up: "),
                "{notice}"
            );
            assert!(!notice.contains("cake"), "{notice}");
        }
    }

    #[test]
    fn apply_token_load_with_token_builds_client_and_opens_day() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.page = Page::Settings;
        app.settings.account_id = "12345".into();
        let loaded =
            easy_harvest_store::token::load(&MemoryStore::with_token("secret-token"), dir.path());

        app.apply_token_load(loaded);

        assert!(app.client.is_some());
        assert_eq!(app.token_notice, None);
        assert_eq!(app.page, Page::Day);
    }
}

// ── Template ordering and overflow list ──────────────────────────────────────

fn template_test_app(dir: &std::path::Path, n: usize) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.cached_project_options = (1..=i64::try_from(n).unwrap())
        .map(|i| easy_harvest_core::state::favorites::ProjectOption {
            project_id: i,
            task_id: 1,
            client_name: "C".into(),
            project_name: format!("P{i}"),
            task_name: "T".into(),
            is_pinned: false,
            use_count: 0,
            search_text: String::new(),
            search_text_lower: String::new(),
        })
        .collect();
    for i in 1..=i64::try_from(n).unwrap() {
        app.templates
            .entries
            .push(easy_harvest_core::state::templates::EntryTemplate {
                label: format!("T{i}"),
                project_id: i,
                task_id: 1,
                hours: format!("{i}:00"),
                notes: format!("note {i}"),
            });
    }
    app.templates.save(dir).unwrap();
    // Load as startup / a data-folder change does, so the list is built from disk.
    app.set_templates(easy_harvest_store::templates::load(dir).0);
    app
}

fn template_labels(app: &EasyHarvest) -> Vec<String> {
    app.templates
        .entries
        .iter()
        .map(|t| t.label.clone())
        .collect()
}

fn overflow_labels(app: &EasyHarvest) -> Vec<String> {
    app.template_overflow
        .options()
        .iter()
        .map(|c| c.label.clone())
        .collect()
}

#[test]
fn template_move_down_swaps_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = template_test_app(dir.path(), 3);
    drop(app.update(Message::Settings(SettingsMsg::TemplateMoveDown(0))));
    assert_eq!(template_labels(&app), ["T2", "T1", "T3"]);
    let on_disk = easy_harvest_store::templates::load(dir.path()).0;
    assert_eq!(
        on_disk
            .entries
            .iter()
            .map(|t| t.label.as_str())
            .collect::<Vec<_>>(),
        ["T2", "T1", "T3"]
    );
}

#[test]
fn template_move_up_swaps_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = template_test_app(dir.path(), 3);
    drop(app.update(Message::Settings(SettingsMsg::TemplateMoveUp(2))));
    assert_eq!(template_labels(&app), ["T1", "T3", "T2"]);
    let on_disk = easy_harvest_store::templates::load(dir.path()).0;
    assert_eq!(
        on_disk
            .entries
            .iter()
            .map(|t| t.label.as_str())
            .collect::<Vec<_>>(),
        ["T1", "T3", "T2"]
    );
}

#[test]
fn template_move_save_failure_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = template_test_app(dir.path(), 3);
    // A regular file where the data directory should be makes the save fail.
    let blocker = dir.path().join("not_a_dir");
    std::fs::write(&blocker, "x").unwrap();
    app.settings.data_dir = blocker;
    drop(app.update(Message::Settings(SettingsMsg::TemplateMoveDown(0))));
    assert!(
        app.error_banner
            .as_deref()
            .is_some_and(|e| e.contains("template"))
    );
}

#[test]
fn overflow_list_empty_with_eight_templates() {
    let dir = tempfile::tempdir().unwrap();
    let app = template_test_app(dir.path(), 8);
    assert!(app.template_overflow.options().is_empty());
}

#[test]
fn overflow_list_holds_templates_nine_and_ten() {
    let dir = tempfile::tempdir().unwrap();
    let app = template_test_app(dir.path(), 10);
    assert_eq!(overflow_labels(&app), ["T9", "T10"]);
}

#[test]
fn overflow_selection_fills_entry_form_like_chip() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = template_test_app(dir.path(), 10);
    let choice = app.template_overflow.options()[1].clone();
    drop(app.update(template_choice_message(choice)));
    let form = app.entry_form.as_ref().unwrap();
    assert_eq!(form.selected_project_key, Some((10, 1)));
    assert_eq!(form.hours_input, "10:00");
    assert_eq!(form.notes_input, "note 10");
}

#[test]
fn overflow_list_rebuilt_after_reorder() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = template_test_app(dir.path(), 10);
    // Move T9 into the visible chips; T8 drops into the overflow.
    drop(app.update(Message::Settings(SettingsMsg::TemplateMoveUp(8))));
    assert_eq!(overflow_labels(&app), ["T8", "T10"]);
    assert_eq!(app.template_overflow.options()[0].idx, 8);
}

#[test]
fn overflow_list_rebuilt_after_delete() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = template_test_app(dir.path(), 10);
    drop(app.update(Message::Settings(SettingsMsg::TemplateDelete(0))));
    assert_eq!(overflow_labels(&app), ["T10"]);
}

#[test]
fn overflow_list_rebuilt_after_add() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = template_test_app(dir.path(), 9);
    drop(app.update(Message::Settings(SettingsMsg::TemplateAddOpen)));
    drop(
        app.update(Message::Settings(SettingsMsg::TemplateAddLabelChanged(
            "New".into(),
        ))),
    );
    drop(
        app.update(Message::Settings(SettingsMsg::TemplateAddProjectSelected(
            0,
        ))),
    );
    drop(app.update(Message::Settings(SettingsMsg::TemplateAddSave)));
    assert_eq!(overflow_labels(&app), ["T9", "New"]);
}

#[tokio::test]
async fn a_panicking_install_task_becomes_a_retryable_error() {
    let joined = tokio::task::spawn_blocking(
        || -> Result<(), easy_harvest_update::installer::InstallError> {
            panic!("install task blew up")
        },
    )
    .await
    .unwrap_or_else(|e| update::install_join_failure(&e));
    match joined {
        Err(easy_harvest_update::installer::InstallError::ReplaceFailed(text)) => {
            assert!(text.contains("panicked"), "{text}");
        }
        other => panic!("expected ReplaceFailed, got {other:?}"),
    }
}

fn write_corrupt_month(dir: &std::path::Path, name: &str) {
    let days = dir.join("work_days");
    std::fs::create_dir_all(&days).unwrap();
    std::fs::write(days.join(name), b"not json").unwrap();
}

#[test]
fn month_change_with_corrupt_file_sets_one_banner_naming_the_backup() {
    let dir = tempfile::tempdir().unwrap();
    write_corrupt_month(dir.path(), "2025-02.json");
    let mut app = EasyHarvest::test_instance(dir.path());
    assert_eq!(app.error_banner, None);

    app.current_date = Date::new(2025, 2, 3).unwrap();
    app.maybe_reload_work_day_store();

    let backup = dir.path().join("work_days").join("2025-02.json.corrupt");
    assert!(backup.exists());
    assert_eq!(
        app.error_banner,
        Some(format!(
            "Some saved data could not be read and was reset. Backups: {}",
            backup.display()
        ))
    );
}

#[test]
fn month_change_to_missing_month_sets_no_banner() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.current_date = Date::new(2025, 3, 3).unwrap();
    app.maybe_reload_work_day_store();
    assert_eq!(app.error_banner, None);
}

const CORRUPT_PREFIX: &str = "Some saved data could not be read and was reset. Backups: ";

#[test]
fn month_change_appends_the_corrupt_banner_to_an_existing_one() {
    let dir = tempfile::tempdir().unwrap();
    write_corrupt_month(dir.path(), "2025-02.json");
    let mut app = EasyHarvest::test_instance(dir.path());
    app.error_banner = Some("earlier".to_owned());
    app.current_date = Date::new(2025, 2, 3).unwrap();
    app.maybe_reload_work_day_store();
    let banner = app.error_banner.unwrap();
    assert!(
        banner.starts_with(&format!("earlier\n{CORRUPT_PREFIX}")),
        "{banner}"
    );
}

#[test]
fn data_folder_change_with_corrupt_file_sets_the_banner() {
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    std::fs::write(new.path().join("favorites.json"), b"not json").unwrap();
    let mut app = EasyHarvest::test_instance(old.path());
    app.reload_stores_from(new.path());
    assert_eq!(
        app.error_banner,
        Some(format!(
            "{CORRUPT_PREFIX}{}",
            new.path().join("favorites.json.corrupt").display()
        ))
    );
}

#[test]
fn data_folder_change_reports_a_corrupt_project_tracking_layout() {
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    std::fs::write(new.path().join("project_tracking_layout.json"), b"not json").unwrap();
    let mut app = EasyHarvest::test_instance(old.path());
    app.reload_stores_from(new.path());
    let banner = app.error_banner.unwrap();
    assert!(
        banner.contains("project_tracking_layout.json.corrupt"),
        "{banner}"
    );
}

#[test]
fn data_folder_change_appends_the_corrupt_banner_after_a_migration_banner() {
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    std::fs::write(new.path().join("templates.json"), b"not json").unwrap();
    let mut app = EasyHarvest::test_instance(old.path());
    app.error_banner = Some("Data folder migration: x".to_owned());
    app.reload_stores_from(new.path());
    assert_eq!(
        app.error_banner,
        Some(format!(
            "Data folder migration: x\n{CORRUPT_PREFIX}{}",
            new.path().join("templates.json.corrupt").display()
        ))
    );
}

#[test]
fn data_folder_change_with_clean_files_leaves_the_banner_alone() {
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(old.path());
    app.error_banner = Some("keep".to_owned());
    app.reload_stores_from(new.path());
    assert_eq!(app.error_banner.as_deref(), Some("keep"));
}

#[test]
fn disconnect_reports_a_corrupt_budgets_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("project_budgets.json"), b"not json").unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.credentials = Box::new(easy_harvest_store::token::fake::MemoryStore::with_token(
        "t",
    ));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    let banner = app.error_banner.unwrap();
    assert!(banner.starts_with(CORRUPT_PREFIX), "{banner}");
    assert!(banner.contains("project_budgets.json.corrupt"), "{banner}");
}

#[test]
fn disconnect_keeps_a_settings_save_error_beside_the_corrupt_report() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("project_budgets.json"), b"not json").unwrap();
    // A directory in place of settings.json makes the save fail.
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.credentials = Box::new(easy_harvest_store::token::fake::MemoryStore::with_token(
        "t",
    ));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    let banner = app.error_banner.unwrap();
    assert!(banner.contains("Failed to save settings"), "{banner}");
    assert!(banner.contains("project_budgets.json.corrupt"), "{banner}");
}

#[test]
fn disconnect_with_a_failing_settings_save_shows_the_save_error() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.credentials = Box::new(easy_harvest_store::token::fake::MemoryStore::with_token(
        "t",
    ));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    let banner = app.error_banner.unwrap();
    assert!(banner.contains("Failed to save settings"), "{banner}");
}

#[test]
fn startup_reports_a_corrupt_project_tracking_layout() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("project_tracking_layout.json"), b"not json").unwrap();
    let banner = startup(dir.path()).banner.unwrap();
    assert!(
        banner.contains("project_tracking_layout.json.corrupt"),
        "{banner}"
    );
    assert!(
        dir.path()
            .join("project_tracking_layout.json.corrupt")
            .exists()
    );
}

#[test]
fn disconnect_reports_a_corrupt_project_tracking_layout() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("project_tracking_layout.json"), b"not json").unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.credentials = Box::new(easy_harvest_store::token::fake::MemoryStore::with_token(
        "t",
    ));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    let banner = app.error_banner.unwrap();
    assert!(
        banner.contains("project_tracking_layout.json.corrupt"),
        "{banner}"
    );
}

#[test]
fn disconnect_keeps_the_removal_error_out_of_the_corrupt_banner() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("project_budgets.json"), b"not json").unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.credentials = Box::new(easy_harvest_store::token::fake::MemoryStore::broken());
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    let banner = app.error_banner.unwrap();
    assert!(banner.starts_with(CORRUPT_PREFIX), "{banner}");
    assert!(!banner.contains("could not be removed"), "{banner}");
    let notice = app.token_notice.unwrap();
    assert!(notice.contains("could not be removed"), "{notice}");
}

#[test]
fn debug_output_of_the_form_and_a_token_message_hides_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(
        app.update(Message::Connect(ConnectMsg::TokenChanged(ApiToken::new(
            "tok-7f3a9c-distinct",
        )))),
    );
    assert_eq!(app.connect.token_input.expose(), "tok-7f3a9c-distinct");
    let form = format!("{:?}", app.connect);
    let msg = format!(
        "{:?}",
        ConnectMsg::TokenChanged(ApiToken::new("tok-7f3a9c-distinct"))
    );
    assert!(!form.contains("tok-7f3a9c"), "{form}");
    assert!(!msg.contains("tok-7f3a9c"), "{msg}");
}

fn startup(dir: &std::path::Path) -> StartupStores {
    let bootstrap = BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    let now = Timestamp::from_unix_seconds(1_775_822_400).unwrap();
    load_startup_stores(&bootstrap, None, (now, &Zone::utc()), false)
}

#[test]
fn startup_settings_show_the_os_autostart_state() {
    for autostart_enabled in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = Settings {
            data_dir: dir.path().to_path_buf(),
            ..Default::default()
        };
        saved.autostart = !autostart_enabled;
        easy_harvest_store::settings::save(&saved).unwrap();
        let bootstrap = BootstrapConfig {
            data_dir: dir.path().to_path_buf(),
        };
        let now = Timestamp::from_unix_seconds(1_775_822_400).unwrap();
        let stores = load_startup_stores(&bootstrap, None, (now, &Zone::utc()), autostart_enabled);
        assert_eq!(stores.settings.autostart, autostart_enabled);
    }
}

#[test]
fn startup_with_one_corrupt_file_gives_one_banner_naming_its_backup() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("favorites.json"), b"not json").unwrap();
    let banner = startup(dir.path()).banner;
    let backup = dir.path().join("favorites.json.corrupt");
    assert!(backup.exists());
    assert_eq!(
        banner,
        Some(format!(
            "Some saved data could not be read and was reset. Backups: {}",
            backup.display()
        ))
    );
}

#[test]
fn startup_with_nothing_saved_gives_no_banner() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(startup(dir.path()).banner, None);
}

#[test]
fn startup_with_two_corrupt_files_gives_one_banner_listing_both() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), b"not json").unwrap();
    write_corrupt_month(dir.path(), "2026-04.json");
    let banner = startup(dir.path()).banner.unwrap();
    let settings = dir.path().join("settings.json.corrupt");
    let month = dir.path().join("work_days").join("2026-04.json.corrupt");
    assert_eq!(
        banner,
        format!(
            "Some saved data could not be read and was reset. Backups: {}, {}",
            settings.display(),
            month.display()
        )
    );
}

#[test]
fn startup_carries_the_bootstrap_report_into_the_banner() {
    let dir = tempfile::tempdir().unwrap();
    let report = easy_harvest_store::io::CorruptFile {
        file: dir.path().join("bootstrap.json"),
        backup: None,
    };
    let bootstrap = BootstrapConfig {
        data_dir: dir.path().to_path_buf(),
    };
    let now = Timestamp::from_unix_seconds(1_775_822_400).unwrap();
    let banner =
        load_startup_stores(&bootstrap, Some(report.into()), (now, &Zone::utc()), false).banner;
    assert_eq!(
        banner,
        Some(format!(
            "Some saved data could not be read and was reset. Backups: {} (no backup)",
            dir.path().join("bootstrap.json").display()
        ))
    );
}

// ── validation error texts (ADR-0004: Display equals the old string) ───────

#[test]
fn profile_error_texts() {
    let text = |w: &str, h: &str, f: &str| {
        profile_form(w, h, f)
            .validate_profile()
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        text("0", "25", ""),
        "Invalid weekly hours (must be 1\u{2013}168)"
    );
    assert_eq!(text("41", "400", ""), "Invalid vacation days");
    assert_eq!(text("41", "25", "nope"), "Enter the day like 01.07.2026.");
}

#[test]
fn profile_first_work_day_error_is_its_own_variant() {
    // The facade parser carries no cause, so the variant is unit-like.
    let e = profile_form("41", "25", "nope")
        .validate_profile()
        .unwrap_err();
    assert!(matches!(e, super::settings::ProfileError::FirstWorkDay));
}

#[test]
fn adjustment_error_texts_are_unchanged() {
    let text = |d: &str, h: &str, r: &str| {
        OvertimeAdjustmentForm {
            date_input: d.into(),
            hours_input: h.into(),
            reason_input: r.into(),
            ..Default::default()
        }
        .validate(2025)
        .unwrap_err()
        .to_string()
    };
    assert_eq!(text("x", "1", "r"), "Enter a valid date (DD.MM.YYYY).");
    assert_eq!(text("01.01.2024", "1", "r"), "Date must be in year 2025.");
    assert_eq!(
        text("01.01.2025", "0", "r"),
        "Enter a non-zero number of hours (negative to subtract)."
    );
    assert_eq!(
        text("01.01.2025", "1", " "),
        "Enter a reason for the adjustment."
    );
}

#[test]
fn budget_error_texts_are_unchanged() {
    let text = |n: &str, h: &str, sel: bool| {
        BudgetForm {
            name_input: n.into(),
            budget_hours_input: h.into(),
            selected_projects: if sel {
                vec![(1, "P".into(), "C".into())]
            } else {
                vec![]
            },
            ..Default::default()
        }
        .validate()
        .unwrap_err()
        .to_string()
    };
    assert_eq!(text("", "1", true), "Name is required.");
    assert_eq!(
        text("n", "0", true),
        "Enter a valid positive number for budget hours."
    );
    assert_eq!(text("n", "1", false), "Select at least one project.");
}

#[test]
fn report_returns_the_display_text_without_the_path() {
    let e = easy_harvest_store::StoreError::Write {
        path: std::path::PathBuf::from("/some/secret-dir/file.json"),
        source: std::io::Error::other("disk full"),
    };
    assert_eq!(super::report(&e), "disk full");
}

use crate::logging::capture::capture_log;

#[test]
fn report_logs_a_store_error_at_error_level_with_the_path() {
    let e = easy_harvest_store::StoreError::Write {
        path: std::path::PathBuf::from("/some/dir/file.json"),
        source: std::io::Error::other("disk full"),
    };
    let log = capture_log(|| {
        let _ = super::report(&e);
    });
    assert!(log.contains("ERROR"), "{log}");
    assert!(log.contains("error=disk full"), "{log}");
    assert!(log.contains("path=/some/dir/file.json"), "{log}");
}

#[test]
fn join_notices_keeps_both_texts() {
    assert_eq!(super::join_notices(None, None), None);
    assert_eq!(
        super::join_notices(None, Some("off")),
        Some("off".to_owned())
    );
    assert_eq!(
        super::join_notices(Some("a".to_owned()), None),
        Some("a".to_owned())
    );
    assert_eq!(
        super::join_notices(Some("a".to_owned()), Some("b")),
        Some("a b".to_owned())
    );
}

/// 2025-01-14 23:59:59 UTC, one second before midnight on the test day.
const BEFORE_MIDNIGHT: i64 = 1_736_899_199;

fn clock_at(seconds: i64) -> super::Clock {
    super::Clock::Fixed(easy_harvest_core::time::Timestamp::from_unix_seconds(seconds).unwrap())
}

/// A fixed clock at `date` `h:m` (wall clock) in Europe/Zurich.
fn zurich_clock(date: Date, h: u32, m: u32) -> super::Clock {
    let zone = Zone::named("Europe/Zurich").unwrap();
    let at = zone
        .instant(
            date,
            easy_harvest_core::time::Time::new(h, m, 0).unwrap(),
            None,
        )
        .unwrap();
    super::Clock::FixedIn(at, zone)
}

#[test]
fn fixed_in_clock_reads_its_zone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.clock = zurich_clock(Date::new(2026, 7, 1).unwrap(), 9, 0);
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    assert_eq!(
        app.now.time(),
        easy_harvest_core::time::Time::new(9, 0, 0).unwrap()
    );
    assert_eq!(app.zone.offset_at(app.now_stamp).seconds(), 7200);
}

/// Names the child process's system zone for [`fixed_clock_zone_is_utc_child`].
const CHILD_TZ: &str = "EASY_HARVEST_TEST_CHILD_TZ";

/// The child half of [`fixed_clock_zone_is_utc`]: it runs with `TZ=Europe/Zurich`, so a
/// fixed clock that took the system zone would read +01:00 at the epoch.
#[test]
#[ignore = "child process of fixed_clock_zone_is_utc"]
fn fixed_clock_zone_is_utc_child() {
    // Run by hand with `--ignored` and no parent: nothing to do.
    if std::env::var_os(CHILD_TZ).is_none() {
        return;
    }
    let epoch = Timestamp::from_unix_seconds(0).unwrap();
    // The system zone took effect, so the assertion below can tell the zones apart.
    assert_eq!(Zone::system().offset_at(epoch).seconds(), 3600);
    assert_eq!(
        clock_at(BEFORE_MIDNIGHT).zone().offset_at(epoch).seconds(),
        0
    );
}

#[test]
fn fixed_clock_zone_is_utc() {
    // CI runs in UTC, where the system zone and UTC agree: the check runs in a child
    // process whose system zone is Europe/Zurich.
    let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "--exact",
            "app::tests::fixed_clock_zone_is_utc_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("TZ", "Europe/Zurich")
        .env(CHILD_TZ, "1")
        .output()
        .expect("run the child test");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "{stdout}");
}

#[test]
fn system_now_lies_between_two_reads() {
    let before = super::system_now();
    let got = super::system_now();
    let after = super::system_now();
    assert!(before <= got && got <= after);
    assert!(got.seconds_since(Timestamp::from_unix_seconds(0).expect("epoch")) > 1_700_000_000);
}

/// The system clock reads local values in the system zone (the one test of `to_local`).
#[test]
fn system_clock_reads_the_system_zone() {
    let epoch = Timestamp::from_unix_seconds(0).expect("epoch");
    let local = super::Clock::System.zone().local(epoch);
    // The system zone is unknown here: the local date is within a day of UTC.
    let day = easy_harvest_core::time::Date::new(1970, 1, 1).expect("date");
    assert!(local.date().days_until(day).abs() <= 1);
    assert_eq!(epoch.to_local(), local);
}

#[test]
fn view_follows_midnight_when_showing_today() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let jan14 = Date::new(2025, 1, 14).unwrap();
    app.clock = clock_at(BEFORE_MIDNIGHT);
    app.current_date = jan14;
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    let generation = app.entries_gen;
    app.clock = clock_at(BEFORE_MIDNIGHT + 2);
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    assert_eq!(app.current_date, jan14.add_days(1).unwrap());
    assert_eq!(app.entries_gen, generation + 1);
}

#[test]
fn hidden_window_shown_after_midnight_shows_new_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.clock = clock_at(BEFORE_MIDNIGHT);
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    app.window_id = None;
    app.window.visible = false;
    let day = app.now.date();

    app.clock = clock_at(BEFORE_MIDNIGHT + 3600);
    drop(app.update(Message::TrayToggle));
    assert!(app.window.visible);
    assert_eq!(app.now.date(), day.add_days(1).unwrap());
}

/// A work day running at midnight ends at 24:00 and continues on the new day.
#[test]
fn timer_running_across_midnight_continues_on_the_new_day() {
    use easy_harvest_core::state::work_day::{DayEnd, WorkPhase};
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let start_day = Date::new(2025, 1, 14).unwrap();
    app.current_date = start_day;
    app.clock = clock_at(BEFORE_MIDNIGHT);
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));

    app.clock = clock_at(BEFORE_MIDNIGHT + 2);
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    let store = WorkDayStore::load(dir.path(), 2025, 1).0;
    assert_eq!(
        store.get(start_day).unwrap().day_end(),
        Some(DayEnd::Midnight)
    );
    let next = store.get(start_day.add_days(1).unwrap()).unwrap();
    assert_eq!(next.phase(), WorkPhase::Working);
}

#[tokio::test]
async fn blocking_work_runs_off_the_runtime_thread() {
    // `#[tokio::test]` runs on one thread; work run inline would see its id.
    let runtime_thread = std::thread::current().id();
    let worker_thread = on_blocking_pool(|| std::thread::current().id())
        .await
        .unwrap();
    assert_ne!(worker_thread, runtime_thread);
}

#[tokio::test]
async fn the_project_cache_round_trips_through_the_blocking_pool() {
    let dir = tempfile::tempdir().unwrap();
    let fetched_at = easy_harvest_core::time::Timestamp::from_unix_seconds(1_750_000_000).unwrap();
    assert!(load_project_cache(dir.path().to_path_buf()).await.is_none());
    save_project_cache(
        ProjectCache::new(Vec::new(), fetched_at),
        dir.path().to_path_buf(),
    )
    .await;
    let loaded = load_project_cache(dir.path().to_path_buf()).await.unwrap();
    assert_eq!(loaded.fetched_at, fetched_at);
    assert!(loaded.assignments.is_empty());
}

/// Guards `assignments::from_cache_or_api`, the function `load_assignments_task` wraps (RSUI-09):
/// it reads a fresh cache through the blocking pool, so the future is pending on its first poll.
/// Read inline, it would finish at once. It does not cover the `Task::perform` call site itself,
/// which iced gives no way to drive in a test.
///
/// The runtime has one blocking thread, held by `hold` until after the first poll. The cache read
/// queues behind it, so it cannot finish before that poll and the assertion has no race.
#[test]
fn assignments_task_reads_the_cache_off_the_runtime() {
    use std::task::{Context, Waker};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let now = easy_harvest_core::time::Timestamp::from_unix_seconds(1_750_000_000).unwrap();
        easy_harvest_store::cache::save_projects(&ProjectCache::new(Vec::new(), now), dir.path())
            .unwrap();
        let client =
            easy_harvest_harvest::client::HarvestClient::new(&ApiToken::new("t"), "1").unwrap();
        let (release, hold) = std::sync::mpsc::channel::<()>();
        let blocker = tokio::task::spawn_blocking(move || hold.recv());

        let mut task = std::pin::pin!(super::assignments::from_cache_or_api(
            client,
            dir.path().to_path_buf(),
            now,
            false
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(
            task.as_mut().poll(&mut cx).is_pending(),
            "the cache read must wait on the blocking pool"
        );
        release.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        assert!(task.await.unwrap().is_empty());
    });
}

/// Answers one request with `200` and `body`; returns its URL and the request head, lower-cased.
fn one_shot_stub(body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (sent, head) = std::sync::mpsc::channel();
    // Detached: it ends with its one request, or with the test process.
    std::thread::spawn(move || {
        let Ok((stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream);
        let mut text = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            text.push_str(&line.to_lowercase());
        }
        drop(sent.send(text));
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        drop(reader.get_mut().write_all(reply.as_bytes()));
    });
    (url, head)
}

/// The update crate reads no `env!`, so the app must pass its own version.
fn app_user_agent_line() -> String {
    format!("user-agent: easy-harvest/{}", env!("CARGO_PKG_VERSION"))
}

#[tokio::test]
async fn release_check_agent_carries_the_app_version() {
    let (url, head) = one_shot_stub(r#"{"tag_name":"v0.0.1","assets":[]}"#);
    let dir = tempfile::tempdir().unwrap();
    let program = Installation::at(dir.path().join("easy_harvest"));
    drop(super::update_check::check(&program, Ok(url), Channel::Stable).await);
    let head = head
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the stub received no request within 10 s");
    assert!(head.lines().any(|l| l == app_user_agent_line()), "{head}");
}

#[tokio::test]
async fn installer_agent_carries_the_app_version() {
    let (url, head) = one_shot_stub("bytes");
    assert_eq!(
        super::tasks::download_update(&url, None).await.unwrap(),
        b"bytes"
    );
    let head = head
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the stub received no request within 10 s");
    assert!(head.lines().any(|l| l == app_user_agent_line()), "{head}");
}

/// A server on 127.0.0.1 that answers every request with `200` and `body`, reached through
/// `http://localhost`, which the test-only plain-HTTP exception does not cover.
fn localhost_stub(body: &'static str) -> String {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://localhost:{}", listener.local_addr().unwrap().port());
    // Detached: it ends with the test process.
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            drop(write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ));
        }
    });
    url
}

/// RSSEC-10: the update download refuses a plain-HTTP URL before connecting.
#[tokio::test]
async fn update_download_rejects_plain_http() {
    let url = localhost_stub("bytes");
    match super::tasks::download_update(&url, None).await {
        Err(easy_harvest_update::installer::UpdateError::Http(e)) => {
            assert!(e.is_builder(), "{e:?}");
        }
        other => panic!("expected the scheme to be refused, got {other:?}"),
    }
}

/// RSSEC-10: the release check refuses a plain-HTTP URL, so a newer release there is not seen.
#[tokio::test]
async fn release_check_rejects_plain_http() {
    let url = localhost_stub(r#"{"tag_name":"v999.0.0","assets":[]}"#);
    let dir = tempfile::tempdir().unwrap();
    let program = Installation::at(dir.path().join("easy_harvest"));
    assert_eq!(
        super::update_check::check(&program, Ok(url), Channel::Stable).await,
        UpdateCheck::Failed
    );
}

/// A stub on 127.0.0.1 that answers one request with `200` and `body`, with or without a
/// `Content-Length`; returns its URL.
fn download_stub(body: &'static [u8], with_length: bool) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/bin", listener.local_addr().unwrap());
    // Detached: it ends with its one request, or with the test process.
    std::thread::spawn(move || {
        let Ok((stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
            line.clear();
        }
        let length = if with_length {
            format!("Content-Length: {}\r\n", body.len())
        } else {
            String::new()
        };
        let stream = reader.get_mut();
        drop(write!(
            stream,
            "HTTP/1.1 200 OK\r\n{length}Connection: close\r\n\r\n"
        ));
        drop(stream.write_all(body));
    });
    url
}

/// RSSEC-16: a body longer than the release's size is refused, with or without a length.
#[tokio::test]
async fn oversized_download_is_stopped() {
    for with_length in [true, false] {
        let url = download_stub(b"123456", with_length);
        match super::tasks::download_update(&url, Some(5)).await {
            Err(easy_harvest_update::installer::UpdateError::TooLarge { limit: 5 }) => {}
            other => panic!("with_length {with_length}: expected TooLarge, got {other:?}"),
        }
    }
}

/// A stub on 127.0.0.1 that answers one request with `200`, an optional declared
/// `Content-Length`, and `body`, then keeps the socket open without ending the body;
/// returns its URL.
fn stalled_download_stub(
    declared_length: Option<usize>,
    body: &'static [u8],
) -> (String, std::sync::mpsc::Sender<()>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/bin", listener.local_addr().unwrap());
    let (release, held) = std::sync::mpsc::channel::<()>();
    // Detached: it keeps the socket open until the test drops the returned sender.
    std::thread::spawn(move || {
        let Ok((stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
            line.clear();
        }
        let length = declared_length.map_or(String::new(), |length| {
            format!("Content-Length: {length}\r\n")
        });
        let stream = reader.get_mut();
        drop(write!(stream, "HTTP/1.1 200 OK\r\n{length}\r\n"));
        drop(stream.write_all(body));
        drop(stream.flush());
        while held.recv().is_ok() {}
    });
    (url, release)
}

/// RSSEC-16: the download stops as soon as the body passes the limit. The stub sends
/// limit + 1 bytes without a length and never ends the body, so only a loop that checks each
/// chunk returns; one that buffers the whole body waits for the timeout.
#[tokio::test]
async fn oversized_download_stops_without_waiting_for_the_end() {
    let (url, _held) = stalled_download_stub(None, b"123456");
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        super::tasks::download_update(&url, Some(5)),
    )
    .await;
    assert!(
        matches!(
            result,
            Ok(Err(easy_harvest_update::installer::UpdateError::TooLarge {
                limit: 5
            }))
        ),
        "expected TooLarge before the timeout, got {result:?}"
    );
}

/// RSSEC-16: a declared length past the limit is refused before any body byte arrives.
#[tokio::test]
async fn declared_oversize_is_refused_before_the_body() {
    let (url, _held) = stalled_download_stub(Some(6), b"");
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        super::tasks::download_update(&url, Some(5)),
    )
    .await;
    assert!(
        matches!(
            result,
            Ok(Err(easy_harvest_update::installer::UpdateError::TooLarge {
                limit: 5
            }))
        ),
        "expected TooLarge before the timeout, got {result:?}"
    );
}

/// RSSEC-16: a body of exactly the release's size passes whole.
#[tokio::test]
async fn exact_size_download_passes() {
    for with_length in [true, false] {
        let url = download_stub(b"12345", with_length);
        assert_eq!(
            super::tasks::download_update(&url, Some(5)).await.unwrap(),
            b"12345",
            "with_length {with_length}"
        );
    }
}

/// A newer release without a file for this system.
fn newer(tag: &str) -> UpdateCheck {
    UpdateCheck::Newer {
        tag: tag.into(),
        assets: None,
    }
}

// ── Test channel ──────────────────────────────────────────────────────────────

#[test]
fn toggling_test_versions_saves_the_setting_and_starts_a_check() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    let task = app.update(Message::TestVersionsToggled(true));
    assert_eq!(app.settings.update_channel, UpdateChannel::Test);
    assert!(task.units() > 0);
    let (reloaded, corrupt) = easy_harvest_store::settings::load(dir.path());
    assert!(corrupt.is_none());
    assert_eq!(reloaded.update_channel, UpdateChannel::Test);
}

#[test]
fn toggling_test_versions_during_a_download_or_install_starts_no_check_and_keeps_the_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    app.update_state = UpdateState::Installing {
        tag: "v9.0.0".into(),
        assets: UpdateAssets {
            binary_url: "https://example.invalid/b".into(),
            expected_sha256: "00".into(),
            size: None,
        },
    };
    let task = app.update(Message::TestVersionsToggled(true));
    assert_eq!(task.units(), 0);
    assert!(matches!(app.update_state, UpdateState::Installing { .. }));
    assert_eq!(app.settings.update_channel, UpdateChannel::Test);
    let (reloaded, corrupt) = easy_harvest_store::settings::load(dir.path());
    assert!(corrupt.is_none());
    assert_eq!(reloaded.update_channel, UpdateChannel::Test);
}

#[test]
fn a_check_result_from_the_old_channel_is_dropped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.update_channel = UpdateChannel::Test;
    drop(app.update(Message::UpdateCheckResult(
        Channel::Stable,
        newer("v1.13.0"),
    )));
    assert!(matches!(app.update_state, UpdateState::Idle));
}

#[test]
fn turning_the_setting_off_withdraws_an_offered_beta_at_once_and_drops_a_stale_test_result() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(app.update(Message::TestVersionsToggled(true)));
    app.update_state = UpdateState::Available {
        tag: "v1.13.0-beta.2".into(),
        assets: None,
    };
    let task = app.update(Message::TestVersionsToggled(false));
    assert!(task.units() > 0);
    assert!(matches!(app.update_state, UpdateState::Idle));
    // A test-channel check still in flight reports a newer beta: it must not land.
    drop(app.update(Message::UpdateCheckResult(
        Channel::Test,
        newer("v1.13.0-beta.3"),
    )));
    assert!(matches!(app.update_state, UpdateState::Idle));
}

#[test]
fn turning_the_setting_off_withdraws_a_failed_beta_install() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(app.update(Message::TestVersionsToggled(true)));
    app.update_state = UpdateState::Failed {
        reason: "boom".into(),
        tag: "v1.13.0-beta.2".into(),
        assets: UpdateAssets {
            binary_url: "https://example.invalid/b".into(),
            expected_sha256: "00".into(),
            size: None,
        },
    };
    drop(app.update(Message::TestVersionsToggled(false)));
    assert!(matches!(app.update_state, UpdateState::Idle));
}

#[test]
fn tray_end_on_1_dec_writes_the_december_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let (nov30, dec1) = (
        Date::new(2026, 11, 30).unwrap(),
        Date::new(2026, 12, 1).unwrap(),
    );
    app.clock = zurich_clock(dec1, 8, 0);
    app.current_date = nov30;
    app.maybe_reload_work_day_store();
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    let nov_file = dir.path().join("work_days/2026-11.json");
    let before = std::fs::read(&nov_file).ok();
    app.clock = zurich_clock(dec1, 17, 0);
    drop(app.update(Message::WorkDay(WorkDayMsg::End)));
    let dec = WorkDayStore::load(dir.path(), 2026, 12).0;
    assert_eq!(
        dec.get(dec1).unwrap().day_end(),
        Some(easy_harvest_core::state::work_day::DayEnd::At(
            easy_harvest_core::time::Time::new(17, 0, 0).unwrap()
        ))
    );
    assert_eq!(std::fs::read(&nov_file).ok(), before);
    // The view's November store is not touched.
    assert!(app.work_day_store.get(dec1).is_none());
}

#[test]
fn transitions_record_the_clock_offset() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let july1 = Date::new(2026, 7, 1).unwrap();
    app.clock = zurich_clock(july1, 9, 0);
    // The view shows another month, so the day is read from and written to the file.
    app.current_date = Date::new(2026, 5, 10).unwrap();
    app.maybe_reload_work_day_store();
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    let july = WorkDayStore::load(dir.path(), 2026, 7).0;
    let day = july.get(july1).unwrap();
    assert_eq!(
        day.start_offset
            .map(easy_harvest_core::time::UtcOffset::seconds),
        Some(7200)
    );
}

#[test]
fn resume_clears_the_midnight_flag() {
    use easy_harvest_core::state::work_day::{DayEnd, Stamp, WorkDay};
    use easy_harvest_core::time::Time;
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let july1 = Date::new(2026, 7, 1).unwrap();
    app.clock = zurich_clock(july1, 9, 0);
    let offset = Some(app.clock.zone().offset_at(app.clock.read().0));
    let mut stored = WorkDayStore::load(dir.path(), 2026, 7).0;
    let mut day = WorkDay::new(july1);
    day.set_start(Some(Stamp::new(Time::new(0, 0, 0).unwrap(), offset)));
    day.set_end(Some(Stamp::new(DayEnd::Midnight, offset)));
    stored.set(day);
    stored.save(dir.path()).unwrap();
    app.current_date = Date::new(2026, 5, 10).unwrap();
    app.maybe_reload_work_day_store();

    drop(app.update(Message::WorkDay(WorkDayMsg::Resume)));
    let july = WorkDayStore::load(dir.path(), 2026, 7).0;
    let day = july.get(july1).unwrap();
    assert_eq!(day.end_time, None);
    assert_eq!(day.end_offset, None);
    assert!(!day.ends_at_midnight);
}

/// Today's month file cannot be read: a transition writes nothing, says why,
/// and keeps the banner that was already showing.
#[test]
fn transition_refuses_to_write_an_unreadable_month() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.current_date = Date::new(2024, 12, 10).unwrap();
    app.maybe_reload_work_day_store();
    let work_days = dir.path().join("work_days");
    std::fs::create_dir_all(work_days.join("2025-01.json")).unwrap();
    app.error_banner = Some("earlier notice".into());

    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));

    let banner = app.error_banner.clone().unwrap();
    assert!(banner.contains("earlier notice"), "{banner}");
    assert!(
        banner.contains("Failed to save work day: not saving 2025-01"),
        "{banner}"
    );
    let names: Vec<_> = std::fs::read_dir(&work_days)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["2025-01.json"]);
    assert!(work_days.join("2025-01.json").is_dir());
}

/// The view shows today's month: the transition changes the shown store and
/// saves its file.
#[test]
fn transition_on_the_shown_month_updates_the_store_and_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let today = app.now.date();
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    let noon = easy_harvest_core::time::Time::new(12, 0, 0).unwrap();
    assert_eq!(
        app.work_day_store.get(today).unwrap().start_time,
        Some(noon)
    );
    let file = WorkDayStore::load(dir.path(), 2025, 1).0;
    assert_eq!(file.get(today).unwrap().start_time, Some(noon));
}

/// While the view shows another month, every transition (breaks included)
/// lands in today's month file and the tray follows it.
#[test]
#[cfg(not(target_os = "macos"))]
fn tray_phase_follows_transitions_while_the_view_shows_another_month() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let today = app.now.date();
    app.current_date = Date::new(2024, 12, 10).unwrap();
    app.maybe_reload_work_day_store();
    let phase = |app: &EasyHarvest| *app.tray_phase.lock().unwrap();

    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));
    assert_eq!(phase(&app), WorkPhase::Working);
    app.clock = clock_at(1_736_942_400 + 600);
    drop(app.update(Message::WorkDay(WorkDayMsg::StartBreak)));
    assert_eq!(phase(&app), WorkPhase::OnBreak);
    app.clock = clock_at(1_736_942_400 + 1200);
    drop(app.update(Message::WorkDay(WorkDayMsg::EndBreak)));
    assert_eq!(phase(&app), WorkPhase::Working);

    let file = WorkDayStore::load(dir.path(), 2025, 1).0;
    let breaks = &file.get(today).unwrap().breaks;
    assert_eq!(breaks.len(), 1);
    assert_eq!(breaks[0].start.hh_mm(), "12:10");
    assert_eq!(
        breaks[0]
            .end
            .map(easy_harvest_core::time::Time::hh_mm)
            .as_deref(),
        Some("12:20")
    );
    assert!(app.work_day_store.get(today).is_none());
}

// ── What the app asks of Harvest and shows from it ─────────────────────────

/// The balance the statistics page shows for `year` when Harvest holds `entries`.
async fn shown_balance(app: &mut EasyHarvest, entries: &[String]) -> YearBalance {
    use super::harvest_stub::{client, entry_list, run, stub};
    let entries = entries.to_vec();
    let (url, _) = stub(move |_, _| entry_list(&entries));
    app.client = Some(client(&url));
    app.harvest_user_id = Some(1);
    run(app, Message::Stats(StatsMsg::Refresh)).await;
    app.year_balance.clone().unwrap()
}

#[tokio::test]
async fn the_balance_holds_the_carryover_and_todays_entries() {
    use super::harvest_stub::entry_json;
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // Monday 13 January to today, Wednesday the 15th.
    app.settings.first_work_day = Date::new(2025, 1, 13);
    app.settings.carryover.insert(
        2025,
        YearCarryover {
            overtime_hours: 12.0,
            ..YearCarryover::default()
        },
    );
    let entries = [
        entry_json(1, "2025-01-13", 8.2, 1, false),
        entry_json(2, "2025-01-14", 8.2, 1, false),
        entry_json(3, "2025-01-15", 9.2, 1, false),
        entry_json(4, "2025-01-16", 5.0, 1, false),
    ];
    let balance = shown_balance(&mut app, &entries).await;
    assert!((balance.total_balance - 13.0).abs() < 1e-9, "{balance:?}");
}

#[tokio::test]
async fn viewing_a_member_loads_their_entries_with_their_pensum() {
    use super::harvest_stub::{connected, entry_json, entry_list, run, stub};
    let dir = tempfile::tempdir().unwrap();
    // Four hours on Monday, half a full-time day.
    let (url, log) = stub(|_, _| entry_list(&[entry_json(1, "2025-01-13", 4.0, 1, false)]));
    let mut app = connected(dir.path(), &url);
    app.settings.total_weekly_hours = 40.0;
    // Monday 13 January, 12:00 UTC.
    let monday = Timestamp::from_unix_seconds(1_736_769_600).unwrap();
    app.clock = super::Clock::Fixed(monday);
    let mut member = team_member(9, "Sam");
    member.work_percentage = 0.5;
    member.first_work_day = Date::new(2025, 1, 13);
    app.team_settings.members.push(member);
    app.impersonating = Some(9);
    run(&mut app, Message::Nav(NavMsg::DateToday)).await;
    run(&mut app, Message::Stats(StatsMsg::Refresh)).await;

    let requests: Vec<String> = log.all().into_iter().map(|r| r.path).collect();
    let entries = requests.iter().filter(|p| p.starts_with("/time_entries"));
    assert!(entries.clone().count() >= 2, "{requests:?}");
    for path in entries {
        let query = path.split(['?', '&']).any(|part| part == "user_id=9");
        assert!(query, "{path}");
    }
    assert_eq!(app.year_balance.unwrap().total_balance, 0.0);
}

#[tokio::test]
async fn years_outside_the_employment_have_no_deficit_and_store_none() {
    use super::harvest_stub::entry_json;
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.first_work_day = Date::new(2025, 1, 13);
    for year in [2024, 2026] {
        app.overtime_year = year;
        let vacation = entry_json(1, &format!("{year}-07-01"), 8.2, 1, false);
        let balance = shown_balance(&mut app, &[vacation]).await;
        assert_eq!(balance.total_balance, 0.0, "{year}");
        let shown = app.month_summaries.as_ref().unwrap();
        assert!(
            shown.iter().all(|m| m.balance_hours.abs() < 1e-9),
            "{year}: {shown:?}"
        );
    }
    assert!(app.settings.carryover.is_empty());
}

#[tokio::test]
async fn a_past_year_counts_from_the_first_work_day_and_is_not_stored() {
    use super::harvest_stub::entry_json;
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.overtime_year = 2024;
    app.settings.first_work_day = Date::new(2024, 12, 31);
    let entries = [entry_json(1, "2024-12-31", 8.2, 1, false)];
    let balance = shown_balance(&mut app, &entries).await;
    let is_right = (balance.total_balance - 4.1).abs() < 1e-9;
    assert!(is_right, "31 December is a half holiday: {balance:?}");
    assert!(app.settings.carryover.is_empty());
}

#[test]
fn the_day_view_expects_half_a_day_on_a_half_holiday() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    for (day, want) in [
        ((2025, 1, 15), 8.2),
        ((2025, 12, 24), 4.1),
        ((2025, 12, 25), 0.0),
        ((2025, 1, 18), 0.0),
    ] {
        app.current_date = Date::new(day.0, day.1, day.2).unwrap();
        app.recompute_expected_hours();
        assert_eq!(app.cached_expected_hours, want, "{day:?}");
    }
}

fn update_assets(sha256: &str) -> UpdateAssets {
    UpdateAssets {
        binary_url: "https://example.com/bin".into(),
        expected_sha256: sha256.into(),
        size: None,
    }
}

/// The checksum is what stands between a download and the running program.
#[test]
fn a_download_with_another_checksum_is_not_installed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.update_state = UpdateState::Downloading {
        tag: "v9.0.0".into(),
        assets: update_assets(&"0".repeat(64)),
    };
    let task = app.update(Message::UpdateDownloaded(Ok(b"not the release".to_vec())));
    assert_eq!(task.units(), 0, "nothing is installed");
    let UpdateState::Failed { reason, .. } = &app.update_state else {
        panic!("{:?}", app.update_state);
    };
    assert!(reason.contains("failed verification"), "{reason}");
}

#[test]
fn a_new_version_that_did_not_start_asks_for_a_restart() {
    use super::InstallError;
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.update_state = UpdateState::Installing {
        tag: "v9.0.0".into(),
        assets: update_assets("aa"),
    };
    let failed = Err(InstallError::RelaunchFailed("no such file".into()));
    drop(app.update(Message::UpdateInstalled(failed)));
    assert!(matches!(
        &app.update_state,
        UpdateState::InstalledNeedsManualRestart(reason) if reason == "no such file"
    ));
    // A release check that ends now does not hide the notice.
    drop(app.update(Message::UpdateCheckResult(
        Channel::Stable,
        UpdateCheck::NoNewer,
    )));
    assert!(matches!(
        app.update_state,
        UpdateState::InstalledNeedsManualRestart(_)
    ));
}

#[test]
fn a_check_result_during_a_download_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let assets = || update_assets("aa");
    for state in [
        UpdateState::Downloading {
            tag: "v9.0.0".into(),
            assets: assets(),
        },
        UpdateState::Installing {
            tag: "v9.0.0".into(),
            assets: assets(),
        },
    ] {
        let before = format!("{state:?}");
        app.update_state = state;
        let newer = newer("v9.0.0");
        drop(app.update(Message::UpdateCheckResult(Channel::Stable, newer)));
        assert_eq!(format!("{:?}", app.update_state), before);
    }
}

#[test]
fn an_adjustment_that_is_not_a_number_is_refused() {
    let form = |hours: &str| OvertimeAdjustmentForm {
        date_input: "15.01.2025".into(),
        hours_input: hours.into(),
        reason_input: "x".into(),
        error: None,
    };
    for hours in ["nan", "inf", "-inf"] {
        form(hours).validate(2025).unwrap_err();
    }
    assert_eq!(form("1,5").validate(2025).unwrap().hours, 1.5);
}

/// The app with a client that reaches nothing, on the profile step.
fn on_the_profile_step(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.client = HarvestClient::for_stub(&ApiToken::new("t"), "1", "http://127.0.0.1:9").ok();
    app.page = Page::Settings;
    app.wizard_step = 2;
    // As on a first run: nothing was read and nothing entered yet.
    app.pensum.set_settings_known(false);
    drop(app.update(Message::CurrentUserLoaded(Ok(CurrentUserInfo {
        id: 1,
        is_admin: false,
        name: "Ann".into(),
    }))));
    app.fill_profile_form();
    app
}

#[test]
fn leaving_the_wizard_loads_the_day_page() {
    for msg in [SettingsMsg::WizardProfileContinue, SettingsMsg::WizardBack] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_the_profile_step(dir.path());
        assert_eq!(app.entries_gen, 0);
        let assignments = app.assignments_gen;
        drop(app.update(Message::Settings(msg)));
        assert_eq!(app.page, Page::Day);
        assert_eq!((app.entries_gen, app.assignments_gen), (1, assignments + 1));
    }
}

#[test]
fn the_wizard_keeps_the_full_time_week() {
    for pensum in ["75", "85", "33,3"] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_the_profile_step(dir.path());
        for msg in [
            SettingsMsg::WizardPensumChanged(pensum.into()),
            SettingsMsg::WizardProfileContinue,
        ] {
            drop(app.update(Message::Settings(msg)));
        }
        assert_eq!(app.settings.total_weekly_hours, 41.0, "{pensum} %");
        assert_eq!(app.settings_form.weekly_hours_input, "41");
    }
}

#[test]
fn saving_the_profile_unchanged_keeps_the_exact_values() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.total_weekly_hours = 41.0 / 0.9;
    app.settings.work_percentage = 1.0 / 3.0;
    app.fill_profile_form();
    drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    assert!(app.settings_form.saved.profile);
    assert_eq!(app.settings.total_weekly_hours, 41.0 / 0.9);
    assert_eq!(app.settings.work_percentage, 1.0 / 3.0);
}

#[test]
fn a_two_digit_year_is_refused_everywhere() {
    let text = "Write the year with four digits, for example 01.05.2025.";
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_the_profile_step(dir.path());
    app.settings_form.first_work_day_input = "1.5.25".into();
    for msg in [SettingsMsg::WizardProfileContinue, SettingsMsg::SaveProfile] {
        app.settings_form.profile_error = None;
        drop(app.update(Message::Settings(msg)));
        assert_eq!(app.settings_form.profile_error.as_deref(), Some(text));
        assert_eq!(app.settings.first_work_day, None);
    }
    app.team
        .first_work_day_inputs
        .insert(9, "1.5.25".to_owned());
    drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(9))));
    assert_eq!(app.error_banner.as_deref(), Some(text));
}

#[test]
fn a_template_keeps_the_picked_project_when_the_list_is_sorted_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let option = |project_id: i64| ProjectOption {
        project_id,
        task_id: 1,
        client_name: "C".into(),
        project_name: format!("P{project_id}"),
        task_name: "T".into(),
        is_pinned: false,
        use_count: 0,
        search_text: String::new(),
        search_text_lower: String::new(),
    };
    app.cached_project_options = vec![option(10), option(20)];
    for msg in [
        SettingsMsg::TemplateAddOpen,
        SettingsMsg::TemplateAddLabelChanged("Standup".into()),
        SettingsMsg::TemplateAddProjectSelected(0),
    ] {
        drop(app.update(Message::Settings(msg)));
    }
    app.cached_project_options.reverse();
    drop(app.update(Message::Settings(SettingsMsg::TemplateAddSave)));
    assert_eq!(app.templates.entries[0].project_id, 10);
}
