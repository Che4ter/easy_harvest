//! The carryover somebody types for themselves: an official figure, or what they bring along from
//! the time before the app. Its vacation is typed and kept in days.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use super::pensum::{entry_mut, mark_from};
use super::profile::{ProfileSaveError, field_text, field_value, typed_number};
use super::settings_save::{SettingsSaveError, SettingsWrites};
use super::{EasyHarvest, Message, Person, Task};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::state::pensum_history::{Carried, TypedVacation};
use easy_harvest_core::time::Date;

#[cfg(test)]
mod tests;

/// The first year something can be typed for.
const FIRST_YEAR: i32 = 2000;

/// Overtime in hours; more is a typing error.
const ALLOWED_OVERTIME: RangeInclusive<f64> = -1000.0..=1000.0;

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

    /// The entry for the settings, and its days for the history. `hours` are those of the person who
    /// started on `first_work_day`.
    pub(super) fn entries(
        &self,
        hours: &WorkHours,
        first_work_day: Option<Date>,
    ) -> (YearCarryover, TypedVacation) {
        let is_first_year = first_work_day.is_none_or(|first| first.year() == self.year);
        let entry = YearCarryover::typed(self.year, self.carried(), hours);
        let vacation = TypedVacation {
            vacation_days: self.vacation_days,
            holiday_hours: entry.holiday_hours,
            overtime_hours: is_first_year.then_some(self.overtime_hours),
        };
        (entry, vacation)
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
    typed_number(text).filter(|number| allowed.contains(number))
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
    parse_overtime(text).ok_or(match typed_number(text) {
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
    parse_vacation_days(text).ok_or(match typed_number(text) {
        Some(_) => CarryoverFormError::VacationRange,
        None => CarryoverFormError::Vacation,
    })
}

/// Gives `year` the value it had before.
fn put_back<T>(years: &mut BTreeMap<i32, T>, year: i32, before: Option<T>) {
    match before {
        Some(before) => drop(years.insert(year, before)),
        None => drop(years.remove(&year)),
    }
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

    /// What the user typed for `year` earlier.
    pub(super) fn typed_before(&self, year: i32) -> Option<Carried> {
        let entry = self.settings.carryover.get(&year)?;
        let inputs = self.year_inputs(Person::Own, year);
        inputs
            .filter(|_| entry.is_user_defined)
            .map(|inputs| inputs.carried)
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
        let saved = self.save_carryover_form();
        Task::batch([arrived, saved])
    }

    fn save_carryover_form(&mut self) -> Task<Message> {
        let typed = match self.typed_carryover() {
            Ok(typed) => typed,
            Err(e) => {
                self.settings_form.carryover_error = Some(e.to_string());
                return Task::none();
            }
        };
        let year = typed.year;
        let known = self.settings.carryover.get(&year);
        let form = &mut self.settings_form;
        if let Some(known) = known
            && form.carryover_overwrite_confirm != Some(year)
        {
            form.carryover_overwrite_confirm = Some(year);
            form.carryover_error = Some(if known.is_user_defined {
                format!("You have already entered {year}. Press Save again to replace it.")
            } else {
                format!("The app has calculated {year}. Press Save again to use your numbers.")
            });
            return Task::none();
        }
        form.carryover_overwrite_confirm = None;
        match self.save_typed_carryover(&typed) {
            Ok(job) => {
                let form = &mut self.settings_form;
                form.carryover_year_input.clear();
                form.carryover_holiday_input.clear();
                form.carryover_overtime_input.clear();
                form.carryover_error = None;
                job
            }
            Err(e) => {
                self.settings_form.carryover_error = Some(format!("Save failed: {e}"));
                Task::none()
            }
        }
    }

    /// Saves what the user typed for themselves and calculates the years after it again, unless it
    /// is what they typed before: then no figure taken over from an older version is replaced. The
    /// days are saved in the history, before the entry in the settings: alone they count nowhere.
    ///
    /// # Errors
    ///
    /// As [`Self::store_profile`]. Every figure stays as it was.
    pub(super) fn save_typed_carryover(
        &mut self,
        typed: &BroughtAlong,
    ) -> Result<Task<Message>, ProfileSaveError> {
        let year = typed.year;
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return Err(SettingsSaveError::Blocked.into());
        }
        let (entry, vacation) =
            typed.entries(&self.work_hours(Person::Own), self.settings.first_work_day);
        let is_change = self.typed_before(year) != Some(typed.carried());
        let mut days_before = None;
        self.change_history(|history| {
            if let Some(own) = entry_mut(history, Person::Own) {
                days_before = own.typed_vacation.insert(year, vacation);
                mark_from(own, is_change.then_some(year));
            }
        })?;
        let entry_before = self.settings.carryover.insert(year, entry);
        if let Err(e) = self.save_settings() {
            put_back(&mut self.settings.carryover, year, entry_before);
            // The days typed before belong to the entry that stays.
            self.change_history_or_warn(|history| {
                if let Some(own) = entry_mut(history, Person::Own) {
                    put_back(&mut own.typed_vacation, year, days_before);
                }
            });
            return Err(e.into());
        }
        self.recompute_vacation_summary();
        Ok(self.start_carryover_job(Person::Own))
    }
}
