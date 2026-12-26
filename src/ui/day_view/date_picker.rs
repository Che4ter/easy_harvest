//! The month to choose a day from.

use super::super::kit::{field_label, name, nav_arrow_btn, section_heading};
use super::super::theme::{ACCENT, ITEM_GAP, LINE_GAP, SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY};
use super::band;
use crate::app::{EasyHarvest, Message, NavMsg};
use easy_harvest_core::show::month_name;
use easy_harvest_core::time::{Date, Weekday};
use iced::widget::{Space, button, column, container, row};
use iced::{Alignment, Color, Element, Length};

pub(super) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let today = state.now.date();
    let m = state.date_picker.month;
    let current = state.current_date;
    let year = m.year();
    let month = m.month();

    // An impossible month yields an empty grid.
    let (offset, days_in_month) = match (
        Date::month_start(year, month),
        Date::next_month_start(year, month),
    ) {
        (Some(first_day), Some(next_month)) => (
            first_day.weekday().days_from_monday(),
            // Always 28..=31; an impossible value yields an empty grid.
            u32::try_from(first_day.days_until(next_month)).unwrap_or(0),
        ),
        _ => (0, 0),
    };

    let header = header(year, month);

    // Weekday column headers
    let dow_cells: Vec<Element<Message>> = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .iter()
        .map(|d| {
            container(field_label(*d))
                .width(Length::FillPortion(1))
                .align_x(Alignment::Center)
                .into()
        })
        .collect();

    // Week rows
    let total_cells = offset + days_in_month;
    let num_weeks = total_cells.div_ceil(7);

    let week_rows: Vec<Element<Message>> = (0..num_weeks)
        .map(|week| {
            let cells: Vec<Element<Message>> = (0..7_u32)
                .map(|dow| {
                    let idx = week * 7 + dow;
                    if idx < offset || idx >= offset + days_in_month {
                        container(Space::new()).width(Length::FillPortion(1)).into()
                    } else {
                        day_cell(year, month, idx - offset + 1, today, current)
                    }
                })
                .collect();
            row(cells).spacing(LINE_GAP).into()
        })
        .collect();

    let weeks = column(week_rows).spacing(LINE_GAP);
    let grid = column![header, row(dow_cells), weeks].spacing(ITEM_GAP);

    band(grid).padding([10, 16]).into()
}

/// Builds the month header (previous / next arrows and month name) of the date picker.
fn header<'a>(year: i32, month: u32) -> Element<'a, Message> {
    row![
        nav_arrow_btn("‹").on_press(Message::Nav(NavMsg::DatePickerMonthPrev)),
        Space::new().width(Length::Fill),
        section_heading(format!("{} {year}", month_name(month))),
        Space::new().width(Length::Fill),
        nav_arrow_btn("›").on_press(Message::Nav(NavMsg::DatePickerMonthNext)),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Builds one day button of the date picker grid.
fn day_cell<'a>(
    year: i32,
    month: u32,
    day: u32,
    today: Date,
    current: Date,
) -> Element<'a, Message> {
    let Some(date) = Date::new(year, month, day) else {
        return container(Space::new()).width(Length::FillPortion(1)).into();
    };
    let is_selected = date == current;
    let is_today = date == today;
    let is_weekend = matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday);

    let txt_color = if is_selected {
        Color::WHITE
    } else if is_today {
        ACCENT
    } else if is_weekend {
        TEXT_MUTED
    } else {
        TEXT_PRIMARY
    };
    let bg = is_selected.then_some(ACCENT);
    let ring = is_today && !is_selected;

    button(
        container(name(day.to_string()).color(txt_color))
            .width(Length::Fill)
            .align_x(Alignment::Center),
    )
    .style(move |_, status: button::Status| button::Style {
        background: Some(iced::Background::Color(if let Some(c) = bg {
            c
        } else if matches!(status, button::Status::Hovered) {
            SURFACE_RAISED
        } else {
            Color::TRANSPARENT
        })),
        text_color: txt_color,
        border: iced::Border {
            color: if ring { ACCENT } else { Color::TRANSPARENT },
            width: if ring { 1.0 } else { 0.0 },
            radius: 6.0.into(),
        },
        ..Default::default()
    })
    .padding([4, 2])
    .width(Length::FillPortion(1))
    .on_press(Message::Nav(NavMsg::DatePickerSelect(date)))
    .into()
}
