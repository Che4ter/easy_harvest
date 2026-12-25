use easy_harvest_core::show::{Decimals, month_abbr, signed, unsigned};
use iced::alignment::Horizontal;
use iced::widget::{Space, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Color, Element, Length};

use super::delete_question::{DeleteButton, Deletion};
use super::{
    DANGER, FONT_REGULAR, FONT_SEMIBOLD, PAGE_PADDING_END, SECTION_GAP, SURFACE_RAISED, TEXT_MUTED,
    TEXT_PRIMARY, balance_color, card_btn_sm, card_style, field_label, input_style, nav_arrow_btn,
    outline_btn_sm, primary_btn, refresh_btn, section_heading,
};
use crate::app::{EasyHarvest, ListEntry, Message, OvertimeAdjustmentForm, Page, Person, StatsMsg};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::stats::MonthSummary;
use easy_harvest_core::time::Date;

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.overtime_year;
    let is_loading = state.is_loading(&Page::Stats);

    let content: Element<Message> = if is_loading {
        container(
            text("Loading overtime…")
                .font(FONT_REGULAR)
                .size(13)
                .color(TEXT_MUTED),
        )
        .center_x(Length::Fill)
        .padding([60, 0])
        .width(Length::Fill)
        .into()
    } else {
        let balance_card = build_balance_card(state, year);
        let monthly_section = build_monthly_breakdown(state);
        let adjustments_section = build_adjustments_section(state, year);

        // One part: what comes with an answer must not move the form of the adjustments.
        let figures = column![
            super::pensum_view::carryover_note(state, state.shown_person()),
            super::carryover_view::empty_years_note(state, state.shown_person()),
            balance_card,
            monthly_section,
        ]
        .spacing(SECTION_GAP);
        let sections = column![figures, adjustments_section].spacing(SECTION_GAP);
        scrollable(sections).height(Length::Fill).into()
    };

    let year_nav = row![
        nav_arrow_btn("‹").on_press(Message::Stats(StatsMsg::YearPrev)),
        Space::new().width(10).height(10),
        text(year.to_string())
            .font(FONT_SEMIBOLD)
            .size(18)
            .color(TEXT_PRIMARY),
        Space::new().width(10).height(10),
        nav_arrow_btn("›").on_press(Message::Stats(StatsMsg::YearNext)),
    ]
    .align_y(Alignment::Center);

    let refresh_label = if is_loading {
        "Syncing…"
    } else {
        "↻  Refresh"
    };
    let heading = row![
        year_nav,
        Space::new().width(Length::Fill),
        refresh_btn(refresh_label).on_press_maybe(if is_loading {
            None
        } else {
            Some(Message::Stats(StatsMsg::Refresh))
        }),
    ]
    .align_y(Alignment::Center);

    container(column![heading, content].spacing(SECTION_GAP))
        .padding(PAGE_PADDING_END)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn build_balance_card(state: &EasyHarvest, year: i32) -> Element<'_, Message> {
    if let Some(bal) = &state.year_balance {
        let mut rows = vec![
            stat_row_owned(
                "Hours booked",
                plain_hours(bal.period.total_hours),
                TEXT_PRIMARY,
            ),
            stat_row_owned(
                "Expected",
                plain_hours(bal.period.expected_hours),
                TEXT_MUTED,
            ),
            balance_row("Period balance", bal.period.balance_hours),
            divider(),
            stat_row_owned(
                "Carryover from last year",
                hours_text(bal.carryover_hours),
                TEXT_MUTED,
            ),
        ];

        if bal.manual_adjustments_hours != 0.0 {
            rows.push(balance_row(
                "Manual adjustments",
                bal.manual_adjustments_hours,
            ));
        }

        rows.push(balance_row("Total balance", bal.total_balance));

        stat_card(format!("{year} Overtime Balance"), rows)
    } else {
        empty_card("Overtime Balance", "Not loaded.")
    }
}

fn build_monthly_breakdown(state: &EasyHarvest) -> Element<'_, Message> {
    let Some(months) = &state.month_summaries else {
        return Space::new().into();
    };

    let header = breakdown_header();

    // For the current year, don't show months beyond today — pre-booked
    // entries in future months would show 0 expected hours and inflate overtime.
    let today = state.now.date();
    let max_month = if state.overtime_year == today.year() {
        today.month()
    } else {
        12
    };

    // Seed the running total with carryover + manual adjustments so that the
    // "Status" column stays in sync with the headline balance figure above.
    let mut running = state
        .year_balance
        .as_ref()
        .map_or(0.0, |b| b.carryover_hours + b.manual_adjustments_hours);
    let rows: Vec<Element<Message>> = months
        .iter()
        .filter(|m| m.month <= max_month && (m.total_hours > 0.0 || m.expected_hours > 0.0))
        .map(|m| {
            running += m.balance_hours;

            breakdown_row(m, running)
        })
        .collect();

    if rows.is_empty() {
        return Space::new().into();
    }

    container(
        column![
            section_heading("Monthly Breakdown"),
            header,
            divider(),
            column(rows).spacing(6),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

/// Builds the column header row of the monthly breakdown table.
fn breakdown_header<'a>() -> Element<'a, Message> {
    row![
        text("Month")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(48),
        text("Booked")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        text("Expected")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        text("Month Δ")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(72)
            .align_x(Horizontal::Right),
        text("Status")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(80)
            .align_x(Horizontal::Right),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// Builds one month row of the monthly breakdown table.
fn breakdown_row<'a>(m: &MonthSummary, running: f64) -> Element<'a, Message> {
    row![
        text(month_abbr(m.month))
            .font(FONT_SEMIBOLD)
            .size(13)
            .color(TEXT_PRIMARY)
            .width(48),
        text(plain_hours(m.total_hours))
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_PRIMARY)
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        text(plain_hours(m.expected_hours))
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        text(hours_text(m.balance_hours))
            .font(FONT_REGULAR)
            .size(13)
            .color(balance_color(m.balance_hours, Decimals::Two))
            .width(72)
            .align_x(Horizontal::Right),
        text(hours_text(running))
            .font(FONT_SEMIBOLD)
            .size(13)
            .color(balance_color(running, Decimals::Two))
            .width(80)
            .align_x(Horizontal::Right),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn build_adjustments_section(state: &EasyHarvest, year: i32) -> Element<'_, Message> {
    let adjustments = match state.impersonated_member() {
        Some(member) => member.overtime_adjustments.adjustments_for(year),
        None => state.overtime_adjustments.adjustments_for(year),
    };

    // "Cancel" is in the form: here the second click of a double click would close it again.
    let may_open = state.impersonating.is_none() && state.overtime_adj_form.is_none();
    let button = may_open.then(|| {
        outline_btn_sm("+ Add Adjustment").on_press(Message::Stats(StatsMsg::ShowAdjForm))
    });
    let heading_row = row![
        section_heading("Adjustments"),
        Space::new().width(Length::Fill),
        button,
    ]
    .align_y(Alignment::Center);

    let mut content = column![heading_row].spacing(8);

    // Form
    if let Some(form) = &state.overtime_adj_form {
        content = content.push(adjustment_form(form));
    }

    // List
    if adjustments.is_empty() {
        content = content.push(
            text("No adjustments for this year.")
                .font(FONT_REGULAR)
                .size(13)
                .color(TEXT_MUTED),
        );
    } else {
        let rows: Vec<Element<Message>> = adjustments
            .iter()
            .map(|adj| adjustment_row(state, adj))
            .collect();
        content = content.push(column(rows).spacing(4));
    }

    container(content).width(Length::Fill).into()
}

fn adjustment_row<'a>(state: &EasyHarvest, adj: &'a OvertimeAdjustment) -> Element<'a, Message> {
    // Format date for display: YYYY-MM-DD → DD.MM.YYYY
    let display_date = Date::parse_iso(&adj.date).map_or_else(|| adj.date.clone(), Date::swiss);

    let id = adj.id;
    let deletion = Deletion::new(
        state,
        Person::Own,
        ListEntry::Adjustment(id),
        DeleteButton::Card,
        Message::Stats(StatsMsg::AdjDelete(id)),
    );
    let delete = if state.impersonating.is_some() {
        card_btn_sm("Delete").into()
    } else {
        deletion.button()
    };
    let row = row![
        text(display_date)
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .width(90),
        text(hours_text(adj.hours))
            .font(FONT_SEMIBOLD)
            .size(13)
            .color(balance_color(adj.hours, Decimals::Two))
            .width(80)
            .align_x(Horizontal::Right),
        text(adj.reason.clone())
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_PRIMARY)
            .width(Length::Fill),
        delete,
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    container(deletion.over(row, SURFACE_RAISED))
        .style(card_style)
        .padding([8, 12])
        .width(Length::Fill)
        .into()
}

fn adjustment_form(form: &OvertimeAdjustmentForm) -> Element<'_, Message> {
    let error_el: Element<Message> = if let Some(err) = &form.error {
        text(err.clone())
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else {
        Space::new().into()
    };

    container(
        column![
            field_label("Date (DD.MM.YYYY)"),
            text_input("DD.MM.YYYY", &form.date_input)
                .on_input(|v| Message::Stats(StatsMsg::AdjDateChanged(v)))
                .style(input_style)
                .size(13)
                .padding([8, 10]),
            field_label("Hours (negative to subtract)"),
            text_input("e.g. -8 or 4.5", &form.hours_input)
                .on_input(|v| Message::Stats(StatsMsg::AdjHoursChanged(v)))
                .style(input_style)
                .size(13)
                .padding([8, 10]),
            field_label("Reason"),
            text_input("e.g. Hours payout", &form.reason_input)
                .on_input(|v| Message::Stats(StatsMsg::AdjReasonChanged(v)))
                .style(input_style)
                .size(13)
                .padding([8, 10]),
            error_el,
            row![
                primary_btn("Add Adjustment").on_press(Message::Stats(StatsMsg::AdjSubmit)),
                card_btn_sm("Cancel").on_press(Message::Stats(StatsMsg::HideAdjForm)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(8),
    )
    .style(card_style)
    .padding(14)
    .width(Length::Fill)
    .into()
}

fn stat_card(title: String, rows: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(
        column![
            text(title).font(FONT_SEMIBOLD).size(14).color(TEXT_PRIMARY),
            column(rows).spacing(10),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

fn empty_card<'a>(title: &'a str, hint: &'a str) -> Element<'a, Message> {
    container(
        column![
            text(title).font(FONT_SEMIBOLD).size(14).color(TEXT_MUTED),
            text(hint).font(FONT_REGULAR).size(13).color(TEXT_MUTED),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

/// Hours that count for or against the user, as this page shows them.
fn hours_text(hours: f64) -> String {
    format!("{}h", signed(hours, Decimals::Two))
}

/// Hours without a sign; the sum of no entries is -0.0.
fn plain_hours(hours: f64) -> String {
    format!("{}h", unsigned(hours, Decimals::Two))
}

fn balance_row(label: &'static str, hours: f64) -> Element<'static, Message> {
    let color = balance_color(hours, Decimals::Two);
    stat_row_owned(label, hours_text(hours), color)
}

fn stat_row_owned(
    label: &'static str,
    value: String,
    value_color: Color,
) -> Element<'static, Message> {
    row![
        text(label).font(FONT_REGULAR).size(14).color(TEXT_MUTED),
        Space::new().width(Length::Fill),
        text(value).font(FONT_SEMIBOLD).size(14).color(value_color),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn divider() -> Element<'static, Message> {
    // The colour of the outlines on a card: the card's own would not show.
    let line = super::with_alpha(TEXT_MUTED, 0.35);
    container(Space::new())
        .style(move |_| container::Style {
            background: Some(line.into()),
            ..Default::default()
        })
        .width(Length::Fill)
        .height(1)
        .into()
}
