use super::super::harvest_stub::{Log, assignment, connected, entry_msg, finish, stub};
use super::super::{EntryMsg, Message, NavMsg, Page};
use super::*;

const LIST: &str = "/users/me/project_assignments";

/// User 1 has the list with "Old Aperture" in the cache; Harvest answers with `status` and the one
/// with "Aperture Science".
fn with_a_cached_list(dir: &std::path::Path, status: u16) -> (EasyHarvest, Log) {
    let (url, log) = stub(move |request, _| {
        let list = r#"{"id":10,"project":{"id":10,"name":"Aperture Science","code":null},"client":{"id":1,"name":"GLaDOS"},"is_active":true,"is_project_manager":false,"task_assignments":[]}"#;
        if request.path.starts_with(LIST) {
            let body = format!(r#"{{"project_assignments":[{list}],"total_pages":1}}"#);
            return (status, body);
        }
        (200, r#"{"time_entries":[],"total_pages":1}"#.into())
    });
    let app = connected(dir, &url);
    cache_list_of(
        &app,
        Some(serde_json::json!({"account_id": "1", "user_id": 1})),
    );
    (app, log)
}

/// Writes the list with "Old Aperture" of `owner` to the cache.
fn cache_list_of(app: &EasyHarvest, owner: Option<serde_json::Value>) {
    let mut cache = serde_json::json!({
        "assignments": [assignment(10, "Old Aperture", 1)],
        "fetched_at": app.now_stamp,
    });
    if let Some(owner) = owner {
        cache["owner"] = owner;
    }
    let dir = app.settings.data_dir.join("cache");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("project_assignments.json"), cache.to_string()).unwrap();
}

fn projects(app: &EasyHarvest) -> Vec<&str> {
    let assignments = app.assignments.iter();
    assignments.map(|a| a.project.name.as_str()).collect()
}

fn asked(log: &Log) -> usize {
    let all = log.all();
    all.iter().filter(|r| r.path.starts_with(LIST)).count()
}

fn open_day() -> Message {
    Message::Nav(NavMsg::PageChanged(Page::Day))
}

/// The page asks for the list too, and may take it from the cache: for up to a day the user would
/// have the one they wanted to replace.
#[tokio::test]
async fn opening_a_page_does_not_undo_a_refresh_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = with_a_cached_list(dir.path(), 200);
    let refresh = app.update(entry_msg(EntryMsg::SyncAssignments));
    let page = app.update(open_day());
    let again = app.update(open_day());
    for task in [refresh, page, again] {
        finish(&mut app, task).await;
    }
    assert_eq!(projects(&app), ["Aperture Science"]);
    let cached = easy_harvest_store::cache::load_projects(dir.path()).unwrap();
    assert_eq!(cached.assignments[0].project.name, "Aperture Science");

    // The refresh is over.
    let before = asked(&log);
    let page = app.update(open_day());
    finish(&mut app, page).await;
    assert_eq!(asked(&log), before);
}

/// Without this the app would ask Harvest at every page for as long as it does not answer.
#[tokio::test]
async fn a_refresh_that_failed_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = with_a_cached_list(dir.path(), 500);
    let refresh = app.update(entry_msg(EntryMsg::SyncAssignments));
    finish(&mut app, refresh).await;
    assert_eq!(asked(&log), 1);
    let page = app.update(open_day());
    finish(&mut app, page).await;
    assert_eq!(asked(&log), 1);
    assert_eq!(projects(&app), ["Old Aperture"]);
}

/// Another computer with the same data folder may still use the account before, and 1.13.0 does
/// not say whose list it wrote.
#[tokio::test]
async fn only_the_list_of_the_same_user_and_account_is_taken_from_the_cache() {
    let owner = |account: &str, user: i64| {
        Some(serde_json::json!({"account_id": account, "user_id": user}))
    };
    for (cached, is_own) in [
        (owner("1", 1), true),
        (owner("2", 1), false),
        (owner("1", 2), false),
        (None, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, log) = with_a_cached_list(dir.path(), 200);
        cache_list_of(&app, cached.clone());
        let page = app.update(open_day());
        finish(&mut app, page).await;
        assert_eq!(asked(&log), usize::from(!is_own), "{cached:?}");
        let shown = if is_own {
            "Old Aperture"
        } else {
            "Aperture Science"
        };
        assert_eq!(projects(&app), [shown], "{cached:?}");
        // The next time it is taken from there.
        let page = app.update(open_day());
        finish(&mut app, page).await;
        assert_eq!(asked(&log), usize::from(!is_own), "{cached:?}");
        assert_eq!(projects(&app), [shown], "{cached:?}");
    }
}

/// Nobody could tell later whose list it is.
#[tokio::test]
async fn the_cache_is_left_alone_while_the_user_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = with_a_cached_list(dir.path(), 200);
    let file = dir.path().join("cache").join("project_assignments.json");
    let before = std::fs::read_to_string(&file).unwrap();
    app.harvest_user_id = None;
    let refresh = app.update(entry_msg(EntryMsg::SyncAssignments));
    finish(&mut app, refresh).await;
    assert_eq!(projects(&app), ["Aperture Science"]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);

    // The refresh counts for the first page of the known user, or the old list would come back.
    app.harvest_user_id = Some(1);
    let page = app.update(open_day());
    finish(&mut app, page).await;
    assert_eq!(projects(&app), ["Aperture Science"]);
    assert_ne!(std::fs::read_to_string(&file).unwrap(), before);
}
