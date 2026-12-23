use iced::advanced::renderer::Headless as _;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, layout};
use iced::{Pixels, Rectangle, Size};

use super::*;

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

/// Where the texts of `element` are in a window of `width`.
async fn texts_in(mut element: Element<'_, Message>, width: f32) -> Vec<Rectangle> {
    {
        let mut fonts = iced::advanced::graphics::text::font_system()
            .write()
            .unwrap();
        for font in crate::app::FONTS {
            fonts.load_font(font.into());
        }
    }
    let renderer = iced::Renderer::new(FONT_REGULAR, Pixels(16.0), Some("tiny-skia"))
        .await
        .unwrap();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, Size::new(width, 720.0));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let mut open = vec![Layout::new(&node)];
    let mut texts = Vec::new();
    while let Some(part) = open.pop() {
        if part.children().len() == 0 && part.bounds().height > 0.0 {
            texts.push(part.bounds());
        }
        open.extend(part.children());
    }
    texts
}

/// Every label is as wide as in a wide window, on one line, inside the bar and beside the others.
#[tokio::test]
async fn all_navigation_buttons_are_fully_visible() {
    let window = crate::app::window_settings();
    let smallest = window.min_size.map_or(window.size.width, |s| s.width);
    for (is_team_lead, count) in [(false, 6), (true, 7)] {
        let bar = || nav_bar(&Page::Day, is_team_lead, false);
        let size = |text: &Rectangle| (text.width.to_bits(), text.height.to_bits());
        let wide: Vec<_> = texts_in(bar(), 2000.0).await.iter().map(size).collect();
        assert_eq!(wide.len(), count);
        for width in [window.size.width, smallest] {
            let texts = texts_in(bar(), width).await;
            let case = format!("{width} wide, team lead {is_team_lead}: {texts:?}");
            assert_eq!(texts.iter().map(size).collect::<Vec<_>>(), wide, "{case}");
            for (i, text) in texts.iter().enumerate() {
                assert!(text.x >= 0.0 && text.x + text.width <= width, "{case}");
                let mut others = texts.iter().skip(i + 1);
                assert!(!others.any(|other| text.intersects(other)), "{case}");
            }
        }
    }
}
