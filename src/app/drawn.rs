//! A view as it is laid out and drawn in a window, for the tests: what the user can see.

use std::sync::RwLockWriteGuard;

use iced::advanced::graphics::text::{FontSystem, font_system};
use iced::advanced::renderer::Headless as _;
use iced::advanced::widget::operation::{Scrollable, TextInput};
use iced::advanced::widget::{Id, Operation, Tree};
use iced::advanced::{Layout, clipboard, layout, renderer};
use iced::keyboard::{self, key};
use iced::{Color, Element, Event, Pixels, Rectangle, Size, Vector, mouse, window};
use iced_runtime::user_interface::{Cache, UserInterface};

use super::{EasyHarvest, Message};
use crate::ui::theme::FONT_REGULAR;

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

/// What the pages leave between two things in a row, 8 px, less the rounding of the layout.
pub(super) const BETWEEN: f32 = 7.5;

/// Collects every text, field, box and scrollable of a view and where it is. Buttons, containers,
/// rows and columns are all boxes to iced.
#[derive(Default)]
struct Parts {
    texts: Vec<(String, Rectangle)>,
    /// For each of `texts` the boxes around it, from the innermost one out.
    around: Vec<Vec<Rectangle>>,
    fields: Vec<(String, Rectangle)>,
    boxes: Vec<Rectangle>,
    /// What is seen and what there is.
    scrollables: Vec<(Rectangle, Rectangle)>,
    /// The boxes around what is reported now.
    open: Vec<Rectangle>,
    last: Option<Rectangle>,
}

impl Operation for Parts {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let depth = self.open.len();
        self.open.extend(self.last.take());
        operate(self);
        self.open.truncate(depth);
    }

    fn container(&mut self, _id: Option<&Id>, bounds: Rectangle) {
        self.boxes.push(bounds);
        self.last = Some(bounds);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.scrollables.push((bounds, content_bounds));
        self.last = None;
    }

    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        self.texts.push((text.to_owned(), bounds));
        self.around.push(self.open.iter().rev().copied().collect());
    }

    fn text_input(&mut self, _id: Option<&Id>, bounds: Rectangle, field: &mut dyn TextInput) {
        self.fields.push((field.text().to_owned(), bounds));
    }
}

/// Where the texts that are `wanted` are.
pub(super) fn all(texts: &[(String, Rectangle)], wanted: &str) -> Vec<Rectangle> {
    let found = texts.iter().filter(|(text, _)| text == wanted);
    found.map(|(_, at)| *at).collect()
}

/// Where the first text that is `wanted` is.
pub(super) fn place(texts: &[(String, Rectangle)], wanted: &str) -> Rectangle {
    let found = all(texts, wanted).first().copied();
    found.unwrap_or_else(|| panic!("no {wanted}: {texts:?}"))
}

/// Whether `at` leaves `margin` or more to the right edge of a window of `width`.
pub(super) fn room_on_the_right(at: Rectangle, margin: f32, width: f32) -> bool {
    at.x + at.width <= width - margin + 0.5
}

/// A view as it is laid out and drawn.
pub(super) struct Drawn {
    pub(super) texts: Vec<(String, Rectangle)>,
    pub(super) picture: Picture,
    around: Vec<Vec<Rectangle>>,
    /// What each text field shows, where it is and where the text in it has room.
    pub(super) fields: Vec<(String, Rectangle, Rectangle)>,
    boxes: Vec<Rectangle>,
    scrollables: Vec<(Rectangle, Rectangle)>,
}

impl Drawn {
    /// The box of the button around the text `at`: the innermost one that is higher than the text.
    /// iced does not tell a button from any other box, so this is right only for a button with one
    /// line of text, directly in it, and room above and below. Without that room the box is one
    /// around the button: [`Self::buttons`] refuses it if it holds a second text, but not if it
    /// holds none. A content that is itself higher than the text is taken for the button.
    fn button_around(&self, at: usize) -> Option<Rectangle> {
        let bounds = self.texts[at].1;
        let higher = |around: &&Rectangle| around.height > bounds.height + 0.5;
        self.around[at].iter().find(higher).copied()
    }

    /// How many texts stand in the box `around`.
    fn texts_in_box(&self, around: Rectangle) -> usize {
        let holding = self.around.iter().filter(|boxes| boxes.contains(&around));
        holding.count()
    }

    /// The buttons that say `label`.
    pub(super) fn buttons(&self, label: &str) -> Vec<Rectangle> {
        let texts = self.texts.iter().enumerate();
        let found = texts.filter(|(_, (text, _))| text == label);
        let button = |(at, (text, _)): (usize, &(String, Rectangle))| {
            let found = self.button_around(at);
            let found = found.unwrap_or_else(|| panic!("no button around {text}"));
            let texts = self.texts_in_box(found);
            assert_eq!(texts, 1, "no button of its own around {text}: {found:?}");
            found
        };
        found.map(button).collect()
    }

    /// The first button that says `label`.
    pub(super) fn button(&self, label: &str) -> Rectangle {
        let found = self.buttons(label).first().copied();
        found.unwrap_or_else(|| panic!("no {label}: {:?}", self.texts))
    }

    /// The controls, line by line from the top and from the left: each field, and each box higher
    /// than the only text in it. A line without a second control is left out, and so is a button
    /// without padding above and below its text, like the links of the setup.
    pub(super) fn control_rows(&self) -> Vec<Vec<(&str, Rectangle)>> {
        let fields = self.fields.iter().map(|(_, at, _)| ("field", *at));
        let buttons = self.texts.iter().enumerate().filter_map(|(at, (text, _))| {
            let around = self.button_around(at)?;
            let has_field = self.fields.iter().any(|(_, f, _)| around.intersects(f));
            (self.texts_in_box(around) == 1 && !has_field).then_some((text.as_str(), around))
        });
        let mut controls: Vec<_> = fields.chain(buttons).collect();
        controls.sort_by(|(_, a), (_, b)| a.center_y().total_cmp(&b.center_y()));
        let level = |(_, a): &(&str, Rectangle), (_, b): &(&str, Rectangle)| {
            (a.center_y() - b.center_y()).abs() < a.height.min(b.height) / 2.0
        };
        let mut rows: Vec<Vec<_>> = controls.chunk_by(level).map(<[_]>::to_vec).collect();
        rows.retain(|row| row.len() > 1);
        for row in &mut rows {
            row.sort_by(|(_, a), (_, b)| a.x.total_cmp(&b.x));
        }
        rows
    }

    /// The boxes around the first text `wanted`, from the innermost one out.
    pub(super) fn around(&self, wanted: &str) -> &[Rectangle] {
        let found = self.texts.iter().position(|(text, _)| text == wanted);
        &self.around[found.unwrap_or_else(|| panic!("no {wanted}: {:?}", self.texts))]
    }

    /// The card around the first text with `part`: the widest box around it that is narrower than
    /// a window of `width`.
    pub(super) fn card(&self, part: &str, width: f32) -> Rectangle {
        let found = self.texts.iter().position(|(text, _)| text.contains(part));
        let at = found.unwrap_or_else(|| panic!("no {part}: {:?}", self.texts));
        let narrower = |around: &&Rectangle| around.width < width - 0.5;
        *self.around[at].iter().rfind(narrower).unwrap()
    }

    /// The buttons and whatever else is a box.
    pub(super) fn boxes(&self) -> &[Rectangle] {
        &self.boxes
    }

    /// What is seen of the innermost list around the text `wanted`, and what there is of it.
    pub(super) fn list_around(&self, wanted: &str) -> (Rectangle, Rectangle) {
        let at = place(&self.texts, wanted).center();
        let around = self.scrollables.iter().filter(|(_, all)| all.contains(at));
        let innermost = around.min_by(|(a, _), (b, _)| a.height.total_cmp(&b.height));
        *innermost.unwrap_or_else(|| panic!("no list around {wanted}"))
    }

    /// Whether the innermost list around the text `wanted` has more than it shows.
    pub(super) fn scrolls(&self, wanted: &str) -> bool {
        let (seen, all) = self.list_around(wanted);
        all.height > seen.height + 0.5
    }
}

/// Where the text of the field at `bounds` has room: the first part of its layout. The innermost
/// match, so that a stack of the field and a cross over it is not taken for the field.
fn inner(layout: Layout<'_>, bounds: Rectangle) -> Option<Rectangle> {
    let deeper = layout.children().find_map(|child| inner(child, bounds));
    deeper.or_else(|| {
        let text = layout.children().next()?;
        (layout.bounds() == bounds).then(|| text.bounds())
    })
}

/// Where the first button `label` of the page is, in a new window that shows all of it.
pub(super) async fn button_of(app: &EasyHarvest, label: &str) -> Rectangle {
    let view = app.view(window::Id::unique());
    draw(view, Size::new(520.0, 6000.0)).await.button(label)
}

/// The messages `app` gets when the user clicks into the field that shows `text` and presses Enter.
pub(super) async fn enter_in(app: &EasyHarvest, text: &str) -> Vec<Message> {
    let enter = keyboard::Key::Named(key::Named::Enter);
    press_in(app, text, enter, key::Code::Enter).await
}

/// [`enter_in`] with any key; the window is high enough for a whole page.
pub(super) async fn press_in(
    app: &EasyHarvest,
    text: &str,
    key: keyboard::Key,
    code: key::Code,
) -> Vec<Message> {
    let mut renderer = new_renderer().await;
    let view = app.view(window::Id::unique());
    let size = Size::new(520.0, 9000.0);
    let mut window = UserInterface::build(view, size, Cache::new(), &mut renderer);
    let mut parts = Parts::default();
    window.operate(&renderer, &mut parts);
    let field = parts.fields.iter().find(|(shown, _)| shown == text);
    let Some((_, bounds)) = field else {
        panic!("no field shows {text}: {:?}", parts.fields);
    };
    let typed = match &key {
        keyboard::Key::Character(typed) => Some(typed.clone()),
        _ => None,
    };
    let events = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: key::Physical::Code(code),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: typed,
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
    let mut parts = Parts::default();
    window.operate(&renderer, &mut parts);
    parts.fields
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
    element: Element<'_, Message>,
    size: Size,
) -> (Vec<(String, Rectangle)>, Picture) {
    let drawn = draw(element, size).await;
    (drawn.texts, drawn.picture)
}

/// [`drawn_on`] with everything that is known about the view.
pub(super) async fn draw(mut element: Element<'_, Message>, size: Size) -> Drawn {
    let mut renderer = new_renderer().await;
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, size);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let mut parts = Parts::default();
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut parts);
    let fields = parts.fields.into_iter().map(|(shown, at)| {
        let text = inner(Layout::new(&node), at).unwrap();
        (shown, at, text)
    });
    let fields = fields.collect();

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
    Drawn {
        texts: parts.texts,
        picture: picture.collect(),
        around: parts.around,
        fields,
        boxes: parts.boxes,
        scrollables: parts.scrollables,
    }
}

/// A window that stays while the app changes, so that a field keeps what iced knows of it: its
/// focus and cursor, by its place among its neighbours.
pub(super) struct Typing {
    renderer: iced::Renderer,
    cache: Cache,
}

impl Typing {
    const SIZE: Size = Size::new(520.0, 6000.0);

    pub(super) async fn new() -> Self {
        Self {
            renderer: new_renderer().await,
            cache: Cache::new(),
        }
    }

    /// Lays out what `app` shows now, sends `events` and gives the fields and what was said.
    fn send(
        &mut self,
        app: &EasyHarvest,
        events: &[Event],
        cursor: mouse::Cursor,
    ) -> (Vec<(String, Rectangle)>, Vec<Message>) {
        let view = app.view(window::Id::unique());
        let cache = std::mem::take(&mut self.cache);
        let mut window = UserInterface::build(view, Self::SIZE, cache, &mut self.renderer);
        let mut messages = Vec::new();
        let clipboard = &mut clipboard::Null;
        let _ = window.update(events, cursor, &mut self.renderer, clipboard, &mut messages);
        let mut parts = Parts::default();
        window.operate(&self.renderer, &mut parts);
        self.cache = window.into_cache();
        (parts.fields, messages)
    }

    /// What each field shows now.
    pub(super) fn fields(&mut self, app: &EasyHarvest) -> Vec<String> {
        let (fields, _) = self.send(app, &[], mouse::Cursor::Unavailable);
        fields.into_iter().map(|(shown, _)| shown).collect()
    }

    /// Clicks at the end of the one field that shows `text`.
    pub(super) fn click_into(&mut self, app: &EasyHarvest, text: &str) {
        let (fields, _) = self.send(app, &[], mouse::Cursor::Unavailable);
        let found: Vec<_> = fields.iter().filter(|(shown, _)| shown == text).collect();
        let [(_, at)] = found[..] else {
            panic!("not one field shows {text:?}: {fields:?}");
        };
        let end = iced::Point::new(at.x + at.width - 3.0, at.center_y());
        let events = [
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        self.send(app, &events, mouse::Cursor::Available(end));
    }

    /// Presses the key of `letter`; the field that has the focus says what it has now.
    pub(super) fn type_letter(&mut self, app: &mut EasyHarvest, letter: &str) {
        let key = keyboard::Key::Character(letter.into());
        let press = Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: key::Physical::Code(key::Code::KeyA),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: Some(letter.into()),
            repeat: false,
        });
        let (_, messages) = self.send(app, &[press], mouse::Cursor::Unavailable);
        for message in messages {
            drop(app.update(message));
        }
    }
}

/// The texts of the page in a new window of `width`.
pub(super) async fn texts_of(app: &EasyHarvest, width: f32) -> Vec<(String, Rectangle)> {
    texts_in(app.view(window::Id::unique()), width).await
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
        for message in click_at(app, &mut renderer, label, &mut point) {
            drop(app.update(message));
        }
    }
}

/// What a click on the first button `label` says; nothing from one that is switched off.
pub(super) async fn said_by(app: &EasyHarvest, label: &str) -> Vec<Message> {
    click_at(app, &mut new_renderer().await, label, &mut None)
}

/// Clicks at `point`, at first where the text `label` is.
fn click_at(
    app: &EasyHarvest,
    renderer: &mut iced::Renderer,
    label: &str,
    point: &mut Option<iced::Point>,
) -> Vec<Message> {
    let view = app.view(window::Id::unique());
    let size = Size::new(520.0, 4000.0);
    let mut window = UserInterface::build(view, size, Cache::new(), renderer);
    let mut parts = Parts::default();
    window.operate(renderer, &mut parts);
    let point = *point.get_or_insert_with(|| place(&parts.texts, label).center());
    let events = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let mut messages = Vec::new();
    let cursor = mouse::Cursor::Available(point);
    let clipboard = &mut clipboard::Null;
    let _ = window.update(&events, cursor, renderer, clipboard, &mut messages);
    messages
}
