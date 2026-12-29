mod missing;

use crate::app::harvest_stub::{NOBODY, assignment, connected, entry_msg, run};
use crate::app::{
    EasyHarvest, EntryMsg, ListEntry, Message, NavMsg, Page, PensumMsg, Person, SettingsMsg,
    TeamMsg, TemplateFormState,
};
use easy_harvest_core::state::templates::EntryTemplate;

/// A folder in the place of the file: it can neither be read nor saved.
fn block(app: &EasyHarvest, name: &str) {
    let file = app.settings.data_dir.join(name);
    if file.is_file() {
        std::fs::remove_file(&file).unwrap();
    }
    std::fs::create_dir(file).unwrap();
}

fn unblock(app: &EasyHarvest, name: &str) {
    std::fs::remove_dir(app.settings.data_dir.join(name)).unwrap();
}

fn send(app: &mut EasyHarvest, msg: SettingsMsg) {
    drop(app.update(Message::Settings(msg)));
}

fn banner(app: &EasyHarvest) -> String {
    app.notices.text().unwrap_or_default()
}

fn labels(app: &EasyHarvest) -> Vec<&str> {
    let templates = app.templates.entries.iter();
    templates.map(|template| template.label.as_str()).collect()
}

fn with_templates(app: &mut EasyHarvest, labels: &[&str]) {
    app.templates.entries = labels
        .iter()
        .map(|&label| EntryTemplate {
            label: label.into(),
            project_id: 10,
            task_id: 1,
            hours: "1:30".into(),
            notes: String::new(),
        })
        .collect();
}

#[test]
fn a_template_that_could_not_be_saved_is_not_in_the_list_and_its_form_stays_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    block(&app, "templates.json");
    app.template_form = TemplateFormState {
        open: true,
        label: "Test chamber".into(),
        project: Some((10, 1)),
        hours: "1:30".into(),
        notes: "Cake".into(),
        error: Some("Please enter a name.".into()),
        ..Default::default()
    };
    send(&mut app, SettingsMsg::TemplateAddSave);
    assert_eq!(labels(&app), [""; 0]);
    let form = &app.template_form;
    let typed = (
        form.label.as_str(),
        form.hours.as_str(),
        form.notes.as_str(),
    );
    assert!(form.open);
    assert_eq!(typed, ("Test chamber", "1:30", "Cake"));
    assert_eq!(form.error, None, "the name is there now");
    let told = banner(&app);
    assert!(told.starts_with("Failed to save templates: "), "{told}");

    unblock(&app, "templates.json");
    send(&mut app, SettingsMsg::TemplateAddSave);
    assert_eq!(labels(&app), ["Test chamber"]);
    assert!(!app.template_form.open);
    assert_eq!(app.notices.text(), None);
}

fn ask_to_delete(app: &mut EasyHarvest, place: usize) {
    let asked = PensumMsg::DeleteAsk(Person::Own, ListEntry::Template(place));
    drop(app.update(Message::Pensum(asked)));
}

/// Two clicks can come from the same picture while the app is busy, and the next template has moved
/// into the place by then.
#[test]
fn a_second_confirm_deletes_no_other_template() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    with_templates(&mut app, &["Portal", "Cube", "Cake"]);
    ask_to_delete(&mut app, 0);
    for _ in 0..2 {
        send(&mut app, SettingsMsg::TemplateDelete(0));
        assert_eq!(labels(&app), ["Cube", "Cake"]);
    }
}

#[test]
fn a_second_save_adds_no_second_template() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    send(&mut app, SettingsMsg::TemplateAddOpen);
    let typed = SettingsMsg::TemplateAddLabelChanged("Test chamber".into());
    send(&mut app, typed);
    app.template_form.project = Some((10, 1));
    for _ in 0..2 {
        send(&mut app, SettingsMsg::TemplateAddSave);
        assert_eq!(labels(&app), ["Test chamber"]);
    }
}

#[test]
fn a_list_of_templates_that_could_not_be_saved_stays_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    with_templates(&mut app, &["Portal", "Cube"]);
    block(&app, "templates.json");
    for msg in [
        SettingsMsg::TemplateDelete(0),
        SettingsMsg::TemplateMoveDown(0),
        SettingsMsg::TemplateMoveUp(1),
    ] {
        let name = format!("{msg:?}");
        ask_to_delete(&mut app, 0);
        send(&mut app, msg);
        assert_eq!(labels(&app), ["Portal", "Cube"], "{name}");
        assert!(
            banner(&app).starts_with("Failed to save templates: "),
            "{name}"
        );
    }
}

/// The list of projects is sorted by how often each was booked.
#[test]
fn a_booking_that_could_not_be_counted_leaves_the_order_of_the_projects() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.assignments = vec![assignment(10, "Alpha", 1), assignment(20, "Beta", 1)];
    app.recompute_project_options();
    let book_second = |app: &mut EasyHarvest| {
        for msg in [
            EntryMsg::ShowForm,
            EntryMsg::ProjectSelected(1),
            EntryMsg::HoursChanged("1:00".into()),
            EntryMsg::Submit,
        ] {
            drop(app.update(entry_msg(msg)));
        }
        app.cached_project_options[0].project_id
    };
    block(&app, "favorites.json");
    assert_eq!(book_second(&mut app), 10);
    let told = banner(&app);
    assert!(told.starts_with("Failed to save favorites: "), "{told}");
    assert!(app.entry_form.as_ref().unwrap().submitting, "it is booked");

    unblock(&app, "favorites.json");
    app.entry_form = None;
    assert_eq!(book_second(&mut app), 20);
    assert_eq!(app.notices.text(), None);
}

/// Without the own user nothing loads on the Team page, so what a card says would stay. Here it is
/// why the figures could not be loaded.
#[tokio::test]
async fn what_the_team_page_shows_about_a_member_goes_with_the_folder() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = connected(old.path(), NOBODY);
    app.settings.team_lead_mode = true;
    app.harvest_user_id = None;
    let wheatley = crate::app::tests::team_member(9, "Wheatley");
    app.team_settings.members.push(wheatley);
    let team = Message::Nav(NavMsg::PageChanged(Page::Team));
    drop(app.update(team.clone()));
    run(&mut app, Message::Team(TeamMsg::Refresh)).await;
    assert!(app.team.stats[&9].error.is_some());

    let folder = new.path().display().to_string();
    send(&mut app, SettingsMsg::DataDirChanged(folder));
    send(&mut app, SettingsMsg::SaveDataDir);
    drop(app.update(team));
    assert_eq!(app.settings.data_dir, new.path());
    assert!(app.team.stats.is_empty());
}
