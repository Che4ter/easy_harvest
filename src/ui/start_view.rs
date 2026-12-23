//! The last two pages of the setup: since when to count, and the check with the balance.

use iced::widget::{button, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::setup_view::{
    NUMBER_WIDTH, back, buttons, chosen, connected_as, error, main_button, sentence, with_link,
};
use super::{
    DANGER, FONT_MEDIUM, SECTION_GAP, TEXT_PRIMARY, WARNING, caption, card_btn_sm, input_style,
    on_card,
};
use crate::app::{EasyHarvest, Message, Preview, SetupMsg, Since, StartField};

/// The width of the field for a day.
const DAY_WIDTH: f32 = 110.0;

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
        answers.spacing(12),
        fields,
        error(state),
        buttons(Some(back()), Some(go_on.into())),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// One of the two answers, half of the line.
fn answer(label: String, since: Since, is_chosen: bool) -> Element<'static, Message> {
    let label = text(label).font(FONT_MEDIUM).size(14).color(TEXT_PRIMARY);
    let label = label.width(Length::Fill).align_x(Alignment::Center);
    let answer = on_card(button(label).padding([9, 12]))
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
        StartField::Day => ("DD.MM.YYYY", DAY_WIDTH, Alignment::Start),
    };
    let input = text_input(placeholder, typed)
        .on_input(move |v| Message::Setup(on_input(v)))
        .on_submit(Message::Setup(SetupMsg::Next))
        .size(13)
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
    let line = row![label, input, unit].spacing(8);
    let wrong = wrong.map(|text| caption(text).color(DANGER));
    column![line.align_y(Alignment::Center), wrong]
        .spacing(4)
        .into()
}

/// What was left at the end of the year before.
fn left(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.setup.start.year;
    // Whoever has used the app until now has figures: 0 is no answer for them.
    let is_known = state.setup.start.known.is_some();
    let hint = if is_known {
        "The app has used these values until now."
    } else {
        "Nothing left: enter 0. Not known yet: enter 0 and correct it later in Settings → Carryover."
    };
    let earlier = (!state.is_setup_open()).then(|| {
        caption("Earlier years are not calculated any more. What they left is in the two fields.")
    });
    column![
        sentence(format!(
            "The app counts from 1 January {year}. What did you have left on 31 December {}?",
            year - 1
        )),
        column![
            field(state, StartField::Overtime, "Overtime", Some("hours")),
            caption("Missing hours with a minus, for example -4.5"),
        ]
        .spacing(4),
        field(state, StartField::Vacation, "Vacation", Some("days")),
        caption(hint),
        earlier,
    ]
    .spacing(SECTION_GAP)
    .into()
}

fn first_day(state: &EasyHarvest) -> Element<'_, Message> {
    column![
        field(state, StartField::Day, "Your first work day", None),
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
    let lines = state.check_sentences().into_iter();
    let lines = lines.map(|(line, at)| with_link(sentence(line), "Change", SetupMsg::ChangeOn(at)));
    let finish = Message::Setup(SetupMsg::Finish);
    let finish = main_button("Start", state.can_finish().then_some(finish));
    column![
        connected_as(state),
        folder.map(|problem| caption(problem).color(WARNING)),
        history.map(|notice| caption(notice).color(WARNING)),
        column(lines).spacing(8),
        balance(state),
        stays,
        error(state),
        buttons(Some(back()), Some(finish.into())),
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
        Preview::Slow => column![
            caption("Loading your bookings from Harvest…"),
            caption("Harvest answers slowly. You can start anyway.").color(WARNING),
        ]
        .spacing(4)
        .into(),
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
