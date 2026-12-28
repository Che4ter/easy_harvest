//! The entries of the day below the entry form, after a create request without an answer: the user
//! sees whether the entry exists without losing what was typed.

use easy_harvest_core::show::h_mm;
use iced::Element;
use iced::widget::column;

use crate::app::{EasyHarvest, EntryForm, Message};

use super::kit::{caption, field_label};
use super::theme::{SMALL_GAP, TEXT_PRIMARY};

/// Nothing unless the form's last create request is unconfirmed.
pub(super) fn view<'a>(state: &'a EasyHarvest, form: &EntryForm) -> Option<Element<'a, Message>> {
    if !form.check_day {
        return None;
    }
    let mut list = column![field_label("Booked on this day")].spacing(SMALL_GAP);
    if let Some(note) = state.check_note() {
        return Some(list.push(caption(note)).into());
    }
    if state.entries.is_empty() {
        list = list.push(caption("No entries"));
    }
    for entry in &state.entries {
        let hours = h_mm(state.live_hours(entry));
        let note = entry.notes.as_deref().unwrap_or_default();
        list = list.push(
            caption(format!(
                "{hours}  {} › {}  {note}",
                entry.project.name, entry.task.name
            ))
            .color(TEXT_PRIMARY),
        );
    }
    Some(list.into())
}
