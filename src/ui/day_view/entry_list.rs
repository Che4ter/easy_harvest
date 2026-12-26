//! The entries of the day.

use super::super::delete_question::delete_question;
use super::super::kit::{
    amount, caption, dot, large_primary_btn, list_row, muted, name, section_heading, small_btn,
};
use super::super::theme::{
    ACCENT, DANGER, FONT_MEDIUM, HEADING, ITEM_GAP, LINE_GAP, LIST_ROW_SPACING, SECTION_GAP,
    SMALL_GAP, SUCCESS, TEXT_MUTED, with_alpha,
};
use super::status_badge;
use crate::app::{EasyHarvest, EntryMsg, ListEntry, Message, PensumMsg, Person};
use easy_harvest_core::models::{ApprovalStatus, TimeEntry};
use easy_harvest_core::show::h_mm;
use iced::widget::{Space, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Padding};

pub(super) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let impersonating = state.impersonating.is_some();

    let mut header_row = row![
        section_heading("Time Entries"),
        Space::new().width(Length::Fill)
    ]
    .align_y(Alignment::Center);
    if !impersonating {
        let add_btn =
            large_primary_btn("+ Add Entry").on_press(Message::Entry(Box::new(EntryMsg::ShowForm)));
        header_row = header_row.push(add_btn);
    }

    let header = container(header_row)
        .padding(Padding::ZERO.bottom(SECTION_GAP))
        .width(Length::Fill);

    let entries: Element<Message> = if let Some(note) = state.day_note() {
        container(muted(note))
            .padding([32, 0])
            .width(Length::Fill)
            .center_x(Length::Fill)
            .into()
    } else if state.entries.is_empty() {
        container(
            column![
                text("No entries yet")
                    .font(FONT_MEDIUM)
                    .size(HEADING)
                    .color(TEXT_MUTED),
                caption(if impersonating {
                    "Read-only view — nothing tracked yet"
                } else if state.client.is_none() {
                    "Connect to Harvest in Settings to see your entries"
                } else {
                    "Click + Add Entry to start tracking"
                })
                .color(with_alpha(TEXT_MUTED, 0.6)),
            ]
            .spacing(ITEM_GAP)
            .align_x(Alignment::Center),
        )
        .padding([40, 0])
        .width(Length::Fill)
        .center_x(Length::Fill)
        .into()
    } else {
        let rows: Vec<Element<Message>> =
            state.entries.iter().map(|e| entry_row(state, e)).collect();
        scrollable(column(rows).spacing(LIST_ROW_SPACING).width(Length::Fill))
            .height(Length::Fill)
            .into()
    };

    container(column![header, entries])
        .padding(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn entry_row<'a>(state: &EasyHarvest, entry: &'a TimeEntry) -> Element<'a, Message> {
    let locked_indicator = entry_status_badge(entry);

    let client_project = name(format!("{} › {}", entry.client.name, entry.project.name));
    let notes = entry.notes.as_deref().filter(|n| !n.is_empty());
    let hours = amount(h_mm(state.live_hours(entry)), ACCENT);

    let actions = entry_actions(state, entry);

    let title: Element<Message> = if entry.is_running {
        row![dot(SUCCESS), client_project]
            .spacing(SMALL_GAP)
            .align_y(Alignment::Center)
            .into()
    } else {
        client_project.into()
    };

    let left_col = column![title, caption(&entry.task.name), notes.map(caption)]
        .spacing(LINE_GAP)
        .width(Length::Fill);

    let right_col = column![locked_indicator, hours, actions]
        .spacing(SMALL_GAP)
        .align_x(Alignment::End);

    list_row(row![left_col, right_col].align_y(Alignment::Start)).into()
}

/// Builds the billed / pending / approved / locked badge of an entry row.
fn entry_status_badge(entry: &TimeEntry) -> Option<Element<'_, Message>> {
    if entry.is_billed {
        Some(status_badge("Billed", TEXT_MUTED).into())
    } else if entry.approval_status == Some(ApprovalStatus::Submitted) {
        Some(status_badge("Pending", ACCENT).into())
    } else if entry.approval_status == Some(ApprovalStatus::Approved) {
        Some(status_badge("Approved", SUCCESS).into())
    } else if entry.is_locked {
        Some(status_badge("Locked", ACCENT).into())
    } else {
        None
    }
}

/// Builds the start / stop timer button of an entry row.
fn entry_timer_button<'a>(entry: &TimeEntry, impersonating: bool) -> Option<Element<'a, Message>> {
    if entry.is_running {
        let stop = small_btn("■  Stop", SUCCESS).on_press_maybe(
            (!impersonating).then_some(Message::Entry(Box::new(EntryMsg::TimerStop(entry.id)))),
        );
        Some(stop.into())
    } else if !entry.is_locked && entry.approval_status != Some(ApprovalStatus::Submitted) {
        let start = small_btn("▶  Start", TEXT_MUTED).on_press_maybe(
            (!impersonating).then_some(Message::Entry(Box::new(EntryMsg::TimerStart(entry.id)))),
        );
        Some(start.into())
    } else {
        None
    }
}

/// Builds the confirm-delete row or the timer / edit / delete buttons of an entry row.
fn entry_actions<'a>(state: &EasyHarvest, entry: &TimeEntry) -> Option<Element<'a, Message>> {
    let impersonating = state.impersonating.is_some();
    let can_delete = !impersonating && !state.is_deleting_entry(entry.id);
    let timer_btn = entry_timer_button(entry, impersonating);
    let locked_or_pending =
        entry.is_locked || entry.approval_status == Some(ApprovalStatus::Submitted);
    if locked_or_pending {
        return None;
    }
    let actions = if state.is_asking_to_delete(Person::Own, ListEntry::DayEntry(entry.id)) {
        delete_question(
            Some("Delete?"),
            small_btn("Cancel", TEXT_MUTED).on_press(Message::Pensum(PensumMsg::DeleteCancel)),
            Message::Entry(Box::new(EntryMsg::Delete(entry.id))),
        )
    } else {
        row![
            timer_btn,
            Space::new().width(LINE_GAP),
            small_btn("Edit", TEXT_MUTED).on_press_maybe(
                (!impersonating).then_some(Message::Entry(Box::new(EntryMsg::Edit(entry.id))))
            ),
            Space::new().width(LINE_GAP),
            small_btn("Delete", DANGER).on_press_maybe(can_delete.then_some(Message::Pensum(
                PensumMsg::DeleteAsk(Person::Own, ListEntry::DayEntry(entry.id),)
            ))),
        ]
        .align_y(Alignment::Center)
        .into()
    };
    Some(actions)
}
