use easy_harvest_core::show::{Decimals, month_abbr, signed, unsigned};
use iced::alignment::Horizontal;
use iced::widget::{Space, column, container, row, scrollable, text};
use iced::{Alignment, Color, Element, Length};

use super::adjustment_view::year_section;
use super::amount::balance_color;
use super::carryover_view::{LOADING_YEARS, years_missing};
use super::kit::{
    Ground, amount, body, caption, card, muted, refresh_btn, section_heading, year_switch,
};
use super::theme::{
    FONT_REGULAR, FONT_SEMIBOLD, PAGE_PADDING_END, SECTION_GAP, TEXT_MUTED, TEXT_PRIMARY,
    with_alpha,
};
use crate::app::{AdjustmentList, Load, Message, StatsMsg};
use easy_harvest_core::stats::{MonthSummary, YearBalance, YearOverview};

/// `note` says what is wrong with the figures below it. The year is that of `adjustments`.
pub(crate) fn view<'a>(
    overtime: Load<YearOverview>,
    note: Option<Element<'a, Message>>,
    adjustments: AdjustmentList<'a>,
) -> Element<'a, Message> {
    let year = adjustments.year;
    let is_loading = matches!(overtime, Load::Loading);
    let loading = |hint| -> Element<Message> {
        container(muted(hint))
            .center_x(Length::Fill)
            .padding([60, 0])
            .into()
    };
    let figures: Element<Message> = match overtime {
        Load::Loading => loading("Loading overtime…"),
        Load::LoadingYears => loading(LOADING_YEARS),
        Load::NotLoaded => figures_of(note, empty_card(muted("Not loaded.").into()), None),
        Load::NoEntry(why) => figures_of(note, empty_card(muted(why).into()), None),
        Load::YearsMissing => {
            let refresh = Message::Stats(StatsMsg::Refresh);
            figures_of(note, empty_card(years_missing(refresh, Ground::Card)), None)
        }
        Load::Loaded(figures) => {
            let balance_card = build_balance_card(&figures.balance, year);
            figures_of(note, balance_card, build_monthly_breakdown(&figures))
        }
    };
    // The adjustments stay in their place while the overtime is read, so the form stays as typed.
    let sections = column![figures, year_section(adjustments)].spacing(SECTION_GAP);
    let content = scrollable(sections).height(Length::Fill);

    let refresh_label = if is_loading {
        "Syncing…"
    } else {
        "↻  Refresh"
    };
    let refresh = (!is_loading).then_some(Message::Stats(StatsMsg::Refresh));
    let heading = year_switch(
        year,
        Message::Stats(StatsMsg::YearPrev),
        Message::Stats(StatsMsg::YearNext),
    )
    .push(Space::new().width(Length::Fill))
    .push(refresh_btn(refresh_label).on_press_maybe(refresh));

    container(column![heading, content].spacing(SECTION_GAP))
        .padding(PAGE_PADDING_END)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// What an answer says, below the note about it. One part: what comes with an answer must not
/// move the form of the adjustments.
fn figures_of<'a>(
    note: Option<Element<'a, Message>>,
    balance_card: Element<'a, Message>,
    monthly_section: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![note, balance_card, monthly_section]
        .spacing(SECTION_GAP)
        .into()
}

fn build_balance_card<'a>(bal: &YearBalance, year: i32) -> Element<'a, Message> {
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
}

fn build_monthly_breakdown<'a>(figures: &YearOverview) -> Option<Element<'a, Message>> {
    let header = breakdown_header();

    let rows: Vec<Element<Message>> = figures
        .months_with_status()
        .map(|(m, status)| breakdown_row(m, status))
        .collect();

    if rows.is_empty() {
        return None;
    }

    let table = card(
        column![
            section_heading("Monthly Breakdown"),
            header,
            divider(),
            column(rows).spacing(6),
        ]
        .spacing(SECTION_GAP),
    );
    Some(table.into())
}

/// Builds the column header row of the monthly breakdown table.
fn breakdown_header<'a>() -> Element<'a, Message> {
    row![
        caption("Month").width(48),
        caption("Booked")
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        caption("Expected")
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        caption("Month Δ").width(72).align_x(Horizontal::Right),
        caption("Status").width(80).align_x(Horizontal::Right),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// Builds one month row of the monthly breakdown table.
fn breakdown_row<'a>(m: &MonthSummary, status: f64) -> Element<'a, Message> {
    row![
        amount(month_abbr(m.month), TEXT_PRIMARY).width(48),
        body(plain_hours(m.total_hours))
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        muted(plain_hours(m.expected_hours))
            .width(Length::Fill)
            .align_x(Horizontal::Right),
        body(hours_text(m.balance_hours))
            .color(balance_color(m.balance_hours, Decimals::Two))
            .width(72)
            .align_x(Horizontal::Right),
        amount(hours_text(status), balance_color(status, Decimals::Two))
            .width(80)
            .align_x(Horizontal::Right),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn stat_card(title: String, rows: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    card(column![section_heading(title), column(rows).spacing(10)].spacing(SECTION_GAP)).into()
}

fn empty_card(hint: Element<'_, Message>) -> Element<'_, Message> {
    let title = section_heading("Overtime Balance").color(TEXT_MUTED);
    card(column![title, hint].spacing(SECTION_GAP)).into()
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
    let line = with_alpha(TEXT_MUTED, 0.35);
    container(Space::new())
        .style(move |_| container::Style {
            background: Some(line.into()),
            ..Default::default()
        })
        .width(Length::Fill)
        .height(1)
        .into()
}
