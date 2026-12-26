//! A file of the data folder that a sync tool has taken away for a moment.

use crate::app::{EasyHarvest, Message, SettingsMsg, Topic};
use easy_harvest_core::state::templates::EntryTemplate;

const TOLD: &str = "its file is missing, it may still be syncing. Try again in a minute. If it is still missing then, it is written anew with what you see here.";

/// A sync tool has taken `file` away: `change` is refused and told, and is there when the file is back.
fn refused_while_away(
    file: &str,
    what: &str,
    is_changed: fn(&EasyHarvest) -> bool,
    change: impl Fn(&mut EasyHarvest) -> bool,
) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    assert!(app.save_settings_or_warn());
    app.reload_stores_from(dir.path());
    assert!(change(&mut app) && is_changed(&app));
    assert!(change(&mut app) && !is_changed(&app));
    let path = dir.path().join(file);
    let away = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(!change(&mut app) && !is_changed(&app));
    assert!(!path.exists());
    assert_eq!(app.notices.text(), Some(format!("{what}: {TOLD}")));

    std::fs::write(&path, away).unwrap();
    assert!(change(&mut app) && is_changed(&app));
    assert_eq!(app.notices.text(), None);
}

#[test]
fn a_store_whose_file_is_away_is_not_written_anew_at_once() {
    refused_while_away(
        "templates.json",
        "Failed to save templates",
        |app| !app.templates.entries.is_empty(),
        |app| {
            app.change_templates(|templates| {
                if templates.entries.pop().is_none() {
                    templates.entries.push(EntryTemplate {
                        label: "Cake".into(),
                        project_id: 1,
                        task_id: 2,
                        hours: String::new(),
                        notes: String::new(),
                    });
                }
            })
        },
    );
}

#[test]
fn settings_whose_file_is_away_are_not_written_anew_at_once() {
    refused_while_away(
        "settings.json",
        "Failed to save settings",
        |app| app.settings.team_lead_mode,
        |app| {
            let before = app.settings.team_lead_mode;
            drop(app.update(Message::Settings(SettingsMsg::TeamLeadModeToggle)));
            app.settings.team_lead_mode != before
        },
    );
}

/// A log out reads the budgets again, for the next account.
#[test]
fn budgets_that_are_away_at_the_log_out_are_not_written_anew_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    assert!(app.save_settings_or_warn());
    let change = |app: &mut EasyHarvest, id| {
        app.change_store(
            crate::app::pensum::Changer::User,
            |app| &mut app.project_tracking.budgets,
            (Topic::Budgets, "Failed to save budgets"),
            |budgets| budgets.next_id = id,
        )
    };
    assert!(change(&mut app, 42));
    let file = dir.path().join("project_budgets.json");
    std::fs::remove_file(&file).unwrap();
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert_eq!(app.project_tracking.budgets.next_id, 42);
    assert!(!change(&mut app, 7) && !file.exists());
}
