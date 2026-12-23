//! The last two pages of the setup: since when to count, and the check with the balance.

use iced::widget::{button, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::setup_view::{NUMBER_WIDTH, back, buttons, connected_as, error, sentence};
use super::{
    ACCENT, DANGER, FONT_MEDIUM, SECTION_GAP, TEXT_PRIMARY, WARNING, accent_btn_style, caption,
    card_btn_sm, input_style, on_card, primary_btn, with_alpha,
};
use crate::app::{EasyHarvest, Message, Preview, SetupMsg, Since};

/// The width of the field for a day.
const DAY_WIDTH: f32 = 110.0;

/// Just fits "hours", so that both fields are in one column and the word ends where the buttons do.
const UNIT_WIDTH: f32 = 33.0;

/// How much of its colour the main button keeps while it is off.
const OFF: f32 = 0.35;

/// The orange button, dimmed while it is off, and as high as the one on the left.
fn main_button(label: &str, msg: Option<SetupMsg>) -> Element<'_, Message> {
    let button = primary_btn(label).padding([9, 18]).style(|theme, status| {
        let style = accent_btn_style(theme, status);
        match status {
            button::Status::Disabled => style.with_background(with_alpha(ACCENT, OFF)),
            _ => style,
        }
    });
    button.on_press_maybe(msg.map(Message::Setup)).into()
}

pub(super) fn start(state: &EasyHarvest) -> Element<'_, Message> {
    let form = &state.setup.start;
    let year = form.year;
    let answers = row![
        answer(format!("Before {year}"), Since::Before, form.since),
        answer(format!("In {year} or later"), Since::ThisYear, form.since),
    ];
    let is_answered = form.since != Since::Open;
    let go_on = main_button("Continue", is_answered.then_some(SetupMsg::Next));
    let fields = match form.since {
        Since::Open => None,
        Since::Before => Some(left(state)),
        Since::ThisYear => Some(first_day(state)),
    };
    let refused = form.error.as_ref();
    column![
        answers.spacing(12),
        fields,
        refused.map(|text| caption(text).color(DANGER)),
        error(state),
        buttons(Some(back()), Some(go_on)),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// One of the two answers, half of the line; the chosen one has a border and a tint.
fn answer(label: String, since: Since, chosen: Since) -> Element<'static, Message> {
    let label = text(label).font(FONT_MEDIUM).size(14).color(TEXT_PRIMARY);
    let label = label.width(Length::Fill).align_x(Alignment::Center);
    let answer = on_card(button(label).padding([9, 12]))
        .width(Length::FillPortion(1))
        .on_press(Message::Setup(SetupMsg::Since(since)));
    if since != chosen {
        return answer.into();
    }
    answer
        .style(|theme, status| {
            let style = super::outline_btn_style(theme, status);
            button::Style {
                background: Some(with_alpha(ACCENT, 0.12).into()),
                border: style.border.color(ACCENT),
                ..style
            }
        })
        .into()
}

fn input<'a>(
    placeholder: &str,
    typed: &str,
    on_input: impl Fn(String) -> SetupMsg + 'a,
) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, typed)
        .on_input(move |v| Message::Setup(on_input(v)))
        .on_submit(Message::Setup(SetupMsg::Next))
        .size(13)
        .padding([7, 8])
        .style(input_style)
}

/// A label with its field on the right.
fn field<'a>(
    label: &'a str,
    field: impl Into<Element<'a, Message>>,
    unit: Option<&'a str>,
) -> Element<'a, Message> {
    let unit = unit.map(|unit| container(caption(unit)).width(UNIT_WIDTH));
    row![
        container(sentence(label)).width(Length::Fill),
        field.into(),
        unit
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// What was left at the end of the year before.
fn left(state: &EasyHarvest) -> Element<'_, Message> {
    let form = &state.setup.start;
    let number = |typed, on_input: fn(String) -> SetupMsg| {
        let input = input("", typed, on_input);
        input.width(NUMBER_WIDTH).align_x(Alignment::End)
    };
    let overtime = number(&form.overtime_input, SetupMsg::OvertimeChanged);
    let vacation = number(&form.vacation_input, SetupMsg::VacationChanged);
    column![
        sentence(format!(
            "The app counts from 1 January {}. What did you have left on 31 December {}?",
            form.year,
            form.year - 1
        )),
        column![
            field("Overtime", overtime, Some("hours")),
            caption("Missing hours with a minus, for example -4.5"),
        ]
        .spacing(4),
        field("Vacation", vacation, Some("days")),
        caption(
            "Nothing left: enter 0. Not known yet: enter 0 and correct it later in Settings → Carryover."
        ),
    ]
    .spacing(SECTION_GAP)
    .into()
}

fn first_day(state: &EasyHarvest) -> Element<'_, Message> {
    let typed = &state.setup.start.day_input;
    let day = input("DD.MM.YYYY", typed, SetupMsg::StartDayChanged).width(DAY_WIDTH);
    column![
        field("Your first work day", day, None),
        caption("Overtime and vacation count from this day."),
    ]
    .spacing(8)
    .into()
}

/// Everything that was typed, with the balance that follows from it.
pub(super) fn check(state: &EasyHarvest) -> Element<'_, Message> {
    let folder = state.setup_folder_problem();
    // The button says it again, in the place of an error.
    let folder = folder.filter(|problem| state.setup.error.as_ref() != Some(problem));
    let history = state.history_notice_here();
    let stays = state.window.tray_available.then(|| {
        caption(
            "Closing the window does not end Easy Harvest. Its icon stays beside the clock, perhaps behind the small arrow.",
        )
    });
    let finish = state.can_finish().then_some(SetupMsg::Finish);
    let finish = main_button("Start", finish);
    column![
        connected_as(state),
        folder.map(|problem| caption(problem).color(WARNING)),
        history.map(|notice| caption(notice).color(WARNING)),
        column(state.check_sentences().into_iter().map(sentence)).spacing(8),
        balance(state),
        stays,
        error(state),
        buttons(Some(back()), Some(finish)),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// The balance up to yesterday, or why there is none; nothing without a connection or a history.
pub(super) fn balance(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    if state.client.is_none() || !state.has_usable_history() {
        return None;
    }
    Some(match &state.setup.preview {
        Preview::Loading => caption("Loading your bookings from Harvest…").into(),
        Preview::Failed(why) => {
            let again = Message::Setup(SetupMsg::TryPreview);
            column![
                caption(why).color(WARNING),
                card_btn_sm("Try again").on_press(again),
            ]
            .spacing(8)
            .into()
        }
        Preview::Known(balance) if state.is_unusual(balance) => column![
            text(balance.sentence())
                .font(super::FONT_REGULAR)
                .size(14)
                .color(DANGER),
            caption("That is unusual. Check the start day, the hours and the pensum.")
                .color(DANGER),
        ]
        .spacing(4)
        .into(),
        Preview::Known(balance) => sentence(balance.sentence()),
    })
}
