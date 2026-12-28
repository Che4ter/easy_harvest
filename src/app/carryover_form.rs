//! The carryover somebody types for themselves: an official figure, or what they bring along from
//! the time before the app. Its vacation is typed and kept in days.

use std::ops::RangeInclusive;

use super::pensum::FactsSaveError;
use super::profile::{field_text, field_value};
use super::{EasyHarvest, Message, Person, Task};
use easy_harvest_core::carryover::Carried;
use easy_harvest_core::state::employment::{CarriedVacation, Figure, FigureOrigin};
use easy_harvest_core::typed;

#[cfg(test)]
mod tests;

/// The first year something can be typed for.
const FIRST_YEAR: i32 = 2000;

/// Overtime in hours, of a carryover or an adjustment; more is a typing error.
pub(super) const ALLOWED_OVERTIME: RangeInclusive<f64> = -1000.0..=1000.0;

/// Vacation in days, less than 0 for somebody who took too many; more is a typing error.
const ALLOWED_VACATION: RangeInclusive<f64> = -100.0..=100.0;

/// What `year` starts with, as somebody typed it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BroughtAlong {
    pub(crate) year: i32,
    pub(crate) vacation_days: f64,
    pub(crate) overtime_hours: f64,
}

impl BroughtAlong {
    pub(super) fn carried(&self) -> Carried {
        Carried {
            vacation_days: self.vacation_days,
            overtime_hours: self.overtime_hours,
        }
    }

    pub(super) const fn figure(&self) -> Figure {
        Figure {
            origin: FigureOrigin::Typed,
            vacation: CarriedVacation::Days(self.vacation_days),
            overtime_hours: self.overtime_hours,
        }
    }
}

/// Why a typed carryover was refused. `Display` is the text the form shows.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum CarryoverFormError {
    #[error("Enter a year from {FIRST_YEAR} to {last}.")]
    Year { last: i32 },
    #[error("Enter the days, or 0.")]
    Vacation,
    #[error("Enter the hours, or 0.")]
    Overtime,
    #[error("Enter {} to {} days.", ALLOWED_VACATION.start(), ALLOWED_VACATION.end())]
    VacationRange,
    #[error("Enter {} to {} hours.", ALLOWED_OVERTIME.start(), ALLOWED_OVERTIME.end())]
    OvertimeRange,
}

fn parse_number(text: &str, allowed: &RangeInclusive<f64>) -> Option<f64> {
    typed::number(text).filter(|number| allowed.contains(number))
}

/// Overtime in hours, with a point or a comma; `None` for an empty text and beyond 1000 hours.
pub(super) fn parse_overtime(text: &str) -> Option<f64> {
    parse_number(text, &ALLOWED_OVERTIME)
}

/// Vacation in days, with a point or a comma; `None` for an empty text and beyond 100 days.
pub(super) fn parse_vacation_days(text: &str) -> Option<f64> {
    parse_number(text, &ALLOWED_VACATION)
}

/// [`parse_overtime`] for a field.
///
/// # Errors
///
/// - [`CarryoverFormError::Overtime`] when it is no number, [`CarryoverFormError::OvertimeRange`]
///   beyond 1000 hours.
pub(super) fn typed_overtime(text: &str) -> Result<f64, CarryoverFormError> {
    parse_overtime(text).ok_or(match typed::number(text) {
        Some(_) => CarryoverFormError::OvertimeRange,
        None => CarryoverFormError::Overtime,
    })
}

/// [`parse_vacation_days`] for a field.
///
/// # Errors
///
/// - [`CarryoverFormError::Vacation`] when it is no number, [`CarryoverFormError::VacationRange`]
///   beyond 100 days.
pub(super) fn typed_vacation_days(text: &str) -> Result<f64, CarryoverFormError> {
    parse_vacation_days(text).ok_or(match typed::number(text) {
        Some(_) => CarryoverFormError::VacationRange,
        None => CarryoverFormError::Vacation,
    })
}

impl EasyHarvest {
    pub(super) fn on_carryover_year_changed(&mut self, year: String) -> Task<Message> {
        let form = &mut self.settings_form;
        form.carryover_year_input = year;
        // The question was about the other year.
        form.carryover_overwrite_confirm = None;
        form.carryover_error = None;
        Task::none()
    }

    /// What is typed in the form. A number of a typed year that still stands as [`Self::on_carryover_edit`]
    /// wrote it is the stored one: the field shows fewer digits.
    fn typed_carryover(&self) -> Result<BroughtAlong, CarryoverFormError> {
        let form = &self.settings_form;
        let last = self.now.date().year() + 1;
        let year = form.carryover_year_input.trim().parse().ok();
        let year = year
            .filter(|year| (FIRST_YEAR..=last).contains(year))
            .ok_or(CarryoverFormError::Year { last })?;
        let (vacation, overtime) = (
            &form.carryover_holiday_input,
            &form.carryover_overtime_input,
        );
        let typed = BroughtAlong {
            year,
            vacation_days: typed_vacation_days(vacation)?,
            overtime_hours: typed_overtime(overtime)?,
        };
        Ok(self
            .typed_before(year)
            .map_or(typed, |stored| BroughtAlong {
                year,
                vacation_days: field_value(vacation, typed.vacation_days, stored.vacation_days),
                overtime_hours: field_value(overtime, typed.overtime_hours, stored.overtime_hours),
            }))
    }

    /// Whether the form holds figures that are not saved.
    pub(super) fn is_carryover_typed(&self) -> bool {
        let form = &self.settings_form;
        let fields = [
            &form.carryover_year_input,
            &form.carryover_holiday_input,
            &form.carryover_overtime_input,
        ];
        let is_saved = |typed: BroughtAlong| self.typed_before(typed.year) == Some(typed.carried());
        !fields.iter().all(|field| field.is_empty()) && !self.typed_carryover().is_ok_and(is_saved)
    }

    /// What the user typed for `year` earlier.
    pub(super) fn typed_before(&self, year: i32) -> Option<Carried> {
        self.start_into(Person::Own, year)?.typed()
    }

    /// Fills the form with what was typed for `year`. Saving that asks nothing.
    pub(super) fn on_carryover_edit(&mut self, year: i32) -> Task<Message> {
        if let Some(stored) = self.typed_before(year) {
            let form = &mut self.settings_form;
            form.carryover_year_input = year.to_string();
            form.carryover_holiday_input = field_text(stored.vacation_days);
            form.carryover_overtime_input = field_text(stored.overtime_hours);
            form.carryover_overwrite_confirm = Some(year);
            form.carryover_error = None;
        }
        Task::none()
    }

    /// Saves the typed carryover; a year that has one already needs a second press.
    ///
    /// What other computers wrote is read first: against an older state the same figure typed
    /// again would count as no change, and theirs would stay.
    pub(super) fn on_carryover_save(&mut self) -> Task<Message> {
        let form = &self.settings_form;
        let fields = [
            &form.carryover_year_input,
            &form.carryover_holiday_input,
            &form.carryover_overtime_input,
        ];
        // Enter pressed twice: the first one saved and emptied the form.
        if fields.iter().all(|field| field.is_empty()) {
            return Task::none();
        }
        let arrived = self.follow_other_computers_on_page();
        self.save_carryover_form();
        arrived
    }

    fn save_carryover_form(&mut self) {
        let typed = match self.typed_carryover() {
            Ok(typed) => typed,
            Err(e) => {
                self.settings_form.carryover_error = Some(e.to_string());
                return;
            }
        };
        let year = typed.year;
        let listed = self.carryover_rows(Person::Own).unwrap_or_default();
        let known = listed.iter().find(|row| row.year == year);
        let form = &mut self.settings_form;
        if let Some(known) = known
            && form.carryover_overwrite_confirm != Some(year)
        {
            form.carryover_overwrite_confirm = Some(year);
            form.carryover_error = Some(if known.is_typed {
                format!("You have already entered {year}. Press Save again to replace it.")
            } else {
                format!("The app has calculated {year}. Press Save again to use your numbers.")
            });
            return;
        }
        form.carryover_overwrite_confirm = None;
        match self.save_typed_carryover(&typed) {
            Ok(()) => self.empty_carryover_form(),
            Err(e) => self.settings_form.carryover_error = Some(format!("Save failed: {e}")),
        }
    }

    /// Forgets what is typed, what the form says and what it asks about.
    pub(super) fn empty_carryover_form(&mut self) {
        let form = &mut self.settings_form;
        form.carryover_year_input.clear();
        form.carryover_holiday_input.clear();
        form.carryover_overtime_input.clear();
        form.carryover_error = None;
        form.carryover_overwrite_confirm = None;
    }

    /// Saves what the user typed for themselves.
    ///
    /// # Errors
    ///
    /// As [`Self::change_facts`]. Every figure stays as it was.
    fn save_typed_carryover(&mut self, typed: &BroughtAlong) -> Result<(), FactsSaveError> {
        let year = typed.year;
        // One that is saved as it was keeps the hours of an older version, which count with the
        // pensum.
        let is_change = self.typed_before(year) != Some(typed.carried());
        self.change_facts(Person::Own, |known| {
            if is_change {
                known.figures.insert(year, typed.figure());
            }
        })?;
        if is_change {
            self.note_not_counted(Person::Own, year..=year);
        }
        Ok(())
    }
}
