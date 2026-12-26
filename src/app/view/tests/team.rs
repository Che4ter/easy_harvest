//! The cards of the team page in a new and in the smallest window.

use iced::{Size, window};

use crate::app::drawn::{all, draw, place, texts_of};
use crate::app::harvest_stub::{card_arrives, shown_card};
use crate::app::tests::team_member;
use crate::app::{EasyHarvest, Page, window_settings};

/// A team lead looks at Aperture Science: a name and the overtime of each member.
pub(super) fn team_page(dir: &std::path::Path, members: &[(&str, f64)]) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.page = Page::Team;
    app.settings.team_lead_mode = true;
    let members = (11..).zip(members);
    for (id, &(name, _)) in members.clone() {
        app.team_settings.members.push(team_member(id, name));
    }
    app.change_history(|_| {}).unwrap();
    for (id, &(_, overtime)) in members {
        card_arrives(&mut app, id, &[]);
        let less = shown_card(&app, id).unwrap().balance.total_balance;
        let list = &mut app
            .team_settings
            .member_mut(id)
            .unwrap()
            .overtime_adjustments;
        list.add(app.now.date(), overtime - less, "Cake".into());
    }
    app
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
    let drawn = draw(app.view(window::Id::unique()), window).await;
    assert_eq!(all(&drawn.texts, "Vacation remaining").len(), 5);
    // With the room below the last card, nothing is left to scroll to.
    assert!(!drawn.scrolls("Vacation remaining"));
}

/// Whatever the number: +1184.0h stands in its column like 0.0h.
#[tokio::test]
async fn the_figures_of_all_cards_stand_below_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let app = team_page(dir.path(), &[("Chell", 0.0), ("GLaDOS", 1184.0)]);
    let window = window_settings();
    for width in [window.size.width, window.min_size.unwrap().width] {
        let texts = texts_of(&app, width).await;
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
    let size = Size::new(width, 720.0);
    let drawn = draw(app.view(window::Id::unique()), size).await;
    let (texts, buttons) = (&drawn.texts, drawn.buttons("Impersonate"));
    assert_eq!(buttons.len(), 3);
    for (name, button) in ["Chell", long, &endless].into_iter().zip(&buttons) {
        let name = place(texts, name);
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
    let app = team_page(dir.path(), &[("GLaDOS", 0.0)]);
    let texts = texts_of(&app, 520.0).await;
    assert_eq!(all(&texts, "0.00d").len(), 1, "{texts:?}");
}
