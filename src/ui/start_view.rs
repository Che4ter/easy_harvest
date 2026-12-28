//! The last two pages of the setup: since when to count, and the check with the balance.

use iced::widget::{column, container, row, text_input};
use iced::{Alignment, Element, Length};

use super::kit::{
    Ground, caption, error_line, input, input_style, outline_btn, outlined, section_heading,
};
use super::setup_view::{
    NUMBER_WIDTH, back, buttons, chosen, connected_as, error, main_button, sentence, with_link,
};
use super::theme::{DANGER, DATE_FIELD_WIDTH, ITEM_GAP, SECTION_GAP, SMALL_GAP, WARNING};
use crate::app::{EasyHarvest, Message, Preview, SetupMsg, Since, StartField};

/// Just fits "hours", so that both fields are in one column and the word ends where the buttons do.
const UNIT_WIDTH: f32 = 33.0;

pub(super) fn start(state: &EasyHarvest) -> Element<'_, Message> {
    let form = &state.setup.start;
    let year = form.year;
    let answers = row![
        answer(
            format!("Before {year}"),
            Since::Before,
            form.since == Since::Before
        ),
        answer(
            format!("In {year} or later"),
            Since::ThisYear,
            form.since == Since::ThisYear
        ),
    ];
    let is_answered = form.since != Since::Open;
    let next = Message::Setup(SetupMsg::Next);
    let go_on = main_button("Continue", is_answered.then_some(next));
    let fields = match form.since {
        Since::Open => None,
        Since::Before => Some(left(state)),
        Since::ThisYear => Some(first_day(state)),
    };
    column![
        answers.spacing(SECTION_GAP),
        fields,
        error(state),
        buttons(Some(back()), Some(go_on.into())),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// One of the two answers, half of the line.
fn answer(label: String, since: Since, is_chosen: bool) -> Element<'static, Message> {
    let label = section_heading(label).width(Length::Fill);
    let answer = outlined(label.align_x(Alignment::Center), Ground::Card)
        .padding([10, 12])
        .width(Length::FillPortion(1))
        .on_press(Message::Setup(SetupMsg::Since(since)));
    if is_chosen {
        chosen(answer).into()
    } else {
        answer.into()
    }
}

/// The field `at` with its label on the left, and what is wrong with it below.
fn field<'a>(
    state: &'a EasyHarvest,
    at: StartField,
    label: &'a str,
    unit: Option<&'a str>,
) -> Element<'a, Message> {
    let form = &state.setup.start;
    let wrong = form.error_at(at);
    let is_wrong = wrong.is_some();
    let (typed, on_input): (_, fn(String) -> SetupMsg) = match at {
        StartField::Overtime => (&form.overtime_input, SetupMsg::OvertimeChanged),
        StartField::Vacation => (&form.vacation_input, SetupMsg::VacationChanged),
        StartField::Day => (&form.day_input, SetupMsg::StartDayChanged),
    };
    let (placeholder, width, side) = match at {
        StartField::Overtime | StartField::Vacation => ("", NUMBER_WIDTH, Alignment::End),
        StartField::Day => ("DD.MM.YYYY", DATE_FIELD_WIDTH, Alignment::Start),
    };
    let input = input(placeholder, typed)
        .on_input(move |v| Message::Setup(on_input(v)))
        .on_submit(Message::Setup(SetupMsg::Next))
        .padding([7, 8])
        .width(width)
        .align_x(side)
        .style(move |theme, status| {
            let style = input_style(theme, status);
            if is_wrong {
                text_input::Style {
                    border: style.border.color(DANGER),
                    ..style
                }
            } else {
                style
            }
        });
    let unit = unit.map(|unit| container(caption(unit)).width(UNIT_WIDTH));
    let label = container(sentence(label)).width(Length::Fill);
    let line = row![label, input, unit].spacing(ITEM_GAP);
    let wrong = wrong.map(error_line);
    column![line.align_y(Alignment::Center), wrong]
        .spacing(SMALL_GAP)
        .into()
}

/// What was left at the end of the year before.
fn left(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.setup.start.year;
    let earlier =
        (!state.is_setup_open()).then(|| caption("Earlier years are not calculated any more."));
    column![
        sentence(format!(
            "The app counts from 1 January {year}. What did you have left on 31 December {}?",
            year - 1
        )),
        column![
            field(state, StartField::Overtime, "Overtime", Some("hours")),
            caption("Missing hours with a minus, for example -4.5"),
        ]
        .spacing(SMALL_GAP),
        field(state, StartField::Vacation, "Vacation", Some("days")),
        caption(state.start_hint()),
        earlier,
    ]
    .spacing(SECTION_GAP)
    .into()
}

fn first_day(state: &EasyHarvest) -> Element<'_, Message> {
    column![
        field(state, StartField::Day, "Your first work day", None),
        caption(
            "Overtime and your vacation days count from this day. Vacation booked earlier in that year is deducted too.",
        ),
    ]
    .spacing(ITEM_GAP)
    .into()
}

/// Everything that was typed, with the balance that follows from it.
pub(super) fn check(state: &EasyHarvest) -> Element<'_, Message> {
    let folder = state.setup_folder_problem();
    // The button says it again, in the place of an error.
    let folder = folder.filter(|problem| state.setup.error.as_ref() != Some(problem));
    let history = state.facts_notice_here();
    let stays = state.window.tray_available.then(|| {
        caption(
            "Closing the window does not end Easy Harvest. Its icon stays beside the clock, perhaps behind the small arrow.",
        )
    });
    let lines = state.check_sentences().into_iter();
    let lines =
        lines.map(|(line, at)| with_link(sentence(line).into(), "Change", SetupMsg::ChangeOn(at)));
    let finish = Message::Setup(SetupMsg::Finish);
    let finish = main_button("Start", state.can_finish().then_some(finish));
    column![
        connected_as(state),
        folder.map(|problem| caption(problem).color(WARNING)),
        history.map(|notice| caption(notice).color(WARNING)),
        column(lines).spacing(ITEM_GAP),
        balance(state),
        stays,
        error(state),
        buttons(Some(back()), Some(finish.into())),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// The balance up to yesterday, or why there is none; nothing without a connection or facts.
pub(super) fn balance(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    if state.client.is_none() || !state.has_usable_facts() {
        return None;
    }
    Some(match &state.preview() {
        Preview::Loading => caption("Loading your bookings from Harvest…").into(),
        Preview::Slow => column![
            caption("Loading your bookings from Harvest…"),
            caption("Harvest answers slowly. You can start anyway.").color(WARNING),
        ]
        .spacing(SMALL_GAP)
        .into(),
        Preview::Failed(why) => {
            let again = Message::Setup(SetupMsg::TryPreview);
            column![
                caption(why).color(WARNING),
                outline_btn("Try again", Ground::Card).on_press(again),
            ]
            .spacing(ITEM_GAP)
            .into()
        }
        Preview::Known(balance) if state.is_unusual(balance) => column![
            sentence(balance.sentence()).color(DANGER),
            error_line("That is unusual. Check the start day, the hours and the pensum."),
        ]
        .spacing(SMALL_GAP)
        .into(),
        Preview::Known(balance) => sentence(balance.sentence()).into(),
    })
}
