//! What words and controls stand on. The colour of a surface is that of the outlines on the page:
//! see [`super::Ground`] for controls on a card.

use iced::widget::text::IntoFragment;
use iced::widget::{Column, Container, Space, column, container, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length};

use super::caption;
use crate::app::Message;
use crate::ui::theme::{
    ACCENT, FIGURE, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, LINE_GAP, PAGE_PADDING_END,
    SECTION_GAP, SMALL, SURFACE, SURFACE_RAISED, TEXT_MUTED, with_alpha,
};

/// A page that scrolls as a whole.
pub(crate) fn page(sections: Column<'_, Message>) -> Element<'_, Message> {
    let sections = sections.spacing(SECTION_GAP).padding(PAGE_PADDING_END);
    scrollable(sections).height(Length::Fill).into()
}

/// A block of a page with a form or several lines.
pub(crate) fn card<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    let card = container(content).style(card_style);
    card.padding(12).width(Length::Fill)
}

/// [`card`] with an orange border: it is there only now and wants to be seen.
pub(crate) fn accent_card<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    card(content).style(|_| card_style_bordered(ACCENT))
}

/// A row of a list with two lines of text.
pub(crate) fn list_row<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    let row = container(content).style(list_row_style);
    row.padding([10, 12]).width(Length::Fill)
}

/// A row of a list with one line of text, or as high as the button in it.
pub(crate) fn low_row<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    let row = container(content).style(list_row_style);
    row.padding([8, 12]).width(Length::Fill)
}

/// [`card`] on a card, darker than it.
pub(crate) fn inner_card<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    card(content).style(inner_style)
}

/// [`low_row`] on a card, darker than it.
pub(crate) fn inner_row<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    low_row(content).style(inner_style)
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

/// Small muted outline chip, e.g. "Manual" next to a card title.
pub(crate) fn badge<'a>(label: impl IntoFragment<'a>) -> Element<'a, Message> {
    badge_in(label, TEXT_MUTED)
}

/// [`badge`] that takes its place without being seen.
pub(crate) fn unseen_badge<'a>(label: impl IntoFragment<'a>) -> Element<'a, Message> {
    badge_in(label, Color::TRANSPARENT)
}

fn badge_in<'a>(label: impl IntoFragment<'a>, color: Color) -> Element<'a, Message> {
    container(text(label).font(FONT_MEDIUM).size(SMALL).color(color))
        .style(move |_: &iced::Theme| container::Style {
            border: Border {
                color: with_alpha(color, color.a * 0.5),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .padding([1, 6])
        .into()
}

/// The mark in front of a state: `color` says which.
pub(crate) fn dot<'a>(color: Color) -> Element<'a, Message> {
    let round = Border::default().rounded(4);
    let style = container::Style::default().background(color).border(round);
    container(Space::new())
        .style(move |_| style)
        .width(8)
        .height(8)
        .into()
}

/// What fits to the text in the field above it, as a list of [`super::suggestion`].
pub(crate) fn dropdown<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    let list = container(content).style(dropdown_container_style);
    list.width(Length::Fill)
}

/// [`dropdown`] with so many `rows` that they scroll; the page says how high it may be.
pub(crate) fn scrolled_dropdown(rows: Column<'_, Message>) -> Container<'_, Message> {
    let bar = scrollable::Scrollbar::new().width(4).scroller_width(4);
    let list = scrollable(rows.spacing(LINE_GAP));
    dropdown(list.direction(scrollable::Direction::Vertical(bar)))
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

fn card_style(_: &iced::Theme) -> container::Style {
    raised_container_style(10.0)
}

/// Card style with an additional coloured border — used for highlighted form cards.
fn card_style_bordered(border_color: Color) -> container::Style {
    let style = raised_container_style(10.0);
    let border = style.border.color(border_color).width(1.0);
    container::Style { border, ..style }
}

fn list_row_style(_: &iced::Theme) -> container::Style {
    raised_container_style(8.0)
}

/// Accent-tinted chip container — ACCENT background and border at the given opacity levels.
pub(crate) fn accent_chip_style(bg_alpha: f32, border_alpha: f32) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(with_alpha(ACCENT, bg_alpha))),
        border: Border {
            color: with_alpha(ACCENT, border_alpha),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

fn inner_style(_: &iced::Theme) -> container::Style {
    raised_container_style(8.0).background(SURFACE)
}

/// Suggestion dropdown container style — SURFACE bg, 8px radius, 1px border.
fn dropdown_container_style(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE)),
        border: Border {
            radius: 8.0.into(),
            color: Color {
                r: 0.165,
                g: 0.180,
                b: 0.231,
                a: 1.0,
            },
            width: 1.0,
        },
        ..Default::default()
    }
}
