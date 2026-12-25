//! What words and controls stand on.

use iced::widget::{Column, Container, column, container, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length};

use super::caption;
use crate::app::Message;
use crate::ui::theme::{
    FIGURE, FONT_REGULAR, FONT_SEMIBOLD, LINE_GAP, PAGE_PADDING_END, SECTION_GAP, SMALL,
    SURFACE_RAISED,
};

/// A page that scrolls as a whole.
pub(crate) fn page(sections: Column<'_, Message>) -> Element<'_, Message> {
    let sections = sections.spacing(SECTION_GAP).padding(PAGE_PADDING_END);
    scrollable(sections).height(Length::Fill).into()
}

/// A row of a list with two lines of text.
pub(crate) fn list_row<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    let row = container(content).style(list_row_style);
    row.padding([10, 12]).width(Length::Fill)
}

/// A figure of the page with `subtitle` and its `label` below; those beside each other are
/// equally wide.
pub(crate) fn stat_chip(
    label: &str,
    value: String,
    subtitle: String,
    color: Color,
) -> Element<'_, Message> {
    container(
        column![
            text(value).font(FONT_SEMIBOLD).size(FIGURE).color(color),
            text(subtitle).font(FONT_REGULAR).size(SMALL).color(color),
            caption(label),
        ]
        .spacing(LINE_GAP)
        .align_x(Alignment::Center),
    )
    .style(list_row_style)
    .padding([10, 16])
    .center_x(Length::Fill)
    .into()
}

/// Standard `SURFACE_RAISED` container background with the given corner radius.
///
/// Nothing has a shadow: without a graphics card it is drawn wrongly
/// (`tests/software_renderer.rs`).
pub(crate) fn raised_container_style(radius: f32) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) fn card_style(_: &iced::Theme) -> container::Style {
    raised_container_style(10.0)
}

/// Card style with an additional coloured border — used for highlighted form cards.
pub(crate) fn card_style_bordered(border_color: Color) -> container::Style {
    let style = raised_container_style(10.0);
    let border = style.border.color(border_color).width(1.0);
    container::Style { border, ..style }
}

pub(crate) fn list_row_style(_: &iced::Theme) -> container::Style {
    raised_container_style(8.0)
}
