//! The cards of the team page in a new and in the smallest window.

use iced::{Rectangle, window};

use crate::app::drawn::texts_in;
use crate::app::team::TeamMemberStats;
use crate::app::tests::{team_member, zero_balance, zero_holiday_stats};
use crate::app::{EasyHarvest, Page, window_settings};

/// A team lead looks at Aperture Science: a name and the overtime of each member.
pub(super) fn team_page(dir: &std::path::Path, members: &[(&str, f64)]) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.page = Page::Team;
    app.settings.team_lead_mode = true;
    for (id, &(name, overtime)) in (11..).zip(members) {
        app.team_settings.members.push(team_member(id, name));
        let mut stats = TeamMemberStats::default();
        let mut balance = zero_balance();
        balance.total_balance = overtime;
        stats.year_balance = Some(balance);
        stats.holiday_stats = Some(zero_holiday_stats());
        app.team.stats.insert(id, stats);
    }
    app
}

async fn texts(app: &EasyHarvest, width: f32) -> Vec<(String, Rectangle)> {
    texts_in(app.view(window::Id::unique()), width).await
}

/// The bounds of the texts that are `wanted`.
fn all(texts: &[(String, Rectangle)], wanted: &str) -> Vec<Rectangle> {
    let wanted = texts.iter().filter(|(text, _)| text == wanted);
    wanted.map(|(_, bounds)| *bounds).collect()
}

#[tokio::test]
async fn five_cards_fit_into_a_new_window() {
    let dir = tempfile::tempdir().unwrap();
    let team = [
        ("Chell", 16.8),
        ("Wheatley", -46.0),
        ("Cave Johnson", 50.8),
        ("Caroline", 33.1),
        ("GLaDOS", 1184.0),
    ];
    let app = team_page(dir.path(), &team);
    let window = window_settings().size;
    let texts = texts(&app, window.width).await;
    let last = all(&texts, "Vacation remaining")[4];
    // The padding of the card and that of the page.
    let end = last.y + last.height + 12.0 + 12.0;
    assert!(end <= window.height, "{end}");
}

/// Whatever the number: +1184.0h stands in its column like 0.0h.
#[tokio::test]
async fn the_figures_of_all_cards_stand_below_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let app = team_page(dir.path(), &[("Chell", 0.0), ("GLaDOS", 1184.0)]);
    let window = window_settings();
    for width in [window.size.width, window.min_size.unwrap().width] {
        let texts = texts(&app, width).await;
        let columns = ["Overtime", "Vacation booked", "Vacation remaining"].map(|label| {
            // The first "Overtime" is the page in the navigation.
            let cards = all(&texts, label).split_off(usize::from(label == "Overtime"));
            assert_eq!(cards.len(), 2, "{label}");
            assert_eq!(cards[0].x, cards[1].x, "{label}");
            cards[0].x
        });
        let steps = [columns[1] - columns[0], columns[2] - columns[1]];
        assert!((steps[0] - steps[1]).abs() < 0.1, "{columns:?}");
        let number = all(&texts, "+1184.00h")[0];
        assert!(number.x + number.width < columns[1], "{number:?}");
    }
}

#[tokio::test]
async fn a_long_name_wraps_beside_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let long = "Genetic Lifeform and Disk Operating System, formerly Caroline of Aperture Science";
    let endless = "Wheatley".repeat(12);
    let app = team_page(dir.path(), &[("Chell", 1.0), (long, 1.0), (&endless, 1.0)]);
    let width = window_settings().min_size.unwrap().width;
    let texts = texts(&app, width).await;
    let buttons = all(&texts, "Impersonate");
    assert_eq!(buttons.len(), 3);
    for (name, button) in ["Chell", long, &endless].into_iter().zip(&buttons) {
        let name = all(&texts, name)[0];
        assert_eq!(button.x, buttons[0].x, "the button stays");
        assert_eq!(
            (button.width, button.height),
            (buttons[0].width, buttons[0].height)
        );
        assert!(name.x + name.width < button.x, "{name:?} {button:?}");
        let is_beside = name.y < button.y + button.height && button.y < name.y + name.height;
        assert!(is_beside, "{name:?} {button:?}");
    }
}

/// The sum of no booking is -0.
#[tokio::test]
async fn no_vacation_has_no_sign() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = team_page(dir.path(), &[("GLaDOS", 0.0)]);
    let stats = app.team.stats.get_mut(&11).unwrap();
    stats.holiday_stats.as_mut().unwrap().days_taken = -0.0;
    let texts = texts(&app, 520.0).await;
    assert_eq!(all(&texts, "0.0d").len(), 1, "{texts:?}");
}
