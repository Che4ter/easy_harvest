use iced::Rectangle;

use super::*;
use crate::app::drawn::{shown, texts_in};
use easy_harvest_harvest::client::HarvestClient;

#[test]
fn an_update_this_copy_cannot_install_is_told_without_a_button() {
    let state = UpdateState::AvailableByHand {
        tag: "v1.13.0-beta.2".into(),
    };
    assert_eq!(
        update_text(&state).as_deref(),
        Some(
            "Version 1.13.0-beta.2 is available. This copy cannot update itself because its folder is write-protected. Ask your IT or install it by hand."
        )
    );
    assert_eq!(update_button(&state), None);
    assert!(update_banner(&state).is_some(), "the link is there");
}

#[test]
fn nothing_is_offered_while_updates_are_switched_off() {
    assert!(update_banner(&UpdateState::SwitchedOff).is_none());
}

/// A connected app that shows the settings.
fn settings_page(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.page = Page::Settings;
    let token = easy_harvest_core::secret::ApiToken::new("t");
    app.client = HarvestClient::for_stub(&token, "1", "http://127.0.0.1:9").ok();
    app
}

#[tokio::test]
async fn every_notice_is_drawn_and_one_that_can_be_closed_has_its_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let quiet = shown(&app).await;
    app.token_notice = Some("the store is locked".into());
    app.error_banner = Some("the entry was not saved".into());
    app.update_state = UpdateState::Available {
        tag: "v9.0.0".into(),
        assets: None,
    };
    let texts = shown(&app).await;
    for notice in [
        "the store is locked",
        "the entry was not saved",
        "Update available: v9.0.0",
    ] {
        assert!(!quiet.iter().any(|text| text == notice), "{quiet:?}");
        assert!(
            texts.iter().any(|text| text == notice),
            "{notice}: {texts:?}"
        );
    }
    assert!(!texts.iter().any(|text| text == "✕"), "{texts:?}");

    app.old_token_notice = Some("create a new token".into());
    let texts = shown(&app).await;
    for part in ["create a new token", "✕"] {
        assert!(texts.iter().any(|text| text == part), "{part}: {texts:?}");
    }
}

/// The settings say who looks after updates while the IT of the company does.
#[tokio::test]
async fn the_settings_show_who_manages_the_updates() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = settings_page(dir.path());
    let parts = ["Updates are managed by your IT.", "Receive test versions"];
    for (state, expected) in [
        (UpdateState::SwitchedOff, [true, false]),
        (UpdateState::Idle, [false, true]),
    ] {
        app.update_state = state;
        let texts = shown(&app).await;
        let found = parts.map(|part| texts.iter().any(|text| text == part));
        assert_eq!(found, expected, "{texts:?}");
    }
}

/// Smaller, the settings are cut off; a new window shows all pages on one line.
#[tokio::test]
async fn a_window_starts_large_enough_and_cannot_be_made_too_small() {
    let window = crate::app::window_settings();
    let smallest = window.min_size.unwrap();
    assert_eq!((smallest.width, smallest.height), (480.0, 480.0));
    let texts = texts_in(nav_bar(&Page::Day, true, false), window.size.width).await;
    let line = texts[0].1.y.to_bits();
    assert!(
        texts.iter().all(|(_, text)| text.y.to_bits() == line),
        "{texts:?}"
    );
}

/// Every label is as wide as in a wide window, on one line, inside the bar and beside the others.
#[tokio::test]
async fn all_navigation_buttons_are_fully_visible() {
    let window = crate::app::window_settings();
    let smallest = window.min_size.map_or(window.size.width, |s| s.width);
    for (is_team_lead, count) in [(false, 6), (true, 7)] {
        let bar = || nav_bar(&Page::Day, is_team_lead, false);
        let size = |(_, text): &(_, Rectangle)| (text.width.to_bits(), text.height.to_bits());
        let wide: Vec<_> = texts_in(bar(), 2000.0).await.iter().map(size).collect();
        assert_eq!(wide.len(), count);
        for width in [window.size.width, smallest] {
            let texts = texts_in(bar(), width).await;
            let case = format!("{width} wide, team lead {is_team_lead}: {texts:?}");
            assert_eq!(texts.iter().map(size).collect::<Vec<_>>(), wide, "{case}");
            for (i, (_, text)) in texts.iter().enumerate() {
                assert!(text.x >= 0.0 && text.x + text.width <= width, "{case}");
                let mut others = texts.iter().skip(i + 1);
                assert!(!others.any(|(_, other)| text.intersects(other)), "{case}");
            }
        }
    }
}
