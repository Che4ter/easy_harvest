//! Another computer changed what an open question is about.

use super::*;
use crate::app::harvest_stub::messages;
use crate::app::project_tracking::EntriesKnown;
use easy_harvest_core::state::pensum_history::TypedVacation;
use easy_harvest_core::state::templates::Templates;

/// Another computer changed the entry the open question is about: it is not the one that was asked
/// about any more.
#[tokio::test]
async fn an_entry_that_another_computer_changed_is_not_deleted() {
    const THEIRS: &str = "9.25";
    let set = |value: &mut serde_json::Value| *value = 9.25.into();
    let mut deleted = Vec::new();
    let mut left_behind = Vec::new();
    let mut loaded_again = Vec::new();
    for list in lists() {
        let dir = old_folder();
        let dir = dir.path();
        let mut app = opened(dir, &list);
        app.project_tracking.budgets.save(dir).unwrap();
        // As after a load that found no hours, so that the budgets have their rows.
        app.project_tracking.entries_known = EntriesKnown::Year(2025);
        ask(&mut app, &list, 0);
        let file = match list.name {
            "extra vacation days" => {
                let mut other = started(dir);
                other
                    .change_history(|history| {
                        let person = entry_mut(history, Person::Own).unwrap();
                        person.extra_vacation.years.get_mut(&2025).unwrap()[0].days = 9.25;
                    })
                    .unwrap();
                "pensum_history.json"
            }
            "own adjustments" => {
                edit(dir, "overtime_adjustments.json", |all| {
                    set(&mut all["years"]["2025"][0]["hours"]);
                });
                "overtime_adjustments.json"
            }
            "adjustments of a member" => {
                edit(dir, "team_settings.json", |team| {
                    let all = &mut team["members"][0]["overtime_adjustments"];
                    set(&mut all["years"]["2025"][0]["hours"]);
                });
                "team_settings.json"
            }
            "own carryovers" => {
                edit(dir, "settings.json", |settings| {
                    set(&mut settings["carryover"]["2025"]["overtime_hours"]);
                });
                "settings.json"
            }
            "carryovers of a member" => {
                edit(dir, "team_settings.json", |team| {
                    set(&mut team["members"][0]["carryover"]["2025"]["overtime_hours"]);
                });
                "team_settings.json"
            }
            "manual budgets" => {
                edit(dir, "project_budgets.json", |all| {
                    set(&mut all["years"]["2025"][0]["budget_hours"]);
                });
                "project_budgets.json"
            }
            // Harvest's own numbers, and a template goes by what it says.
            _ => continue,
        };
        // Twice, as a double click sends it.
        let answered = messages(app.update((list.delete)(0))).await;
        loaded_again.extend(answered.iter().filter_map(|message| match message {
            Message::Stats(StatsMsg::Refresh) => Some((list.name, "Overtime")),
            Message::Team(TeamMsg::Refresh) => Some((list.name, "Team")),
            _ => None,
        }));
        send(&mut app, (list.delete)(0));
        let text = String::from_utf8(read(dir, file)).unwrap();
        // Reading the other files can add a year nothing was carried into.
        let is_there = (list.left)(&app) >= 2 && text.contains(THEIRS);
        if !is_there || app.pensum.question.is_some() {
            deleted.push(list.name);
        }
        // What is there now is in memory, and asked about again it is deleted.
        let entry = (list.entry)(0);
        let held = app.as_listed(list.who, entry);
        if list.name == "manual budgets" {
            let shown = app.project_tracking.summaries.iter();
            let hours = shown.map(|summary| summary.budget.budget_hours.to_string());
            assert_eq!(hours.collect::<Vec<_>>(), [THEIRS, "50"]);
        }
        ask(&mut app, &list, 0);
        send(&mut app, (list.delete)(0));
        if !held.is_some_and(|held| held.contains(THEIRS))
            || app.as_listed(list.who, entry).is_some()
        {
            left_behind.push(list.name);
        }
    }
    assert_eq!(deleted, Vec::<&str>::new());
    assert_eq!(left_behind, Vec::<&str>::new());
    // The adjustments are in no file whose changes load the figures again.
    let figures = [
        ("own adjustments", "Overtime"),
        ("adjustments of a member", "Team"),
    ];
    assert_eq!(loaded_again, figures);
}

#[test]
fn a_pensum_change_that_another_computer_changed_is_not_deleted() {
    let dir = old_folder();
    let dir = dir.path();
    let mut app = started(dir);
    let date = d(2025, 3, 1);
    let set = |app: &mut EasyHarvest, share| {
        app.change_history(|history| {
            let person = entry_mut(history, Person::Own).unwrap();
            let change = PensumChange {
                percentage: pct(share),
            };
            person.pensum.changes.insert(date, change);
        })
        .unwrap();
    };
    set(&mut app, 60.0);
    let asked = PensumMsg::DeleteAsk(Person::Own, ListEntry::PensumChange(date));
    send(&mut app, Message::Pensum(asked));
    let mut other = started(dir);
    set(&mut other, 40.0);
    send(
        &mut app,
        Message::Pensum(PensumMsg::Delete(Person::Own, date)),
    );
    let changes = |app: &EasyHarvest| {
        app.person_pensum(Person::Own)
            .unwrap()
            .pensum
            .changes
            .clone()
    };
    let theirs = PensumChange {
        percentage: pct(40.0),
    };
    assert_eq!(changes(&app).get(&date), Some(&theirs));
    assert_eq!(changes(&started(dir)).get(&date), Some(&theirs));
    assert!(app.pensum.question.is_none());
}

/// A template is asked about by its place, where something else stands once a save has taken in
/// the list of another computer.
#[test]
fn the_question_about_a_template_closes_when_a_new_one_is_saved() {
    let dir = old_folder();
    let dir = dir.path();
    let open = || {
        let mut app = started(dir);
        app.set_templates(Tracked::<Templates>::load(dir).0);
        app
    };
    let add = |app: &mut EasyHarvest, label: &str| {
        send(app, Message::Settings(SettingsMsg::TemplateAddOpen));
        let typed = SettingsMsg::TemplateAddLabelChanged(label.into());
        send(app, Message::Settings(typed));
        app.template_form.project = Some((10, 1));
        send(app, Message::Settings(SettingsMsg::TemplateAddSave));
    };
    let mut app = open();
    add(&mut app, "Aperture");
    add(&mut app, "Black Mesa");
    app.page = Page::Settings;
    let asked = PensumMsg::DeleteAsk(Person::Own, ListEntry::Template(0));
    send(&mut app, Message::Pensum(asked));
    send(
        &mut open(),
        Message::Settings(SettingsMsg::TemplateDelete(0)),
    );
    add(&mut app, "Cake");
    let labels = app.templates.entries.iter().map(|one| one.label.as_str());
    assert_eq!(labels.collect::<Vec<_>>(), ["Black Mesa", "Cake"]);
    assert_eq!(app.pensum.question, None);
}

/// The history file is on its way, so nothing else of the other computer is taken over.
#[test]
fn a_refused_carryover_shows_their_figures_while_the_history_is_missing() {
    let [_, _, _, own, ..] = lists();
    let dir = old_folder();
    let dir = dir.path();
    let mut app = opened(dir, &own);
    std::fs::rename(dir.join("pensum_history.json"), dir.join("elsewhere")).unwrap();
    edit(dir, "settings.json", |settings| {
        settings["carryover"]["2025"]["overtime_hours"] = 9.25.into();
    });
    ask(&mut app, &own, 0);
    send(&mut app, (own.delete)(0));
    let hours = app.settings.carryover.get(&2025).unwrap().overtime_hours;
    assert_eq!(hours.to_string(), "9.25");
    // Asked about what is there now, the answer deletes.
    ask(&mut app, &own, 0);
    send(&mut app, (own.delete)(0));
    assert!(!app.settings.carryover.contains_key(&2025));
}

/// The other computer's typed days are in the history, which can arrive before its settings.
#[test]
fn a_carryover_whose_typed_days_another_computer_changed_is_not_deleted() {
    let [_, _, _, own, ..] = lists();
    let dir = old_folder();
    let dir = dir.path();
    let mut app = opened(dir, &own);
    ask(&mut app, &own, 0);
    started(dir)
        .change_history(|history| {
            let person = entry_mut(history, Person::Own).unwrap();
            let typed = TypedVacation {
                vacation_days: 7.0,
                holiday_hours: 57.4,
                overtime_hours: Some(1.0),
            };
            person.typed_vacation.insert(2025, typed);
        })
        .unwrap();
    send(&mut app, (own.delete)(0));
    assert!(app.settings.carryover.contains_key(&2025));
    let days = |app: &EasyHarvest| {
        let person = app.person_pensum(Person::Own).unwrap();
        person
            .typed_vacation
            .get(&2025)
            .map(|one| one.vacation_days)
    };
    assert_eq!(days(&app), Some(7.0));
    assert_eq!(days(&started(dir)), Some(7.0));
    assert!(app.pensum.question.is_none());
}
