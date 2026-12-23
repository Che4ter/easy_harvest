//! The settings section for updates: the channel, or who manages them.

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element, Length};

use super::{
    FONT_MEDIUM, FONT_REGULAR, caption, card_style, field_label, toggle_active_style,
    toggle_inactive_style,
};
use easy_harvest_core::state::settings::UpdateChannel;

use crate::app::{EasyHarvest, Message, UpdateState};

/// The "Receive test versions" toggle with its caption, or a note while updates are switched off.
pub fn section(state: &EasyHarvest) -> Element<'_, Message> {
    let content = if matches!(state.update_state, UpdateState::SwitchedOff) {
        text("Updates are managed by your IT.")
            .font(FONT_REGULAR)
            .size(13)
            .into()
    } else {
        channel_toggle(state)
    };
    container(content)
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}

fn channel_toggle(state: &EasyHarvest) -> Element<'_, Message> {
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

    row![
        column![
            field_label("Receive test versions"),
            caption("Test versions may be unfinished and can contain bugs."),
        ]
        .spacing(3)
        .width(Length::Fill),
        toggle,
    ]
    .align_y(Alignment::Center)
    .into()
}
