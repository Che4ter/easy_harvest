//! Extra vacation days in a folder that other computers and older versions use too.

use super::*;
use crate::app::NavMsg;

const EVERYONE: [Person; 2] = [Person::Own, SAM];

/// 5 days in 2025.
fn give(app: &mut EasyHarvest, who: Person) {
    app.change_history(|history| {
        let extra = &mut entry_mut(history, who).unwrap().extra_vacation;
        extra.add(2025, 5.0, "gift".into());
    })
    .unwrap();
}

/// v1.13.0 does not know the history file; the carryover it writes into its own file is ignored.
#[test]
fn a_save_by_v1_13_0_leaves_them_alone() {
    let dir = old_folder();
    let mut app = started(dir.path());
    for who in EVERYONE {
        give(&mut app, who);
    }
    let history = read(dir.path(), HISTORY);
    std::fs::write(dir.path().join("settings.json"), SETTINGS).unwrap();
    std::fs::write(dir.path().join("team_settings.json"), TEAM).unwrap();
    edit(dir.path(), "settings.json", |settings| {
        settings["carryover"]["2025"]["holiday_hours"] = 0.0.into();
    });

    let app = started_on(dir.path(), d(2025, 1, 20));
    assert_eq!(app.error_banner, None);
    assert_eq!(read(dir.path(), HISTORY), history);
    // 25 + 5 carried + 5, and 20 + 3 + 5.
    for (who, days) in [(Person::Own, 35.0), (SAM, 28.0)] {
        let total = app.vacation_entitlement(who, 2025).unwrap();
        assert!((total - days).abs() < 1e-9, "{who:?}: {total}");
    }
    let settings = String::from_utf8(read(dir.path(), "settings.json")).unwrap();
    assert!(!settings.contains("extra"), "{settings}");
}

/// No year is calculated for days of this year, so only the changed list says that the card is old.
#[test]
fn days_added_on_another_computer_load_the_card_of_the_member_again() {
    let dir = old_folder();
    drop(started(dir.path()));
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    for app in [&mut here, &mut there] {
        for who in EVERYONE {
            calculate(app, who, &[2025]);
        }
    }
    here.page = Page::Team;
    here.window_id = Some(iced::window::Id::unique());
    let requests = |app: &EasyHarvest| app.team.last_card_request;
    let look = |app: &mut EasyHarvest| send(app, Message::TrayToggle);
    look(&mut here);
    let before = requests(&here);
    look(&mut here);
    assert_eq!(requests(&here), before, "nothing changed");
    give(&mut there, SAM);
    look(&mut here);
    assert_eq!(requests(&here), before + 1);
}

#[test]
fn days_added_on_another_computer_are_on_the_vacation_page_when_it_opens() {
    let dir = old_folder();
    drop(started(dir.path()));
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    give(&mut there, Person::Own);
    here.vacation.year = 2025;
    send(&mut here, Message::Nav(NavMsg::PageChanged(Page::Vacation)));
    let extra = here.vacation.summary.as_ref().unwrap().extra_days;
    assert_eq!(extra, 5.0);
}
