//! The pensum in the settings and on the team member card: the list with its form, and what is wrong
//! with the facts.

use iced::widget::{Column, Space, button, column, container, row};
use iced::{Alignment, Element, Length};

use super::delete_question::{DeleteButton, delete_question, question_with};
use super::kit::{
    Ground, badge, caption, error_line, field_label, input, outline_btn, outlined, primary_btn,
    section_heading, small_btn,
};
use super::theme::{
    DANGER, DATE_FIELD_WIDTH, ITEM_GAP, LIST_ROW_SPACING, SECTION_GAP, SMALL_GAP, TEXT_MUTED,
    TEXT_PRIMARY, WARNING,
};
use crate::app::{
    EasyHarvest, Group, ListEntry, ListedPensum, Message, PensumEffect, PensumForm, PensumMsg,
    PensumRow, Person,
};

// Fixed widths, so the columns line up whatever buttons a row has. Together with a date and the
// mark "planned" they fit into the member card of the smallest window.
const PERCENTAGE_WIDTH: f32 = 52.0;
const HOURS_WIDTH: f32 = 68.0;
const EDIT_WIDTH: f32 = 42.0;
const DELETE_WIDTH: f32 = 56.0;
const ROW_GAP: f32 = 6.0;
// The labels of the ways out of facts that cannot be used.
const TRY_AGAIN_WIDTH: f32 = 54.0;
const START_NEW_WIDTH: f32 = 108.0;
/// Three lines, as in the smallest window.
const QUESTION_HEIGHT: f32 = 48.0;

/// The pensum of `who`: the list with its form, or why it cannot be shown.
pub(super) fn pensum_section(state: &EasyHarvest, who: Person) -> Element<'_, Message> {
    let mut section = match who {
        Person::Own => column![section_heading("Pensum")],
        Person::Member(_) => column![field_label("Pensum")],
    }
    .spacing(ITEM_GAP);
    if let Some(notice) = state.facts_notice() {
        return match who {
            Person::Own => section.push(problem_notice(state)),
            // The way out is beside the user's own pensum.
            Person::Member(_) => section.push(facts_unusable(notice)),
        }
        .into();
    }
    let rows = state.pensum_rows(who).into_iter();
    let rows = rows.map(|listed| pensum_row(state, who, listed));
    // The notice comes and goes: in one part with the list, so that the form keeps its place.
    let list = Column::with_children(rows).spacing(LIST_ROW_SPACING);
    section = section.push(list);
    section = match state.pensum_form(who) {
        Some(form) => section.push(form_view(state, form)),
        None => section.push(
            outline_btn("+ Pensum change", Ground::Card)
                .on_press(Message::Pensum(PensumMsg::AddOpen(who))),
        ),
    };
    section = section.push(follow_up(state, who));
    if who != Person::Own {
        let whose = caption("Your entries here do not change this person\u{2019}s own app.");
        section = section.push(Element::from(whose));
    }
    section.into()
}

fn pensum_row(state: &EasyHarvest, who: Person, listed: ListedPensum) -> Element<'_, Message> {
    let mark = listed.mark.map(|mark| badge(mark.to_string()));
    let value = |content: String, width: f32| {
        field_label(content)
            .color(TEXT_PRIMARY)
            .align_x(Alignment::End)
            .width(width)
    };
    let edit = small_btn("Edit", TEXT_MUTED)
        .width(EDIT_WIDTH)
        .on_press(Message::Pensum(PensumMsg::EditOpen(who, listed.row)));
    let hours_and_edit = row![value(listed.hours, HOURS_WIDTH), edit]
        .spacing(ROW_GAP)
        .align_y(Alignment::Center);
    let deleted = match listed.row {
        PensumRow::Start => None,
        PensumRow::From(date) => Some(date),
    }
    .filter(|&date| state.is_asking_to_delete(who, ListEntry::PensumChange(date)));
    let buttons: Element<Message> =
        match listed.row {
            PensumRow::Start => hours_and_edit.into(),
            PensumRow::From(date) if deleted.is_some() => delete_question(
                Some("Delete?"),
                small_btn("Cancel", TEXT_MUTED)
                    .width(DELETE_WIDTH)
                    .on_press(Message::Pensum(PensumMsg::DeleteCancel)),
                Message::Pensum(PensumMsg::Delete(who, date)),
            ),
            PensumRow::From(date) => {
                hours_and_edit
                    .push(small_btn("Delete", DANGER).width(DELETE_WIDTH).on_press(
                        Message::Pensum(PensumMsg::DeleteAsk(who, ListEntry::PensumChange(date))),
                    ))
                    .into()
            }
        };
    let line = row![
        caption(listed.row),
        mark,
        Space::new().width(Length::Fill),
        value(listed.percentage, PERCENTAGE_WIDTH),
        container(buttons)
            .width(HOURS_WIDTH + EDIT_WIDTH + DELETE_WIDTH + 2.0 * ROW_GAP)
            .align_x(if deleted.is_some() {
                Alignment::End
            } else {
                Alignment::Start
            }),
    ]
    .spacing(ROW_GAP)
    .align_y(Alignment::Center);
    let effect = deleted.and_then(|date| state.deletion_effect(who, date));
    let effect = effect.map(effect_text);
    column![line, effect].spacing(SMALL_GAP).into()
}

fn form_view<'a>(state: &'a EasyHarvest, form: &'a PensumForm) -> Element<'a, Message> {
    let date: Element<Message> = if form.is_start() {
        caption(PensumRow::Start).into()
    } else {
        row![
            field_label("Valid from"),
            input("DD.MM.YYYY", &form.date_input)
                .on_input(|v| Message::Pensum(PensumMsg::DateChanged(v)))
                .on_submit(Message::Pensum(PensumMsg::Save))
                .padding([6, 10])
                .width(DATE_FIELD_WIDTH),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center)
        .into()
    };
    let inputs = row![
        date,
        Space::new().width(ITEM_GAP),
        field_label("New pensum"),
        input("", &form.percentage_input)
            .on_input(|v| Message::Pensum(PensumMsg::PercentageChanged(v)))
            .on_submit(Message::Pensum(PensumMsg::Save))
            .padding([6, 10])
            .align_x(Alignment::End)
            .width(72),
        caption("%"),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center);
    column![
        inputs,
        state.pensum_effect().map(effect_text),
        form.error.as_ref().map(error_line),
        row![
            Space::new().width(Length::Fill),
            outline_btn("Cancel", Ground::Card).on_press(Message::Pensum(PensumMsg::Cancel)),
            primary_btn("Save").on_press(Message::Pensum(PensumMsg::Save)),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center),
    ]
    .spacing(ITEM_GAP)
    .into()
}

/// What an open form or question does to the days, a warning when past ones change.
fn effect_text(effect: PensumEffect) -> Element<'static, Message> {
    let color = if effect.is_past {
        WARNING
    } else {
        TEXT_PRIMARY
    };
    caption(effect.text).color(color).into()
}

fn facts_unusable(notice: &'static str) -> Element<'static, Message> {
    error_line(notice).into()
}

/// Why the facts cannot be used and the ways out; nothing while they can.
pub(super) fn problem_notice(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let problem = state.facts_problem()?;
    let is_asking = state.is_asking_to_delete(Person::Own, ListEntry::MissingFacts);
    let question = is_asking
        .then(|| error_line("The folder may still be syncing. Start a new history anyway?"));
    let asks_first = state.asks_before_new_facts();
    let ways = if is_asking {
        WaysOut::Answers
    } else if !state.can_start_new_facts() {
        WaysOut::TryAgain
    } else if asks_first {
        WaysOut::AskToStart
    } else {
        WaysOut::Start
    };
    let lost = (ways != WaysOut::TryAgain).then(|| {
        caption(
            "A new history starts with the pensum from the first start of this version, for all days. What was entered since, also extra vacation days and carryovers, is lost.",
        )
    });
    let notice = column![
        facts_unusable(state.facts_notice_here()?),
        caption(problem),
        lost,
        // Beside the buttons and with room for its lines, so that asking moves nothing.
        row![ways_out(ways), question]
            .height(if asks_first {
                Length::Fixed(QUESTION_HEIGHT)
            } else {
                Length::Shrink
            })
            .spacing(ITEM_GAP)
            .align_y(Alignment::Center),
    ]
    .spacing(ITEM_GAP);
    Some(notice.into())
}

/// The buttons below the notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaysOut {
    /// Another file is to blame, so a new history would not help.
    TryAgain,
    Start,
    /// A question comes before the new history.
    AskToStart,
    /// The answers to that question.
    Answers,
}

/// The buttons of `ways`; "Cancel" is in the place of the last one.
fn ways_out(ways: WaysOut) -> Element<'static, Message> {
    const PADDING: f32 = 24.0;
    let start = Message::Pensum(PensumMsg::StartNew);
    let ask = PensumMsg::DeleteAsk(Person::Own, ListEntry::MissingFacts);
    let pressed = match ways {
        WaysOut::Answers => {
            let cancel = wide_btn("Cancel", START_NEW_WIDTH)
                .on_press(Message::Pensum(PensumMsg::DeleteCancel));
            return in_place(
                question_with(DeleteButton::Card, None, cancel, start),
                PADDING,
            );
        }
        WaysOut::TryAgain => None,
        WaysOut::Start => Some(start),
        WaysOut::AskToStart => Some(Message::Pensum(ask)),
    };
    let start =
        pressed.map(|pressed| wide_btn("Start a new history", START_NEW_WIDTH).on_press(pressed));
    let try_again =
        wide_btn("Try again", TRY_AGAIN_WIDTH).on_press(Message::Pensum(PensumMsg::TryAgain));
    if start.is_none() {
        return try_again.into();
    }
    in_place(row![try_again, start].spacing(ITEM_GAP).into(), PADDING)
}

/// `buttons` at the end of the room of the two buttons, each with this `padding`.
fn in_place(buttons: Element<'static, Message>, padding: f32) -> Element<'static, Message> {
    container(buttons)
        .width(TRY_AGAIN_WIDTH + padding + ITEM_GAP + START_NEW_WIDTH + padding)
        .align_x(Alignment::End)
        .into()
}

/// A button with a label of `width`, because it takes the place of another one.
fn wide_btn(label: &str, width: f32) -> button::Button<'_, Message> {
    let label = field_label(label).width(width).align_x(Alignment::Center);
    outlined(label, Ground::Card)
}

/// What to look at after the last change of `who`; nothing when nothing was found.
fn follow_up(state: &EasyHarvest, who: Person) -> Option<Element<'_, Message>> {
    let found = state.pensum_follow_up(who)?;
    let line = |content: String, color| Element::from(caption(content).color(color));
    let list = |heading: &str, lines: Vec<String>| {
        (!lines.is_empty()).then(|| {
            let lines = lines.into_iter().map(|content| line(content, TEXT_PRIMARY));
            column![line(heading.to_owned(), WARNING)]
                .extend(lines)
                .spacing(SMALL_GAP)
        })
    };
    let bookings = list(
        "Vacation that is still booked with the old hours:",
        found.bookings,
    );
    let unsure = found.unsure.into_iter().map(|group| {
        let button = group.correct.map(|(label, group)| {
            let correct = Message::Pensum(PensumMsg::CorrectBookings(group));
            let button = outline_btn(label, Ground::Card).on_press(correct);
            row![Space::new().width(Length::Fill), button]
        });
        let bookings = list(&group.reason, group.bookings);
        column![bookings, button].spacing(SMALL_GAP).into()
    });
    let unsure = (unsure.len() > 0).then(|| Column::with_children(unsure).spacing(SECTION_GAP));
    let by_hand = list(
        "Entered by hand in the years this change affects. Check whether it is still right:",
        found.by_hand,
    );
    let problems = (!found.problems.is_empty()).then(|| {
        let problems = found.problems.into_iter();
        Column::with_children(problems.map(|p| line(p, DANGER))).spacing(SMALL_GAP)
    });
    let buttons = found.running.is_none().then(|| {
        let again = Message::Pensum(PensumMsg::ReadBookingsAgain(who));
        row![
            Space::new().width(Length::Fill),
            outline_btn("Close", Ground::Card)
                .on_press(Message::Pensum(PensumMsg::CloseFollowUp(who))),
            found
                .can_try_again
                .then(|| outline_btn("Try again", Ground::Card).on_press(again)),
            found.correct.map(|label| {
                primary_btn(label)
                    .on_press(Message::Pensum(PensumMsg::CorrectBookings(Group::Sure)))
            }),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center)
    });
    let notice = column![
        bookings,
        unsure,
        problems,
        found.hint.map(caption),
        by_hand,
        found.running.map(caption),
        buttons,
    ]
    .spacing(ITEM_GAP);
    Some(notice.into())
}
