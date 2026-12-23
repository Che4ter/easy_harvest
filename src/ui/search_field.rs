//! The field that filters a list while the user types.

use iced::widget::{Space, container, stack, text_input};
use iced::{Element, Length, Padding};

use super::{delete_chip_btn, input_style};
use crate::app::Message;

/// A field with `text`, and a cross in it that empties it.
pub(super) fn search_field<'a>(
    placeholder: &'a str,
    text: &str,
    on_input: fn(String) -> Message,
) -> Element<'a, Message> {
    let input = text_input(placeholder, text)
        .on_input(on_input)
        .style(input_style)
        .size(13)
        // The cross is on the right.
        .padding(Padding::from([8, 10]).right(32));
    // Always there, so that the field keeps the focus when the cross appears.
    let clear: Element<Message> = if text.is_empty() {
        Space::new().into()
    } else {
        delete_chip_btn(on_input(String::new()))
    };
    let clear = container(clear)
        .align_right(Length::Fill)
        .center_y(Length::Fill)
        .padding(Padding::ZERO.right(6));
    stack![input, clear].into()
}
