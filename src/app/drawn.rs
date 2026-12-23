//! The texts of a view as it is laid out in a window, for the tests: what the user can read.

use std::sync::RwLockWriteGuard;

use iced::advanced::graphics::text::{FontSystem, font_system};
use iced::advanced::renderer::Headless as _;
use iced::advanced::widget::{Id, Operation, Tree};
use iced::advanced::{Layout, layout};
use iced::{Element, Pixels, Rectangle, Size, window};

use super::{EasyHarvest, Message};
use crate::ui::FONT_REGULAR;

/// The fonts text is drawn with, those of the app among them.
pub(super) fn fonts() -> RwLockWriteGuard<'static, FontSystem> {
    let mut fonts = font_system().write().unwrap();
    for font in crate::app::FONTS {
        fonts.load_font(font.into());
    }
    fonts
}

/// Collects every text of a view and where it is.
struct Texts(Vec<(String, Rectangle)>);

impl Operation for Texts {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        self.0.push((text.to_owned(), bounds));
    }
}

/// The texts of `element` in a window of `width`.
pub(super) async fn texts_in(
    mut element: Element<'_, Message>,
    width: f32,
) -> Vec<(String, Rectangle)> {
    drop(fonts());
    let renderer = iced::Renderer::new(FONT_REGULAR, Pixels(16.0), Some("tiny-skia"))
        .await
        .unwrap();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, Size::new(width, 720.0));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let mut texts = Texts(Vec::new());
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut texts);
    texts.0
}

/// What `app` shows in a new window.
pub(super) async fn shown(app: &EasyHarvest) -> Vec<String> {
    let texts = texts_in(app.view(window::Id::unique()), 520.0).await;
    texts.into_iter().map(|(text, _)| text).collect()
}
