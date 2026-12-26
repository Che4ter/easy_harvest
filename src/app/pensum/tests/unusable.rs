//! Facts that cannot be used: nothing is calculated from them and nothing writes their file.

use super::form::add;
use super::*;
use crate::app::banner::Notice;

/// How the facts of a folder that had one cannot be used.
pub(super) const WAYS: [&str; 4] = ["missing", "damaged", "incomplete", "unreadable"];

/// A folder that was used by this version, whose facts then went the given way.
pub(super) fn folder(way: &str) -> tempfile::TempDir {
    let dir = old_folder();
    drop(started(dir.path()));
    break_facts(dir.path(), way);
    dir
}

pub(super) fn break_facts(dir: &Path, way: &str) {
    let file = dir.join(FACTS);
    let mut facts = json(dir, FACTS);
    std::fs::remove_file(&file).unwrap();
    match way {
        "damaged" => std::fs::write(&file, "{ \"own\": {").unwrap(),
        // Whole JSON, but this version always writes this key.
        "incomplete" => {
            facts.as_object_mut().unwrap().remove("members").unwrap();
            std::fs::write(&file, facts.to_string()).unwrap();
        }
        // Reading a folder as a file fails for every user, root included.
        "unreadable" => std::fs::create_dir(&file).unwrap(),
        _ => {}
    }
}

/// What is shown in place of a balance.
pub(super) fn notice(way: &str) -> &'static str {
    if way == "missing" {
        FACTS_MISSING
    } else {
        FACTS_UNUSABLE
    }
}

/// What lies at the path of the facts: nothing, a folder or the bytes of a file.
pub(super) fn at_file(dir: &Path) -> (bool, Option<Vec<u8>>) {
    let file = dir.join(FACTS);
    (file.is_dir(), std::fs::read(file).ok())
}

#[test]
fn it_shows_no_balance_and_no_vacation_and_says_so() {
    for way in WAYS {
        let dir = folder(way);
        let app = started(dir.path());
        assert!(!app.has_usable_facts(), "{way}");
        let banner = app.notices.text().unwrap();
        assert!(
            banner.lines().any(|line| line == notice(way)),
            "{way}: {banner}"
        );
        assert!(app.facts_problem().unwrap().contains(FACTS), "{way}");
        for who in [Person::Own, SAM] {
            assert!(app.year_inputs(who, 2025).is_none(), "{way}");
        }
        assert!(shown_vacation(&app).is_none(), "{way}");
        // The old fields know a pensum, but not the one that was entered since.
        assert_eq!(app.cached_expected_hours, None, "{way}");
        assert!(app.pensum_rows(Person::Own).is_empty(), "{way}");
        assert_eq!(app.vacation_text(Person::Own, 2.0), "2.00d", "{way}");
    }
}

/// 60 % were entered after the import, and the old fields still say 80 %.
#[tokio::test]
async fn no_page_shows_hours_of_the_old_pensum() {
    for way in WAYS {
        let dir = old_folder();
        let mut app = started(dir.path());
        drop(set_in_force(&mut app, Person::Own, "60"));
        let mut hours_shown = Vec::new();
        for is_known in [true, false] {
            if !is_known {
                break_facts(dir.path(), way);
                app = started(dir.path());
            }
            let mut texts = Vec::new();
            for page in [Page::Settings, Page::Vacation, Page::Day] {
                app.page = page;
                texts.extend(shown(&app).await);
            }
            assert!(texts.iter().any(|text| text == "Not started"), "{way}");
            let is_hours = |text: &&String| text.contains("/day") || text.contains("1 day ");
            hours_shown.push(texts.iter().filter(is_hours).count());
        }
        assert!(
            hours_shown[0] > 0,
            "{way}: the test looks at the right texts"
        );
        assert_eq!(hours_shown[1], 0, "{way}");
    }
}

/// The pensum is known then, and the corrections say nothing about a day.
#[test]
fn a_target_does_not_need_the_corrections() {
    let dir = old_folder();
    drop(started(dir.path()));
    std::fs::write(dir.path().join("overtime_adjustments.json"), "{").unwrap();
    let app = started(dir.path());
    assert!(app.year_inputs(Person::Own, 2025).is_none());
    assert!((app.target() - 6.56).abs() < 1e-9);
}

#[tokio::test]
async fn the_statistics_page_ends_loading_with_the_reason() {
    let dir = folder("missing");
    let mut app = started(dir.path());
    app.notices.clear();
    app.page = Page::Stats;
    let task = app.load_stats();
    assert!(app.is_loading(&Page::Stats));
    for message in super::super::super::harvest_stub::messages(task).await {
        send(&mut app, message);
    }
    assert!(!app.is_loading(&Page::Stats));
    assert_eq!(app.notices.text().as_deref(), Some(FACTS_MISSING));
}

/// What an action is called, and the action.
type Action = (&'static str, fn(&mut EasyHarvest));

/// Every action that saves the facts when they can be used.
fn saving_actions() -> Vec<Action> {
    vec![
        ("save the profile", |app| {
            app.settings_form.first_work_day_input = "01.02.2023".into();
            app.settings_form.weekly_hours_input = "42".into();
            send(app, Message::Settings(SettingsMsg::SaveProfile));
        }),
        ("confirm the values", |app| {
            open_work(app);
            for msg in [
                SetupMsg::Change,
                SetupMsg::WeekChanged("24".into()),
                SetupMsg::FitsMe,
            ] {
                send(app, Message::Setup(msg));
            }
            app.setup.step = None;
        }),
        ("change the pensum", |app| {
            for who in [Person::Own, SAM] {
                add(app, who, "10.01.2025", "60");
                let error = app.pensum_form(who).unwrap().error.clone().unwrap();
                assert!(error.contains(app.facts_notice().unwrap()), "{error}");
                let delete = PensumMsg::Delete(who, d(2024, 7, 1));
                send(app, Message::Pensum(delete));
            }
        }),
        ("toggle a setting", |app| {
            send(app, Message::Settings(SettingsMsg::TeamLeadModeToggle));
        }),
        ("delete a carryover", |app| {
            send(app, Message::Settings(SettingsMsg::CarryoverDelete(2025)));
            send(app, Message::Team(TeamMsg::CarryoverDelete(9, 2025)));
        }),
        ("type a carryover", |app| {
            app.settings_form.carryover_year_input = "2022".into();
            app.settings_form.carryover_holiday_input = "8".into();
            app.settings_form.carryover_overtime_input = "8".into();
            send(app, Message::Settings(SettingsMsg::CarryoverSave));
            let error = app.settings_form.carryover_error.as_deref();
            assert!(
                error.unwrap().contains(app.facts_notice().unwrap()),
                "{error:?}"
            );
        }),
        ("recalculate", |app| {
            send(app, Message::Settings(SettingsMsg::CarryoverReset));
            send(app, Message::Team(TeamMsg::CarryoverReset(9)));
        }),
        ("receive the statistics of a past year", |app| {
            show_overtime_of(app, 2024);
            overtime_arrives(app, &[]);
        }),
        ("save a member", |app| {
            app.team
                .first_work_day_inputs
                .insert(9, "01.02.2024".into());
            send(app, Message::Team(TeamMsg::FirstWorkDaySave(9)));
        }),
        ("add a member", |app| {
            app.team.add_form.id_input = "10".into();
            app.team.add_form.name_input = "Kim".into();
            send(app, Message::Team(TeamMsg::AddMember));
        }),
        ("remove a member", |app| {
            send(app, Message::Team(TeamMsg::RemoveMember(9)));
        }),
        ("pass midnight", |app| read_clock_on(app, d(2025, 1, 16))),
        ("sign in", |app| {
            let user = super::super::super::CurrentUserInfo {
                id: 1,
                is_admin: false,
                name: "Ann".into(),
            };
            send(app, Message::CurrentUserLoaded(Ok(user)));
        }),
        ("try again", |app| {
            send(app, Message::Pensum(PensumMsg::TryAgain));
        }),
        ("log out", |app| {
            send(app, Message::Settings(SettingsMsg::Disconnect));
        }),
    ]
}

#[test]
fn no_action_that_saves_touches_its_file() {
    for way in WAYS {
        let dir = folder(way);
        let before = at_file(dir.path());
        for (name, action) in saving_actions() {
            let mut app = started(dir.path());
            action(&mut app);
            assert_eq!(at_file(dir.path()), before, "{way}: {name}");
            assert!(!app.has_usable_facts(), "{way}: {name}");
        }
    }
}

#[test]
fn no_carryover_is_stored_and_no_pensum_changed() {
    for way in WAYS {
        let dir = folder(way);
        let settings = json(dir.path(), "settings.json");
        let team = read(dir.path(), "team_settings.json");
        for (name, action) in saving_actions() {
            if name == "remove a member" {
                continue;
            }
            let mut app = started(dir.path());
            action(&mut app);
            let now = json(dir.path(), "settings.json");
            let field = "total_weekly_hours";
            assert_eq!(now[field], settings[field], "{way}: {name}");
            assert_eq!(
                read(dir.path(), "team_settings.json"),
                team,
                "{way}: {name}"
            );
        }
    }
}

#[test]
fn a_profile_change_that_needs_it_is_refused_with_the_reason() {
    let dir = folder("missing");
    let mut app = started(dir.path());
    app.settings_form.weekly_hours_input = "42".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    let error = app.settings_form.profile_error.clone().unwrap();
    assert!(error.contains(FACTS_MISSING), "{error}");
    assert_eq!(app.settings.total_weekly_hours, 41.0);
}

#[test]
fn booking_vacation_is_refused_with_the_reason() {
    let dir = folder("missing");
    let mut app = started(dir.path());
    let mut form = super::super::super::VacationForm::new();
    form.from_input = "03.03.2025".into();
    form.to_input = "04.03.2025".into();
    form.selected_task_id = Some(99);
    app.vacation.form = Some(form);
    let task = app.update(Message::Vacation(VacationMsg::FormSubmit));
    assert_eq!(task.units(), 0);
    let form = app.vacation.form.as_ref().unwrap();
    assert_eq!(form.error.as_deref(), Some(FACTS_MISSING));
}

#[test]
fn try_again_shows_the_balance_once_the_file_arrived() {
    for way in WAYS {
        let dir = old_folder();
        let mut app = started(dir.path());
        plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
        let history = read(dir.path(), FACTS);
        let file = dir.path().join(FACTS);
        break_facts(dir.path(), way);
        let mut app = started(dir.path());
        send(&mut app, Message::Pensum(PensumMsg::TryAgain));
        assert!(!app.has_usable_facts(), "{way}");
        assert_eq!(
            app.notices
                .text()
                .as_deref()
                .unwrap()
                .matches(notice(way))
                .count(),
            1
        );

        match way {
            "damaged" | "incomplete" => std::fs::remove_file(&file).unwrap(),
            "unreadable" => std::fs::remove_dir(&file).unwrap(),
            _ => {}
        }
        std::fs::write(&file, &history).unwrap();
        send(&mut app, Message::Pensum(PensumMsg::TryAgain));
        assert_eq!(app.notices.text(), None, "{way}");
        assert_eq!(app.known_pensum(Person::Own), pct(60.0), "{way}");
        assert!(app.year_inputs(Person::Own, 2025).is_some(), "{way}");
        app.vacation.is_loaded = true;
        assert!(shown_vacation(&app).is_some(), "{way}");
        assert!((app.target() - 4.92).abs() < 1e-9, "{way}");
        assert_eq!(read(dir.path(), FACTS), history, "{way}");
    }
}

#[test]
fn a_new_history_starts_with_the_old_fields() {
    for way in ["missing", "damaged", "incomplete"] {
        let dir = folder(way);
        let (_, before) = at_file(dir.path());
        let mut app = started(dir.path());
        send(&mut app, Message::Pensum(PensumMsg::StartNew));
        // Only where the kept copy of the damaged file is.
        let banner = app.notices.text().unwrap_or_default();
        assert_eq!(
            banner.contains(".corrupt"),
            way != "missing",
            "{way}: {banner}"
        );
        assert!(!banner.contains(notice(way)), "{way}: {banner}");
        assert_eq!(app.known_pensum(Person::Own), pct(80.0), "{way}");
        assert_eq!(app.known_pensum(SAM), pct(50.0), "{way}");
        let facts = json(dir.path(), FACTS);
        assert_eq!(facts["own"]["pensum"]["initial"], 0.8, "{way}");
        let backups = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|file| file.unwrap())
            .filter(|file| file.file_name().to_string_lossy().contains("json.corrupt"))
            .filter(|file| std::fs::read(file.path()).ok() == before)
            .count();
        assert_eq!(
            backups,
            usize::from(way != "missing"),
            "{way}: the file is kept once"
        );
    }
}

/// Who had an entry in the file before was not removed on another computer.
#[test]
fn a_new_history_takes_the_members_over_once_their_file_can_be_read() {
    let dir = old_folder();
    drop(started(dir.path()));
    let team = read(dir.path(), "team_settings.json");
    std::fs::write(dir.path().join("team_settings.json"), "{").unwrap();
    let mut app = started(dir.path());
    std::fs::write(dir.path().join(FACTS), "{").unwrap();
    send(&mut app, Message::Pensum(PensumMsg::TryAgain));
    assert!(!app.has_usable_facts());
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    let nobody = serde_json::json!({});
    assert_eq!(json(dir.path(), FACTS)["members"], nobody);

    std::fs::write(dir.path().join("team_settings.json"), team).unwrap();
    app.follow_other_computers();
    assert_eq!(app.known_pensum(SAM), pct(50.0));
}

#[test]
fn no_new_history_starts_where_the_file_cannot_be_written() {
    let dir = folder("unreadable");
    let mut app = started(dir.path());
    let before = state_of(dir.path());
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    assert!(!app.has_usable_facts());
    let banner = app.notices.text().unwrap();
    assert!(banner.starts_with("No new history was started"), "{banner}");
    assert_eq!(state_of(dir.path()), before);
}

/// The facts are saved first; when that fails nothing else is.
#[test]
fn a_failed_save_leaves_the_settings_and_the_members_as_they_were() {
    let dir = old_folder();
    let mut app = started(dir.path());
    // The file vanished for a folder: neither read nor written, whoever runs the test.
    std::fs::remove_file(dir.path().join(FACTS)).unwrap();
    std::fs::create_dir(dir.path().join(FACTS)).unwrap();
    let before = state_of(dir.path());
    let history = app.facts_of(Person::Own).cloned();
    app.settings_form.weekly_hours_input = "42".into();
    app.settings_form.holidays_input = "30".into();
    app.settings_form.first_work_day_input = "01.06.2024".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    let error = app.settings_form.profile_error.clone().unwrap();
    assert!(error.starts_with("Save failed: "), "{error}");
    assert_eq!(app.settings.total_weekly_hours, 41.0);
    assert_eq!(app.first_work_day(Person::Own), Some(d(2023, 3, 1)));
    assert_eq!(app.facts_of(Person::Own).cloned(), history);

    app.team
        .first_work_day_inputs
        .insert(9, "01.02.2025".into());
    // The figure into 2025, which the facts have, would go with it.
    send(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    assert_eq!(app.first_work_day(SAM), Some(d(2024, 7, 1)));
    app.team.add_form.id_input = "10".into();
    app.team.add_form.name_input = "Kim".into();
    send(&mut app, Message::Team(TeamMsg::AddMember));
    let ids: Vec<_> = app
        .team_settings
        .members
        .iter()
        .map(|m| m.harvest_user_id)
        .collect();
    assert_eq!(ids, [9]);
    assert_eq!(app.facts_of(Person::Own).cloned(), history);
    assert_eq!(state_of(dir.path()), before);
}

#[test]
fn a_new_history_without_real_settings_takes_nobody_over() {
    let dir = folder("damaged");
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    let mut app = started(dir.path());
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    assert!(app.has_usable_facts());
    assert_eq!(
        json(dir.path(), FACTS),
        serde_json::json!({ "members": {} })
    );
}

#[test]
fn the_page_that_shows_the_notice_has_no_banner_with_it() {
    let dir = folder("damaged");
    let mut app = started(dir.path());
    app.page = Page::Settings;
    let banner = app.banner_text().unwrap();
    assert!(banner.lines().any(|line| line == FACTS_UNUSABLE));
    app.setup.step = Some(SetupStep::Work);
    let other = app.banner_text();
    assert!(other.is_none_or(|text| !text.contains("could not be read, so no balance")));
    app.notices.add(Topic::Files, "Not saved.");
    app.notices.add(Topic::Facts, FACTS_UNUSABLE);
    assert_eq!(app.banner_text().unwrap(), "Not saved.");
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    assert_eq!(app.banner_text(), None);
    // It is not on any other page.
    app.page = Page::Stats;
    assert!(app.banner_text().unwrap().contains(FACTS_UNUSABLE));
}

#[tokio::test]
async fn no_carryover_is_listed_and_none_can_be_edited() {
    let dir = folder("missing");
    let mut app = started(dir.path());
    app.page = Page::Settings;
    let texts = shown(&app).await;
    let listed = texts.iter().filter(|text| text.contains(" \u{2192} 20"));
    assert_eq!(listed.count(), 0, "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Edit"), "{texts:?}");
}

#[test]
fn the_ways_out_clear_only_their_own_lines() {
    let dir = folder("unreadable");
    let mut app = started(dir.path());
    app.notices.add(Topic::Files, "One");
    app.notices.add(Topic::Facts, FACTS_UNUSABLE);
    app.notices.add(Topic::Files, "Two");
    let lines = |app: &EasyHarvest| -> Vec<String> {
        let banner = app.notices.text().unwrap_or_default();
        banner.lines().map(str::to_owned).collect()
    };
    for _ in 0..2 {
        send(&mut app, Message::Pensum(PensumMsg::StartNew));
        let shown = lines(&app);
        assert_eq!((shown.len(), &*shown[0], &*shown[1]), (3, "One", "Two"));
        let start = "No new history was started";
        assert!(shown[2].starts_with(start), "{shown:?}");
    }
    send(&mut app, Message::Pensum(PensumMsg::TryAgain));
    assert_eq!(lines(&app), ["One", "Two", FACTS_UNUSABLE]);

    std::fs::remove_dir(dir.path().join(FACTS)).unwrap();
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    assert!(app.has_usable_facts());
    assert_eq!(lines(&app), ["One", "Two"]);
}
