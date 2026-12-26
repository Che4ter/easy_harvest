//! An update and what is typed into a field that is always there in the settings.

use super::super::super::harvest_stub::{NOBODY, connected};
use super::super::super::{ConnectMsg, NavMsg, SettingsMsg, TeamMsg};
use super::super::*;
use super::{download, send, waits_for_form_on};
use crate::app::drawn::shown;
use easy_harvest_core::secret::ApiToken;
use easy_harvest_store::token::fake::MemoryStore;

/// What the banner says while only a typed field holds the version.
const SAVE: &str =
    "The update is ready. Save what is typed on Settings, or restart now and lose it.";

/// An app on the settings page, with a member of the team in team lead mode.
fn on_settings(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.team_lead_mode = true;
    let wheatley = crate::app::tests::team_member(9, "Wheatley");
    app.team_settings.members.push(wheatley);
    app.connect.needs_account_id = true;
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Settings)));
    app
}

/// What is typed into a field that is always there in the settings, and what is typed there
/// again that says the same as what is saved.
fn fields(app: &EasyHarvest) -> Vec<(Message, Message)> {
    use SettingsMsg as S;
    let settings = &app.settings;
    let week = |text: String| Message::Settings(S::WeeklyHoursChanged(text));
    let days = |text: String| Message::Settings(S::HolidaysChanged(text));
    let start = |text: &str| Message::Settings(S::FirstWorkDayChanged(text.into()));
    let folder = |text: String| Message::Settings(S::DataDirChanged(text));
    let year = |text: &str| Message::Settings(S::CarryoverYearChanged(text.into()));
    let vacation = |text: &str| Message::Settings(S::CarryoverHolidayChanged(text.into()));
    let overtime = |text: &str| Message::Settings(S::CarryoverOvertimeChanged(text.into()));
    let address = |text: &str| Message::Settings(S::WebAddressChanged(text.into()));
    let token = |text: &str| Message::Connect(ConnectMsg::TokenChanged(ApiToken::new(text)));
    let account = |text: &str| Message::Connect(ConnectMsg::AccountChanged(text.into()));
    let name = |text: &str| Message::Team(TeamMsg::NameChanged(text.into()));
    let id = |text: &str| Message::Team(TeamMsg::HarvestIdChanged(text.into()));
    let pensum = |text: &str| Message::Team(TeamMsg::PercentageChanged(text.into()));
    let member = |text: &str| Message::Team(TeamMsg::FirstWorkDayInputChanged(9, text.into()));
    let hours = settings.total_weekly_hours;
    let holidays = settings.total_holiday_days_per_year;
    let data_dir = settings.data_dir.display();
    vec![
        (week("12".into()), week(format!("{hours},0"))),
        (days("12".into()), days(format!(" {holidays}"))),
        (start("01.07.2025"), start(" ")),
        (folder("/aperture".into()), folder(format!(" {data_dir}/ "))),
        (year("2025"), year("")),
        (vacation("3"), vacation("")),
        (overtime("1"), overtime("")),
        (address("aperture.harvestapp.com"), address(" ")),
        (token("cake"), token(" ")),
        (account("10255"), account("")),
        (name("Chell"), name(" ")),
        (id("7"), id("")),
        (pensum("80"), pensum("100,0")),
        (member("01.07.2025"), member("")),
    ]
}

#[tokio::test]
async fn an_update_waits_for_what_is_typed_in_the_settings_and_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let count = fields(&on_settings(dir.path())).len();
    for nr in 0..count {
        let mut app = on_settings(dir.path());
        let (typed, back) = fields(&app).swap_remove(nr);
        send(&mut app, typed);
        download(&mut app);
        assert!(!app.is_installing(), "field {nr}");
        let texts = shown(&app).await;
        assert!(texts.iter().any(|shown| shown == SAVE), "{nr}: {texts:?}");
        send(&mut app, back);
        assert!(app.is_installing(), "field {nr}");
    }
}

#[tokio::test]
async fn an_open_form_is_named_before_a_typed_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_settings(dir.path());
    app.template_form.open = true;
    let typed = SettingsMsg::CarryoverOvertimeChanged("1".into());
    send(&mut app, Message::Settings(typed));
    download(&mut app);
    let texts = shown(&app).await;
    let waits = waits_for_form_on("Settings");
    assert!(texts.contains(&waits), "{texts:?}");
    assert!(!texts.iter().any(|shown| shown == SAVE), "{texts:?}");
}

#[tokio::test]
async fn saving_what_is_typed_in_the_settings_ends_the_wait() {
    use SettingsMsg as S;
    let set = Message::Settings;
    let team = Message::Team;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().display().to_string();
    let saves = [
        (
            vec![set(S::HolidaysChanged("12".into()))],
            set(S::SaveProfile),
        ),
        (vec![set(S::DataDirChanged(folder))], set(S::SaveDataDir)),
        (
            vec![set(S::WebAddressChanged("aperture.harvestapp.com".into()))],
            set(S::SaveWebAddress),
        ),
        (
            vec![
                set(S::CarryoverYearChanged("2025".into())),
                set(S::CarryoverHolidayChanged("3".into())),
                set(S::CarryoverOvertimeChanged("1".into())),
            ],
            set(S::CarryoverSave),
        ),
        (
            vec![
                team(TeamMsg::NameChanged("Chell".into())),
                team(TeamMsg::HarvestIdChanged("7".into())),
            ],
            team(TeamMsg::AddMember),
        ),
        (
            vec![team(TeamMsg::FirstWorkDayInputChanged(
                9,
                "01.07.2025".into(),
            ))],
            team(TeamMsg::FirstWorkDaySave(9)),
        ),
    ];
    for (typed, save) in saves {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_settings(dir.path());
        for msg in typed {
            send(&mut app, msg);
        }
        download(&mut app);
        assert!(!app.is_installing());
        send(&mut app, save);
        assert!(app.is_installing(), "{:?}", app.settings_form);
    }
}

/// The fields of the profile and the folder are filled again when the page is opened, so what
/// is typed there is gone once the user has left it.
#[test]
fn an_update_does_not_wait_for_a_field_that_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_settings(dir.path());
    let typed = SettingsMsg::HolidaysChanged("12".into());
    send(&mut app, Message::Settings(typed));
    download(&mut app);
    assert!(!app.is_installing());
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Day)));
    assert!(app.is_installing());

    // The fields of the team are not there without team lead mode.
    for msg in [
        TeamMsg::NameChanged("Chell".into()),
        TeamMsg::FirstWorkDayInputChanged(9, "01.07.2025".into()),
    ] {
        let mut app = on_settings(dir.path());
        send(&mut app, Message::Team(msg));
        app.settings.team_lead_mode = false;
        download(&mut app);
        assert!(app.is_installing());
    }
}

#[test]
fn an_address_from_another_computer_does_not_hold_an_update() {
    // Read again when a page is opened, or brought along by a save of something else.
    let arrivals = [
        Message::Nav(NavMsg::PageChanged(Page::Settings)),
        Message::Settings(SettingsMsg::DismissAdminHint),
    ];
    for arrival in arrivals {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_settings(dir.path());
        let mut other = app.settings.clone();
        other.harvest_web_address = Some("https://aperture.harvestapp.com".into());
        let mut seen = app.settings_seen.clone();
        easy_harvest_store::settings::save_changes(&mut other, &mut seen).unwrap();
        send(&mut app, arrival);
        assert_eq!(app.settings.harvest_web_address, other.harvest_web_address);
        download(&mut app);
        assert!(app.is_installing(), "nothing was typed");
    }
}

/// The stored token in the field is no typed text: "Use another account" puts it there, and
/// somebody can paste it again after a start.
#[tokio::test]
async fn the_stored_token_in_its_field_does_not_hold_an_update() {
    let text = || ApiToken::new("GLaDOS-1");
    let pasted = ConnectMsg::TokenChanged(text());
    for msg in [ConnectMsg::OtherAccount, pasted] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = on_settings(dir.path());
        let store = MemoryStore::default();
        easy_harvest_store::token::save_stored(&store, &text()).unwrap();
        app.off_thread.credentials = std::sync::Arc::new(store);
        if matches!(msg, ConnectMsg::TokenChanged(_)) {
            let loaded = easy_harvest_store::token::load_stored(&*app.off_thread.credentials);
            app.apply_token_load(loaded);
        }
        send(&mut app, Message::Connect(msg));
        assert!(!app.connect.token_input.is_empty());
        download(&mut app);
        assert!(app.is_installing());
    }
}

/// An address that no save would take, as a hand-edited file can hold, is still the saved one.
#[test]
fn the_saved_address_in_its_field_does_not_hold_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_settings(dir.path());
    app.settings.harvest_web_address = Some("aperture".into());
    send(
        &mut app,
        Message::Settings(SettingsMsg::WebAddressChanged("aperture".into())),
    );
    download(&mut app);
    assert!(app.is_installing());
}

#[test]
fn a_start_day_typed_back_does_not_hold_an_update_when_another_computer_changes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_settings(dir.path());
    let day = |month| easy_harvest_core::time::Date::new(2025, month, 1);
    app.team_settings.members[0].first_work_day = day(7);
    for text in ["02.07.2025", "01.07.2025"] {
        let typed = TeamMsg::FirstWorkDayInputChanged(9, text.into());
        send(&mut app, Message::Team(typed));
    }
    app.team_settings.members[0].first_work_day = day(8);
    download(&mut app);
    assert!(app.is_installing(), "nothing is typed");
}

#[test]
fn a_credential_store_that_cannot_be_read_does_not_make_the_stored_token_typed_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_settings(dir.path());
    let text = || ApiToken::new("GLaDOS-1");
    let store = MemoryStore::default();
    easy_harvest_store::token::save_stored(&store, &text()).unwrap();
    app.apply_token_load(easy_harvest_store::token::load_stored(&store));
    app.off_thread.credentials = std::sync::Arc::new(MemoryStore::broken());
    // Reads the store again for its field, which is empty.
    send(&mut app, Message::Connect(ConnectMsg::OtherAccount));
    send(&mut app, Message::Connect(ConnectMsg::TokenChanged(text())));
    download(&mut app);
    assert!(app.is_installing());
}

/// The field is written again with the saved day only when it says it in the same way already.
#[test]
fn another_way_to_write_the_saved_start_day_stays_as_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_settings(dir.path());
    app.team_settings.members[0].first_work_day = easy_harvest_core::time::Date::new(2025, 7, 1);
    for text in ["1.07.2025", "01.07.2025 "] {
        let typed = TeamMsg::FirstWorkDayInputChanged(9, text.into());
        send(&mut app, Message::Team(typed));
        // The field shows this, and without it the saved day.
        let field = app.team.first_work_day_inputs.get(&9);
        assert_eq!(field.map(String::as_str), Some(text));
    }
}
