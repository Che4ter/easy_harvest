//! The day-view notice for a Harvest timer running since an earlier day.

use iced::widget::{container, row, text};
use iced::{Alignment, Element, Length};

use crate::app::{EasyHarvest, Message, NavMsg};

use super::{FONT_REGULAR, WARNING, compact_ghost_btn};

/// Nothing unless today is shown and a timer has been running since an earlier day.
pub(super) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let Some(since) = state
        .running_since
        .as_ref()
        .filter(|_| state.current_date == state.now.date())
    else {
        return iced::widget::Space::new().into();
    };
    let label = format!(
        "Harvest timer running since {}: {} / {}",
        since.date.swiss(),
        since.project,
        since.task
    );
    container(
        row![
            text(label).font(FONT_REGULAR).size(12).color(WARNING),
            compact_ghost_btn("Go to that day", WARNING)
                .on_press(Message::Nav(NavMsg::DatePickerSelect(since.date))),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([6, 12])
    .into()
}
