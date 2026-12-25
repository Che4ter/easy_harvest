//! The overtime page.

use super::member_card::with_wheatley;
use super::not_loaded::{opened, overtime};
use crate::app::drawn::{fields, said_by, shown};
use crate::app::harvest_stub::{overtime_arrives, show_overtime_of, type_adjustment};
use crate::app::tests::zero_year;
use crate::app::{EasyHarvest, Message, NavMsg, Page, Person, TeamMsg, YearBalance};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::stats::{MonthSummary, PeriodStats, YearOverview};

/// The sum of no entries is -0.0.
#[tokio::test]
async fn a_year_without_entries_shows_nothing_with_a_minus() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Stats);
    let nothing: f64 = std::iter::empty::<f64>().sum();
    assert!(nothing.is_sign_negative());
    let balance = YearBalance {
        period: PeriodStats {
            total_hours: nothing,
            expected_hours: nothing,
            balance_hours: nothing,
            working_days_expected: 0,
            days_with_entries: 0,
        },
        carryover_hours: nothing,
        manual_adjustments_hours: nothing,
        total_balance: nothing,
    };
    let january = MonthSummary {
        month: 1,
        total_hours: nothing,
        expected_hours: 8.2,
        balance_hours: -8.2,
    };
    let months = vec![january];
    overtime_arrives(&mut app, YearOverview { balance, months });
    let texts = shown(&app).await;
    assert!(!texts.iter().any(|text| text == "-0.00h"), "{texts:?}");
    let zeros = texts.iter().filter(|text| *text == "0.00h").count();
    assert_eq!(zeros, 6, "{texts:?}");
}

/// The Overtime page of Wheatley. He has an adjustment of 2024 and one of 2025.
fn page_of_wheatley(dir: &std::path::Path) -> EasyHarvest {
    let mut app = with_wheatley(dir);
    let list = &mut app
        .team_settings
        .member_mut(9)
        .unwrap()
        .overtime_adjustments;
    for (id, year, reason) in [(0, 2024, "moon"), (1, 2025, "space")] {
        list.adjustments_for_mut(year).push(OvertimeAdjustment {
            id,
            date: format!("{year}-01-10"),
            hours: 1.0,
            reason: reason.into(),
        });
    }
    drop(app.update(Message::Team(TeamMsg::ImpersonationStart(9))));
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));
    drop(app.update(overtime(&app)));
    app
}

/// It was opened on his card, for a list that the lead can change there.
#[tokio::test]
async fn the_form_on_the_card_of_a_member_is_not_on_their_overtime_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = page_of_wheatley(dir.path());
    type_adjustment(&mut app, Person::Member(9), ["10.01.2025", "2", "cake"]);
    assert_eq!(fields(&app).await, [""; 0]);
    let texts = shown(&app).await;
    assert!(texts.iter().any(|text| text == "space"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "+ Add Adjustment"));
    let said = said_by(&app, "Delete").await;
    assert!(said.is_empty(), "{said:?}");

    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    let on_card = fields(&app).await;
    assert!(on_card.iter().any(|text| text == "cake"), "{on_card:?}");
}

#[tokio::test]
async fn the_page_of_a_member_shows_the_year_of_the_page_and_the_card_this_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = page_of_wheatley(dir.path());
    let both = |texts: &[String]| ["moon", "space"].map(|one| texts.iter().any(|t| t == one));
    assert_eq!(both(&shown(&app).await), [false, true]);
    show_overtime_of(&mut app, 2024);
    overtime_arrives(&mut app, zero_year());
    assert_eq!(both(&shown(&app).await), [true, false]);
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    assert_eq!(both(&shown(&app).await), [false, true]);
}
