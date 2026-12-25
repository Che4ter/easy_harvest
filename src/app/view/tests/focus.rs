//! Typing goes on while a part of the page comes or goes. iced keeps the focus and the cursor of a
//! field by its place among its neighbours, at every level: a part in front of a field, or in front
//! of anything around it, must not move it.

use super::not_loaded;
use super::projects::budget;
use crate::app::drawn::{Typing, shown};
use crate::app::harvest_stub::{NOBODY, answer_to, connected, entry_msg};
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, EasyHarvest, EntryMsg, Message, NavMsg, Page, RunningSince, SettingsMsg,
    StatsMsg,
};
use easy_harvest_core::state::templates::EntryTemplate;
use easy_harvest_core::stats::MonthSummary;
use easy_harvest_core::time::Date;

/// Types into the field that shows `field`, lets `change(app, true)` bring a part, which says
/// `part` unless that is empty, types, takes it back with `change(app, false)` and types again.
/// What went wrong, if a letter did not arrive.
async fn typing_goes_on(
    case: &str,
    app: &mut EasyHarvest,
    field: &str,
    part: &str,
    change: impl Fn(&mut EasyHarvest, bool),
) -> Option<String> {
    let mut window = Typing::new().await;
    let is_shown = async |app: &EasyHarvest| shown(app).await.iter().any(|t| t.contains(part));
    window.click_into(app, field);
    let mut typed = field.to_owned();
    for (letter, is_there) in [("7", None), ("8", Some(true)), ("9", Some(false))] {
        if let Some(is_there) = is_there {
            change(app, is_there);
            if !part.is_empty() {
                assert_eq!(is_shown(app).await, is_there, "{case}: {part}");
            }
        } else if !part.is_empty() {
            assert!(!is_shown(app).await, "{case}: {part} is there already");
        }
        window.type_letter(app, letter);
        typed.push_str(letter);
        let fields = window.fields(app);
        if !fields.contains(&typed) {
            change(app, false);
            return Some(format!("{case}: no field shows {typed:?}: {fields:?}"));
        }
    }
    None
}

fn all_kept(wrong: impl IntoIterator<Item = Option<String>>) {
    let wrong: Vec<_> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn send(app: &mut EasyHarvest, messages: impl IntoIterator<Item = Message>) {
    for message in messages {
        drop(app.update(message));
    }
}

fn open(app: &mut EasyHarvest, page: Page) {
    send(app, [Message::Nav(NavMsg::PageChanged(page))]);
}

fn template() -> EntryTemplate {
    EntryTemplate {
        label: "Turret QA".into(),
        project_id: 10,
        task_id: 1,
        hours: "1:30".into(),
        notes: String::new(),
    }
}

/// The day page with the form for a new entry, its project chosen if `is_chosen`.
fn entry_form(dir: &std::path::Path, is_chosen: bool) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.recompute_project_options();
    open(&mut app, Page::Day);
    let answer = entry_msg(EntryMsg::Loaded(Ok(Vec::new())));
    let answer = answer_to(&app, AccountRequest::Day, answer);
    send(&mut app, [answer, entry_msg(EntryMsg::ShowForm)]);
    if is_chosen {
        send(&mut app, [entry_msg(EntryMsg::ProjectSelected(0))]);
    }
    let typed = [
        EntryMsg::HoursChanged("4".into()),
        EntryMsg::NotesChanged("note".into()),
    ];
    send(&mut app, typed.map(entry_msg));
    app
}

fn budgets(app: &mut EasyHarvest, is_there: bool) {
    let managed = is_there.then(|| budget(10, 10.25, false));
    app.project_tracking.managed = managed.into_iter().collect();
}

#[tokio::test]
async fn typing_goes_on_when_the_budgets_arrive() {
    let part = "Test Chamber 10 · Aperture Science";
    let mut wrong = Vec::new();
    for (field, name) in [("4", "hours"), ("note", "notes")] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = entry_form(dir.path(), true);
        wrong.push(typing_goes_on(name, &mut app, field, part, budgets).await);
    }
    all_kept(wrong);
}

#[tokio::test]
async fn typing_goes_on_in_the_entry_form() {
    let dir = || tempfile::tempdir().unwrap();
    let templates = |app: &mut EasyHarvest, is_there: bool| {
        app.templates.entries = is_there.then(template).into_iter().collect();
    };
    let suggestions = |app: &mut EasyHarvest, is_there: bool| {
        let form = app.entry_form.as_mut().unwrap();
        form.project_query = if is_there { "Al".into() } else { String::new() };
    };
    let running = |app: &mut EasyHarvest, is_there: bool| {
        app.running_since = is_there.then(|| RunningSince {
            date: Date::new(2025, 1, 2).unwrap(),
            project: "Alpha".into(),
            task: "T1".into(),
        });
    };
    // The vacation tasks are loaded again: until then the form says so where the projects are.
    let tasks = |app: &mut EasyHarvest, is_there: bool| {
        let known = (!is_there).then(|| (1, "T1".into(), "Alpha".into()));
        app.settings_form.cached_task_list = known.into_iter().collect();
    };
    let mut wrong = Vec::new();
    for (field, name) in [("4", "hours"), ("note", "notes")] {
        let dirs = [dir(), dir(), dir(), dir()];
        let mut app = entry_form(dirs[0].path(), false);
        let case = format!("templates, {name}");
        let part = "Quick fill from template";
        wrong.push(typing_goes_on(&case, &mut app, field, part, templates).await);
        let mut app = entry_form(dirs[1].path(), false);
        tasks(&mut app, false);
        let case = format!("suggestions, {name}");
        wrong.push(typing_goes_on(&case, &mut app, field, "C > Alpha — T1", suggestions).await);
        let mut app = entry_form(dirs[2].path(), false);
        tasks(&mut app, false);
        let case = format!("tasks, {name}");
        let part = "your tasks from Harvest";
        wrong.push(typing_goes_on(&case, &mut app, field, part, tasks).await);
        let mut app = entry_form(dirs[3].path(), true);
        let case = format!("running timer, {name}");
        let part = "Harvest timer running since";
        wrong.push(typing_goes_on(&case, &mut app, field, part, running).await);
    }
    all_kept(wrong);
}

/// The settings of a connected app, with a folder of its own to tell its field by.
fn settings(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.recompute_project_options();
    open(&mut app, Page::Settings);
    app.settings_form.weekly_hours_input = "43".into();
    app.settings_form.data_dir_input = "/aperture".into();
    app
}

#[tokio::test]
async fn typing_goes_on_in_the_template_form() {
    let dir = || tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    let templates = |app: &mut EasyHarvest, is_there: bool| {
        app.templates.entries = is_there.then(template).into_iter().collect();
    };
    let suggestions = |app: &mut EasyHarvest, is_there: bool| {
        let query = if is_there { "Al" } else { "" };
        app.template_form.project_query = query.into();
    };
    for (field, name) in [("2:15", "hours"), ("pipes", "notes")] {
        type Change<'a> = &'a dyn Fn(&mut EasyHarvest, bool);
        let parts: [(&str, &str, Change); 2] = [
            ("templates arrive", "Turret QA", &templates),
            ("suggestions", "C > Alpha — T1", &suggestions),
        ];
        for (what, part, change) in parts {
            let dir = dir();
            let mut app = settings(dir.path());
            send(&mut app, [Message::Settings(SettingsMsg::TemplateAddOpen)]);
            app.template_form.hours = "2:15".into();
            app.template_form.notes = "pipes".into();
            let case = format!("{what}, {name}");
            wrong.push(typing_goes_on(&case, &mut app, field, part, change).await);
        }
    }
    all_kept(wrong);
}

#[tokio::test]
async fn typing_goes_on_when_the_months_arrive() {
    let months = |app: &mut EasyHarvest, is_there: bool| {
        let month = MonthSummary {
            month: 1,
            total_hours: 90.5,
            expected_hours: 82.0,
            balance_hours: 8.5,
        };
        app.month_summaries = Some(is_there.then_some(month).into_iter().collect());
    };
    let dir = tempfile::tempdir().unwrap();
    let mut app = adjustment_form(dir.path());
    let part = "Monthly Breakdown";
    all_kept([typing_goes_on("months", &mut app, "cake", part, months).await]);
}

/// The overtime page with the form for an adjustment, a reason typed.
fn adjustment_form(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.change_history(|_| {}).unwrap();
    open(&mut app, Page::Stats);
    let answer = not_loaded::overtime(&app);
    send(&mut app, [answer, Message::Stats(StatsMsg::ShowAdjForm)]);
    let typed = Message::Stats(StatsMsg::AdjReasonChanged("cake".into()));
    send(&mut app, [typed]);
    app
}

#[tokio::test]
async fn typing_goes_on_in_the_budget_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.recompute_project_options();
    app.page = Page::ProjectTracking;
    let show = crate::app::ProjectTrackingMsg::ShowForm;
    let query = crate::app::ProjectTrackingMsg::ProjectQueryChanged("zz".into());
    send(&mut app, [show, query].map(Message::ProjectTracking));
    let lead = |app: &mut EasyHarvest, is_there: bool| {
        app.settings.team_lead_mode = is_there;
        let member = is_there.then(|| team_member(9, "Wheatley"));
        app.team_settings.members = member.into_iter().collect();
    };
    let part = "Count hours of";
    all_kept([typing_goes_on("team", &mut app, "zz", part, lead).await]);
}
