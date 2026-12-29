//! The list of templates: its order, and the menu for those that do not fit beside the entry form.

use super::*;

fn template_test_app(dir: &std::path::Path, n: usize) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.cached_project_options = (1..=i64::try_from(n).unwrap())
        .map(|i| easy_harvest_core::state::favorites::ProjectOption {
            project_id: i,
            task_id: 1,
            client_name: "C".into(),
            project_name: format!("P{i}"),
            task_name: "T".into(),
            use_count: 0,
            search_text: String::new(),
            search_text_lower: String::new(),
            search: easy_harvest_core::search::SearchText::default(),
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
    app.set_templates(Tracked::<Templates>::load(dir).0);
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
    let on_disk = Tracked::<Templates>::load(dir.path()).0;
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
    let on_disk = Tracked::<Templates>::load(dir.path()).0;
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
        app.notices
            .text()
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
    let asked = PensumMsg::DeleteAsk(Person::Own, ListEntry::Template(0));
    drop(app.update(Message::Pensum(asked)));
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
    let save = |app: &mut EasyHarvest, hours: &str| {
        let typed = SettingsMsg::TemplateAddHoursChanged(hours.into());
        drop(app.update(Message::Settings(typed)));
        drop(app.update(Message::Settings(SettingsMsg::TemplateAddSave)));
        app.template_form.error.clone()
    };
    // Hours that no entry could be booked with.
    for hours in ["cake", "0", "-2"] {
        let error = save(&mut app, hours);
        let wanted = "Enter a valid number of hours, or leave it empty";
        assert_eq!(error.as_deref(), Some(wanted), "{hours}");
        assert!(app.template_form.open);
    }
    assert_eq!(overflow_labels(&app), ["T9"]);
    assert_eq!(save(&mut app, ""), None);
    assert_eq!(overflow_labels(&app), ["T9", "New"]);
}
