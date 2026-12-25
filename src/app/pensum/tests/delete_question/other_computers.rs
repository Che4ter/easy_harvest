//! Another computer changed what an open question is about.

use super::*;

/// Another computer changed the entry the open question is about: it is not the one that was asked
/// about any more.
#[test]
fn an_entry_that_another_computer_changed_is_not_deleted() {
    const THEIRS: &str = "9.25";
    let set = |value: &mut serde_json::Value| *value = 9.25.into();
    let mut deleted = Vec::new();
    for list in lists() {
        let dir = old_folder();
        let dir = dir.path();
        let mut app = opened(dir, &list);
        app.project_tracking.budgets.save(dir).unwrap();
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
        send(&mut app, (list.delete)(0));
        send(&mut app, (list.delete)(0));
        let text = String::from_utf8(read(dir, file)).unwrap();
        // Reading the other files can add a year nothing was carried into.
        let is_there = (list.left)(&app) >= 2 && text.contains(THEIRS);
        if !is_there || app.pensum.question.is_some() {
            deleted.push(list.name);
        }
    }
    assert_eq!(deleted, Vec::<&str>::new());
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
