//! The pensum as a list, and the form that changes it: what each row and the form say, what is
//! wrong with an input, and saving it.

use super::super::person::hours_at;
use super::super::profile::{is_plausible_year, parse_percentage};
use super::extra_vacation::{ExtraVacationError, ExtraVacationForm};
use super::{Changer, EasyHarvest, FactsSaveError, Message, Page, Person, Task, percentage_text};
use easy_harvest_core::pensum::{ChangedPeriod, Pensum, PensumChange, Percentage, WorkHours};
use easy_harvest_core::show::month_name;
use easy_harvest_core::time::Date;
use easy_harvest_core::typed::{self, DayError};

/// A row of the list: what holds before the first change, or from a date on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Row {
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
pub(crate) enum PensumFormError {
    #[error("Invalid date \u{2014} use DD.MM.YYYY")]
    Date,
    #[error("Write the year with four digits, for example 01.07.2026")]
    Year,
    /// With the row that decides the first work day.
    #[error(
        "The date must be after the start day. For the pensum from the first day on, edit \"{0}\"."
    )]
    BeforeFirstWorkDay(Row),
    #[error("There is already a change on this date. Edit that one.")]
    Exists,
    #[error("Invalid pensum (1\u{2013}100)")]
    Percentage,
}

/// Why a form was not saved and stays open. `Display` is the text it shows.
#[derive(Debug, thiserror::Error)]
pub(super) enum PensumSaveError {
    #[error(transparent)]
    Input(#[from] PensumFormError),
    #[error(transparent)]
    ExtraVacation(#[from] ExtraVacationError),
    #[error("Save failed: {0}")]
    Facts(#[source] FactsSaveError),
    /// The user has to do something else first.
    #[error(transparent)]
    NobodyKnown(FactsSaveError),
}

impl From<FactsSaveError> for PensumSaveError {
    fn from(e: FactsSaveError) -> Self {
        match e {
            FactsSaveError::NobodyKnown => Self::NobodyKnown(e),
            e => Self::Facts(e),
        }
    }
}

/// How a row relates to today. `Display` is the mark beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowMark {
    /// In force today.
    Now,
    /// In force later than today.
    Planned,
    /// Never in force: another one follows on or before the first work day.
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

/// An entry of one of the lists of a person that is deleted only after a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListEntry {
    PensumChange(Date),
    /// A booking on the day page; it is deleted in Harvest.
    DayEntry(i64),
    ExtraVacation(u64),
    Adjustment(u64),
    /// The carryover into this year.
    Carryover(i32),
    /// A planned vacation; it is deleted in Harvest.
    Booking(i64),
    /// A manual budget on the Projects page.
    Budget(u64),
    /// The entry template at this place of the list.
    Template(usize),
    /// The team member with everything that is stored of them.
    Member,
    /// The file with the facts that is missing: a new one takes its place.
    MissingFacts,
}

/// The form that is open on a list of one person; one at a time.
#[derive(Debug, Clone)]
pub(in crate::app) enum PensumEdit {
    Form(PensumForm),
    /// The form for extra vacation days, on the vacation page and on the member card.
    ExtraVacation(ExtraVacationForm),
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

/// What saving or deleting does to the days, as text with one line per changed period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PensumEffect {
    pub(crate) text: String,
    /// Whether days before today change.
    pub(crate) is_past: bool,
}

impl Row {
    /// The row of `pensum` that is in force on `date`.
    fn in_force(pensum: &Pensum, date: Date) -> Self {
        let last = pensum.changes.range(..=date).next_back();
        last.map_or(Self::Start, |(&date, _)| Self::From(date))
    }

    /// The percentage of the row in `pensum`, `None` when there is no such change.
    fn percentage_in(self, pensum: &Pensum) -> Option<Percentage> {
        match self {
            Self::Start => Some(pensum.initial),
            Self::From(date) => pensum.changes.get(&date).map(|change| change.percentage),
        }
    }
}

impl RowMark {
    fn of(row: Row, pensum: &Pensum, today: Date, first_work_day: Option<Date>) -> Option<Self> {
        // Before the first work day nothing is in force: its row is the first that counts.
        let day = first_work_day.map_or(today, |first| first.max(today));
        if row == Row::in_force(pensum, day) {
            return Some(if day > today {
                Self::Planned
            } else {
                Self::Now
            });
        }
        let Row::From(date) = row else {
            return None;
        };
        if first_work_day.is_some_and(|first| date <= first && row != Row::in_force(pensum, first))
        {
            return Some(Self::Inactive);
        }
        (date > today).then_some(Self::Planned)
    }
}

/// The rows of `hours`, the oldest first.
fn listed(hours: &WorkHours, first_work_day: Option<Date>, today: Date) -> Vec<ListedPensum> {
    let changes = &hours.pensum.changes;
    let rows = changes
        .iter()
        .map(|(&date, c)| (Row::From(date), c.percentage));
    std::iter::once((Row::Start, hours.pensum.initial))
        .chain(rows)
        .map(|(row, percentage)| ListedPensum {
            row,
            percentage: percent(percentage),
            hours: format!(
                "{:.2} h/day",
                hours_at(hours.weekly, percentage).daily_hours(today)
            ),
            mark: RowMark::of(row, &hours.pensum, today, first_work_day),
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
        // A short year is refused below, unless it is the date of the row that is edited.
        let date = match typed::day(&self.date_input) {
            Ok(date) | Err(DayError::ShortYear(date)) => date,
            Err(DayError::NotADay) => return Err(PensumFormError::Date),
        };
        let row = Row::From(date);
        if self.edited_row() == Some(row) {
            return Ok(row);
        }
        if !is_plausible_year(date) {
            return Err(PensumFormError::Year);
        }
        if let Some(first) = first_work_day
            && date <= first
        {
            let first_row = Row::in_force(pensum, first);
            return Err(PensumFormError::BeforeFirstWorkDay(first_row));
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

    /// What to tell when saving the form changes no day. Someone who enters an earlier change is
    /// told how to give the days before it their pensum. The other order would offer bookings
    /// that are right for correction.
    fn unchanged_text(&self, pensum: &Pensum, row: Row, percentage: Percentage) -> String {
        let (None, Row::From(date)) = (self.edited, row) else {
            return NO_DAY_CHANGES.to_owned();
        };
        let before = date
            .add_days(-1)
            .map_or(Row::Start, |day| Row::in_force(pensum, day));
        format!(
            "No work day changes: the days before {} are at {} too. If they were different, save this change first, then edit \"{before}\".",
            long_date(date),
            percent(percentage)
        )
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
}

const NO_DAY_CHANGES: &str = "No work day changes.";

/// `text` with a capital at the beginning.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

/// What changes in `period`. `works` is "you work" or "Sam works".
fn period_line(period: &ChangedPeriod, weekly: f64, today: Date, works: &str) -> String {
    let hours = |percentage| format!("{:.2} h", hours_at(weekly, percentage).daily_hours(today));
    let (mut after, mut before) = (hours(period.after), hours(period.before));
    if after == before {
        after = format!("{after} ({})", percent(period.after));
        before = format!("{before} ({})", percent(period.before));
    }
    let change = format!("{works} {after} per day instead of {before}");
    match (period.from.map(long_date), period.until.map(long_date)) {
        (Some(from), Some(until)) => format!("From {from} to {until} {change}."),
        (Some(from), None) => format!("From {from} {change}."),
        (None, Some(until)) => format!("Until {until} {change}."),
        (None, None) => format!("{} on all days.", capitalized(&change)),
    }
}

impl PensumEffect {
    /// Compares `hours` with `after`, the pensum once it is saved; `unchanged` is the text for
    /// when that is the same on every day.
    fn of(
        hours: &WorkHours,
        after: &Pensum,
        first_work_day: Option<Date>,
        today: Date,
        works: &str,
        unchanged: String,
    ) -> Self {
        let periods = hours.pensum.changed_periods(after, first_work_day);
        let lines: Vec<_> = periods
            .iter()
            .map(|period| period_line(period, hours.weekly, today, works))
            .collect();
        let text = match periods.as_slice() {
            [] => unchanged,
            [all] if all.from == first_work_day && all.until.is_none() => lines.join("\n"),
            _ => format!("{} All other days stay as they are.", lines.join("\n")),
        };
        Self {
            text,
            is_past: periods
                .iter()
                .any(|period| period.from.is_none_or(|from| from < today)),
        }
    }
}

impl EasyHarvest {
    /// The rows of the list; none while it is not known.
    pub(crate) fn pensum_rows(&self, who: Person) -> Vec<ListedPensum> {
        let first_work_day = self.first_work_day(who);
        let hours = self.hours_to_change(who);
        let rows = hours.map(|hours| listed(&hours, first_work_day, self.now.date()));
        rows.unwrap_or_default()
    }

    /// The hours of `who` for what changes their pensum; `None` while nothing can be saved.
    fn hours_to_change(&self, who: Person) -> Option<WorkHours> {
        self.facts_of(who)?;
        self.work_hours(who)
    }

    /// The open form of `who`.
    pub(crate) fn pensum_form(&self, who: Person) -> Option<&PensumForm> {
        match &self.pensum.edit {
            Some(PensumEdit::Form(form)) if form.who == who => Some(form),
            _ => None,
        }
    }

    /// The open question before something is deleted, and of whom.
    pub(crate) const fn delete_question(&self) -> Option<(Person, ListEntry)> {
        self.pensum.question
    }

    /// Whether the question before `entry` of `who` is deleted is open.
    pub(crate) fn is_asking_to_delete(&self, who: Person, entry: ListEntry) -> bool {
        self.delete_question() == Some((who, entry))
    }

    /// Closes the question before `entry` of `who` is deleted: it is answered.
    pub(in crate::app) fn close_delete_question(&mut self, who: Person, entry: ListEntry) {
        self.pensum.question.take_if(|open| *open == (who, entry));
    }

    /// Whether the question about a booking of the day page is open.
    pub(in crate::app) fn is_asking_about_day_entry(&self) -> bool {
        matches!(self.pensum.question, Some((_, ListEntry::DayEntry(_))))
    }

    /// Closes it: the bookings it was asked about are read again or left.
    pub(in crate::app) fn close_day_question(&mut self) {
        let question = &mut self.pensum.question;
        question.take_if(|(_, entry)| matches!(entry, ListEntry::DayEntry(_)));
    }

    /// Closes the question about any template: it names a place in the list, and another one can
    /// stand there now.
    pub(in crate::app) fn close_template_question(&mut self) {
        let question = &mut self.pensum.question;
        question.take_if(|(_, entry)| matches!(entry, ListEntry::Template(_)));
    }

    /// Closes the question when its entry is not in the list any more: another computer deleted
    /// it, or the day of a planned vacation has come.
    pub(in crate::app) fn close_question_without_entry(&mut self) {
        let is_gone = self
            .pensum
            .question
            .is_some_and(|(who, entry)| !self.is_listed(who, entry));
        if is_gone {
            self.pensum.question = None;
        }
    }

    /// Whether `entry` is in the list of `who` that is shown.
    fn is_listed(&self, who: Person, entry: ListEntry) -> bool {
        let member = match who {
            Person::Own => None,
            Person::Member(id) => self.team_settings.member(id),
        };
        match entry {
            ListEntry::PensumChange(date) => self
                .facts_of(who)
                .is_some_and(|known| known.pensum.changes.contains_key(&date)),
            ListEntry::ExtraVacation(id) => {
                let year = self.extra_vacation(who).and_then(|list| list.year_of(id));
                year.is_some_and(|year| who != Person::Own || year == self.vacation.year)
            }
            ListEntry::Adjustment(id) => self.lists_adjustment(who, id),
            ListEntry::Carryover(year) => self
                .facts_of(who)
                .is_some_and(|known| known.figures.contains_key(&year)),
            ListEntry::DayEntry(id) => self.entries.iter().any(|entry| entry.id == id),
            ListEntry::Booking(id) => {
                let entry = self.vacation.entries.iter().find(|entry| entry.id == id);
                let date = entry.and_then(|entry| Date::parse_iso(&entry.spent_date));
                date.is_some_and(|date| date > self.now.date())
            }
            ListEntry::Budget(id) => {
                let projects = &self.project_tracking;
                let list = projects.budgets.budgets_for(projects.year);
                list.iter().any(|budget| budget.id == id)
            }
            ListEntry::Template(place) => place < self.templates.entries.len(),
            ListEntry::Member => member.is_some(),
            ListEntry::MissingFacts => self.asks_before_new_facts(),
        }
    }

    /// What the open form does to the days; `None` when none is open, while an input is wrong, and
    /// while it still shows the edited row as it is.
    pub(crate) fn pensum_effect(&self) -> Option<PensumEffect> {
        let Some(PensumEdit::Form(form)) = &self.pensum.edit else {
            return None;
        };
        let before = self.hours_to_change(form.who)?.pensum;
        let first_work_day = self.first_work_day(form.who);
        let (row, percentage) = form.checked(&before, first_work_day).ok()?;
        let mut after = before.clone();
        form.apply(&mut after, row, percentage);
        if form.edited == Some((row, percentage)) && after == before {
            return None;
        }
        self.effect_of(
            form.who,
            &after,
            form.unchanged_text(&before, row, percentage),
        )
    }

    /// What deleting the pensum change of `who` from `date` on does to the days.
    pub(crate) fn deletion_effect(&self, who: Person, date: Date) -> Option<PensumEffect> {
        let mut after = self.hours_to_change(who)?.pensum;
        after.changes.remove(&date);
        self.effect_of(who, &after, NO_DAY_CHANGES.to_owned())
    }

    /// What `after` in place of the pensum of `who` does to the days; `unchanged` when nothing.
    fn effect_of(&self, who: Person, after: &Pensum, unchanged: String) -> Option<PensumEffect> {
        let works = match who {
            Person::Own => "you work".to_owned(),
            Person::Member(id) => format!("{} works", self.team_settings.member(id)?.display_name),
        };
        let (first_work_day, today) = (self.first_work_day(who), self.now.date());
        let hours = self.hours_to_change(who)?;
        Some(PensumEffect::of(
            &hours,
            after,
            first_work_day,
            today,
            &works,
            unchanged,
        ))
    }

    /// Opens the form for a new change of `who`.
    pub(super) fn open_new_pensum(&mut self, who: Person) {
        let form = PensumForm::new_change(who, self.now.date());
        self.pensum.edit = Some(PensumEdit::Form(form));
    }

    /// Opens the form for `row`; one that is gone meanwhile only closes what is open.
    pub(super) fn open_pensum_row(&mut self, who: Person, row: Row) {
        let hours = self.hours_to_change(who);
        let percentage = hours.and_then(|hours| row.percentage_in(&hours.pensum));
        self.pensum.edit = percentage.map(|p| PensumEdit::Form(PensumForm::of_row(who, row, p)));
    }

    /// Takes over an input of the open form; its error is out of date then.
    pub(super) fn type_in_pensum_form(&mut self, input: impl FnOnce(&mut PensumForm)) {
        if let Some(PensumEdit::Form(form)) = &mut self.pensum.edit {
            input(form);
            form.error = None;
        }
    }

    /// The page on which such a form is open. Those of members are shown in team lead mode only.
    pub(in crate::app) fn page_with_pensum_edit(&self) -> Option<Page> {
        let (who, page) = match self.pensum.edit.as_ref()? {
            PensumEdit::Form(form) => (form.who, Page::Settings),
            PensumEdit::ExtraVacation(form) if form.who == Person::Own => {
                (form.who, Page::Vacation)
            }
            PensumEdit::ExtraVacation(form) => (form.who, Page::Settings),
        };
        (who == Person::Own || self.settings.team_lead_mode).then_some(page)
    }

    /// Closes what is open on a list of `who`, who is not in the team any more. Returns whether
    /// something was.
    pub(in crate::app) fn close_pensum_edit_of(&mut self, who: Person) -> bool {
        let form = self.pensum.edit.take_if(|edit| match edit {
            PensumEdit::Form(form) => form.who == who,
            PensumEdit::ExtraVacation(form) => form.who == who,
        });
        let question = self.pensum.question.take_if(|(of, _)| *of == who);
        form.is_some() || question.is_some()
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

    /// Saves what `form` says. Nothing is written when it changes nothing or the member is gone.
    fn store_pensum_form(&mut self, form: &PensumForm) -> Result<Task<Message>, PensumSaveError> {
        let who = form.who;
        if !self.is_still_in_team_or_warn(who) {
            return Ok(Task::none());
        }
        // The list can have changes of another computer that nobody has looked at yet.
        self.facts_before_save(Changer::User)?;
        let before = self.hours_to_change(who);
        let before = before.ok_or_else(|| self.no_entry(who))?;
        let (row, percentage) = form.checked(&before.pensum, self.first_work_day(who))?;
        let mut after = before.pensum.clone();
        form.apply(&mut after, row, percentage);
        if after == before.pensum {
            return Ok(Task::none());
        }
        self.change_facts(who, |known| {
            form.apply(&mut known.pensum, row, percentage);
        })?;
        Ok(self.follow_changed_pensum(who, before))
    }

    /// Deletes the change of `who` on `date`; when that cannot be saved the banner says why.
    pub(super) fn delete_pensum_change(&mut self, who: Person, date: Date) -> Task<Message> {
        if !self.is_still_in_team_or_warn(who) {
            return Task::none();
        }
        let before = self.hours_to_change(who);
        let is_deleted = self.change_facts_or_warn(who, |known| {
            known.pensum.changes.remove(&date);
        });
        if !is_deleted {
            return Task::none();
        }
        self.close_delete_question(who, ListEntry::PensumChange(date));
        // The row a form edits is gone.
        self.pensum.edit.take_if(|edit| {
            matches!(edit, PensumEdit::Form(form)
                if form.who == who && form.edited_row() == Some(Row::From(date)))
        });
        before.map_or_else(Task::none, |before| self.follow_changed_pensum(who, before))
    }

    /// After a saved change of `who`, whose hours were `before`: the banner says which figure does not
    /// count it, and the bookings that no longer fit are looked for.
    fn follow_changed_pensum(&mut self, who: Person, before: WorkHours) -> Task<Message> {
        self.recompute_expected_hours();
        let after = self.work_hours(who);
        let start = self.first_work_day(who);
        let periods =
            after.map_or_default(|after| before.pensum.changed_periods(&after.pensum, start));
        for period in periods {
            if self.note_not_counted(who, period.years()) {
                break;
            }
        }
        self.start_follow_up(who, before)
    }
}
