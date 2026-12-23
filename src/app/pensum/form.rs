//! The pensum as a list, and the form that changes it: what each row and the form say, what is
//! wrong with an input, and saving it.

use super::super::person::hours_at;
use super::super::profile::{is_plausible_year, parse_percentage};
use super::{
    EasyHarvest, HistorySaveError, Message, Person, Task, entry_mut, old_carryover, percentage_text,
};
use crate::ui::month_name;
use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage, WorkHours};
use easy_harvest_core::time::Date;

/// A row of the list: what holds before the first change, or from a date on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Start,
    From(Date),
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Start => f.write_str("since start"),
            Self::From(date) => write!(f, "from {}", date.swiss()),
        }
    }
}

/// Why the form was not saved. `Display` is the text it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PensumFormError {
    #[error("Invalid date \u{2014} use DD.MM.YYYY")]
    Date,
    #[error("Write the year with four digits, for example 01.07.2026")]
    Year,
    #[error(
        "The date must be after the first work day. For the pensum from the first day on, edit \"since start\"."
    )]
    BeforeFirstWorkDay,
    #[error("There is already a change on this date. Edit that one.")]
    Exists,
    #[error("Invalid pensum (1\u{2013}100)")]
    Percentage,
}

/// Why a form was not saved and stays open. `Display` is the text it shows.
#[derive(Debug, thiserror::Error)]
enum PensumSaveError {
    #[error(transparent)]
    Input(#[from] PensumFormError),
    #[error("Save failed: {0}")]
    History(#[from] HistorySaveError),
    /// Nothing is known of the person while the settings are defaults.
    #[error(
        "The pensum was not saved, because your settings are missing or could not be read. Save your work profile first."
    )]
    NoProfile,
}

/// How a row relates to today. `Display` is the mark beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowMark {
    /// In force today.
    Now,
    /// Later than today.
    Planned,
    /// Before the first work day.
    Inactive,
}

impl std::fmt::Display for RowMark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Now => "now",
            Self::Planned => "planned",
            Self::Inactive => "inactive",
        })
    }
}

/// A row as the list shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ListedPensum {
    pub(crate) row: Row,
    pub(crate) percentage: String,
    pub(crate) hours: String,
    pub(crate) mark: Option<RowMark>,
}

/// What is open on the list of one person; one thing at a time.
#[derive(Debug, Clone)]
pub(in crate::app) enum PensumEdit {
    Form(PensumForm),
    /// The question before a change is deleted.
    DeleteQuestion(Person, Date),
}

/// The inputs of a new change or of a row that is edited.
#[derive(Debug, Clone)]
pub(crate) struct PensumForm {
    who: Person,
    /// The edited row as it was when the form was opened, `None` for a new change.
    edited: Option<(Row, Percentage)>,
    pub(crate) date_input: String,
    pub(crate) percentage_input: String,
    pub(crate) error: Option<String>,
}

/// `1 July 2026`.
fn long_date(date: Date) -> String {
    format!(
        "{} {} {}",
        date.day(),
        month_name(date.month()),
        date.year()
    )
}

fn percent(percentage: Percentage) -> String {
    format!("{} %", percentage_text(percentage))
}

impl Row {
    /// The percentage of the row in `pensum`, `None` when there is no such change.
    fn percentage_in(self, pensum: &Pensum) -> Option<Percentage> {
        match self {
            Self::Start => Some(pensum.initial),
            Self::From(date) => pensum.changes.get(&date).map(|change| change.percentage),
        }
    }
}

impl RowMark {
    fn of(row: Row, in_force: Row, today: Date, first_work_day: Option<Date>) -> Option<Self> {
        match row {
            _ if row == in_force => Some(Self::Now),
            Row::From(date) if first_work_day.is_some_and(|first| date < first) => {
                Some(Self::Inactive)
            }
            Row::From(date) if date > today => Some(Self::Planned),
            Row::Start | Row::From(_) => None,
        }
    }
}

/// The rows of `hours`, the oldest first.
fn listed(hours: &WorkHours, first_work_day: Option<Date>, today: Date) -> Vec<ListedPensum> {
    let changes = &hours.pensum.changes;
    let last = changes.range(..=today).next_back();
    let in_force = last.map_or(Row::Start, |(&date, _)| Row::From(date));
    let rows = changes
        .iter()
        .map(|(&date, c)| (Row::From(date), c.percentage));
    std::iter::once((Row::Start, hours.pensum.initial))
        .chain(rows)
        .map(|(row, percentage)| ListedPensum {
            row,
            percentage: percent(percentage),
            hours: format!(
                "{:.1} h/day",
                hours_at(hours.weekly, percentage).daily_hours(today)
            ),
            mark: RowMark::of(row, in_force, today, first_work_day),
        })
        .collect()
}

impl PensumForm {
    /// A new change, proposed for the first of next month.
    fn new_change(who: Person, today: Date) -> Self {
        let next_month = Date::next_month_start(today.year(), today.month());
        Self {
            who,
            edited: None,
            date_input: next_month.map_or_default(Date::swiss),
            percentage_input: String::new(),
            error: None,
        }
    }

    fn of_row(who: Person, row: Row, percentage: Percentage) -> Self {
        Self {
            who,
            edited: Some((row, percentage)),
            date_input: match row {
                Row::Start => String::new(),
                Row::From(date) => date.swiss(),
            },
            percentage_input: percentage_text(percentage),
            error: None,
        }
    }

    fn edited_row(&self) -> Option<Row> {
        self.edited.map(|(row, _)| row)
    }

    /// The start has no date to enter.
    pub(crate) fn is_start(&self) -> bool {
        self.edited_row() == Some(Row::Start)
    }

    /// The row the inputs describe. A date that stays needs no check: the first work day may
    /// have moved behind it.
    fn row(&self, pensum: &Pensum, first_work_day: Option<Date>) -> Result<Row, PensumFormError> {
        if self.is_start() {
            return Ok(Row::Start);
        }
        let date = Date::parse_swiss(self.date_input.trim()).ok_or(PensumFormError::Date)?;
        let row = Row::From(date);
        if self.edited_row() == Some(row) {
            return Ok(row);
        }
        if !is_plausible_year(date) {
            return Err(PensumFormError::Year);
        }
        if first_work_day.is_some_and(|first| date <= first) {
            return Err(PensumFormError::BeforeFirstWorkDay);
        }
        if pensum.changes.contains_key(&date) {
            return Err(PensumFormError::Exists);
        }
        Ok(row)
    }

    /// The typed percentage; the one of the edited row while the field still shows it, because
    /// the field shows fewer digits.
    fn percentage(&self) -> Result<Percentage, PensumFormError> {
        self.edited
            .map(|(_, percentage)| percentage)
            .filter(|&p| self.percentage_input.trim() == percentage_text(p))
            .or_else(|| parse_percentage(&self.percentage_input))
            .ok_or(PensumFormError::Percentage)
    }

    /// The row and the percentage to save for a person with `pensum`.
    fn checked(
        &self,
        pensum: &Pensum,
        first_work_day: Option<Date>,
    ) -> Result<(Row, Percentage), PensumFormError> {
        Ok((self.row(pensum, first_work_day)?, self.percentage()?))
    }

    /// Puts `row` with `percentage` in the place of the edited row.
    fn apply(&self, pensum: &mut Pensum, row: Row, percentage: Percentage) {
        if let Some(Row::From(before)) = self.edited_row() {
            pensum.changes.remove(&before);
        }
        match row {
            Row::Start => pensum.initial = percentage,
            Row::From(date) => {
                pensum.changes.insert(date, PensumChange { percentage });
            }
        }
    }

    /// What saving does for a person with `hours`; `works` is "you work" or the like. `None`
    /// for the start and while an input is wrong.
    fn sentence(
        &self,
        hours: &WorkHours,
        first_work_day: Option<Date>,
        works: &str,
    ) -> Option<String> {
        let (row, percentage) = self.checked(&hours.pensum, first_work_day).ok()?;
        let Row::From(date) = row else {
            return None;
        };
        let mut after = hours.pensum.clone();
        self.apply(&mut after, row, percentage);
        let next = after.changes.keys().find(|&&change| change > date);
        let until = next
            .and_then(|next| next.add_days(-1))
            .map_or_default(|last| format!(" to {}", long_date(last)));
        let daily = hours_at(hours.weekly, percentage).daily_hours(date);
        let is_moved_later = matches!(self.edited_row(), Some(Row::From(before)) if before < date);
        let is_first = after.changes.range(..date).next().is_none();
        let earlier = match (is_first, is_moved_later) {
            (true, false) => format!("Earlier days stay at {}.", percent(after.initial)),
            (true, true) => format!("Earlier days are at {}.", percent(after.initial)),
            (false, false) => "Earlier days stay as they are.".to_owned(),
            (false, true) => "The days before follow the previous change.".to_owned(),
        };
        Some(format!(
            "From {}{until} {works} {daily:.1} h per day. {earlier}",
            long_date(date)
        ))
    }

    /// Which days another pensum at the start changes; `None` for any other row.
    fn start_warning(&self, pensum: &Pensum) -> Option<String> {
        self.is_start().then(|| {
            let before = pensum.changes.keys().next();
            let before = before.map_or_default(|date| format!(" before {}", date.swiss()));
            format!("This changes all days{before}.")
        })
    }
}

impl EasyHarvest {
    fn first_work_day(&self, who: Person) -> Option<Date> {
        let (settings, _) = old_carryover(who, &self.settings, &self.team_settings)?;
        settings.first_work_day
    }

    pub(crate) fn pensum_rows(&self, who: Person) -> Vec<ListedPensum> {
        let first_work_day = self.first_work_day(who);
        listed(&self.work_hours(who), first_work_day, self.now.date())
    }

    /// The open form of `who`.
    pub(crate) fn pensum_form(&self, who: Person) -> Option<&PensumForm> {
        match &self.pensum.edit {
            Some(PensumEdit::Form(form)) if form.who == who => Some(form),
            _ => None,
        }
    }

    /// Whether the question before `row` of `who` is deleted is open.
    pub(crate) fn is_deleting_pensum(&self, who: Person, row: Row) -> bool {
        matches!(
            self.pensum.edit,
            Some(PensumEdit::DeleteQuestion(of, date)) if of == who && Row::From(date) == row
        )
    }

    /// What saving the form does, in a sentence; `None` for the start and while an input is
    /// wrong.
    pub(crate) fn pensum_sentence(&self, form: &PensumForm) -> Option<String> {
        let works = match form.who {
            Person::Own => "you work".to_owned(),
            Person::Member(id) => format!("{} works", self.team_settings.member(id)?.display_name),
        };
        let first_work_day = self.first_work_day(form.who);
        form.sentence(&self.work_hours(form.who), first_work_day, &works)
    }

    /// The warning in the form of the start.
    pub(crate) fn pensum_start_warning(&self, form: &PensumForm) -> Option<String> {
        form.start_warning(&self.work_hours(form.who).pensum)
    }

    /// Opens the form for a new change of `who`.
    pub(super) fn open_new_pensum(&mut self, who: Person) {
        let form = PensumForm::new_change(who, self.now.date());
        self.pensum.edit = Some(PensumEdit::Form(form));
    }

    /// Opens the form for `row`; one that is gone meanwhile only closes what is open.
    pub(super) fn open_pensum_row(&mut self, who: Person, row: Row) {
        let percentage = row.percentage_in(&self.work_hours(who).pensum);
        self.pensum.edit = percentage.map(|p| PensumEdit::Form(PensumForm::of_row(who, row, p)));
    }

    /// Takes over an input of the open form; its error is out of date then.
    pub(super) fn type_in_pensum_form(&mut self, input: impl FnOnce(&mut PensumForm)) {
        if let Some(PensumEdit::Form(form)) = &mut self.pensum.edit {
            input(form);
            form.error = None;
        }
    }

    /// Closes what is open on the list of `who`, who is not in the team any more.
    pub(in crate::app) fn close_pensum_edit_of(&mut self, who: Person) {
        self.pensum.edit.take_if(|edit| match edit {
            PensumEdit::Form(form) => form.who == who,
            PensumEdit::DeleteQuestion(of, _) => *of == who,
        });
    }

    /// Saves the open form and closes it; without a save it stays open and says why.
    pub(super) fn save_pensum_form(&mut self) -> Task<Message> {
        let Some(PensumEdit::Form(mut form)) = self.pensum.edit.take() else {
            return Task::none();
        };
        match self.store_pensum_form(&form) {
            Ok(task) => task,
            Err(e) => {
                form.error = Some(e.to_string());
                self.pensum.edit = Some(PensumEdit::Form(form));
                Task::none()
            }
        }
    }

    /// Saves what `form` says. Nothing is written when it changes nothing.
    fn store_pensum_form(&mut self, form: &PensumForm) -> Result<Task<Message>, PensumSaveError> {
        let who = form.who;
        let checked = form.checked(&self.work_hours(who).pensum, self.first_work_day(who))?;
        if form.edited == Some(checked) {
            return Ok(Task::none());
        }
        let (row, percentage) = checked;
        self.change_history(|history| {
            if let Some(person) = entry_mut(history, who) {
                form.apply(&mut person.pensum, row, percentage);
            }
        })?;
        if self.person_pensum(who).is_none() {
            return Err(PensumSaveError::NoProfile);
        }
        Ok(self.follow_changed_pensum(who))
    }

    /// Deletes the change of `who` on `date`; when that cannot be saved the banner says why.
    pub(super) fn delete_pensum_change(&mut self, who: Person, date: Date) -> Task<Message> {
        let is_deleted = self.change_history_or_warn(|history| {
            if let Some(person) = entry_mut(history, who) {
                person.pensum.changes.remove(&date);
            }
        });
        if !is_deleted {
            return Task::none();
        }
        self.pensum.edit = None;
        self.follow_changed_pensum(who)
    }

    /// After a saved change: the old fields and the figures on screen follow, and the
    /// carryovers it makes wrong are calculated again.
    fn follow_changed_pensum(&mut self, who: Person) -> Task<Message> {
        self.copy_pensum_to_old_fields();
        self.recompute_expected_hours();
        self.recompute_vacation_summary();
        self.start_carryover_job(who)
    }
}
