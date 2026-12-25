//! The day-view notice for a Harvest timer running since an earlier day.

use iced::widget::{container, row};
use iced::{Alignment, Element, Length};

use crate::app::{EasyHarvest, Message, NavMsg};

use super::kit::{caption, small_btn};
use super::theme::{ITEM_GAP, WARNING};

/// Nothing unless today is shown and a timer has been running since an earlier day.
pub(super) fn view(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let since = state
        .running_since
        .as_ref()
        .filter(|_| state.current_date == state.now.date())?;
    let label = format!(
        "Harvest timer running since {}: {} / {}",
        since.date.swiss(),
        since.project,
        since.task
    );
    let notice = container(
        row![
            caption(label).color(WARNING),
            small_btn("Go to that day", WARNING)
                .on_press(Message::Nav(NavMsg::DatePickerSelect(since.date))),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([6, 12]);
    Some(notice.into())
}
