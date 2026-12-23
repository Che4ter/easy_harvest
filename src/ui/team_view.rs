use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Color, Element, Length};

use super::{
    DANGER, Decimals, FONT_REGULAR, FONT_SEMIBOLD, PAGE_PADDING_END, SECTION_GAP, TEXT_MUTED,
    TEXT_PRIMARY, WARNING, balance_color, caption, card_style, outline_btn_sm, outline_btn_style,
    section_heading, signed, unsigned, with_alpha,
};
use crate::app::{EasyHarvest, Message, Person, TeamMsg};
use easy_harvest_core::state::team::TeamMember;

pub fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.now.date().year();

    if state.team_settings.members.is_empty() {
        return scrollable(
            column![
                section_heading("Team"),
                caption(
                    "No team members yet. Add teammates in Settings → Team \
                     to see their overtime and vacation here.",
                ),
            ]
            .spacing(SECTION_GAP)
            .padding(PAGE_PADDING_END),
        )
        .height(Length::Fill)
        .into();
    }

    let cards: Vec<Element<Message>> = state
        .team_settings
        .members
        .iter()
        .map(|m| member_card(state, m, year))
        .collect();

    scrollable(
        column![
            row![
                section_heading("Team"),
                Space::new().width(Length::Fill),
                outline_btn_sm("↻ Refresh").on_press(Message::Team(TeamMsg::Refresh)),
            ]
            .align_y(Alignment::Center),
            column(cards).spacing(SECTION_GAP),
        ]
        .spacing(SECTION_GAP)
        .padding(PAGE_PADDING_END),
    )
    .height(Length::Fill)
    .into()
}

fn member_card<'a>(
    state: &'a EasyHarvest,
    member: &'a TeamMember,
    year: i32,
) -> Element<'a, Message> {
    let member_stats = state.team.stats.get(&member.harvest_user_id);

    let warn: Element<Message> = if member.missing_carryover_for(year) {
        text("⚠").size(14).color(WARNING).into()
    } else {
        Space::new().into()
    };

    let name = text(member.display_name.clone())
        .font(FONT_SEMIBOLD)
        .size(15)
        .color(TEXT_PRIMARY)
        .wrapping(text::Wrapping::WordOrGlyph);
    let impersonate = outline_btn_sm("Impersonate")
        .style(on_card_btn_style)
        .on_press(Message::Team(TeamMsg::ImpersonationStart(
            member.harvest_user_id,
        )));
    // The name takes the width that is left and wraps, so a long one never pushes the button out.
    let name_row = row![
        container(
            row![name, warn]
                .spacing(6)
                .align_y(Alignment::Center)
                .wrap()
        )
        .width(Length::Fill),
        impersonate,
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let body: Element<Message> = match member_stats {
        None => caption("Not loaded yet — press Refresh.").into(),
        Some(s) if s.loading => caption("Loading…").into(),
        Some(s) => {
            if let Some(err) = &s.error {
                text(err.clone())
                    .font(FONT_REGULAR)
                    .size(12)
                    .color(DANGER)
                    .into()
            } else {
                let balance = s.year_balance.as_ref();
                let holidays = s.holiday_stats.as_ref();
                let total_balance = balance.map_or(0.0, |b| b.total_balance);
                let days_remaining = holidays.map_or(0.0, |h| h.days_remaining);
                row![
                    figure(
                        "Overtime",
                        format!("{}h", signed(total_balance, Decimals::One)),
                        balance_color(total_balance, Decimals::One),
                    ),
                    figure(
                        "Vacation taken",
                        format!("{:.1}d", holidays.map_or(0.0, |h| h.days_taken)),
                        TEXT_PRIMARY,
                    ),
                    figure(
                        "Vacation remaining",
                        format!("{}d", unsigned(days_remaining, Decimals::One)),
                        TEXT_PRIMARY,
                    ),
                ]
                .spacing(8)
                .into()
            }
        }
    };

    let mut card = column![name_row, body].spacing(8);
    let who = Person::Member(member.harvest_user_id);
    if let Some(note) = super::pensum_view::carryover_note(state, who) {
        card = card.push(note);
    }

    container(card)
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}

/// One of the three equally wide columns of a card, a number above its label.
fn figure(label: &str, value: String, color: Color) -> Element<'_, Message> {
    column![
        text(value).font(FONT_SEMIBOLD).size(20).color(color),
        caption(label),
    ]
    .spacing(2)
    .width(Length::Fill)
    .into()
}

/// The outline button with a border that is visible on a card.
fn on_card_btn_style(theme: &iced::Theme, status: button::Status) -> button::Style {
    let style = outline_btn_style(theme, status);
    button::Style {
        border: style.border.color(with_alpha(TEXT_MUTED, 0.5)),
        ..style
    }
}
