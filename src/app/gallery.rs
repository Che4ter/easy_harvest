//! Pictures of the pages for a comparison before and after a rebuild, with the place of every
//! part. `scripts/gallery.sh` writes and compares them, and says what they do not show.
//!
//! What is on a picture must not change from run to run: the clock of the app stands still, and a
//! folder has the same name every time ([`folder`]).

use std::fmt::Write as _;
use std::path::PathBuf;

use iced::advanced::clipboard;
use iced::advanced::renderer::{Headless as _, Style};
use iced::advanced::widget::operation::TextInput;
use iced::advanced::widget::{Id, Operation};
use iced::{Event, Point, Rectangle, Renderer, Size, Theme, mouse, window};
use iced_runtime::user_interface::{Cache, State, UserInterface};

use super::drawn::new_renderer;
use super::view::app_theme;
use super::{EasyHarvest, Message};

/// The smallest window and a new one.
const WIDTHS: [u16; 2] = [480, 520];
/// Higher than every page, so nothing is hidden by scrolling.
const HEIGHT: f32 = 6000.0;
/// What a picture shows above the first and below the last text.
const MARGIN: f32 = 60.0;
/// Where the pictures go.
const TARGET: &str = "EASY_HARVEST_GALLERY";

/// A new folder that is called the same in every run, because pages show it. The script gives each
/// run a `TMPDIR` that is empty and also called the same.
pub(super) fn folder(name: &str) -> tempfile::TempDir {
    let folder = tempfile::Builder::new()
        .prefix(name)
        .rand_bytes(0)
        .tempdir();
    folder.unwrap_or_else(|e| panic!("start it with scripts/gallery.sh: {name}: {e}"))
}

/// Every part of a page in the order of drawing.
#[derive(Default)]
struct Parts {
    texts: Vec<Rectangle>,
    list: String,
}

impl Parts {
    fn add(&mut self, kind: &str, at: Rectangle, shown: &str) {
        let Rectangle {
            x,
            y,
            width,
            height,
        } = at;
        writeln!(
            self.list,
            "{kind} x {x:.2} y {y:.2} w {width:.2} h {height:.2} {shown:?}"
        )
        .unwrap();
    }
}

impl Operation for Parts {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn container(&mut self, _id: Option<&Id>, bounds: Rectangle) {
        self.add("box", bounds, "");
    }

    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        self.texts.push(bounds);
        self.add("text", bounds, text);
    }

    fn text_input(&mut self, _id: Option<&Id>, bounds: Rectangle, field: &mut dyn TextInput) {
        self.add("field", bounds, field.text());
    }
}

/// The page `app` shows, drawn again and again with the pointer in different places.
struct Sheet<'a> {
    window: UserInterface<'a, Message, Theme, Renderer>,
    renderer: Renderer,
    size: Size<u32>,
}

impl Sheet<'_> {
    /// Moves the pointer to `cursor`. Returns whether something can be clicked there.
    fn point(&mut self, cursor: mouse::Cursor) -> bool {
        let redraw = window::Event::RedrawRequested(std::time::Instant::now());
        let moved = cursor.position();
        let moved = moved.map(|position| Event::Mouse(mouse::Event::CursorMoved { position }));
        let events: Vec<_> = moved.into_iter().chain([Event::Window(redraw)]).collect();
        let (state, _) = self.window.update(
            &events,
            cursor,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        matches!(
            state,
            State::Updated {
                mouse_interaction: mouse::Interaction::Pointer,
                ..
            }
        )
    }

    fn pixels(&mut self, cursor: mouse::Cursor) -> Vec<u8> {
        let theme = app_theme();
        let style = Style {
            text_color: theme.palette().text,
        };
        self.window.draw(&mut self.renderer, &theme, &style, cursor);
        self.renderer
            .screenshot(self.size, 1.0, theme.palette().background)
    }

    /// `plain` with everything that can be clicked at one of `points` as it looks under the
    /// pointer.
    fn pointed(&mut self, plain: &[u8], points: impl Iterator<Item = Point>) -> Vec<u8> {
        let mut pointed = plain.to_vec();
        for cursor in points.map(mouse::Cursor::Available) {
            if !self.point(cursor) {
                continue;
            }
            let pixels = self.pixels(cursor);
            let all = pointed.chunks_mut(4).zip(plain.chunks(4));
            for ((to, before), after) in all.zip(pixels.chunks(4)) {
                if before != after {
                    to.copy_from_slice(after);
                }
            }
        }
        pointed
    }
}

/// Writes the page `app` shows as `<name>-<width>`: a picture, the list of its parts and, in a new
/// window, a picture of everything that can be clicked as it looks under the pointer.
pub(super) async fn save(app: &EasyHarvest, name: &str) {
    let Some(target) = std::env::var_os(TARGET).map(PathBuf::from) else {
        panic!("{TARGET} names no folder; use scripts/gallery.sh");
    };
    std::fs::create_dir_all(&target).unwrap();
    for width in WIDTHS {
        let mut renderer = new_renderer().await;
        let id = window::Id::unique();
        let mut parts = Parts::default();
        let highest = Size::new(f32::from(width), HEIGHT);
        UserInterface::build(app.view(id), highest, Cache::new(), &mut renderer)
            .operate(&renderer, &mut parts);
        let start = parts.texts.iter().map(|text| text.y);
        let end = parts.texts.iter().map(|text| text.y + text.height);
        let (start, end) = (start.fold(HEIGHT, f32::min), end.fold(0.0, f32::max));
        assert!(end + MARGIN < HEIGHT, "{name} does not fit: {end}");

        // As high as the page: a card in the middle of the window has no emptiness around it.
        let page = Size::new(f32::from(width), (end - start + 2.0 * MARGIN).round());
        let size = Rectangle::with_size(page).snap().unwrap();
        let mut window = UserInterface::build(app.view(id), page, Cache::new(), &mut renderer);
        let mut parts = Parts::default();
        window.operate(&renderer, &mut parts);
        let mut sheet = Sheet {
            window,
            renderer,
            size: Size::new(size.width, size.height),
        };
        let _is_button = sheet.point(mouse::Cursor::Unavailable);
        let plain = sheet.pixels(mouse::Cursor::Unavailable);
        let file = |end: &str| target.join(format!("{name}-{width}{end}"));
        std::fs::write(file(".ppm"), picture(&plain, sheet.size)).unwrap();
        std::fs::write(file(".txt"), parts.list).unwrap();
        if width == WIDTHS[1] {
            let points = parts.texts.iter().map(Rectangle::center);
            let pointed = sheet.pointed(&plain, points);
            std::fs::write(file("-pointer.ppm"), picture(&pointed, sheet.size)).unwrap();
        }
    }
}

/// Sends `messages`, does nothing of what follows from them, and saves the page.
pub(super) async fn save_after<const N: usize>(
    app: &mut EasyHarvest,
    name: &str,
    messages: [Message; N],
) {
    for message in messages {
        drop(app.update(message));
    }
    save(app, name).await;
}

/// `pixels` in the PPM format.
fn picture(pixels: &[u8], size: Size<u32>) -> Vec<u8> {
    let mut file = format!("P6\n{} {}\n255\n", size.width, size.height).into_bytes();
    for pixel in pixels.chunks(4) {
        file.extend_from_slice(&pixel[..3]);
    }
    file
}
