//! What the user clicks or types into.

use iced::widget::text::{IntoFragment, Text};
use iced::widget::{Button, Row, Space, TextInput, button, row, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Pixels};

use crate::app::Message;
use crate::ui::theme::{
    ACCENT, BACKGROUND, BODY, DANGER, FONT_MEDIUM, FONT_SEMIBOLD, HEADING, ITEM_GAP, SMALL,
    SURFACE_HOVER, SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY, TITLE, with_alpha,
};

/// How high the text of every control is, whatever its size: with 2 px above and below a control is
/// 21 px high, with 4 px 25, with 8 px 33, with 10 px 37.
pub(crate) const CONTROL_LINE: Pixels = Pixels(17.0);

/// What a control stands on. On the page an outline and what is not chosen have the colour of a
/// card, so on a card they would not be seen.
#[derive(Clone, Copy)]
pub(crate) enum Ground {
    Page,
    Card,
}

/// The outline of a control on `ground`.
pub(crate) fn outline_color(ground: Ground) -> Color {
    match ground {
        Ground::Page => SURFACE_RAISED,
        Ground::Card => with_alpha(TEXT_MUTED, 0.5),
    }
}

/// What the page or the form is there for: white on orange.
pub(crate) fn primary_btn<'a>(label: impl IntoFragment<'a>) -> Button<'a, Message> {
    let label = text(label)
        .font(FONT_SEMIBOLD)
        .size(BODY)
        .color(Color::WHITE);
    control(label).style(accent_btn_style).padding([8, 18])
}

/// [`primary_btn`] beside a [`large_input`].
pub(crate) fn large_primary_btn<'a>(label: impl IntoFragment<'a>) -> Button<'a, Message> {
    let label = text(label)
        .font(FONT_SEMIBOLD)
        .size(HEADING)
        .color(Color::WHITE);
    control(label).style(accent_btn_style).padding([10, 20])
}

/// What else can be done beside [`large_primary_btn`]; seen only under the pointer.
pub(crate) fn large_quiet_btn<'a>(label: impl IntoFragment<'a>) -> Button<'a, Message> {
    let label = quiet(label, HEADING);
    control(label).style(ghost_btn_style).padding([10, 16])
}

/// Everything else that can be done, as high as [`primary_btn`].
pub(crate) fn outline_btn<'a>(label: impl IntoFragment<'a>, ground: Ground) -> Button<'a, Message> {
    outlined(quiet(label, SMALL), ground)
}

/// [`outline_btn`] with a `label` of another size or width.
pub(crate) fn outlined(label: Text<'_>, ground: Ground) -> Button<'_, Message> {
    let style = move |theme: &iced::Theme, status| {
        let style = outline_btn_style(theme, status);
        let border = style.border.color(outline_color(ground));
        button::Style { border, ..style }
    };
    control(label).style(style).padding([8, 12])
}

/// The button of a page that asks Harvest again.
pub(crate) fn refresh_btn<'a>(label: impl IntoFragment<'a>) -> Button<'a, Message> {
    ghost_btn(quiet(label, BODY))
}

/// What can be done with one row of a list, only 21 px high.
pub(crate) fn small_btn<'a>(label: impl IntoFragment<'a>, color: Color) -> Button<'a, Message> {
    let label = text(label).font(FONT_MEDIUM).size(SMALL).color(color);
    control(label).style(ghost_btn_style).padding([2, 8])
}

/// `‹` or `›` beside what a page or a list shows, one before or after it.
pub(crate) fn nav_arrow_btn<'a>(sign: impl IntoFragment<'a>) -> Button<'a, Message> {
    ghost_btn(quiet(sign, HEADING))
}

/// `‹ 2026 ›` at the top of a page; what the page has beside it is pushed behind.
pub(crate) fn year_switch<'a>(year: i32, previous: Message, next: Message) -> Row<'a, Message> {
    let title = text(year.to_string()).font(FONT_SEMIBOLD).size(TITLE);
    row![
        nav_arrow_btn("‹").on_press(previous),
        Space::new().width(ITEM_GAP),
        title.color(TEXT_PRIMARY),
        Space::new().width(ITEM_GAP),
        nav_arrow_btn("›").on_press(next),
    ]
    .align_y(Alignment::Center)
}

/// One of several answers of which one is chosen, or a switch.
pub(crate) fn toggle<'a>(
    label: impl IntoFragment<'a>,
    is_on: bool,
    ground: Ground,
    press: Message,
) -> Button<'a, Message> {
    toggle_of(text(label), is_on, ground, press).padding([4, 14])
}

/// [`toggle`] for many answers, which share the width of the page.
pub(crate) fn tab<'a>(
    label: impl IntoFragment<'a>,
    is_on: bool,
    ground: Ground,
    press: Message,
) -> Button<'a, Message> {
    toggle_of(text(label).align_x(Alignment::Center), is_on, ground, press)
        .padding([4, 6])
        .width(Length::Fill)
}

fn toggle_of(label: Text<'_>, is_on: bool, ground: Ground, press: Message) -> Button<'_, Message> {
    control(label.font(FONT_MEDIUM).size(SMALL))
        .style(move |_, _| {
            if is_on {
                return toggle_active_style(6.0);
            }
            let style = toggle_inactive_style(6.0);
            match ground {
                Ground::Page => style,
                Ground::Card => {
                    let border = style.border.color(outline_color(ground)).width(1.0);
                    button::Style { border, ..style }
                }
            }
        })
        .on_press(press)
}

/// A field to type into, as high as [`primary_btn`].
pub(crate) fn input<'a>(example: &str, value: &str) -> TextInput<'a, Message> {
    text_input(example, value)
        .style(input_style)
        .size(BODY)
        .line_height(CONTROL_LINE)
        .padding([8, 10])
}

/// The field of a form that is all the page shows, 37 px high.
pub(crate) fn large_input<'a>(example: &str, value: &str) -> TextInput<'a, Message> {
    input(example, value).size(HEADING).padding([10, 12])
}

/// A field in a list of them, as high as [`small_btn`].
pub(crate) fn small_input<'a>(example: &str, value: &str) -> TextInput<'a, Message> {
    input(example, value).size(SMALL).padding([2, 6])
}

/// The height a row keeps free for [`delete_chip_btn`], also when it has none.
pub(crate) const DELETE_CHIP_HEIGHT: f32 = 21.0;

/// The width a row keeps free for it, so that what stands before it is in one column.
pub(crate) const DELETE_CHIP_WIDTH: f32 = 23.0;

/// Small "×" delete button with DANGER hover.
pub(crate) fn delete_chip_btn(msg: Message) -> Element<'static, Message> {
    control(quiet("×", BODY))
        .style(|_, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered => with_alpha(DANGER, 0.15),
                _ => Color::TRANSPARENT,
            })),
            text_color: match status {
                button::Status::Hovered => DANGER,
                _ => TEXT_MUTED,
            },
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .padding([2, 7])
        .on_press(msg)
        .into()
}

/// A row of a [`super::dropdown`].
pub(crate) fn suggestion<'a>(content: impl Into<Element<'a, Message>>) -> Button<'a, Message> {
    let row = button(content).style(suggestion_btn_style);
    row.padding([8, 12]).width(Length::Fill)
}

/// The end of a form.
pub(crate) fn form_buttons<'a>(
    submit: Button<'a, Message>,
    cancel: Button<'a, Message>,
) -> Row<'a, Message> {
    row![submit, cancel]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center)
}

fn control(label: Text<'_>) -> Button<'_, Message> {
    button(label.line_height(CONTROL_LINE))
}

fn quiet<'a>(label: impl IntoFragment<'a>, size: f32) -> Text<'a> {
    text(label).font(FONT_MEDIUM).size(size).color(TEXT_MUTED)
}

/// A button that is seen only under the pointer.
fn ghost_btn(label: Text<'_>) -> Button<'_, Message> {
    control(label).style(ghost_btn_style).padding([4, 10])
}

pub(crate) fn input_style(theme: &iced::Theme, status: text_input::Status) -> text_input::Style {
    let palette = theme.extended_palette();
    let base = text_input::default(theme, status);
    text_input::Style {
        background: iced::Background::Color(BACKGROUND),
        border: Border {
            color: if matches!(status, text_input::Status::Focused { .. }) {
                ACCENT
            } else {
                palette.background.strong.color
            },
            width: 1.5,
            radius: 8.0.into(),
        },
        value: base.value,
        placeholder: base.placeholder,
        selection: base.selection,
        icon: base.icon,
    }
}

fn accent_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.85,
        button::Status::Pressed => 0.7,
        button::Status::Disabled => 0.35,
        button::Status::Active => 1.0,
    };
    button::Style {
        background: Some(iced::Background::Color(with_alpha(ACCENT, alpha))),
        text_color: Color::WHITE,
        border: Border {
            radius: 8.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn ghost_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(iced::Background::Color(match status {
            button::Status::Hovered => Color {
                r: SURFACE_RAISED.r + 0.04,
                g: SURFACE_RAISED.g + 0.04,
                b: SURFACE_RAISED.b + 0.04,
                a: 1.0,
            },
            _ => Color::TRANSPARENT,
        })),
        text_color: TEXT_MUTED,
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) fn outline_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered);
    button::Style {
        background: Some(iced::Background::Color(if hovered {
            Color {
                r: SURFACE_RAISED.r + 0.03,
                g: SURFACE_RAISED.g + 0.03,
                b: SURFACE_RAISED.b + 0.03,
                a: 1.0,
            }
        } else {
            Color::TRANSPARENT
        })),
        text_color: TEXT_MUTED,
        border: Border {
            color: SURFACE_RAISED,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub(crate) fn toggle_active_style(radius: f32) -> button::Style {
    button::Style {
        background: Some(iced::Background::Color(ACCENT)),
        text_color: Color::WHITE,
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) fn toggle_inactive_style(radius: f32) -> button::Style {
    button::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        text_color: TEXT_MUTED,
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn suggestion_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => SURFACE_HOVER,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            radius: 4.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_orange_button_that_is_off_does_not_look_like_one_that_works() {
        let theme = iced::Theme::Dark;
        let look = |status| accent_btn_style(&theme, status).background;
        assert_ne!(look(button::Status::Disabled), look(button::Status::Active));
    }
}
