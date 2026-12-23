//! A view as it is laid out and drawn in a window, for the tests: what the user can see.

use std::sync::RwLockWriteGuard;

use iced::advanced::graphics::text::{FontSystem, font_system};
use iced::advanced::renderer::Headless as _;
use iced::advanced::widget::{Id, Operation, Tree};
use iced::advanced::{Layout, layout, renderer};
use iced::{Color, Element, Pixels, Rectangle, Size, mouse, window};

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
    element: Element<'_, Message>,
    width: f32,
) -> Vec<(String, Rectangle)> {
    drawn_in(element, width).await.0
}

/// The rows of pixels of a window.
pub(super) type Picture = Vec<Vec<[u8; 3]>>;

/// The texts of `element` in a window of `width` and what it looks like without a graphics card.
pub(super) async fn drawn_in(
    element: Element<'_, Message>,
    width: f32,
) -> (Vec<(String, Rectangle)>, Picture) {
    drawn_at(element, Size::new(width, 720.0)).await
}

/// [`drawn_in`] in a window of `size`; a high one shows a whole page.
pub(super) async fn drawn_at(
    mut element: Element<'_, Message>,
    size: Size,
) -> (Vec<(String, Rectangle)>, Picture) {
    drop(fonts());
    let mut renderer = iced::Renderer::new(FONT_REGULAR, Pixels(16.0), Some("tiny-skia"))
        .await
        .unwrap();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, size);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let mut texts = Texts(Vec::new());
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut texts);

    let window = Rectangle::with_size(size);
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &window,
    );
    let Rectangle { width, height, .. } = window.snap().unwrap();
    let pixels = renderer.screenshot(Size::new(width, height), 1.0, Color::BLACK);
    let rows = pixels.chunks(pixels.len() / usize::try_from(height).unwrap());
    let picture = rows.map(|row| row.chunks(4).map(|p| [p[0], p[1], p[2]]).collect());
    (texts.0, picture.collect())
}

/// What `app` shows in a new window.
pub(super) async fn shown(app: &EasyHarvest) -> Vec<String> {
    let texts = texts_in(app.view(window::Id::unique()), 520.0).await;
    texts.into_iter().map(|(text, _)| text).collect()
}
