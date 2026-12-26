//! The files of another computer reach an app that runs one by one, and `employment.json` is the last.

use super::*;
use crate::app::NavMsg;
use crate::app::harvest_stub::card_arrives;
use crate::app::older_version::tests::v1_13_0::OldVersion;
use crate::app::tests::known::{facts_in, own_in};

const NUMBER: &str = "schema.json";

pub(super) fn copy(from: &Path, to: &Path, names: &[&str]) {
    for name in names {
        std::fs::copy(from.join(name), to.join(name)).unwrap();
    }
}

/// The folder of a computer that has taken over everybody and entered 60 % from July on.
fn taken_over_there() -> tempfile::TempDir {
    let there = old_folder();
    let mut app = started(there.path());
    plan(&mut app, Person::Own, d(2025, 7, 1), 60.0);
    there
}

/// This app has started while its settings were half synced, so it has imported nobody.
#[test]
fn nobody_is_imported_once_the_folder_says_that_the_file_is_on_its_way() {
    let there = taken_over_there();
    let arrivals: [&[&str]; 4] = [
        &["settings.json", "team_settings.json", NUMBER],
        &["settings.json", NUMBER],
        &["settings.json"],
        &["team_settings.json"],
    ];
    let open_a_page =
        |app: &mut EasyHarvest| send(app, Message::Nav(NavMsg::PageChanged(Page::Stats)));
    let save_a_change = |app: &mut EasyHarvest| {
        let added = app.change_facts(Person::Own, |own| own.pensum = Pensum::constant(pct(50.0)));
        assert!(added.is_err());
    };
    let actions: [fn(&mut EasyHarvest); 2] = [open_a_page, save_a_change];
    for names in arrivals {
        for action in actions {
            let dir = old_folder();
            let settings = dir.path().join("settings.json");
            std::fs::write(&settings, half_of(SETTINGS)).unwrap();
            let mut app = started(dir.path());
            std::fs::write(&settings, SETTINGS).unwrap();
            copy(there.path(), dir.path(), names);
            action(&mut app);

            assert!(!dir.path().join(FACTS).exists(), "{names:?}");
            for who in [Person::Own, SAM] {
                assert!(app.year_inputs(who, 2025).is_none(), "{names:?}");
            }
            open_a_page(&mut app);
            assert!(!dir.path().join(FACTS).exists(), "{names:?}");
            assert_eq!(app.facts_notice(), Some(FACTS_MISSING), "{names:?}");

            copy(
                there.path(),
                dir.path(),
                &["settings.json", "team_settings.json", NUMBER, FACTS],
            );
            open_a_page(&mut app);
            assert_eq!(app.facts_of(Person::Own), Some(&own_in(there.path())));
            assert_eq!(facts_in(dir.path()), facts_in(there.path()));
            assert!(app.year_inputs(Person::Own, 2025).is_some(), "{names:?}");
        }
    }
}

/// The first save here has failed after its own number, and the next one comes before a look.
#[cfg(unix)]
#[test]
fn a_mark_that_has_just_arrived_is_seen_by_a_save_without_a_look() {
    let there = taken_over_there();
    for name in ["settings.json", "team_settings.json"] {
        let dir = old_folder();
        let file = dir.path().join(FACTS);
        std::os::unix::fs::symlink("nowhere", &file).unwrap();
        let mut app = started(dir.path());
        std::fs::remove_file(&file).unwrap();
        copy(there.path(), dir.path(), &[name]);
        let saved = app.change_facts(Person::Own, |own| {
            own.vacation_days_per_year.enter(2025, 27, None);
        });
        assert!(!file.exists(), "{name}");
        let is_missed = matches!(saved, Err(FactsSaveError::Unusable(FactsProblem::Missing)));
        assert!(is_missed, "{name}: {saved:?}");
    }
}

/// What stands on the pages of the user without an entry.
#[cfg(unix)]
const NOT_SAVED: &str = "The pensum and the vacation days are not saved in this folder yet. Open another page to try again.";
/// What stands on the page of a member whose entry has gone.
const REMOVED_THERE: &str = "Their entries were removed on another computer. Remove them here too, or remove and add them again.";

/// Refresh would never bring the years back, and there is a profile.
async fn assert_says(app: &mut EasyHarvest, who: Person, wanted: &str) {
    drop(app.load_stats());
    overtime_arrives(app, &[]);
    app.vacation.is_loaded = true;
    card_arrives(app, 9, &[]);
    let pages: &[Page] = match who {
        Person::Own => &[Page::Stats, Page::Vacation],
        Person::Member(_) => &[Page::Team],
    };
    for page in pages {
        app.page = page.clone();
        let texts = shown(app).await;
        assert!(
            texts.iter().any(|text| text == wanted),
            "{page:?}: {texts:?}"
        );
        let is_wrong = |text: &String| text == "Earlier years are missing";
        assert!(!texts.iter().any(is_wrong), "{page:?}");
    }
    app.page = Page::Settings;
    super::form::add(app, who, "10.01.2025", "70");
    let error = app.pensum_form(who).unwrap().error.clone();
    assert_eq!(error, Some(format!("Save failed: {wanted}")));
}

#[cfg(unix)]
#[tokio::test]
async fn after_a_first_save_that_failed_the_pages_say_what_is_missing() {
    let dir = old_folder();
    std::os::unix::fs::symlink("nowhere", dir.path().join(FACTS)).unwrap();
    let mut app = started(dir.path());
    assert_says(&mut app, Person::Own, NOT_SAVED).await;
}

#[tokio::test]
async fn a_member_written_back_by_v1_13_0_is_shown_with_what_is_missing() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let old = OldVersion::start(dir.path());
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    old.save_team();
    app.follow_other_computers();
    assert_says(&mut app, SAM, REMOVED_THERE).await;
    // What the text says helps.
    for msg in [
        TeamMsg::RemoveMember(9),
        TeamMsg::NameChanged("Sam".into()),
        TeamMsg::HarvestIdChanged("9".into()),
        TeamMsg::AddMember,
    ] {
        send(&mut app, Message::Team(msg));
    }
    assert!(app.year_inputs(SAM, 2025).is_some());
}

/// The first save here has failed, so the member never had an entry in this app. Its first change
/// comes before its first look at the files.
#[cfg(unix)]
#[test]
fn a_member_removed_there_before_the_file_arrived_is_not_imported() {
    let there = taken_over_there();
    let mut other = started(there.path());
    send(&mut other, Message::Team(TeamMsg::RemoveMember(9)));
    let nobody = serde_json::json!({});
    assert_eq!(json(there.path(), FACTS)["members"], nobody);

    let dir = old_folder();
    let file = dir.path().join(FACTS);
    std::os::unix::fs::symlink("nowhere", &file).unwrap();
    let mut app = started(dir.path());
    std::fs::remove_file(&file).unwrap();
    let names = ["settings.json", "team_settings.json", NUMBER, FACTS];
    copy(there.path(), dir.path(), &names);
    assert_eq!(app.team_settings.members.len(), 1, "not read again yet");
    let changed = app.change_facts(Person::Own, |own| {
        own.vacation_days_per_year.enter(2025, 27, None);
    });
    changed.unwrap();
    assert_eq!(app.facts_of(SAM), None);
    let file = json(dir.path(), FACTS);
    assert_eq!(file["members"], nobody);
    let theirs = json(there.path(), FACTS);
    assert_eq!(file["own"]["pensum"], theirs["own"]["pensum"]);
}

/// The number that a first save has written itself says nothing about a file of another computer.
#[cfg(unix)]
#[test]
fn a_first_save_that_failed_is_tried_again_beside_its_own_number() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings.as_object_mut().unwrap().remove("first_work_day");
    });
    let file = dir.path().join(FACTS);
    std::os::unix::fs::symlink("nowhere", &file).unwrap();
    let mut app = started(dir.path());
    let told = app.notices.text().unwrap();
    assert!(told.starts_with("Failed to save employment.json"), "{told}");
    assert!(dir.path().join(NUMBER).exists());
    assert!(!app.asks_for_start(), "nothing is known of the user yet");
    std::fs::remove_file(&file).unwrap();
    app.follow_other_computers();
    assert_eq!(app.known_pensum(Person::Own), pct(80.0));
    assert!(app.year_inputs(SAM, 2025).is_some());
    assert_eq!(own_in(dir.path()).pensum.initial, pct(80.0));
    assert!(app.asks_for_start());
}
