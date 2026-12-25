use iced::alignment::Horizontal;
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Color, Element, Length};

use super::{
    ACCENT, DANGER, Decimals, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING,
    PAGE_PADDING_END, SECTION_GAP, SUCCESS, TEXT_MUTED, TEXT_PRIMARY, caption, format_hhmm,
    list_row_style, nav_arrow_btn, percent, progress_bar, refresh_btn, stat_chip,
    toggle_active_style, toggle_inactive_style,
};
use crate::app::{BillableMsg, BillableSummary, EasyHarvest, Message, Page};

/// Month abbreviations for the month selector.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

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

    scrollable(
        column![
            year_row,
            month_row,
            summary_row,
            progress_bar(billable_pct, tint, 6),
            caption(format!(
                "{} of all hours are billable",
                percent(billable_pct, Decimals::One)
            )),
            column(rows).spacing(LIST_ROW_SPACING),
        ]
        .spacing(SECTION_GAP)
        .padding(PAGE_PADDING_END),
    )
    .height(Length::Fill)
    .into()
}

/// Builds the year selector row with the refresh button.
fn year_selector(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.billable.year;

    row![
        nav_arrow_btn("‹").on_press(Message::Billable(BillableMsg::YearPrev)),
        Space::new().width(10).height(10),
        text(year.to_string())
            .font(FONT_SEMIBOLD)
            .size(18)
            .color(TEXT_PRIMARY),
        Space::new().width(10).height(10),
        nav_arrow_btn("›").on_press(Message::Billable(BillableMsg::YearNext)),
        Space::new().width(Length::Fill),
        refresh_btn("↻  Refresh").on_press_maybe(if state.is_loading(&Page::Billable) {
            None
        } else {
            Some(Message::Billable(BillableMsg::Refresh))
        }),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Builds the month tab row ("All" plus Jan to Dec).
fn month_selector<'a>(selected_month: Option<u32>) -> Element<'a, Message> {
    let month_cells: Vec<Element<Message>> = std::iter::once({
        let active = selected_month.is_none();
        month_tab_btn("All", active, Message::Billable(BillableMsg::MonthClear))
    })
    .chain((1_u32..).zip(MONTHS).map(|(m, abbr)| {
        let active = selected_month == Some(m);
        month_tab_btn(
            abbr,
            active,
            Message::Billable(BillableMsg::MonthSelected(m)),
        )
    }))
    .collect();
    row(month_cells).spacing(2).into()
}

/// Builds the page showing only the selectors and a muted status message.
fn message_page<'a>(
    year_row: Element<'a, Message>,
    month_row: Element<'a, Message>,
    message: &'a str,
) -> Element<'a, Message> {
    scrollable(
        column![
            year_row,
            month_row,
            text(message).font(FONT_REGULAR).size(13).color(TEXT_MUTED),
        ]
        .spacing(SECTION_GAP)
        .padding(PAGE_PADDING_END),
    )
    .height(Length::Fill)
    .into()
}

/// Colour of the billable percentage chip and progress bar.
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
            format_hhmm(billable_hours),
            format!("({billable_hours:.1}h)"),
            ACCENT
        ),
        Space::new().width(8).height(8),
        stat_chip(
            "Non-billable",
            format_hhmm(non_billable_hours),
            format!("({non_billable_hours:.1}h)"),
            TEXT_MUTED
        ),
        Space::new().width(8).height(8),
        pct_chip(summary.billable_pct, tint),
    ]
    .into()
}

fn project_row<'a>(
    name: &str,
    client: &str,
    billable_h: f64,
    total_h: f64,
) -> Element<'a, Message> {
    let pct = if total_h > 0.0 {
        billable_h / total_h
    } else {
        0.0
    };
    let bar_color = if pct >= 0.8 {
        SUCCESS
    } else if pct >= 0.5 {
        ACCENT
    } else {
        DANGER
    };

    container(
        column![
            row![
                column![
                    text(name.to_owned())
                        .font(FONT_MEDIUM)
                        .size(13)
                        .color(TEXT_PRIMARY),
                    caption(client.to_owned()),
                ]
                .spacing(2)
                .width(Length::Fill),
                column![
                    text(format!(
                        "{} / {}",
                        format_hhmm(billable_h),
                        format_hhmm(total_h)
                    ))
                    .font(FONT_SEMIBOLD)
                    .size(13)
                    .color(ACCENT)
                    .width(Length::Fill)
                    .align_x(Horizontal::Right),
                    text(format!("{} billable", percent(pct, Decimals::Zero)))
                        .font(FONT_REGULAR)
                        .size(12)
                        .color(bar_color)
                        .width(Length::Fill)
                        .align_x(Horizontal::Right),
                ]
                .spacing(2)
                .width(120)
                .align_x(Alignment::End),
            ]
            .align_y(Alignment::Center),
            progress_bar(pct, bar_color, 4),
        ]
        .spacing(6),
    )
    .style(list_row_style)
    .padding([10, 12])
    .width(Length::Fill)
    .into()
}

/// The billable share chip, laid out like the hour chips beside it so the
/// three line up in height.
fn pct_chip(pct: f64, color: Color) -> Element<'static, Message> {
    stat_chip(
        "Billable share",
        percent(pct, Decimals::One),
        "of all hours".to_owned(),
        color,
    )
}

fn month_tab_btn(label: &str, active: bool, msg: Message) -> Element<'static, Message> {
    button(
        text(label.to_owned())
            .font(FONT_MEDIUM)
            .size(12)
            .align_x(Alignment::Center),
    )
    .style(move |_, _: iced::widget::button::Status| {
        if active {
            toggle_active_style(5.0)
        } else {
            toggle_inactive_style(5.0)
        }
    })
    .padding([4, 6])
    .width(Length::FillPortion(1))
    .on_press(msg)
    .into()
}
