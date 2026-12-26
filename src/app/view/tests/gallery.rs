//! The pages behind the tabs for `scripts/gallery.sh`.

use super::focus::{budgets, entry_form};
use super::member_card::with_wheatley;
use super::not_loaded::{self, opened};
use super::projects::{budget, manual_budget, projects_page};
use super::team::team_page;
use super::*;
use crate::app::gallery::{folder, save, save_after};
use crate::app::harvest_stub::{answer_to, assignment, client, entry_msg, overtime_answer};
use crate::app::running_timer::RunningSince;
use crate::app::team::DirectoryUser;
use crate::app::{
    AccountRequest, AdjustmentMsg, BillableMsg, EntryMsg, ListEntry, PensumMsg, ProjectTrackingMsg,
    SchemaMsg, SettingsMsg, TypedNumber, UpdateAssets, VacationMsg, WorkDayMsg,
};
use easy_harvest_core::budget_split::{PersonSplit, Segment};
use easy_harvest_core::models::ApprovalStatus;
use easy_harvest_core::state::project_tracking_layout::CardKey;
use easy_harvest_core::state::templates::EntryTemplate;
use easy_harvest_core::time::{Date, Time};
use easy_harvest_harvest::accounts::HarvestAccount;

const STUCK: &str = "The lift is stuck.";

fn two_entries() -> Vec<easy_harvest_core::models::TimeEntry> {
    let mut entries = vec![
        entry(1, "2025-01-15", 1.5, 1, false),
        entry(2, "2025-01-15", 2.25, 1, false),
    ];
    entries[1].notes = Some("The cake is a lie. ".repeat(8));
    entries
}

fn template() -> EntryTemplate {
    EntryTemplate {
        label: "Turret QA".into(),
        project_id: 10,
        task_id: 1,
        hours: "1:30".into(),
        notes: "Are you still there?".into(),
    }
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_day() {
    let dir = folder("day");
    let mut app = opened(dir.path(), &Page::Day);
    save(&app, "day-loading").await;
    let failed = not_loaded::day(&app, Err(STUCK.into()));
    save_after(&mut app, "day-not-loaded", [failed]).await;
    let none = entry_msg(EntryMsg::Loaded(Ok(Vec::new())));
    save_after(&mut app, "day-empty", [none]).await;
    let two = entry_msg(EntryMsg::Loaded(Ok(two_entries())));
    save_after(&mut app, "day", [two]).await;

    let day = |msg| Message::WorkDay(msg);
    save_after(&mut app, "day-working", [day(WorkDayMsg::Start)]).await;
    save_after(&mut app, "day-break", [day(WorkDayMsg::StartBreak)]).await;
    let times = [WorkDayMsg::EndBreak, WorkDayMsg::End, WorkDayMsg::EditStart];
    save_after(&mut app, "day-times", times.map(day)).await;
    let wrong = [
        WorkDayMsg::StartInputChanged("noon".into()),
        WorkDayMsg::EditSave,
    ];
    save_after(&mut app, "day-times-wrong", wrong.map(day)).await;
    drop(app.update(day(WorkDayMsg::EditCancel)));

    let nav = |msg| Message::Nav(msg);
    save_after(&mut app, "day-picker", [nav(NavMsg::DatePickerToggle)]).await;
    drop(app.update(nav(NavMsg::DatePickerToggle)));
    save(&without_pensum(app), "day-no-pensum").await;
}

/// The file with the facts is still on its way: there is only the number of the folder.
fn without_pensum(mut app: EasyHarvest) -> EasyHarvest {
    let dir = app.settings.data_dir.clone();
    assert!(!dir.join("employment.json").exists());
    std::fs::write(dir.join("schema.json"), r#"{"version":1}"#).unwrap();
    app.notices.clear();
    drop(app.update(Message::Pensum(PensumMsg::TryAgain)));
    assert!(!app.has_usable_facts());
    app
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_entry_form() {
    let dir = folder("entry-form");
    let mut app = opened(dir.path(), &Page::Day);
    app.templates.entries = vec![template(), template()];
    let mut entries = two_entries();
    entries[0].is_running = true;
    let loaded = not_loaded::day(&app, Ok(entries));
    save_after(&mut app, "entry-running", [loaded]).await;
    let delete = PensumMsg::DeleteAsk(Person::Own, ListEntry::DayEntry(1));
    save_after(&mut app, "entry-delete", [Message::Pensum(delete)]).await;
    let show = [
        Message::Pensum(PensumMsg::DeleteCancel),
        entry_msg(EntryMsg::ShowForm),
    ];
    save_after(&mut app, "entry-form", show).await;
    let search = [EntryMsg::ProjectQueryChanged("Al".into())];
    save_after(&mut app, "entry-form-search", search.map(entry_msg)).await;
    let wrong = [
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged("cake".into()),
        EntryMsg::Submit,
    ];
    save_after(&mut app, "entry-form-wrong", wrong.map(entry_msg)).await;
    let edit = [EntryMsg::CancelForm, EntryMsg::Edit(2)];
    save_after(&mut app, "entry-edit", edit.map(entry_msg)).await;
    save(&with_budget(dir.path()), "entry-form-budget").await;
}

/// An entry that is more than the project has left, on a day with work time that is not booked.
fn with_budget(dir: &std::path::Path) -> EasyHarvest {
    let mut app = entry_form(dir, true);
    budgets(&mut app, true);
    let too_many = entry_msg(EntryMsg::HoursChanged("40".into()));
    drop(app.update(too_many));
    app.templates.entries = vec![template(); 10];
    let mut day = app.work_day_store.get_or_default(app.current_date);
    day.start_time = Time::new(0, 0, 0);
    day.end_time = Time::new(4, 0, 0);
    app.work_day_store.set(day);
    app
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_locked_entries() {
    let dir = folder("locked-entries");
    let mut app = opened(dir.path(), &Page::Day);
    app.assignments = vec![assignment(10, "Alpha", 1), assignment(20, "Alps", 2)];
    app.recompute_project_options();
    let mut entries: Vec<_> = (1..=4)
        .map(|id| entry(id, "2025-01-15", 1.0, 1, false))
        .collect();
    entries[0].is_billed = true;
    entries[1].approval_status = Some(ApprovalStatus::Submitted);
    entries[2].approval_status = Some(ApprovalStatus::Approved);
    for entry in &mut entries {
        entry.is_locked = true;
    }
    let loaded = not_loaded::day(&app, Ok(entries));
    drop(app.update(loaded));
    app.running_since = Some(RunningSince {
        date: Date::new(2025, 1, 2).unwrap(),
        project: "Alpha".into(),
        task: "T1".into(),
    });
    let task = (1, "T1".into(), "Aperture Science".into());
    app.settings_form.cached_task_list = vec![task];
    save(&app, "day-locked").await;
    let search = [
        EntryMsg::ShowForm,
        EntryMsg::ProjectQueryChanged("Al".into()),
    ];
    save_after(&mut app, "entry-form-list", search.map(entry_msg)).await;
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_notices() {
    let dir = folder("notices");
    let mut app = connected(dir.path(), NOBODY);
    app.token_notice = Some("The store is locked.".into());
    app.old_token_notice = Some("Create a new token.".into());
    app.notices
        .add(Topic::EntrySave(1), "The entry was not saved.");
    app.clock = Clock::FixedIn(app.now_stamp, Zone::unknown());
    app.refresh_now();
    let tag = || "v9.0.0".to_owned();
    for (name, state) in [
        (
            "available",
            UpdateState::Available {
                tag: tag(),
                assets: None,
            },
        ),
        ("by-hand", UpdateState::AvailableByHand { tag: tag() }),
        (
            "restart",
            UpdateState::InstalledNeedsManualRestart {
                tag: tag(),
                reason: STUCK.into(),
            },
        ),
    ] {
        app.update_state = state;
        save(&app, &format!("notices-{name}")).await;
    }
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_vacation() {
    let dir = folder("vacation");
    let mut app = opened(dir.path(), &Page::Vacation);
    save(&app, "vacation-loading").await;
    let failed = not_loaded::vacation(&app, Err(STUCK.into()));
    save_after(&mut app, "vacation-not-loaded", [failed]).await;

    let days = ["2025-01-02", "2025-01-03", "2025-06-02", "2025-06-03"];
    let mut app = with_entries(dir.path(), &days);
    app.page = Page::Vacation;
    save(&app, "vacation").await;
    let form = [VacationMsg::ShowForm, VacationMsg::DayTypeHalf];
    save_after(&mut app, "vacation-form", form.map(Message::Vacation)).await;
    let wrong = [
        VacationMsg::FromChanged("soon".into()),
        VacationMsg::FormSubmit,
    ];
    save_after(
        &mut app,
        "vacation-form-wrong",
        wrong.map(Message::Vacation),
    )
    .await;
    save(&super::rows::vacation(dir.path()), "vacation-both-forms").await;
    drop(app.update(Message::Vacation(VacationMsg::HideForm)));
    save(&without_pensum(app), "vacation-no-pensum").await;
}

/// Two rows for the list of the year in which `who` is changed.
fn add_adjustments(app: &mut EasyHarvest, who: Person) {
    let year = app.adjusted_year(who);
    let store = match who {
        Person::Own => &mut *app.overtime_adjustments,
        Person::Member(_) => &mut app.team_settings.members[0].overtime_adjustments,
    };
    let date = |day| Date::new(year, 1, day).unwrap();
    store.add(date(6), 4.5, "Turret calibration overnight".into());
    store.add(date(20), -2.0, "Left early for cake".into());
    // Without their file the own ones do not count at the next look.
    if who == Person::Own {
        app.overtime_adjustments
            .save(&app.settings.data_dir)
            .unwrap();
    }
}

fn booked_overtime(app: &EasyHarvest) -> Message {
    let nine_hours = |day| entry(day, &format!("2025-01-{day:02}"), 9.0, 1, false);
    let booked: Vec<_> = (6..=15).map(nine_hours).collect();
    let loaded = overtime_answer(app, &booked);
    answer_to(app, AccountRequest::Overtime, loaded)
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_overtime() {
    let dir = folder("overtime");
    let mut app = opened(dir.path(), &Page::Stats);
    add_adjustments(&mut app, Person::Own);
    save(&app, "overtime-loading").await;
    let loaded = booked_overtime(&app);
    save_after(&mut app, "overtime", [loaded]).await;
    let own = |msg| Message::Adjustment(Person::Own, msg);
    save_after(&mut app, "overtime-form", [own(AdjustmentMsg::Open)]).await;
    let wrong = [
        AdjustmentMsg::HoursChanged("cake".into()),
        AdjustmentMsg::Save,
    ];
    save_after(&mut app, "overtime-form-wrong", wrong.map(own)).await;

    let mut app = with_wheatley(dir.path());
    add_adjustments(&mut app, Person::Member(9));
    drop(app.update(Message::Team(TeamMsg::ImpersonationStart(9))));
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));
    let loaded = booked_overtime(&app);
    save_after(&mut app, "overtime-member", [loaded]).await;
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_billable() {
    let dir = folder("billable");
    let mut app = opened(dir.path(), &Page::Billable);
    save(&app, "billable-loading").await;
    let loaded = not_loaded::billable(&app, Ok(two_entries()));
    save_after(&mut app, "billable", [loaded]).await;
    let month = [BillableMsg::MonthSelected(1)];
    save_after(&mut app, "billable-month", month.map(Message::Billable)).await;
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_projects() {
    let dir = folder("projects");
    let managed = vec![
        budget(17, 10.0, false),
        budget(18, 45.0, false),
        budget(19, 0.0, true),
    ];
    let mut app = projects_page(dir.path(), managed);
    manual_budget(&mut app);
    save(&app, "projects-loading").await;
    let people = [("Chell", 6.0), ("GLaDOS", 4.0)];
    let segments = (11..).zip(people).map(|(id, (name, hours))| Segment {
        user_id: Some(id),
        label: name.into(),
        hours,
    });
    let split = PersonSplit {
        segments: segments.collect(),
        approximate: true,
    };
    let answers = [
        ProjectTrackingMsg::SplitLoaded(17, Ok(split)),
        ProjectTrackingMsg::SplitLoaded(18, Err(STUCK.into())),
    ];
    let send = Message::ProjectTracking;
    save_after(&mut app, "projects", answers.map(send)).await;
    let hide = [
        ProjectTrackingMsg::HideCard(CardKey::Harvest(18)),
        ProjectTrackingMsg::ToggleShowHidden,
    ];
    save_after(&mut app, "projects-hidden", hide.map(send)).await;
    let form = [
        ProjectTrackingMsg::ShowForm,
        ProjectTrackingMsg::ProjectQueryChanged("Al".into()),
    ];
    save_after(&mut app, "projects-form", form.map(send)).await;
    let wrong = [
        ProjectTrackingMsg::ProjectSelected(10),
        ProjectTrackingMsg::FormSubmit,
    ];
    save_after(&mut app, "projects-form-wrong", wrong.map(send)).await;
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_team() {
    let dir = folder("team");
    save(&team_page(dir.path(), &[]), "team-empty").await;
    let team = [("Chell", 16.8), ("Wheatley", -46.0), ("GLaDOS", 1184.0)];
    let mut app = team_page(dir.path(), &team);
    save(&app, "team").await;
    // Without a connection nothing of the member would be loading.
    app.client = Some(client(NOBODY));
    let start = [TeamMsg::ImpersonationStart(11)];
    save_after(&mut app, "team-impersonated", start.map(Message::Team)).await;
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_settings() {
    let dir = folder("settings");
    let mut app = settings_page(dir.path());
    save(&app, "settings").await;
    let send = Message::Settings;
    let wrong = [
        SettingsMsg::TemplateAddOpen,
        SettingsMsg::TemplateAddSave,
        SettingsMsg::CarryoverYearChanged("cake".into()),
        SettingsMsg::CarryoverSave,
        SettingsMsg::WeeklyHoursChanged("cake".into()),
        SettingsMsg::SaveProfile,
    ];
    save_after(&mut app, "settings-wrong", wrong.map(send)).await;
    app.client = None;
    app.update_state = UpdateState::SwitchedOff;
    save(&app, "settings-disconnected").await;

    let mut app = with_wheatley(dir.path());
    app.templates.entries = vec![template(), template()];
    add_adjustments(&mut app, Person::Member(9));
    save(&app, "settings-team").await;
    let member = [
        Message::Adjustment(Person::Member(9), AdjustmentMsg::Open),
        Message::Pensum(PensumMsg::AddOpen(Person::Member(9))),
    ];
    save_after(&mut app, "settings-team-forms", member).await;
    let extra = ExtraVacationMsg::Open(Person::Member(9));
    let extra = [Message::ExtraVacation(extra)];
    save_after(&mut app, "settings-team-extra", extra).await;

    let mut app = super::rows::settings(dir.path());
    let user = |id, name: &str| DirectoryUser {
        id,
        name: name.into(),
        email: format!("{}@aperture.example", name.to_lowercase()),
    };
    app.team.directory = Some(vec![user(11, "Chell"), user(12, "GLaDOS")]);
    app.team.directory_query = "e".into();
    app.settings.holiday_task_ids = vec![1];
    app.settings_form.holiday_task_query = "a".into();
    app.connect.needs_account_id = true;
    let account = |id, name: &str| HarvestAccount {
        id,
        name: name.into(),
    };
    app.connect.choices = vec![account(1, "Aperture Science"), account(2, "Black Mesa")];
    save(&app, "settings-lists").await;
    app.settings.team_lead_mode = false;
    app.settings.holiday_task_ids.clear();
    save(&app, "settings-hint").await;
}

/// The page of a data folder that the app must not use.
#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_schema() {
    for (name, number) in [("too-old", r#"{"version":2}"#), ("damaged", "cake")] {
        let dir = folder(name);
        let mut app = opened(dir.path(), &Page::Day);
        std::fs::write(dir.path().join("schema.json"), number).unwrap();
        drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Day))));
        app.update_state = UpdateState::Available {
            tag: "v9.0.0".into(),
            assets: Some(UpdateAssets {
                binary_url: NOBODY.into(),
                expected_sha256: "aa".into(),
                size: None,
            }),
        };
        save(&app, &format!("schema-{name}")).await;
        if name == "damaged" {
            let ask = Message::Schema(SchemaMsg::AskToUse);
            save_after(&mut app, "schema-damaged-question", [ask]).await;
        }
    }
    let dir = folder("typed");
    let mut app = opened(dir.path(), &Page::Settings);
    app.setup.number = TypedNumber::Damaged;
    save(&app, "schema-typed").await;
    app.setup.number = TypedNumber::Asked;
    save(&app, "schema-typed-question").await;
    // A change in Harvest that has failed meanwhile, and a form behind the page.
    let mut app = opened(dir.path(), &Page::Vacation);
    drop(app.update(Message::Vacation(VacationMsg::ShowForm)));
    std::fs::write(dir.path().join("schema.json"), r#"{"version":2}"#).unwrap();
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Day))));
    app.notices.add(
        Topic::VacationBooking(1),
        "Your vacation was not booked: Harvest did not answer.",
    );
    save(&app, "schema-failed-change").await;
}
