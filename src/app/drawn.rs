//! A view as it is laid out and drawn in a window, for the tests: what the user can see.

use std::sync::RwLockWriteGuard;

use iced::advanced::graphics::text::{FontSystem, font_system};
use iced::advanced::renderer::Headless as _;
use iced::advanced::widget::operation::TextInput;
use iced::advanced::widget::{Id, Operation, Tree};
use iced::advanced::{Layout, clipboard, layout, renderer};
use iced::keyboard::{self, key};
use iced::{Color, Element, Event, Pixels, Rectangle, Size, mouse, window};
use iced_runtime::user_interface::{Cache, UserInterface};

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

pub(super) async fn new_renderer() -> iced::Renderer {
    drop(fonts());
    let renderer = iced::Renderer::new(FONT_REGULAR, Pixels(16.0), Some("tiny-skia"));
    renderer.await.unwrap()
}

/// Collects every text field of a view, by what it shows, and where it is.
struct Fields(Vec<(String, Rectangle)>);

impl Operation for Fields {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text_input(&mut self, _id: Option<&Id>, bounds: Rectangle, field: &mut dyn TextInput) {
        self.0.push((field.text().to_owned(), bounds));
    }
}

/// The messages `app` gets when the user clicks into the field that shows `text` and presses Enter.
pub(super) async fn enter_in(app: &EasyHarvest, text: &str) -> Vec<Message> {
    let mut renderer = new_renderer().await;
    let view = app.view(window::Id::unique());
    let size = Size::new(520.0, 1600.0);
    let mut window = UserInterface::build(view, size, Cache::new(), &mut renderer);
    let mut fields = Fields(Vec::new());
    window.operate(&renderer, &mut fields);
    let field = fields.0.iter().find(|(shown, _)| shown == text);
    let Some((_, bounds)) = field else {
        panic!("no field shows {text}: {:?}", fields.0);
    };
    let events = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key::Named::Enter),
            modified_key: keyboard::Key::Named(key::Named::Enter),
            physical_key: key::Physical::Code(key::Code::Enter),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: None,
            repeat: false,
        }),
    ];
    let mut messages = Vec::new();
    let cursor = mouse::Cursor::Available(bounds.center());
    let clipboard = &mut clipboard::Null;
    let _ = window.update(&events, cursor, &mut renderer, clipboard, &mut messages);
    messages
}

/// What each text field of `app` shows; a field does not tell its placeholder.
pub(super) async fn fields(app: &EasyHarvest) -> Vec<String> {
    let fields = fields_in(app, 520.0).await;
    fields.into_iter().map(|(shown, _)| shown).collect()
}

/// [`fields`] in a window of `width`, and where they are.
pub(super) async fn fields_in(app: &EasyHarvest, width: f32) -> Vec<(String, Rectangle)> {
    let mut renderer = new_renderer().await;
    let view = app.view(window::Id::unique());
    let size = Size::new(width, 1600.0);
    let mut window = UserInterface::build(view, size, Cache::new(), &mut renderer);
    let mut fields = Fields(Vec::new());
    window.operate(&renderer, &mut fields);
    fields.0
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

/// [`drawn_on`] in a window as high as a new one.
pub(super) async fn drawn_in(
    element: Element<'_, Message>,
    width: f32,
) -> (Vec<(String, Rectangle)>, Picture) {
    drawn_on(element, Size::new(width, 720.0)).await
}

/// [`drawn_in`] in a window of `size`; a high one shows a whole page.
pub(super) async fn drawn_on(
    mut element: Element<'_, Message>,
    size: Size,
) -> (Vec<(String, Rectangle)>, Picture) {
    let mut renderer = new_renderer().await;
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
    let row = pixels.len() / usize::try_from(height).unwrap();
    let rows = pixels.chunks(row);
    let picture = rows.map(|row| row.chunks(4).map(|p| [p[0], p[1], p[2]]).collect());
    (texts.0, picture.collect())
}

/// What `app` shows in a new window.
pub(super) async fn shown(app: &EasyHarvest) -> Vec<String> {
    let texts = texts_in(app.view(window::Id::unique()), 520.0).await;
    texts.into_iter().map(|(text, _)| text).collect()
}

/// Clicks on the first button `label` and sends what the click says.
pub(super) async fn click(app: &mut EasyHarvest, label: &str) {
    clicks(app, label, 1).await;
}

/// [`click`], and once more on the same point.
pub(super) async fn double_click(app: &mut EasyHarvest, label: &str) {
    clicks(app, label, 2).await;
}

async fn clicks(app: &mut EasyHarvest, label: &str, count: usize) {
    let mut renderer = new_renderer().await;
    let mut point = None;
    for _ in 0..count {
        let mut messages = Vec::new();
        {
            let view = app.view(window::Id::unique());
            let size = Size::new(520.0, 4000.0);
            let mut window = UserInterface::build(view, size, Cache::new(), &mut renderer);
            let mut texts = Texts(Vec::new());
            window.operate(&renderer, &mut texts);
            let point = *point.get_or_insert_with(|| {
                let found = texts.0.iter().find(|(text, _)| text == label);
                let (_, bounds) = found.unwrap_or_else(|| panic!("no {label}: {:?}", texts.0));
                bounds.center()
            });
            let events = [
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ];
            let cursor = mouse::Cursor::Available(point);
            let clipboard = &mut clipboard::Null;
            let _ = window.update(&events, cursor, &mut renderer, clipboard, &mut messages);
        }
        for message in messages {
            drop(app.update(message));
        }
    }
}
