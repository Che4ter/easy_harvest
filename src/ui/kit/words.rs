//! Lines of text, each with its font, size and colour.

use iced::widget::text;
use iced::widget::text::{IntoFragment, Text};
use iced::{Color, Element, Font};

use crate::app::Message;
use crate::ui::theme::{
    BODY, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, HEADING, SMALL, TEXT_MUTED,
    TEXT_PRIMARY,
};

/// The heading of a section or a card.
pub(crate) fn section_heading<'a>(title: impl IntoFragment<'a>) -> Element<'a, Message> {
    line(title, FONT_SEMIBOLD, HEADING, TEXT_PRIMARY).into()
}

/// What a field below or beside it is for.
pub(crate) fn field_label<'a>(label: impl IntoFragment<'a>) -> Element<'a, Message> {
    line(label, FONT_MEDIUM, SMALL, TEXT_MUTED).into()
}

/// Small print: what explains or adds to something else.
pub(crate) fn caption<'a>(content: impl std::fmt::Display) -> Text<'a> {
    line(content.to_string(), FONT_REGULAR, SMALL, TEXT_MUTED)
}

/// Why something cannot be saved or loaded.
pub(crate) fn error_line<'a>(error: impl std::fmt::Display) -> Text<'a> {
    caption(error).color(DANGER)
}

/// What there is to say in the place of a list or of figures.
pub(crate) fn muted<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    line(content, FONT_REGULAR, BODY, TEXT_MUTED)
}

/// Plain text, like a note of the user.
pub(crate) fn body<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    line(content, FONT_REGULAR, BODY, TEXT_PRIMARY)
}

/// What a row of a list is about.
pub(crate) fn name<'a>(content: impl IntoFragment<'a>) -> Text<'a> {
    line(content, FONT_MEDIUM, BODY, TEXT_PRIMARY)
}

/// The figure of a row of a list.
pub(crate) fn amount<'a>(figure: impl IntoFragment<'a>, color: Color) -> Text<'a> {
    line(figure, FONT_SEMIBOLD, BODY, color)
}

fn line<'a>(content: impl IntoFragment<'a>, font: Font, size: f32, color: Color) -> Text<'a> {
    text(content).font(font).size(size).color(color)
}
