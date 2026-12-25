//! The form for extra vacation days: what is wrong with an input, saving an entry and deleting
//! one.

use super::super::profile::PLAUSIBLE_YEARS;
use super::form::{ListEntry, PensumEdit, PensumSaveError};
use super::{EasyHarvest, Message, Person, Task, entry_mut, is_same};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::time::Date;

/// The most days one entry gives or takes away; more is a typing error.
const MOST_DAYS: f64 = 100.0;

/// Messages of the list of extra vacation days and its form.
#[derive(Debug, Clone)]
pub(crate) enum ExtraVacationMsg {
    /// Open the form: for the year of the vacation page, for a member for this year.
    Open(Person),
    Cancel,
    /// Only the form of a member asks for the year.
    YearChanged(String),
    DaysChanged(String),
    NoteChanged(String),
    Save,
    /// Delete the entry with this id.
    Delete(Person, u64),
}

/// Why the form was not saved. `Display` is the text it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum ExtraVacationError {
    #[error(
        "Enter a number of days other than 0 with at most two decimals, for example 5 or -2.5."
    )]
    Days,
    #[error("Enter between -100 and 100 days.")]
    TooMany,
    #[error("Enter a note, for example service anniversary.")]
    Note,
    #[error("Enter the year with four digits, for example 2027.")]
    Year,
    #[error("{0} is before the year of the first work day, so the days would not count.")]
    BeforeFirstWorkDay(i32),
    /// Only for a past year: the days of this one and of later ones count anyway.
    #[error(
        "Enter the day under \u{201c}Counts from\u{201d} in the settings first. Without it nothing is carried over from a past year."
    )]
    NoFirstWorkDay,
    #[error(
        "Enter the day under \u{201c}Counts from\u{201d} on this person's card first. Without it nothing is carried over from a past year."
    )]
    MemberWithoutFirstWorkDay,
}

/// The inputs of a new entry.
#[derive(Debug, Clone)]
pub(crate) struct ExtraVacationForm {
    pub(super) who: Person,
    pub(crate) year_input: String,
    pub(crate) days_input: String,
    pub(crate) note_input: String,
    pub(crate) error: Option<String>,
}

/// An entry as it is saved.
#[derive(Debug, PartialEq)]
struct ValidExtraVacation {
    year: i32,
    days: f64,
    note: String,
}

/// The typed days, with a point or a comma.
fn parse_days(text: &str) -> Result<f64, ExtraVacationError> {
    let days: f64 = text
        .trim()
        .replace(',', ".")
        .parse()
        .ok()
        .ok_or(ExtraVacationError::Days)?;
    if days.is_finite() && days.abs() > MOST_DAYS {
        return Err(ExtraVacationError::TooMany);
    }
    let rounded = (days * 100.0).round() / 100.0;
    if is_same(days, rounded) && !is_same(days, 0.0) {
        Ok(rounded)
    } else {
        Err(ExtraVacationError::Days)
    }
}

impl ExtraVacationForm {
    fn new(who: Person, year: i32) -> Self {
        Self {
            who,
            year_input: year.to_string(),
            days_input: String::new(),
            note_input: String::new(),
            error: None,
        }
    }

    /// The entry to save for a person with this first work day.
    fn validate(
        &self,
        first_work_day: Option<Date>,
        this_year: i32,
    ) -> Result<ValidExtraVacation, ExtraVacationError> {
        let year = self.year_input.trim().parse().ok();
        let year = year
            .filter(|year| PLAUSIBLE_YEARS.contains(year))
            .ok_or(ExtraVacationError::Year)?;
        match first_work_day {
            Some(first) if year < first.year() => {
                return Err(ExtraVacationError::BeforeFirstWorkDay(year));
            }
            None if year < this_year => {
                return Err(match self.who {
                    Person::Own => ExtraVacationError::NoFirstWorkDay,
                    Person::Member(_) => ExtraVacationError::MemberWithoutFirstWorkDay,
                });
            }
            _ => {}
        }
        let days = parse_days(&self.days_input)?;
        let note = self.note_input.trim();
        if note.is_empty() {
            return Err(ExtraVacationError::Note);
        }
        Ok(ValidExtraVacation {
            year,
            days,
            note: note.to_owned(),
        })
    }
}

impl EasyHarvest {
    /// The list of `who`; `None` while the history cannot be used or has no entry of them.
    pub(crate) fn extra_vacation(&self, who: Person) -> Option<&ExtraVacationDays> {
        self.person_pensum(who).map(|person| &person.extra_vacation)
    }

    /// The open form of `who`.
    pub(crate) fn extra_vacation_form(&self, who: Person) -> Option<&ExtraVacationForm> {
        match &self.pensum.edit {
            Some(PensumEdit::ExtraVacation(form)) if form.who == who => Some(form),
            _ => None,
        }
    }

    pub(in crate::app) fn update_extra_vacation(&mut self, msg: ExtraVacationMsg) -> Task<Message> {
        match msg {
            ExtraVacationMsg::Open(who) => {
                if self.can_change_extra_vacation(who) {
                    let year = match who {
                        Person::Own => self.vacation.year,
                        Person::Member(_) => self.now.date().year(),
                    };
                    let form = ExtraVacationForm::new(who, year);
                    self.pensum.edit = Some(PensumEdit::ExtraVacation(form));
                }
            }
            ExtraVacationMsg::Cancel => self.pensum.edit = None,
            ExtraVacationMsg::YearChanged(v) => {
                self.type_in_extra_vacation_form(|form| form.year_input = v);
            }
            ExtraVacationMsg::DaysChanged(v) => {
                self.type_in_extra_vacation_form(|form| form.days_input = v);
            }
            ExtraVacationMsg::NoteChanged(v) => {
                self.type_in_extra_vacation_form(|form| form.note_input = v);
            }
            ExtraVacationMsg::Save => return self.save_extra_vacation_form(),
            ExtraVacationMsg::Delete(who, id) => return self.delete_extra_vacation(who, id),
        }
        Task::none()
    }

    /// The user's own list stays as it is while a member is viewed.
    fn can_change_extra_vacation(&self, who: Person) -> bool {
        who != Person::Own || self.impersonating.is_none()
    }

    /// Takes over an input of the open form; its error is out of date then.
    fn type_in_extra_vacation_form(&mut self, input: impl FnOnce(&mut ExtraVacationForm)) {
        if let Some(PensumEdit::ExtraVacation(form)) = &mut self.pensum.edit {
            input(form);
            form.error = None;
        }
    }

    /// Saves the open form and closes it; without a save it stays open and says why.
    fn save_extra_vacation_form(&mut self) -> Task<Message> {
        let Some(PensumEdit::ExtraVacation(form)) = &self.pensum.edit else {
            return Task::none();
        };
        if !self.can_change_extra_vacation(form.who) {
            return Task::none();
        }
        let form = form.clone();
        match self.store_extra_vacation(&form) {
            Ok(task) => {
                self.pensum.edit = None;
                task
            }
            Err(e) => {
                if let Some(PensumEdit::ExtraVacation(form)) = &mut self.pensum.edit {
                    form.error = Some(e.to_string());
                }
                Task::none()
            }
        }
    }

    /// Adds the entry `form` describes. Nothing is written when the member is gone.
    fn store_extra_vacation(
        &mut self,
        form: &ExtraVacationForm,
    ) -> Result<Task<Message>, PensumSaveError> {
        let who = form.who;
        if !self.is_still_in_team_or_warn(who) {
            return Ok(Task::none());
        }
        let first_work_day = self.first_work_day(who);
        let ValidExtraVacation { year, days, note } =
            form.validate(first_work_day, self.now.date().year())?;
        self.by_user().change_history(|history| {
            if let Some(person) = entry_mut(history, who) {
                person.extra_vacation.add(year, days, note);
            }
        })?;
        if self.person_pensum(who).is_none() {
            return Err(PensumSaveError::NoProfile);
        }
        Ok(self.follow_changed_extra_vacation(who, year))
    }

    /// Deletes the entry of `who` with this id; when that cannot be saved the banner says why.
    fn delete_extra_vacation(&mut self, who: Person, id: u64) -> Task<Message> {
        if !self.can_change_extra_vacation(who) || !self.is_still_in_team_or_warn(who) {
            return Task::none();
        }
        self.close_delete_question(who, ListEntry::ExtraVacation(id));
        let Some(year) = self.extra_vacation(who).and_then(|list| list.year_of(id)) else {
            return Task::none();
        };
        let is_deleted = self.by_user().change_history_or_warn(|history| {
            if let Some(person) = entry_mut(history, who) {
                person.extra_vacation.remove(id);
            }
        });
        if !is_deleted {
            return Task::none();
        }
        self.follow_changed_extra_vacation(who, year)
    }

    /// After a saved change of the days of `who` in `year`: the old fields and the figures on
    /// screen follow, and the years after a past one are calculated again.
    fn follow_changed_extra_vacation(&mut self, who: Person, year: i32) -> Task<Message> {
        self.copy_pensum_to_old_fields();
        self.recompute_vacation_summary();
        if year < self.now.date().year() {
            self.start_carryover_job(who)
        } else {
            Task::none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ExtraVacationError::*;
    use super::*;

    const THIS_YEAR: i32 = 2027;

    fn form(year: &str, days: &str, note: &str) -> ExtraVacationForm {
        ExtraVacationForm {
            who: Person::Own,
            year_input: year.into(),
            days_input: days.into(),
            note_input: note.into(),
            error: None,
        }
    }

    fn first_of(year: i32) -> Option<Date> {
        Date::new(year, 3, 1)
    }

    #[test]
    fn days_are_read_with_point_or_comma_and_two_decimals() {
        for (typed, days) in [
            ("5", 5.0),
            (" 2,5 ", 2.5),
            ("-3", -3.0),
            ("2.08", 2.08),
            ("2.080", 2.08),
            ("100", 100.0),
            ("-100", -100.0),
        ] {
            let valid = form(" 2027 ", typed, " ten years ").validate(first_of(2024), THIS_YEAR);
            let expected = ValidExtraVacation {
                year: 2027,
                days,
                note: "ten years".into(),
            };
            assert_eq!(valid, Ok(expected), "{typed}");
        }
        for typed in [
            "", "x", "0", "-0.00", "NaN", "inf", "2.083", "0.004", "5 days",
        ] {
            let valid = form("2027", typed, "ten years").validate(first_of(2024), THIS_YEAR);
            assert_eq!(valid, Err(Days), "{typed}");
        }
        for typed in ["100.5", "-101", "1e300"] {
            let valid = form("2027", typed, "ten years").validate(first_of(2024), THIS_YEAR);
            assert_eq!(valid, Err(TooMany), "{typed}");
        }
    }

    #[test]
    fn a_note_is_required() {
        let valid = form("2027", "5", " \t ").validate(None, THIS_YEAR);
        assert_eq!(valid, Err(Note));
    }

    #[test]
    fn the_year_has_four_digits_and_the_days_count_in_it() {
        for (year, first, expected) in [
            ("27", first_of(2024), Err(Year)),
            ("1949", None, Err(Year)),
            ("2101", first_of(2024), Err(Year)),
            ("", first_of(2024), Err(Year)),
            ("2023", first_of(2024), Err(BeforeFirstWorkDay(2023))),
            ("2024", first_of(2024), Ok(2024)),
            ("2027", first_of(2028), Err(BeforeFirstWorkDay(2027))),
            // Without a first work day nothing is carried over from a past year.
            ("2026", None, Err(NoFirstWorkDay)),
            ("2027", None, Ok(2027)),
            ("2100", None, Ok(2100)),
        ] {
            let valid = form(year, "5", "ten years").validate(first, THIS_YEAR);
            assert_eq!(valid.map(|valid| valid.year), expected, "{year} {first:?}");
        }
    }

    #[test]
    fn each_error_says_what_to_enter() {
        for (error, text) in [
            (
                Days,
                "Enter a number of days other than 0 with at most two decimals, for example 5 or -2.5.",
            ),
            (TooMany, "Enter between -100 and 100 days."),
            (Note, "Enter a note, for example service anniversary."),
            (Year, "Enter the year with four digits, for example 2027."),
            (
                BeforeFirstWorkDay(2023),
                "2023 is before the year of the first work day, so the days would not count.",
            ),
            (
                NoFirstWorkDay,
                "Enter the day under \u{201c}Counts from\u{201d} in the settings first. Without it nothing is carried over from a past year.",
            ),
        ] {
            assert_eq!(error.to_string(), text);
        }
    }
}
