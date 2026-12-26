use easy_harvest_core::show::{Decimals, signed, unsigned};
use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Color, Element, Length};

use super::amount::balance_color;
use super::carryover_view::{LOADING_YEARS, years_missing};
use super::kit::{self, Ground, caption, error_line, outline_btn, page, section_heading};
use super::theme::{
    FIGURE, FONT_SEMIBOLD, HEADING, ITEM_GAP, LINE_GAP, SECTION_GAP, TEXT_PRIMARY, WARNING,
};
use crate::app::{EasyHarvest, Load, MemberFigures, Message, TeamMsg};
use easy_harvest_core::state::team::TeamMember;

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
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
        .map(|m| member_card(state, m))
        .collect();

    let progress = state.years_progress();
    let progress =
        progress.map(|(done, wanted)| caption(format!("{LOADING_YEARS} {done} of {wanted}")));
    page(column![
        row![
            section_heading("Team"),
            Space::new().width(Length::Fill),
            outline_btn("↻ Refresh", Ground::Page).on_press(Message::Team(TeamMsg::Refresh)),
        ]
        .align_y(Alignment::Center),
        progress,
        column(cards).spacing(SECTION_GAP),
    ])
}

fn member_card<'a>(state: &'a EasyHarvest, member: &'a TeamMember) -> Element<'a, Message> {
    let id = member.harvest_user_id;
    let warn = state
        .misses_start(id)
        .then(|| text("⚠").size(HEADING).color(WARNING));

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

    let error = state.team.stats.get(&id).and_then(|s| s.error.as_deref());
    let figures = member_figures(state.member_figures(id), error, state.facts_notice());
    kit::card(column![name_row, figures].spacing(ITEM_GAP)).into()
}

/// The figures of a card, below the `error` of the last request, or why there are none.
fn member_figures<'a>(
    figures: Load<MemberFigures>,
    error: Option<&'a str>,
    facts_notice: Option<&'static str>,
) -> Element<'a, Message> {
    let error = error.filter(|_| !matches!(figures, Load::Loading));
    if !matches!(figures, Load::Loaded(_))
        && let Some(error) = error
    {
        return error_line(error).into();
    }
    if let Some(notice) = facts_notice {
        return caption(notice).into();
    }
    match figures {
        Load::Loading => caption("Loading…").into(),
        Load::NotLoaded => caption("Not loaded yet — press Refresh.").into(),
        Load::LoadingYears => caption(LOADING_YEARS).into(),
        Load::NoEntry(why) => caption(why).into(),
        Load::YearsMissing => years_missing(Message::Team(TeamMsg::Refresh), Ground::Card),
        Load::Loaded(figures) => column![error.map(error_line), figure_row(&figures)]
            .spacing(ITEM_GAP)
            .into(),
    }
}

fn figure_row<'a>(MemberFigures { balance, vacation }: &MemberFigures) -> Element<'a, Message> {
    row![
        figure(
            "Overtime",
            format!("{}h", signed(balance.total_balance, Decimals::Two)),
            balance_color(balance.total_balance, Decimals::Two),
        ),
        // Planned days too: "remaining" is without them.
        figure(
            "Vacation booked",
            format!("{}d", unsigned(vacation.days_taken, Decimals::Two)),
            TEXT_PRIMARY,
        ),
        figure(
            "Vacation remaining",
            format!("{}d", unsigned(vacation.days_remaining, Decimals::Two)),
            TEXT_PRIMARY,
        ),
    ]
    .spacing(ITEM_GAP)
    .into()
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
