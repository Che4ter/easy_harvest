use easy_harvest_core::show::{Decimals, signed, unsigned};
use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Color, Element, Length};

use super::amount::balance_color;
use super::kit::{self, Ground, caption, error_line, outline_btn, page, section_heading};
use super::theme::{FIGURE, HEADING};
use super::{FONT_SEMIBOLD, ITEM_GAP, LINE_GAP, SECTION_GAP, TEXT_PRIMARY, WARNING};
use crate::app::{AccountRequest, EasyHarvest, Message, Person, TeamMsg};
use easy_harvest_core::state::team::TeamMember;

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.now.date().year();

    if state.team_settings.members.is_empty() {
        return page(column![
            section_heading("Team"),
            caption(
                "No team members yet. Add teammates in Settings → Team \
                 to see their overtime and vacation here.",
            ),
        ]);
    }

    let cards: Vec<Element<Message>> = state
        .team_settings
        .members
        .iter()
        .map(|m| member_card(state, m, year))
        .collect();

    page(column![
        row![
            section_heading("Team"),
            Space::new().width(Length::Fill),
            outline_btn("↻ Refresh", Ground::Page).on_press(Message::Team(TeamMsg::Refresh)),
        ]
        .align_y(Alignment::Center),
        column(cards).spacing(SECTION_GAP),
    ])
}

fn member_card<'a>(
    state: &'a EasyHarvest,
    member: &'a TeamMember,
    year: i32,
) -> Element<'a, Message> {
    let member_stats = state.team.stats.get(&member.harvest_user_id);

    let is_missing = member.missing_carryover_for(year);
    let warn = is_missing.then(|| text("⚠").size(HEADING).color(WARNING));

    let name = section_heading(&member.display_name).wrapping(text::Wrapping::WordOrGlyph);
    let impersonate = outline_btn("Impersonate", Ground::Card).on_press(Message::Team(
        TeamMsg::ImpersonationStart(member.harvest_user_id),
    ));
    // The name takes the width that is left and wraps, so a long one never pushes the button out.
    let name_row = row![
        container(
            row![name, warn]
                .spacing(ITEM_GAP)
                .align_y(Alignment::Center)
                .wrap()
        )
        .width(Length::Fill),
        impersonate,
    ]
    .spacing(SECTION_GAP)
    .align_y(Alignment::Center);

    let body: Element<Message> = match member_stats {
        _ if state.is_running(AccountRequest::Member(member.harvest_user_id)) => {
            caption("Loading…").into()
        }
        None => caption("Not loaded yet — press Refresh.").into(),
        Some(s) => {
            if let Some(err) = &s.error {
                error_line(err).into()
            } else {
                let balance = s.year_balance.as_ref();
                let holidays = s.holiday_stats.as_ref();
                let total_balance = balance.map_or(0.0, |b| b.total_balance);
                let days_booked = holidays.map_or(0.0, |h| h.days_taken);
                let days_remaining = holidays.map_or(0.0, |h| h.days_remaining);
                row![
                    figure(
                        "Overtime",
                        format!("{}h", signed(total_balance, Decimals::Two)),
                        balance_color(total_balance, Decimals::Two),
                    ),
                    // Planned days too: "remaining" is without them.
                    figure(
                        "Vacation booked",
                        format!("{}d", unsigned(days_booked, Decimals::Two)),
                        TEXT_PRIMARY,
                    ),
                    figure(
                        "Vacation remaining",
                        format!("{}d", unsigned(days_remaining, Decimals::Two)),
                        TEXT_PRIMARY,
                    ),
                ]
                .spacing(ITEM_GAP)
                .into()
            }
        }
    };

    let mut card = column![name_row, body].spacing(ITEM_GAP);
    let who = Person::Member(member.harvest_user_id);
    if let Some(note) = super::pensum_view::carryover_note(state, who) {
        card = card.push(note);
    }

    kit::card(card).into()
}

/// One of the three equally wide columns of a card, a number above its label.
fn figure(label: &str, value: String, color: Color) -> Element<'_, Message> {
    column![
        text(value).font(FONT_SEMIBOLD).size(FIGURE).color(color),
        caption(label),
    ]
    .spacing(LINE_GAP)
    .width(Length::Fill)
    .into()
}
