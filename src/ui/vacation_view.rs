use easy_harvest_core::show::{Decimals, is_nothing, month_abbr, unsigned};
use iced::alignment::Horizontal;
use iced::widget::{Button, Row, Space, column, container, row};
use iced::{Alignment, Color, Element, Length};

use super::amount::days_with_hours;
use super::carryover_view::{LOADING_YEARS, years_missing};
use super::delete_question::{DeleteButton, Deletion};
use super::kit::{
    Ground, accent_card, amount, caption, error_line, field_label, form_buttons, input, list_row,
    muted, name, outline_btn, page, primary_btn, refresh_btn, stat_chip, toggle, year_switch,
};
use super::theme::{
    ACCENT, DANGER, FORM_FIELD_GAP, ITEM_GAP, LINE_GAP, LIST_ROW_SPACING, SECTION_GAP, SUCCESS,
    SURFACE_RAISED,
};
use crate::app::{
    EasyHarvest, ListEntry, Load, Message, Page, Person, VacationForm, VacationMsg, VacationSummary,
};
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::time::Date;

const PLANNED_COLOR: Color = Color {
    r: 0.42,
    g: 0.71,
    b: 0.98,
    a: 1.0,
};

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.vacation.year;

    let impersonating = state.impersonating.is_some();
    let task_ids = state
        .vacation_tasks(state.shown_person())
        .unwrap_or_default();
    let year_row = year_nav_row(state, !impersonating && !task_ids.is_empty());

    if task_ids.is_empty() {
        let notice = if impersonating {
            "No vacation task is known for this person."
        } else {
            "The app does not know yet on which task you book vacation in Harvest."
        };
        let choose = primary_btn("Choose the vacation task")
            .on_press(Message::Vacation(VacationMsg::ChooseTask));
        return year_row_notice(year_row, notice, (!impersonating).then_some(choose));
    }

    let who = state.shown_person();
    let notice = state.facts_notice_of(who);
    let (None, Some(hours)) = (notice, state.work_hours(who)) else {
        let unknown = "The pensum is not known, so no vacation is shown.";
        return year_row_notice(year_row, notice.unwrap_or(unknown), None);
    };
    let today = state.now.date();
    // Days that are not booked have no date: their hours are those of today.
    let daily_hours = hours.daily_hours(today);

    // Filter and sort vacation entries for this year
    let mut vac_entries: Vec<&TimeEntry> = state
        .vacation
        .entries
        .iter()
        .filter(|e| task_ids.contains(&e.task.id))
        .collect();
    vac_entries.sort_by(|a, b| a.spent_date.cmp(&b.spent_date));

    // The entries are of this year only, so they need no earlier one.
    let entries = || Some(entries_list(state, &vac_entries, &hours));
    let (figures, entries) = match state.vacation_summary() {
        Load::Loading => (column![muted("Loading…")], None),
        Load::NotLoaded => (column![muted("Not loaded.")], None),
        Load::NoEntry(why) => (column![muted(why)], None),
        Load::LoadingYears => (column![muted(LOADING_YEARS)], entries()),
        Load::YearsMissing => {
            let refresh = Message::Vacation(VacationMsg::Refresh);
            (column![years_missing(refresh, Ground::Page)], entries())
        }
        Load::Loaded(summary) => {
            let figures = column![
                summary_row(&summary, daily_hours),
                caption(entitlement_text(year, &summary, daily_hours)),
            ];
            (figures.spacing(SECTION_GAP), entries())
        }
    };

    // Add form
    let form = state.vacation.form.as_ref();
    let form_el = form.map(|form| vacation_form_view(form, state));

    // Parts that come with an answer are grouped, so that the fields of both forms keep their
    // places.
    let own_days = column![figures, form_el, entries].spacing(SECTION_GAP);

    page(column![
        year_row,
        own_days,
        super::extra_vacation_view::year_section(state, year),
    ])
}

/// Year navigation row: previous/next year, refresh, and the add button if vacation can be booked.
fn year_nav_row(state: &EasyHarvest, can_book: bool) -> Row<'_, Message> {
    // "Cancel" is in the form: here the second click of a double click would close it again.
    // "Refresh" does not move into this place either.
    let add = (can_book && state.vacation.form.is_none()).then(|| {
        let add = primary_btn("+ Add").on_press(Message::Vacation(VacationMsg::ShowForm));
        row![add, Space::new().width(ITEM_GAP)]
    });
    let can_refresh = !state.is_loading(&Page::Vacation);
    let refresh = can_refresh.then_some(Message::Vacation(VacationMsg::Refresh));

    year_switch(
        state.vacation.year,
        Message::Vacation(VacationMsg::YearPrev),
        Message::Vacation(VacationMsg::YearNext),
    )
    .push(Space::new().width(Length::Fill))
    .push(add)
    .push(refresh_btn("↻  Refresh").on_press_maybe(refresh))
}

/// Page showing only the year row, one muted line of text and the button that helps.
fn year_row_notice<'a>(
    year_row: Row<'a, Message>,
    notice: &'a str,
    help: Option<Button<'a, Message>>,
) -> Element<'a, Message> {
    page(column![year_row, muted(notice), help])
}

/// Used / planned / remaining stat chips in days: the first two with the hours of their entries,
/// what remains with `daily_hours` per day.
fn summary_row(summary: &VacationSummary, daily_hours: f64) -> Row<'static, Message> {
    let days_remaining = summary.days_remaining;
    let rem_color = if days_remaining <= 5.0 {
        DANGER
    } else {
        SUCCESS
    };

    row![
        stat_chip(
            "Used",
            format!("{:.2}", summary.used_days),
            format!("({:.2}h)", summary.used_hours),
            ACCENT
        ),
        stat_chip(
            "Planned",
            format!("{:.2}", summary.booked_days),
            format!("({:.2}h)", summary.booked_hours),
            PLANNED_COLOR
        ),
        stat_chip(
            "Remaining",
            unsigned(days_remaining, Decimals::Two),
            format!(
                "({}h)",
                unsigned(days_remaining * daily_hours, Decimals::Two)
            ),
            rem_color
        ),
    ]
    .spacing(ITEM_GAP)
}

/// Caption under the summary: total entitlement, with the extra days and the carryover split out
/// when there are any.
fn entitlement_text(year: i32, summary: &VacationSummary, daily_hours: f64) -> String {
    let (total_days, extra_days, carryover_days) = (
        summary.total_days,
        summary.extra_days,
        summary.carryover_days,
    );
    let total = unsigned(total_days, Decimals::Two);
    let total_hours = unsigned(total_days * daily_hours, Decimals::Two);
    let sign = |days: f64| if days > 0.0 { "+" } else { "-" };
    let extra = if is_nothing(extra_days, Decimals::Two) {
        String::new()
    } else {
        format!(" {} {:.2}d extra", sign(extra_days), extra_days.abs())
    };
    let carried = if is_nothing(carryover_days, Decimals::Two) {
        String::new()
    } else {
        format!(
            " {} {:.2}d ({:.2}h) carried over from {}",
            sign(carryover_days),
            carryover_days.abs(),
            carryover_days.abs() * daily_hours,
            year - 1,
        )
    };
    if extra.is_empty() && carried.is_empty() {
        return format!("{total} days total entitlement  ({total_hours}h)");
    }
    let base = unsigned(total_days - carryover_days - extra_days, Decimals::Two);
    // Joined by spaces at which no line breaks.
    let total = format!("= {total} days  ({total_hours}h)").replace(' ', "\u{a0}");
    format!("{base}d base{extra}{carried} {total}")
}

/// The year's vacation entries as rows, or a hint when there are none.
fn entries_list<'a>(
    state: &EasyHarvest,
    vac_entries: &[&'a TimeEntry],
    hours: &WorkHours,
) -> Element<'a, Message> {
    if vac_entries.is_empty() {
        muted("No vacation entries for this year.").into()
    } else {
        let today = state.now.date();
        let rows: Vec<Element<Message>> = vac_entries
            .iter()
            .map(|e| {
                let date = Date::parse_iso(&e.spent_date).unwrap_or(today);
                let days = hours.days(e.hours, date);
                vacation_row(state, e, days, date > today)
            })
            .collect();
        column(rows).spacing(LIST_ROW_SPACING).into()
    }
}

// ── Add vacation form ─────────────────────────────────────────────────────────

fn vacation_form_view<'a>(form: &VacationForm, state: &'a EasyHarvest) -> Element<'a, Message> {
    let hint =
        caption("Weekends and public holidays are skipped, a half holiday books half a day.");
    let planned = state.planned_vacation();
    let (full_label, half_label) = state.day_type_labels();
    let planned_el = planned.map(|planned| caption(planned.to_string()));

    let submit_label = if form.submitting {
        "Adding…"
    } else if form.allow_double {
        "Book anyway"
    } else {
        "Add vacation"
    };
    let submit = (!form.submitting).then_some(Message::Vacation(VacationMsg::FormSubmit));
    // While a booking runs its form stays, so its result has a place.
    let cancel = (!form.submitting).then_some(Message::Vacation(VacationMsg::HideForm));

    let form = column![
        date_inputs(form, submit.clone()),
        day_type_row(form, full_label, half_label),
        task_picker(form, state),
        hint,
        planned_el,
        form.error.as_ref().map(error_line),
        form_buttons(
            primary_btn(submit_label).on_press_maybe(submit),
            outline_btn("Cancel", Ground::Card).on_press_maybe(cancel),
        ),
    ];
    accent_card(form.spacing(ITEM_GAP)).into()
}

/// Vacation form: the full-day / half-day toggle.
fn day_type_row(
    form: &VacationForm,
    full_label: String,
    half_label: String,
) -> Row<'static, Message> {
    let full = Message::Vacation(VacationMsg::DayTypeFull);
    let half = Message::Vacation(VacationMsg::DayTypeHalf);
    row![
        toggle(full_label, form.full_day, Ground::Card, full),
        toggle(half_label, !form.full_day, Ground::Card, half),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center)
}

/// Vacation form: one toggle per vacation task, shown only when several are configured.
fn task_picker<'a>(form: &VacationForm, state: &'a EasyHarvest) -> Option<Element<'a, Message>> {
    let task_ids = &state.settings.holiday_task_ids;
    if task_ids.len() < 2 {
        return None;
    }
    let buttons: Vec<Element<Message>> = task_ids
        .iter()
        .filter_map(|&id| {
            let mut tasks = state.assignments.iter().flat_map(|a| &a.task_assignments);
            let task = tasks.find(|assigned| assigned.task.id == id)?;
            let choose = Message::Vacation(VacationMsg::TaskSelected(id));
            let is_chosen = form.selected_task_id == Some(id);
            Some(toggle(&task.task.name, is_chosen, Ground::Card, choose).into())
        })
        .collect();
    (!buttons.is_empty()).then(|| {
        let buttons = row(buttons).spacing(ITEM_GAP).align_y(Alignment::Center);
        column![field_label("Vacation task"), buttons]
            .spacing(FORM_FIELD_GAP)
            .into()
    })
}

/// What the field "To" shows while it is empty.
pub(crate) const TO_EXAMPLE: &str = "DD.MM.YYYY, empty for one day";

/// Vacation form: the From / To date inputs.
fn date_inputs(form: &VacationForm, submit: Option<Message>) -> Row<'static, Message> {
    let from = input("DD.MM.YYYY", &form.from_input)
        .on_input(|v| Message::Vacation(VacationMsg::FromChanged(v)))
        .on_submit_maybe(submit.clone());
    let to = input(TO_EXAMPLE, &form.to_input)
        .on_input(|v| Message::Vacation(VacationMsg::ToChanged(v)))
        .on_submit_maybe(submit);
    row![
        column![field_label("From"), from]
            .spacing(FORM_FIELD_GAP)
            .width(Length::Fill),
        column![field_label("To"), to]
            .spacing(FORM_FIELD_GAP)
            .width(Length::FillPortion(2)),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::End)
}

// ── Entry row ─────────────────────────────────────────────────────────────────

const DATE_WIDTH: f32 = 96.0;
/// Fits `1.00 days  (8.00h)`.
const HOURS_WIDTH: f32 = 150.0;
const DELETE_WIDTH: f32 = 32.0;

fn vacation_row<'a>(
    state: &EasyHarvest,
    entry: &'a TimeEntry,
    days: f64,
    is_future: bool,
) -> Element<'a, Message> {
    let date_str = Date::parse_iso(&entry.spent_date).map_or_else(
        || entry.spent_date.clone(),
        |d| format!("{:2} {}", d.day(), month_abbr(d.month())),
    );

    let day_str = days_with_hours(days, entry.hours);

    let hours_color = if is_future { PLANNED_COLOR } else { ACCENT };

    let notes = entry.notes.clone().unwrap_or_default();
    let notes_el = (!notes.is_empty()).then(|| caption(notes));

    let hours = amount(day_str, hours_color)
        .width(HOURS_WIDTH)
        .align_x(Horizontal::Right);
    // Until Harvest has answered nobody knows whether the entry is gone.
    let can_delete = is_future
        && entry.can_be_changed()
        && state.impersonating.is_none()
        && !state.is_deleting_entry(entry.id);
    let deletion = can_delete.then(|| {
        Deletion::new(
            state.delete_question(),
            Person::Own,
            ListEntry::Booking(entry.id),
            DeleteButton::Chip,
            Message::Vacation(VacationMsg::DeleteEntry(entry.id)),
        )
    });
    let delete = container(deletion.as_ref().map(Deletion::button))
        .width(DELETE_WIDTH)
        .height(super::kit::DELETE_CHIP_HEIGHT)
        .align_x(Horizontal::Right);

    let row = row![
        caption(date_str).width(DATE_WIDTH),
        column![name(&entry.task.name), notes_el]
            .spacing(LINE_GAP)
            .width(Length::Fill),
        hours,
        delete,
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center);
    let row = match deletion {
        Some(deletion) => deletion.over(row, SURFACE_RAISED),
        None => row.into(),
    };
    list_row(row).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary_of(base: f64, extra_days: f64, carryover_days: f64) -> VacationSummary {
        VacationSummary {
            total_days: base + extra_days + carryover_days,
            carryover_days,
            extra_days,
            ..VacationSummary::default()
        }
    }

    /// The caption of 2027 at 8.2 hours a day, as it reads.
    fn text_of(base: f64, extra_days: f64, carryover_days: f64) -> String {
        let summary = summary_of(base, extra_days, carryover_days);
        entitlement_text(2027, &summary, 8.2).replace('\u{a0}', " ")
    }

    #[test]
    fn extra_days_have_their_own_part_of_the_caption() {
        assert_eq!(
            text_of(25.0, 5.0, 3.0),
            "25.00d base + 5.00d extra + 3.00d (24.60h) carried over from 2026 = 33.00 days  (270.60h)"
        );
        assert_eq!(
            text_of(25.0, -3.0, 0.0),
            "25.00d base - 3.00d extra = 22.00 days  (180.40h)"
        );
        assert_eq!(
            text_of(25.0, 2.08, -1.5),
            "25.00d base + 2.08d extra - 1.50d (12.30h) carried over from 2026 = 25.58 days  (209.76h)"
        );
    }

    /// A line breaks only at a plain space, so the total and its hours stay together.
    #[test]
    fn the_total_and_its_hours_are_not_split() {
        let text = entitlement_text(2027, &summary_of(25.0, 5.0, 3.0), 8.2);
        let last = text.rsplit(' ').next().unwrap();
        assert_eq!(last, "=\u{a0}33.00\u{a0}days\u{a0}\u{a0}(270.60h)");
    }

    /// Taking the parts off the total again leaves a hair less than 0.
    #[test]
    fn a_base_of_nothing_has_no_sign() {
        let text = text_of(0.0, 0.1, 0.7);
        assert!(text.starts_with("0.00d base + 0.10d extra"), "{text}");
    }

    #[test]
    fn without_extra_days_the_caption_names_none() {
        assert_eq!(
            text_of(25.0, 0.0, 0.0),
            "25.00 days total entitlement  (205.00h)"
        );
        assert_eq!(
            text_of(25.0, 0.0, 3.0),
            "25.00d base + 3.00d (24.60h) carried over from 2026 = 28.00 days  (229.60h)"
        );
        assert_eq!(
            text_of(25.0, 0.0, -3.0),
            "25.00d base - 3.00d (24.60h) carried over from 2026 = 22.00 days  (180.40h)"
        );
    }
}
