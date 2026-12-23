use crate::app::drawn::shown;
use crate::app::harvest_stub::entry_msg;
use crate::app::tests::team_member;
use crate::app::{EasyHarvest, EntryMsg, Message, Page, SettingsMsg, VacationMsg};
use easy_harvest_core::models::ProjectAssignment;
use easy_harvest_core::secret::ApiToken;
use easy_harvest_harvest::client::HarvestClient;

const LOADING: &str = "Loading your tasks from Harvest…";
const NO_PROJECTS: &str = "No projects are assigned to you in Harvest. Ask your project lead.";
const NO_MATCH: &str = "No task fits.";
const CHOOSE: &str = "Choose the vacation task";

fn assignment(project: i64, name: &str, task: i64, task_name: &str) -> ProjectAssignment {
    let json = format!(
        r#"{{"id":{project},"project":{{"id":{project},"name":"{name}","code":null}},
        "client":{{"id":1,"name":"Aperture Science"}},"is_active":true,"task_assignments":
        [{{"id":{task},"task":{{"id":{task},"name":"{task_name}"}},"is_active":true}}]}}"#
    );
    serde_json::from_str(&json).unwrap()
}

/// A connected app on `page` that waits for the assignments.
fn waiting(dir: &std::path::Path, page: Page) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.page = page;
    app.client = HarvestClient::for_stub(&ApiToken::new("t"), "1", "http://127.0.0.1:9").ok();
    app
}

fn answer(app: &mut EasyHarvest, answer: Result<Vec<ProjectAssignment>, String>) {
    let msg = EntryMsg::AssignmentsLoaded(app.assignments_gen, answer);
    drop(app.update(entry_msg(msg)));
}

fn two_tasks(app: &mut EasyHarvest) {
    let tasks = vec![
        assignment(31, "Absences", 900, "Ferien"),
        assignment(10, "Test Chamber 17", 101, "Testing"),
    ];
    answer(app, Ok(tasks));
}

fn search(app: &mut EasyHarvest, query: &str) {
    let msg = SettingsMsg::HolidayTaskQueryChanged(query.into());
    drop(app.update(Message::Settings(msg)));
}

fn has(texts: &[String], text: &str) -> bool {
    texts.iter().any(|t| t == text)
}

#[test]
fn a_task_is_found_by_its_name_its_project_and_its_customer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Settings);
    two_tasks(&mut app);
    let both = &["Ferien", "Testing"][..];
    for (query, expected) in [
        ("", both),
        ("  ", both),
        ("absen", &["Ferien"]),
        ("FER", &["Ferien"]),
        ("chamber", &["Testing"]),
        ("aperture", both),
        ("vac", &[]),
        // As the search on the Projects page: several words in any order, without accents.
        ("science férien", &["Ferien"]),
        ("ferien testing", &[]),
    ] {
        let found = app.vacation_task_matches(query);
        let names: Vec<&str> = found.iter().map(|(_, name, _)| name.as_str()).collect();
        assert_eq!(names, expected, "{query:?}");
    }
}

/// People search for the project they know, so the list then shows that one.
#[test]
fn a_task_of_several_projects_is_found_by_each_of_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Settings);
    let tasks = vec![
        assignment(10, "Test Chamber 17", 101, "Testing"),
        assignment(11, "Old Aperture", 101, "Testing"),
        assignment(31, "Absences", 900, "Ferien"),
    ];
    answer(&mut app, Ok(tasks));
    let testing = |project| (101, "Testing", project);
    let first = testing("Aperture Science — Test Chamber 17");
    let ferien = (900, "Ferien", "Aperture Science — Absences");
    for (query, expected) in [
        ("old", vec![testing("Aperture Science — Old Aperture")]),
        ("chamber", vec![first]),
        // Each task once, with its first project.
        ("testing", vec![first]),
        ("", vec![ferien, first]),
    ] {
        let found = app.vacation_task_matches(query);
        let found: Vec<_> = found
            .iter()
            .map(|(id, name, project)| (*id, name.as_str(), project.as_str()))
            .collect();
        assert_eq!(found, expected, "{query:?}");
    }
}

/// Nobody has to guess what the task is called.
#[tokio::test]
async fn the_settings_list_the_tasks_until_one_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Settings);
    two_tasks(&mut app);
    let texts = shown(&app).await;
    for text in ["Vacation task", "Ferien", "Testing"] {
        assert!(has(&texts, text), "{text}: {texts:?}");
    }
    assert!(!has(&texts, NO_MATCH), "{texts:?}");

    search(&mut app, "vac");
    let texts = shown(&app).await;
    assert!(has(&texts, NO_MATCH), "{texts:?}");
    assert!(!has(&texts, "Ferien"), "{texts:?}");

    drop(app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(900))));
    let texts = shown(&app).await;
    assert!(has(&texts, "Ferien"), "{texts:?}");
    assert!(!has(&texts, "Testing"), "{texts:?}");
    // A second one is found by typing, the chosen one is not offered again.
    search(&mut app, "aperture");
    let texts = shown(&app).await;
    assert!(has(&texts, "Testing"), "{texts:?}");
    assert_eq!(texts.iter().filter(|t| *t == "Ferien").count(), 1);
}

/// In the settings and in the form for an entry.
#[tokio::test]
async fn the_reason_for_an_empty_list_is_told() {
    let dir = tempfile::tempdir().unwrap();
    for page in [Page::Settings, Page::Day] {
        let mut app = waiting(dir.path(), page.clone());
        if page == Page::Day {
            drop(app.update(entry_msg(EntryMsg::ShowForm)));
        }
        assert!(has(&shown(&app).await, LOADING), "{page:?}");

        answer(&mut app, Err("no network".into()));
        let texts = shown(&app).await;
        let failed = "The tasks could not be loaded: no network";
        assert!(has(&texts, failed), "{page:?}: {texts:?}");
        assert!(!has(&texts, LOADING), "{page:?}: {texts:?}");

        answer(&mut app, Ok(Vec::new()));
        let texts = shown(&app).await;
        assert!(has(&texts, NO_PROJECTS), "{page:?}: {texts:?}");
        assert!(!has(&texts, LOADING), "{page:?}: {texts:?}");

        two_tasks(&mut app);
        let texts = shown(&app).await;
        assert!(!has(&texts, NO_PROJECTS), "{page:?}: {texts:?}");
    }
}

/// The old failure does not stay while the app asks again.
#[tokio::test]
async fn a_new_try_replaces_the_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Settings);
    answer(&mut app, Err("no network".into()));
    drop(app.update(entry_msg(EntryMsg::SyncAssignments)));
    let texts = shown(&app).await;
    assert!(has(&texts, LOADING), "{texts:?}");
}

/// What was loaded before is still there and still counted.
#[tokio::test]
async fn a_failed_sync_keeps_the_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Settings);
    two_tasks(&mut app);
    answer(&mut app, Err("no network".into()));
    let texts = shown(&app).await;
    for text in ["2 active projects loaded.", "Ferien", "Testing"] {
        assert!(has(&texts, text), "{text}: {texts:?}");
    }
}

/// Without the user nothing is asked for, so nothing is loading either.
#[tokio::test]
async fn a_user_that_could_not_be_loaded_is_a_reason_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Settings);
    drop(app.update(Message::CurrentUserLoaded(Err("no network".into()))));
    let failed = "The tasks could not be loaded: no network";
    assert!(has(&shown(&app).await, failed));
}

/// The next account or folder must not offer the tasks of the one before.
#[test]
fn the_tasks_are_forgotten_with_the_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Settings);
    two_tasks(&mut app);
    assert_eq!(app.missing_tasks(), None);
    app.reload_stores_from(dir.path());
    assert_eq!(app.missing_tasks().as_deref(), Some(LOADING));
    assert!(app.vacation_task_matches("").is_empty());

    two_tasks(&mut app);
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert_eq!(app.missing_tasks().as_deref(), Some(LOADING));
    assert!(app.vacation_task_matches("").is_empty());
}

#[tokio::test]
async fn the_vacation_page_leads_to_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Vacation);
    app.vacation.year = 2025;
    let texts = shown(&app).await;
    assert!(has(&texts, CHOOSE), "{texts:?}");
    // Without a task it would only turn into "Cancel".
    assert!(!has(&texts, "+ Add"), "{texts:?}");

    let task = app.update(Message::Vacation(VacationMsg::ChooseTask));
    // The search can only be found once the page is there.
    assert_eq!(app.page, Page::Settings);
    drop(task);
    // The card is the first one there while no task is chosen.
    two_tasks(&mut app);
    app.settings.harvest_web_address = Some("https://aperture.harvestapp.com".into());
    let position = |texts: &[String], heading: &str| texts.iter().position(|t| t == heading);
    let texts = shown(&app).await;
    assert!(position(&texts, "Vacation task") < position(&texts, "Project Assignments"));
    app.settings.holiday_task_ids = vec![900];
    let texts = shown(&app).await;
    assert!(position(&texts, "Vacation task") > position(&texts, "Public Holidays"));

    app.page = Page::Vacation;
    let texts = shown(&app).await;
    assert!(!has(&texts, CHOOSE) && has(&texts, "+ Add"), "{texts:?}");
}

/// The team lead cannot choose the task of somebody else here.
#[tokio::test]
async fn the_page_of_a_member_without_a_task_has_no_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = waiting(dir.path(), Page::Vacation);
    app.team_settings.members = vec![team_member(17, "Chell")];
    app.impersonating = Some(17);
    let texts = shown(&app).await;
    assert!(!has(&texts, CHOOSE), "{texts:?}");
    let told = "No vacation task is known for this person.";
    assert!(has(&texts, told), "{texts:?}");

    // The task of the team lead counts for a member without an own one.
    two_tasks(&mut app);
    drop(app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(900))));
    let texts = shown(&app).await;
    assert!(!has(&texts, told), "{texts:?}");
}
