//! The manual overtime adjustments of the user, on the Overtime page, and of the members of the
//! team, on their cards: the form for a new one, saving it, and deleting one.

use super::{
    EasyHarvest, ListEntry, Message, OvertimeAdjustmentStore, Person, StatsMsg, Task, TeamMsg,
    Topic,
};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::time::Date;
use easy_harvest_core::typed::{self, DayError};

#[cfg(test)]
mod tests;

/// What happens in the list of one person; [`Message::Adjustment`] says whose it is.
#[derive(Clone)]
pub(crate) enum AdjustmentMsg {
    Open,
    Cancel,
    DateChanged(String),
    HoursChanged(String),
    ReasonChanged(String),
    Save,
    /// Delete the entry with this id.
    Delete(u64),
}

/// Prints no message: many hold what the user types about a person.
impl std::fmt::Debug for AdjustmentMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdjustmentMsg").finish_non_exhaustive()
    }
}

/// The inputs of a new adjustment.
#[derive(Default)]
pub(crate) struct OvertimeAdjustmentForm {
    pub date_input: String,
    pub hours_input: String,
    pub reason_input: String,
    pub error: Option<String>,
}

#[derive(Debug)]
pub(crate) struct ValidatedAdjustment {
    pub date: Date,
    pub hours: f64,
    pub reason: String,
}

/// Why an overtime adjustment form was rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AdjustmentError {
    #[error("Enter a valid date (DD.MM.YYYY).")]
    Date,
    #[error("Date must be in year {expected_year}.")]
    Year { expected_year: i32 },
    #[error("Enter a non-zero number of hours (negative to subtract).")]
    Hours,
    #[error("Enter a reason for the adjustment.")]
    Reason,
}

impl OvertimeAdjustmentForm {
    /// Check the form and return the validated adjustment.
    ///
    /// # Errors
    ///
    /// - A message if the date is not `DD.MM.YYYY` or `YYYY-MM-DD`, if it lies outside `expected_year`, if the hours are not a finite number other than zero, or if the reason is empty.
    pub(crate) fn validate(
        &self,
        expected_year: i32,
    ) -> Result<ValidatedAdjustment, AdjustmentError> {
        // A year of less than four digits is not the expected one either.
        let date = match typed::day_or_iso(&self.date_input) {
            Ok(date) | Err(DayError::ShortYear(date)) => date,
            Err(DayError::NotADay) => return Err(AdjustmentError::Date),
        };
        if date.year() != expected_year {
            return Err(AdjustmentError::Year { expected_year });
        }
        let hours = typed::number(&self.hours_input)
            .filter(|&v| v.is_finite() && v != 0.0)
            .ok_or(AdjustmentError::Hours)?;
        let reason = self.reason_input.trim().to_string();
        if reason.is_empty() {
            return Err(AdjustmentError::Reason);
        }
        Ok(ValidatedAdjustment {
            date,
            hours,
            reason,
        })
    }
}

/// The adjustments of one person and year, as a page or a card shows them.
#[derive(Clone, Copy)]
pub(crate) struct AdjustmentList<'a> {
    pub(crate) who: Person,
    pub(crate) year: i32,
    pub(crate) entries: &'a [OvertimeAdjustment],
    pub(crate) form: Option<&'a OvertimeAdjustmentForm>,
    /// The open question before something is deleted, of whatever list.
    pub(crate) question: Option<(Person, ListEntry)>,
}

impl EasyHarvest {
    pub(super) fn update_adjustment(&mut self, who: Person, msg: AdjustmentMsg) -> Task<Message> {
        match msg {
            AdjustmentMsg::Open => {
                let form = OvertimeAdjustmentForm::default();
                self.adjustment_forms.insert(who, form);
            }
            AdjustmentMsg::Cancel => {
                self.adjustment_forms.remove(&who);
            }
            AdjustmentMsg::DateChanged(v) => self.type_adjustment(who, |form| form.date_input = v),
            AdjustmentMsg::HoursChanged(v) => {
                self.type_adjustment(who, |form| form.hours_input = v);
            }
            AdjustmentMsg::ReasonChanged(v) => {
                self.type_adjustment(who, |form| form.reason_input = v);
            }
            AdjustmentMsg::Save => return self.save_adjustment(who),
            AdjustmentMsg::Delete(id) => return self.delete_adjustment(who, id),
        }
        Task::none()
    }

    /// Takes over an input of the open form, whose error is about the ones before.
    fn type_adjustment(&mut self, who: Person, input: impl FnOnce(&mut OvertimeAdjustmentForm)) {
        if let Some(form) = self.adjustment_forms.get_mut(&who) {
            input(form);
            form.error = None;
        }
    }

    /// The adjustments of `who`; `None` for someone who is not in the team.
    fn adjustments(&self, who: Person) -> Option<&OvertimeAdjustmentStore> {
        match who {
            Person::Own => Some(&self.overtime_adjustments),
            Person::Member(id) => Some(&self.team_settings.member(id)?.overtime_adjustments),
        }
    }

    /// The year of the list in which `who` can be changed: the one of the Overtime page, on the
    /// card of a member this one, also when their form was opened last year.
    pub(crate) fn adjusted_year(&self, who: Person) -> i32 {
        match who {
            Person::Own => self.stats.year(),
            Person::Member(_) => self.now.date().year(),
        }
    }

    /// The list of `who` in `year`: the Overtime page shows a viewed member in any year.
    pub(crate) fn adjustment_list(&self, who: Person, year: i32) -> AdjustmentList<'_> {
        let all = self.adjustments(who);
        AdjustmentList {
            who,
            year,
            entries: all.map_or(&[], |all| all.adjustments_for(year)),
            form: self.adjustment_forms.get(&who),
            question: self.delete_question(),
        }
    }

    /// Whether the entry `id` is in the list in which `who` can be changed.
    pub(super) fn lists_adjustment(&self, who: Person, id: u64) -> bool {
        let list = self.adjustment_list(who, self.adjusted_year(who));
        list.entries.iter().any(|entry| entry.id == id)
    }

    /// Saves `change` of the adjustments of `who`. Without a save nothing changes, and the banner
    /// says why.
    fn change_adjustments(
        &mut self,
        who: Person,
        change: impl FnOnce(&mut OvertimeAdjustmentStore),
    ) -> bool {
        match who {
            Person::Own => {
                let line = (Topic::Adjustments, "Failed to save adjustments");
                self.change_store(|app| &mut app.overtime_adjustments, line, change)
            }
            Person::Member(id) => {
                self.change_member(id, |member| change(&mut member.overtime_adjustments))
            }
        }
    }

    /// Saves the new adjustment of the open form, which closes with the save.
    fn save_adjustment(&mut self, who: Person) -> Task<Message> {
        let year = self.adjusted_year(who);
        let Some(form) = self.adjustment_forms.get_mut(&who) else {
            return Task::none();
        };
        let ValidatedAdjustment {
            date,
            hours,
            reason,
        } = match form.validate(year) {
            Ok(valid) => valid,
            Err(e) => {
                form.error = Some(e.to_string());
                return Task::none();
            }
        };
        if !self.is_still_in_team_or_warn(who) {
            return Task::none();
        }
        let saved = self.change_adjusted_year(who, year, |all| all.add(date, hours, reason));
        saved.map_or_else(Task::none, |task| {
            self.adjustment_forms.remove(&who);
            task
        })
    }

    /// Deletes the entry. Of the user only one of the year of the page: an entry that another
    /// computer has in another year under this number is not the one that was asked about. Right
    /// after midnight on 31 December the card of a member still shows those of last year.
    fn delete_adjustment(&mut self, who: Person, id: u64) -> Task<Message> {
        if !self.is_still_in_team_or_warn(who) {
            return Task::none();
        }
        self.close_delete_question(who, ListEntry::Adjustment(id));
        // Should two entries have this number, the one in the list is meant.
        let year = if self.lists_adjustment(who, id) {
            Some(self.adjusted_year(who))
        } else {
            match who {
                Person::Own => None,
                Person::Member(_) => self.adjustments(who).and_then(|all| all.year_of(id)),
            }
        };
        let Some(year) = year else {
            // Another computer deleted it, or has its number somewhere else.
            return Task::done(refresh_of(who));
        };
        let saved = self.change_adjusted_year(who, year, |all| all.remove(year, id));
        saved.unwrap_or_else(Task::none)
    }

    /// Saves `change`, which is in `year`, then reads the figures again and calculates the years
    /// after a past one. The history says first that these are stale: should the app end in
    /// between, they are calculated once too often, never too seldom. `None` when one of the two
    /// could not be saved; then both are as before.
    fn change_adjusted_year(
        &mut self,
        who: Person,
        year: i32,
        change: impl FnOnce(&mut OvertimeAdjustmentStore),
    ) -> Option<Task<Message>> {
        let before = self.stale_adjusted_year(who, year)?;
        if !self.change_adjustments(who, change) {
            self.take_back(before);
            return None;
        }
        let job = if year < self.now.date().year() {
            self.start_carryover_job(who)
        } else {
            Task::none()
        };
        Some(Task::batch([Task::done(refresh_of(who)), job]))
    }
}

/// Reads the figures again that count the adjustments of `who`.
pub(super) const fn refresh_of(who: Person) -> Message {
    match who {
        Person::Own => Message::Stats(StatsMsg::Refresh),
        Person::Member(_) => Message::Team(TeamMsg::Refresh),
    }
}
