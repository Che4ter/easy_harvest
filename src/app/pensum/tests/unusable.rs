//! A history that cannot be used: nothing is calculated from it and nothing writes its file.

use super::*;
use crate::app::banner::Notice;
use crate::app::drawn::said_by;

/// How the history of a folder that had one cannot be used.
pub(super) const WAYS: [&str; 3] = ["missing", "damaged", "unreadable"];

/// A folder that was used by this version, whose history then went the given way.
pub(super) fn folder(way: &str) -> tempfile::TempDir {
    let dir = old_folder();
    drop(started(dir.path()));
    break_history(dir.path(), way);
    dir
}

pub(super) fn break_history(dir: &Path, way: &str) {
    let file = dir.join(HISTORY);
    std::fs::remove_file(&file).unwrap();
    match way {
        "damaged" => std::fs::write(&file, "{ \"own\": {").unwrap(),
        // Reading a folder as a file fails for every user, root included.
        "unreadable" => std::fs::create_dir(&file).unwrap(),
        _ => {}
    }
}

/// What is shown in place of a balance.
pub(super) fn notice(way: &str) -> &'static str {
    if way == "missing" {
        HISTORY_MISSING
    } else {
        HISTORY_UNUSABLE
    }
}

/// What lies at the path of the history: nothing, a folder or the bytes of a file.
pub(super) fn at_history(dir: &Path) -> (bool, Option<Vec<u8>>) {
    let file = dir.join(HISTORY);
    (file.is_dir(), std::fs::read(file).ok())
}

#[test]
fn it_shows_no_balance_and_no_vacation_and_says_so() {
    for way in WAYS {
        let dir = folder(way);
        let mut app = started(dir.path());
        assert!(!app.has_usable_history(), "{way}");
        let banner = app.notices.text().unwrap();
        assert!(
            banner.lines().any(|line| line == notice(way)),
            "{way}: {banner}"
        );
        assert!(app.history_problem().unwrap().contains(HISTORY), "{way}");
        for who in [Person::Own, SAM] {
            assert!(app.year_inputs(who, 2025).is_none(), "{way}");
        }
        app.recompute_vacation_summary();
        assert!(app.vacation.summary.is_none(), "{way}");
        assert_eq!(app.pensum_changed_outside(Person::Own), None, "{way}");
        // The day view goes on with the old field.
        assert!((app.cached_expected_hours - 6.56).abs() < 1e-9, "{way}");
    }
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
    assert_eq!(app.notices.text().as_deref(), Some(HISTORY_MISSING));
}

/// What an action is called, and the action.
type Action = (&'static str, fn(&mut EasyHarvest));

/// Every action that saves the history when it can be used.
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
                drop(set_in_force(app, who, "60"));
                let error = app.pensum_form(who).unwrap().error.clone().unwrap();
                assert!(error.contains(app.history_notice().unwrap()), "{error}");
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
                error.unwrap().contains(app.history_notice().unwrap()),
                "{error:?}"
            );
        }),
        ("recalculate", |app| {
            send(app, Message::Settings(SettingsMsg::CarryoverReset));
            send(app, Message::Team(TeamMsg::CarryoverReset(9)));
        }),
        ("receive the statistics of a past year", |app| {
            app.settings.carryover.remove(&2025);
            show_overtime_of(app, 2024);
            let loaded = StatsMsg::Loaded(Ok((year_result(), Vec::new())));
            send(app, Message::Stats(loaded));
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
            app.settings.zero_carryovers_checked = None;
            let user = super::super::super::CurrentUserInfo {
                id: 1,
                is_admin: false,
                name: "Ann".into(),
            };
            send(app, Message::CurrentUserLoaded(Ok(user)));
        }),
        ("ignore a change", |app| {
            app.settings.work_percentage = 0.6;
            send(app, Message::Pensum(PensumMsg::IgnoreOutside(Person::Own)));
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
        let before = at_history(dir.path());
        for (name, action) in saving_actions() {
            let mut app = started(dir.path());
            action(&mut app);
            assert_eq!(at_history(dir.path()), before, "{way}: {name}");
            assert!(!app.has_usable_history(), "{way}: {name}");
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
            app.settings.zero_carryovers_checked = None;
            action(&mut app);
            let now = json(dir.path(), "settings.json");
            for field in [
                "carryover",
                "work_percentage",
                "first_work_day",
                "total_weekly_hours",
            ] {
                assert_eq!(now[field], settings[field], "{way}: {name}: {field}");
            }
            assert_eq!(
                read(dir.path(), "team_settings.json"),
                team,
                "{way}: {name}"
            );
        }
    }
}

/// The jobs were started while the history could be used.
#[test]
fn an_answer_that_finds_it_unusable_stores_nothing() {
    for way in WAYS {
        for who in [Person::Own, SAM] {
            let dir = old_folder();
            let mut app = started_on(dir.path(), d(2026, 1, 15));
            assert_eq!(app.start_carryover_job(who).units(), 1);
            let answer = carryover_answer(&app, who, BTreeMap::from([(2026, COMPUTED)]));
            break_history(dir.path(), way);
            app.pensum = PensumState::load(&app.settings, true);
            assert!(!app.has_usable_history(), "{way}");
            app.notices.clear();
            let before = at_history(dir.path());
            let files = ["settings.json", "team_settings.json"];
            let others = files.map(|name| read(dir.path(), name));
            send(&mut app, answer);
            assert_eq!(app.notices.text().as_deref(), Some(notice(way)), "{way}");
            assert_eq!(at_history(dir.path()), before, "{way}");
            assert_eq!(files.map(|name| read(dir.path(), name)), others, "{way}");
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
    assert!(error.contains(HISTORY_MISSING), "{error}");
    assert_eq!(app.settings.total_weekly_hours, 41.0);

    // The vacation days do not need it.
    app.settings_form.weekly_hours_input = "41".into();
    app.settings_form.holidays_input = "30".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(app.settings_form.profile_error, None);
    assert_eq!(
        json(dir.path(), "settings.json")["total_holiday_days_per_year"],
        30
    );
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
    assert_eq!(form.error.as_deref(), Some(HISTORY_MISSING));
}

#[test]
fn try_again_shows_the_balance_once_the_file_arrived() {
    for way in WAYS {
        let dir = old_folder();
        let mut app = started(dir.path());
        plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
        // No past year is affected.
        assert_eq!(app.start_carryover_job(Person::Own).units(), 0);
        let history = read(dir.path(), HISTORY);
        let file = dir.path().join(HISTORY);
        std::fs::remove_file(&file).unwrap();
        match way {
            "damaged" => std::fs::write(&file, "{").unwrap(),
            "unreadable" => std::fs::create_dir(&file).unwrap(),
            _ => {}
        }
        let mut app = started(dir.path());
        send(&mut app, Message::Pensum(PensumMsg::TryAgain));
        assert!(!app.has_usable_history(), "{way}");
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
            "damaged" => std::fs::remove_file(&file).unwrap(),
            "unreadable" => std::fs::remove_dir(&file).unwrap(),
            _ => {}
        }
        std::fs::write(&file, &history).unwrap();
        send(&mut app, Message::Pensum(PensumMsg::TryAgain));
        assert_eq!(app.notices.text(), None, "{way}");
        assert_eq!(app.pensum_today(Person::Own), pct(60.0), "{way}");
        assert!(app.year_inputs(Person::Own, 2025).is_some(), "{way}");
        assert!(app.vacation.summary.is_some(), "{way}");
        assert!((app.cached_expected_hours - 4.92).abs() < 1e-9, "{way}");
        assert_eq!(read(dir.path(), HISTORY), history, "{way}");
    }
}

#[test]
fn a_new_history_starts_with_the_old_fields() {
    for way in ["missing", "damaged"] {
        let dir = folder(way);
        let mut app = started(dir.path());
        send(&mut app, Message::Pensum(PensumMsg::StartNew));
        // Only where the kept copy of the damaged file is.
        let banner = app.notices.text().unwrap_or_default();
        assert_eq!(
            banner.contains(".corrupt"),
            way == "damaged",
            "{way}: {banner}"
        );
        assert!(!banner.contains(notice(way)), "{way}: {banner}");
        assert_eq!(app.pensum_today(Person::Own), pct(80.0), "{way}");
        assert_eq!(app.pensum_today(SAM), pct(50.0), "{way}");
        assert_eq!(json(dir.path(), HISTORY)["own"]["initial"], 0.8, "{way}");
        let backups = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|file| file.unwrap())
            .filter(|file| file.file_name().to_string_lossy().contains("json.corrupt"))
            .filter(|file| std::fs::read(file.path()).unwrap() == b"{ \"own\": {")
            .count();
        assert_eq!(
            backups,
            usize::from(way == "damaged"),
            "the damaged file is kept once"
        );
    }
}

#[test]
fn no_new_history_starts_where_the_file_cannot_be_written() {
    let dir = folder("unreadable");
    let mut app = started(dir.path());
    let before = state_of(dir.path());
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    assert!(!app.has_usable_history());
    let banner = app.notices.text().unwrap();
    assert!(
        banner.starts_with("No new pensum history was started"),
        "{banner}"
    );
    assert_eq!(state_of(dir.path()), before);
}

/// The history is saved first; when that fails nothing else is.
#[test]
fn a_failed_save_leaves_the_old_fields_and_the_members_as_they_were() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let missing = SettingsMsg::CarryoverDelete(2025);
    send(&mut app, Message::Settings(missing));
    assert_eq!(app.start_carryover_job(Person::Own).units(), 1);
    // The file vanished for a folder: neither read nor written, whoever runs the test.
    std::fs::remove_file(dir.path().join(HISTORY)).unwrap();
    std::fs::create_dir(dir.path().join(HISTORY)).unwrap();
    let before = state_of(dir.path());
    let history = app.person_pensum(Person::Own).cloned();
    app.settings_form.weekly_hours_input = "42".into();
    app.settings_form.holidays_input = "30".into();
    app.settings_form.first_work_day_input = "01.06.2024".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    let error = app.settings_form.profile_error.clone().unwrap();
    assert!(error.starts_with("Save failed: "), "{error}");
    assert_eq!(app.settings.work_percentage, 0.8);
    assert_eq!(app.settings.total_weekly_hours, 41.0);
    assert_eq!(app.settings.total_holiday_days_per_year, 25);
    assert_eq!(app.settings.first_work_day, Some(d(2023, 3, 1)));
    assert_eq!(app.person_pensum(Person::Own).cloned(), history);

    app.team
        .first_work_day_inputs
        .insert(9, "01.08.2024".into());
    send(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    let sam = app.team_settings.member(9).unwrap();
    assert_eq!(sam.first_work_day, Some(d(2024, 7, 1)));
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
    let years = BTreeMap::from([(2025, COMPUTED)]);
    let answer = carryover_answer(&app, Person::Own, years);
    assert_eq!(app.update(answer).units(), 0, "it is not repeated");
    assert_eq!(app.person_pensum(Person::Own).cloned(), history);
    assert_eq!(state_of(dir.path()), before);
}

#[test]
fn the_waiting_calculations_start_once_the_history_can_be_used() {
    let dir = folder("missing");
    let started = || started_on(dir.path(), d(2026, 1, 15));
    // The user's and the member's carryover into 2026.
    let mut app = started();
    let task = app.update(Message::Pensum(PensumMsg::StartNew));
    assert_eq!(task.units(), 2);

    let history = read(dir.path(), HISTORY);
    std::fs::remove_file(dir.path().join(HISTORY)).unwrap();
    let mut app = started();
    let task = app.update(Message::Pensum(PensumMsg::TryAgain));
    assert_eq!(task.units(), 0, "still missing");
    std::fs::write(dir.path().join(HISTORY), history).unwrap();
    let task = app.update(Message::Pensum(PensumMsg::TryAgain));
    assert_eq!(task.units(), 2);
}

#[test]
fn a_new_history_without_real_settings_takes_nobody_over() {
    let dir = folder("damaged");
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    let mut app = started(dir.path());
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    assert!(app.has_usable_history());
    assert_eq!(
        json(dir.path(), HISTORY),
        serde_json::json!({ "members": {} })
    );
}

#[test]
fn no_carryover_is_stored_without_real_settings() {
    let dir = old_folder();
    drop(started(dir.path()));
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    let before = state_of(dir.path());
    let mut app = started_on(dir.path(), d(2026, 1, 15));
    app.settings.first_work_day = Some(d(2023, 3, 1));
    assert_eq!(app.start_carryover_job(Person::Own).units(), 0);
    calculate(&mut app, Person::Own, &[2026]);
    assert_eq!(state_of(dir.path()), before);
}

#[test]
fn the_page_that_shows_the_notice_has_no_banner_with_it() {
    let dir = folder("damaged");
    let mut app = started(dir.path());
    app.page = Page::Settings;
    let banner = app.banner_text().unwrap();
    assert!(banner.lines().any(|line| line == HISTORY_UNUSABLE));
    app.setup.step = Some(SetupStep::Work);
    let other = app.banner_text();
    assert!(other.is_none_or(|text| !text.contains("could not be read, so no balance")));
    app.notices.add(Topic::Files, "Not saved.");
    app.notices.add(Topic::History, HISTORY_UNUSABLE);
    assert_eq!(app.banner_text().unwrap(), "Not saved.");
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    assert_eq!(app.banner_text(), None);
    // It is not on any other page.
    app.page = Page::Stats;
    assert!(app.banner_text().unwrap().contains(HISTORY_UNUSABLE));
}

/// Its form would ask for vacation days, and those are not known.
#[tokio::test]
async fn a_typed_carryover_cannot_be_edited() {
    let dir = folder("missing");
    let mut app = started(dir.path());
    app.page = Page::Settings;
    let texts = shown(&app).await;
    assert_eq!(texts.iter().filter(|text| *text == "Edit").count(), 1);
    assert!(said_by(&app, "Edit").await.is_empty());
}

#[test]
fn the_ways_out_clear_only_their_own_lines() {
    let dir = folder("unreadable");
    let mut app = started(dir.path());
    app.notices.add(Topic::Files, "One");
    app.notices.add(Topic::History, HISTORY_UNUSABLE);
    app.notices.add(Topic::Files, "Two");
    let lines = |app: &EasyHarvest| -> Vec<String> {
        let banner = app.notices.text().unwrap_or_default();
        banner.lines().map(str::to_owned).collect()
    };
    for _ in 0..2 {
        send(&mut app, Message::Pensum(PensumMsg::StartNew));
        let shown = lines(&app);
        assert_eq!((shown.len(), &*shown[0], &*shown[1]), (3, "One", "Two"));
        let start = "No new pensum history was started";
        assert!(shown[2].starts_with(start), "{shown:?}");
    }
    send(&mut app, Message::Pensum(PensumMsg::TryAgain));
    assert_eq!(lines(&app), ["One", "Two", HISTORY_UNUSABLE]);

    std::fs::remove_dir(dir.path().join(HISTORY)).unwrap();
    send(&mut app, Message::Pensum(PensumMsg::StartNew));
    assert!(app.has_usable_history());
    assert_eq!(lines(&app), ["One", "Two"]);
}

/// The question stays until its answer is saved.
#[test]
fn a_pensum_of_an_older_version_is_not_ignored_without_a_save() {
    for (who, name) in [(Person::Own, "settings.json"), (SAM, "team_settings.json")] {
        let dir = old_folder();
        drop(started(dir.path()));
        edit(dir.path(), name, |file| {
            let of_person = match who {
                Person::Own => file,
                Person::Member(_) => &mut file["members"][0],
            };
            of_person["work_percentage"] = 0.6.into();
        });
        let mut app = started(dir.path());
        let contents = read(dir.path(), name);
        std::fs::remove_file(dir.path().join(name)).unwrap();
        std::fs::create_dir(dir.path().join(name)).unwrap();
        send(&mut app, Message::Pensum(PensumMsg::IgnoreOutside(who)));
        assert_eq!(app.pensum_changed_outside(who), Some(pct(60.0)), "{name}");
        let banner = app.notices.text().unwrap();
        assert!(banner.contains("Failed to save "), "{banner}");

        std::fs::remove_dir(dir.path().join(name)).unwrap();
        std::fs::write(dir.path().join(name), contents).unwrap();
        send(&mut app, Message::Pensum(PensumMsg::IgnoreOutside(who)));
        assert_eq!(app.pensum_changed_outside(who), None, "{name}");
        assert_eq!(app.notices.text(), None, "{name}");
    }
}

/// The settings are saved after the history. Half of a profile stays nowhere, and the form keeps
/// what was typed.
#[test]
fn a_profile_whose_settings_could_not_be_saved_changes_nothing() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let name = "settings.json";
    let contents = read(dir.path(), name);
    std::fs::remove_file(dir.path().join(name)).unwrap();
    std::fs::create_dir(dir.path().join(name)).unwrap();
    let all = |app: &EasyHarvest| {
        let settings = serde_json::to_value(&app.settings).unwrap();
        let team = serde_json::to_value(&*app.team_settings).unwrap();
        (settings, team, app.history_now())
    };
    let before = all(&app);
    app.settings_form.weekly_hours_input = "42".into();
    app.settings_form.holidays_input = "30".into();
    app.settings_form.first_work_day_input = "01.06.2024".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    let error = app.settings_form.profile_error.clone().unwrap();
    assert!(error.starts_with("Save failed: "), "{error}");
    let after = all(&app);
    assert_eq!((after.0, after.1), (before.0, before.1));
    assert_eq!(after.2, before.2);
    let form = &app.settings_form;
    assert_eq!(form.weekly_hours_input, "42");
    assert_eq!(form.holidays_input, "30");
    assert_eq!(form.first_work_day_input, "01.06.2024");
    let in_file = easy_harvest_store::pensum_history::load(dir.path()).0;
    assert_eq!(*in_file, before.2);

    std::fs::remove_dir(dir.path().join(name)).unwrap();
    std::fs::write(dir.path().join(name), contents).unwrap();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(app.settings_form.profile_error, None);
    assert_eq!(json(dir.path(), name)["total_weekly_hours"], 42.0);
    assert_eq!(app.settings.first_work_day, Some(d(2024, 6, 1)));
}
