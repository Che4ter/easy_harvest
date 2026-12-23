//! The extra vacation days of a team member, on their card in the settings.

use super::extra_vacation::{act, count, error, fill_and_save, in_file};
use super::other_computer::{MOMENTS, two_computers};
use super::*;
use crate::app::drawn::texts_in;

/// The settings with the card of Sam, who started on 1 July 2024.
fn card(dir: &Path) -> EasyHarvest {
    let mut app = started(dir);
    app.page = Page::Settings;
    app
}

/// Fills the form of Sam's card and saves. Returns how many tasks that started.
fn enter(app: &mut EasyHarvest, year: &str, days: &str, note: &str) -> usize {
    drop(act(app, ExtraVacationMsg::Open(SAM)));
    drop(act(app, ExtraVacationMsg::YearChanged(year.into())));
    fill_and_save(app, days, note)
}

#[test]
fn days_of_a_coming_year_are_in_their_list_and_nowhere_else() {
    let dir = old_folder();
    let mut app = card(dir.path());
    let team = read(dir.path(), "team_settings.json");
    assert_eq!(enter(&mut app, "2027", "5", "gift"), 0, "no job");
    assert_eq!(in_file(dir.path(), SAM, 2027), [(0, 5.0, "gift".into())]);
    assert_eq!(in_file(dir.path(), Person::Own, 2027), []);
    assert_eq!(read(dir.path(), "team_settings.json"), team);
    let totals = [SAM, Person::Own].map(|who| app.vacation_entitlement(who, 2027));
    assert_eq!(totals, [Some(25.0), Some(25.0)], "20 + 5, and 25");
}

#[test]
fn days_of_a_past_year_calculate_the_years_after_it() {
    let dir = old_folder();
    let mut app = card(dir.path());
    assert_eq!(enter(&mut app, "2024", "5", "cake"), 1);
    assert!(app.is_carryover_updating(SAM));
    assert!(!app.is_carryover_updating(Person::Own));
}

#[test]
fn a_year_in_which_the_days_would_not_count_is_refused() {
    let before_the_first =
        "2023 is before the year of the first work day, so the days would not count.";
    let without_one = "Enter the day under \u{201c}Counts from\u{201d} on this person's card first. Without it nothing is carried over from a past year.";
    let four_digits = "Enter the year with four digits, for example 2027.";
    for (has_first, year, text) in [
        (true, "2023", before_the_first),
        (false, "2024", without_one),
        (true, "27", four_digits),
        (true, "", four_digits),
    ] {
        let dir = old_folder();
        let mut app = card(dir.path());
        if !has_first {
            app.team_settings.member_mut(9).unwrap().first_work_day = None;
        }
        let before = read(dir.path(), HISTORY);
        enter(&mut app, year, "5", "cake");
        assert_eq!(error(&app, SAM).as_deref(), Some(text));
        assert_eq!(read(dir.path(), HISTORY), before, "{year}");
        drop(act(&mut app, ExtraVacationMsg::YearChanged("2025".into())));
        assert_eq!(error(&app, SAM), None, "{year}");
    }
}

/// All years, the newest first.
#[tokio::test]
async fn the_card_lists_every_year() {
    let dir = old_folder();
    let mut app = card(dir.path());
    let empty = "No extra vacation days.";
    assert_eq!(count(&shown(&app).await, empty), 1);
    enter(&mut app, "2024", "-1.5", "fell off the rail");
    enter(&mut app, "2027", "5", "ten years of testing");
    let texts = shown(&app).await;
    let at = |wanted: &str| {
        let found = texts.iter().position(|text| text == wanted);
        found.unwrap_or_else(|| panic!("{wanted}: {texts:?}"))
    };
    let heading = at("Extra vacation days");
    assert!(at("Manual overtime adjustments (2025)") < heading);
    let row = |year, days, note| [at(year), at(days), at(note)];
    let newest = row("2027", "+5.00 days", "ten years of testing");
    let oldest = at("-1.50 days");
    assert_eq!(newest, [heading + 1, heading + 2, heading + 3]);
    assert_eq!(
        &texts[oldest - 1..oldest + 2],
        ["2024", "-1.50 days", "fell off the rail"]
    );
    assert!(newest[2] < oldest);
    assert_eq!(count(&texts, empty), 0);

    for (id, year, left) in [(0, 2024, 1), (1, 2027, 0)] {
        let entry = ListEntry::ExtraVacation(id);
        send(&mut app, Message::Pensum(PensumMsg::DeleteAsk(SAM, entry)));
        assert_eq!(count(&shown(&app).await, "Delete?"), 1, "{year}");
        drop(act(&mut app, ExtraVacationMsg::Delete(SAM, id)));
        assert_eq!(in_file(dir.path(), SAM, year), []);
        let texts = shown(&app).await;
        let days = texts
            .iter()
            .filter(|text| text.ends_with(".00 days") || text.ends_with(".50 days"));
        assert_eq!(days.count(), left, "{texts:?}");
    }
}

#[tokio::test]
async fn the_form_starts_with_this_year_and_shows_its_error() {
    let dir = old_folder();
    let mut app = card(dir.path());
    let window = iced::window::Id::unique();
    let texts = texts_in(app.view(window), 520.0).await;
    // The form of the carryover asks for a year too.
    let before: Vec<_> = texts.iter().map(|(text, _)| text.clone()).collect();
    let button = texts
        .iter()
        .find(|(text, _)| text == "+ Add days")
        .unwrap()
        .1;
    drop(act(&mut app, ExtraVacationMsg::Open(SAM)));
    let form = app.extra_vacation_form(SAM).unwrap();
    assert_eq!(form.year_input, "2025");
    let texts = texts_in(app.view(window), 520.0).await;
    let there = texts
        .iter()
        .find(|(_, text)| text.intersects(&button.expand([8.0, 12.0])));
    assert_eq!(there, None, "a second click hits no button");

    fill_and_save(&mut app, "101", "cake");
    let texts = shown(&app).await;
    let error = "Enter between -100 and 100 days.";
    for text in ["Year", "Days (negative to take away)", "Note", error] {
        let found = count(&texts, text) - count(&before, text);
        assert_eq!(found, 1, "{text}: {texts:?}");
    }
    assert_eq!(count(&texts, "+ Add days"), 0);
}

/// "No extra vacation days" would be wrong: nobody knows.
#[tokio::test]
async fn while_the_history_cannot_be_used_no_list_is_called_empty() {
    let dir = super::unusable::folder("damaged");
    let app = card(dir.path());
    let texts = shown(&app).await;
    let wrong = |text: &&String| text.starts_with("No extra") || *text == "+ Add days";
    assert_eq!(texts.iter().find(wrong), None);
}

#[test]
fn the_list_goes_with_the_member() {
    let dir = old_folder();
    let mut app = card(dir.path());
    enter(&mut app, "2027", "5", "gift");
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    let history = json(dir.path(), HISTORY);
    assert_eq!(history["members"], serde_json::json!({}));
    for msg in [
        TeamMsg::NameChanged("Sam".into()),
        TeamMsg::HarvestIdChanged("9".into()),
        TeamMsg::PercentageChanged("50".into()),
        TeamMsg::AddMember,
    ] {
        send(&mut app, Message::Team(msg));
    }
    assert!(app.team_settings.member(9).is_some());
    assert_eq!(in_file(dir.path(), SAM, 2027), []);
}

/// Two computers on which no year is left to calculate.
fn calculated_on_both() -> (tempfile::TempDir, EasyHarvest, EasyHarvest) {
    let (dir, mut here, mut there) = two_computers();
    for app in [&mut here, &mut there] {
        for who in [Person::Own, SAM] {
            calculate(app, who, &[2025]);
        }
    }
    (dir, here, there)
}

/// Added on the other computer, for the member and for the user.
#[test]
fn days_added_there_count_here_at_each_moment() {
    for (moment, follow) in MOMENTS {
        for year in [2025, 2024] {
            let (_dir, mut here, mut there) = calculated_on_both();
            enter(&mut there, &year.to_string(), "5", "cake");
            follow(&mut here);
            let extra = here.year_inputs(SAM, year).unwrap().extra_days;
            assert_eq!(extra, 5.0, "{moment} {year}");
            let own = here.year_inputs(Person::Own, year).unwrap().extra_days;
            assert_eq!(own, 0.0, "{moment} {year}");
            let is_past = year == 2024;
            assert_eq!(here.is_carryover_updating(SAM), is_past, "{moment}");
        }
    }
}

#[test]
fn days_of_the_user_added_there_are_in_the_summary_here_at_each_moment() {
    for (moment, follow) in MOMENTS {
        let (_dir, mut here, mut there) = calculated_on_both();
        for app in [&mut here, &mut there] {
            app.vacation.year = 2025;
        }
        here.recompute_vacation_summary();
        for (year, extra) in [(2025, 5.0), (2024, 5.0)] {
            there.vacation.year = year;
            drop(act(&mut there, ExtraVacationMsg::Open(Person::Own)));
            fill_and_save(&mut there, "5", "cake");
            follow(&mut here);
            let summary = here.vacation.summary.as_ref().unwrap();
            assert_eq!(summary.extra_days, extra, "{moment} {year}");
            let is_updating = here.is_carryover_updating(Person::Own);
            assert_eq!(is_updating, year == 2024, "{moment} {year}");
        }
    }
}
