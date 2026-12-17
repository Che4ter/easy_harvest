//! The settings section for the update channel.

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element, Length};

use super::{
    FONT_MEDIUM, SECTION_GAP, caption, card_style, field_label, toggle_active_style,
    toggle_inactive_style,
};
use easy_harvest_core::state::settings::UpdateChannel;

use crate::app::{EasyHarvest, Message};

/// The "Receive test versions" toggle with its caption.
pub fn section(state: &EasyHarvest) -> Element<'_, Message> {
    let on = state.settings.update_channel == UpdateChannel::Test;
    let toggle = button(
        text(if on { "Enabled" } else { "Disabled" })
            .font(FONT_MEDIUM)
            .size(12),
    )
    .style(move |_, _: button::Status| {
        if on {
            toggle_active_style(6.0)
        } else {
            toggle_inactive_style(6.0)
        }
    })
    .padding([5, 14])
    .on_press(Message::TestVersionsToggled(!on));

    let content = row![
        column![
            field_label("Receive test versions"),
            caption("Test versions may be unfinished and can contain bugs."),
        ]
        .spacing(3)
        .width(Length::Fill),
        toggle,
    ]
    .align_y(Alignment::Center);

    container(column![content].spacing(SECTION_GAP))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}
