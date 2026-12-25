//! The entries of the day below the entry form, after a create request without an answer: the user
//! sees whether the entry exists without losing what was typed.

use easy_harvest_core::show::h_mm;
use iced::Element;
use iced::widget::{column, text};

use crate::app::{EasyHarvest, EntryForm, Message};

use super::{FONT_REGULAR, TEXT_PRIMARY, caption, field_label};

/// Nothing unless the form's last create request is unconfirmed.
pub(super) fn view<'a>(state: &'a EasyHarvest, form: &EntryForm) -> Element<'a, Message> {
    if !form.check_day {
        return iced::widget::Space::new().into();
    }
    let mut list = column![field_label("Booked on this day")].spacing(4);
    if state.entries.is_empty() {
        list = list.push(caption("No entries"));
    }
    for entry in &state.entries {
        let hours = h_mm(state.live_hours(entry));
        let note = entry.notes.as_deref().unwrap_or_default();
        list = list.push(
            text(format!(
                "{hours}  {} › {}  {note}",
                entry.project.name, entry.task.name
            ))
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_PRIMARY),
        );
    }
    list.into()
}
