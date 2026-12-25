//! The settings section for updates: the channel, or who manages them.

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Length};

use super::settings_view::card_switch;
use super::{FONT_REGULAR, caption, card_style, field_label};
use easy_harvest_core::state::settings::UpdateChannel;

use crate::app::{EasyHarvest, Message, UpdateState};

/// The "Receive test versions" toggle with its caption, or a note while updates are switched off.
pub(crate) fn section(state: &EasyHarvest) -> Element<'_, Message> {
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
    let label = if on { "Enabled" } else { "Disabled" };
    let toggle = card_switch(label, on, Message::TestVersionsToggled(!on));

    row![
        column![
            field_label("Receive test versions"),
            caption("Test versions may be unfinished and can contain bugs."),
        ]
        .spacing(2)
        .width(Length::Fill),
        toggle,
    ]
    .align_y(Alignment::Center)
    .into()
}
