use easy_harvest_core::show::{h_mm, month_abbr, percent};
use iced::alignment::Horizontal;
use iced::widget::{Space, column, row};
use iced::{Alignment, Color, Element, Length};

use super::kit::{
    Ground, amount, caption, list_row, muted, name, page, refresh_btn, stat_chip, tab, year_switch,
};
use super::{
    ACCENT, DANGER, ITEM_GAP, LINE_GAP, LIST_ROW_SPACING, SUCCESS, TEXT_MUTED, stacked_progress_bar,
};
use crate::app::{BillableMsg, BillableSummary, EasyHarvest, Message, Page};

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year_row = year_selector(state);
    let month_row = month_selector(state.billable.month);

    if state.is_loading(&Page::Billable) {
        return message_page(year_row, month_row, "Loading…");
    }

    let entries = &state.billable.entries;

    let Some(summary) = &state.billable.summary else {
        return message_page(year_row, month_row, "Not loaded.");
    };

    if entries.is_empty() {
        return message_page(year_row, month_row, "No entries for this period.");
    }

    let billable_pct = summary.billable_pct;
    let tint = pct_color(billable_pct);
    let summary_row = summary_chips(summary, tint);

    let rows: Vec<Element<Message>> = summary
        .projects
        .iter()
        .map(|(name, client, b, t)| project_row(name, client, *b, *t))
        .collect();

    page(column![
        year_row,
        month_row,
        summary_row,
        stacked_progress_bar(&[(billable_pct, tint)], 6),
        caption(format!(
            "{} of all hours are billable",
            percent(billable_pct, 1)
        )),
        column(rows).spacing(LIST_ROW_SPACING),
    ])
}

/// Builds the year selector row with the refresh button.
fn year_selector(state: &EasyHarvest) -> Element<'_, Message> {
    let can_refresh = !state.is_loading(&Page::Billable);
    let refresh = can_refresh.then_some(Message::Billable(BillableMsg::Refresh));
    year_switch(
        state.billable.year,
        Message::Billable(BillableMsg::YearPrev),
        Message::Billable(BillableMsg::YearNext),
    )
    .push(Space::new().width(Length::Fill))
    .push(refresh_btn("↻  Refresh").on_press_maybe(refresh))
    .into()
}

/// Builds the month tab row ("All" plus Jan to Dec).
fn month_selector<'a>(selected_month: Option<u32>) -> Element<'a, Message> {
    let all = tab(
        "All",
        selected_month.is_none(),
        Ground::Page,
        Message::Billable(BillableMsg::MonthClear),
    );
    let months = (1..=12).map(|month| {
        let select = Message::Billable(BillableMsg::MonthSelected(month));
        tab(
            month_abbr(month),
            selected_month == Some(month),
            Ground::Page,
            select,
        )
        .into()
    });
    row![all].extend(months).spacing(LINE_GAP).into()
}

/// Builds the page showing only the selectors and a muted status message.
fn message_page<'a>(
    year_row: Element<'a, Message>,
    month_row: Element<'a, Message>,
    message: &'a str,
) -> Element<'a, Message> {
    page(column![year_row, month_row, muted(message)])
}

/// Colour of a billable share and its progress bar.
fn pct_color(billable_pct: f64) -> Color {
    if billable_pct >= 0.8 {
        SUCCESS
    } else if billable_pct >= 0.5 {
        ACCENT
    } else {
        DANGER
    }
}

/// Builds the row of billable, non-billable and percentage chips.
fn summary_chips<'a>(summary: &BillableSummary, tint: Color) -> Element<'a, Message> {
    let billable_hours = summary.billable_hours;
    let non_billable_hours = summary.non_billable_hours;
    row![
        stat_chip(
            "Billable",
            h_mm(billable_hours),
            format!("({billable_hours:.2}h)"),
            ACCENT
        ),
        stat_chip(
            "Non-billable",
            h_mm(non_billable_hours),
            format!("({non_billable_hours:.2}h)"),
            TEXT_MUTED
        ),
        pct_chip(summary.billable_pct, tint),
    ]
    .spacing(ITEM_GAP)
    .into()
}

const HOURS_WIDTH: f32 = 120.0;

fn project_row<'a>(
    project: &str,
    client: &str,
    billable_h: f64,
    total_h: f64,
) -> Element<'a, Message> {
    let pct = if total_h > 0.0 {
        billable_h / total_h
    } else {
        0.0
    };
    let bar_color = pct_color(pct);
    let hours = format!("{} / {}", h_mm(billable_h), h_mm(total_h));
    let share = format!("{} billable", percent(pct, 0));
    list_row(
        column![
            row![
                column![name(project.to_owned()), caption(client)]
                    .spacing(LINE_GAP)
                    .width(Length::Fill),
                column![
                    amount(hours, ACCENT)
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                    caption(share)
                        .color(bar_color)
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                ]
                .spacing(LINE_GAP)
                .width(HOURS_WIDTH)
                .align_x(Alignment::End),
            ]
            .align_y(Alignment::Center),
            stacked_progress_bar(&[(pct, bar_color)], 4),
        ]
        .spacing(ITEM_GAP),
    )
    .into()
}

/// The billable share chip, laid out like the hour chips beside it so the
/// three line up in height.
fn pct_chip(pct: f64, color: Color) -> Element<'static, Message> {
    stat_chip(
        "Billable share",
        percent(pct, 1),
        "of all hours".to_owned(),
        color,
    )
}
