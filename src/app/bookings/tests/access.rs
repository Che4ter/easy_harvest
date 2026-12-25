//! Whose bookings the user can see, and what the page says about it.

use super::*;

const OF_THIS: &str = "You may not see all bookings of this project.";
const ONLY_OWN: &str = "You see only your own bookings of this project.";

/// The page with one project, which `is_manager` and `budgets` say something about.
async fn page_with(
    dir: &std::path::Path,
    is_manager: bool,
    budgets: Vec<ManagedBudget>,
) -> EasyHarvest {
    let (mut app, _) = connected_page(dir);
    app.assignments[0].is_project_manager = is_manager;
    app.project_tracking.managed = budgets;
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    app
}

/// Harvest gives a team lead the bookings of their team on every project: the names look like
/// everybody and are not.
#[tokio::test]
async fn bookings_of_some_others_may_not_be_all() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = page_with(dir.path(), false, Vec::new()).await;
    let texts = shown(&app).await;
    assert!(has(&texts, OF_THIS) && !has(&texts, ONLY_OWN), "{texts:?}");

    // Several projects are named, each with what is true of it.
    act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
    let texts = shown(&app).await;
    for text in [
        "You may not see all bookings of Test Chamber 17.",
        "You see only your own bookings of Cake fund.",
    ] {
        assert!(has(&texts, text), "{texts:?}");
    }

    app.harvest_user_is_admin = true;
    let texts = shown(&app).await;
    assert!(!texts.iter().any(|t| t.starts_with("You ")), "{texts:?}");
}

/// The list of projects is up to a day old; the budgets are loaded at every start.
#[tokio::test]
async fn a_project_with_a_managed_budget_is_managed() {
    let budget = |personal| {
        let mut budget = managed(CHAMBER, "Test Chamber 17");
        budget.personal = personal;
        vec![budget]
    };
    for (is_manager, budgets, is_told) in [
        (false, budget(false), false),
        (false, budget(true), true),
        (true, Vec::new(), false),
        (false, Vec::new(), true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let app = page_with(dir.path(), is_manager, budgets.clone()).await;
        let texts = shown(&app).await;
        assert_eq!(has(&texts, OF_THIS), is_told, "{is_manager} {budgets:?}");
    }
}

/// Nothing is known about a project that did not answer.
#[tokio::test]
async fn a_failed_project_has_no_note() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| match project_of(request) {
        CAKE => (500, String::new()),
        _ => june(request),
    });
    let mut app = on_page(dir.path(), &url);
    act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
    let texts = shown(&app).await;
    assert!(has(&texts, "Try again"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("You ")), "{texts:?}");
}

#[tokio::test]
async fn an_administrator_is_known_by_either_field() {
    for (fields, is_admin) in [
        (r#""access_roles":["administrator"]"#, true),
        (r#""access_roles":["manager","administrator"]"#, true),
        (r#""is_admin":true"#, true),
        (r#""is_admin":true,"access_roles":["administrator"]"#, true),
        (r#""access_roles":["manager"]"#, false),
        (r#""is_admin":false,"access_roles":null"#, false),
        (r#""is_active":true"#, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _) = stub(move |request: &Request, _| match &*request.path {
            "/users/me" => {
                let user = r#""id":1,"first_name":"Doug","last_name":"Rattmann","email":"d@a.example","weekly_capacity":0"#;
                (200, format!("{{{user},{fields}}}"))
            }
            "/company" => (200, r#"{"base_uri":"https://aperture.example"}"#.into()),
            path if path.starts_with("/reports") => {
                (200, r#"{"results":[],"total_pages":1}"#.into())
            }
            _ => june(request),
        });
        let mut app = on_page(dir.path(), &url);
        app.harvest_user_id = None;
        run(&mut app, Message::LoadProfile).await;
        assert_eq!(app.harvest_user_id, Some(1), "{fields}");
        assert_eq!(app.harvest_user_is_admin, is_admin, "{fields}");
    }
}
