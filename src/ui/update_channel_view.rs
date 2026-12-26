//! The settings section for updates: the channel, or who manages them.

use iced::widget::{column, row};
use iced::{Alignment, Element, Length};

use super::kit::{Ground, body, caption, card, field_label, toggle};
use super::theme::LINE_GAP;
use easy_harvest_core::state::settings::UpdateChannel;

use crate::app::{EasyHarvest, Message, UpdateState};

/// Said in the place of every offer while updates are switched off.
pub(crate) const MANAGED: &str = "Updates are managed by your IT.";

/// The "Receive test versions" toggle with its caption, or a note while updates are switched off.
pub(crate) fn section(state: &EasyHarvest) -> Element<'_, Message> {
    let content = if matches!(state.update_state, UpdateState::SwitchedOff) {
        body(MANAGED).into()
    } else {
        channel_toggle(state)
    };
    card(content).into()
}

fn channel_toggle(state: &EasyHarvest) -> Element<'_, Message> {
    let on = state.settings.update_channel == UpdateChannel::Test;
    let label = if on { "Enabled" } else { "Disabled" };
    let pressed = Message::TestVersionsToggled(!on);
    let switch = toggle(label, on, Ground::Card, pressed);

    row![
        column![
            field_label("Receive test versions"),
            caption("Test versions may be unfinished and can contain bugs."),
        ]
        .spacing(LINE_GAP)
        .width(Length::Fill),
        switch,
    ]
    .align_y(Alignment::Center)
    .into()
}
