//! The page with the usual working hours: sentences to confirm, and the fields for whoever they do
//! not fit.

use super::start::StartError;
use super::{SetupReason, SetupStep, StartForm, TaskChoice};
use crate::app::profile::{field_text, field_value, parse_percentage};
use crate::app::{EasyHarvest, Message, Person, Task, ValidatedProfile, percentage_text};
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::typed;

/// The most hours of a full-time week.
const MOST_HOURS: f64 = 60.0;

/// The most vacation days a year.
const MOST_DAYS: u32 = 60;

/// Said when no task in the list fits.
const TASK_LATER: &str = "Choose your vacation task later in Settings \u{2192} Vacation task.";

const TASK_STAYS: &str = "Your vacation task stays as it is.";

/// What the names of vacation tasks hold, in the languages of the country and in English.
const VACATION_WORDS: [&str; 8] = [
    "vacation", "holiday", "ferien", "urlaub", "vacances", "congé", "vacanze", "ferie",
];

/// What those of public holidays hold.
const PUBLIC_WORDS: [&str; 2] = ["public", "feiertag"];

/// Whether people book vacation on a task with this name.
fn is_vacation(name: &str) -> bool {
    let name = name.to_lowercase();
    let holds = |words: &[&str]| words.iter().any(|word| name.contains(word));
    holds(&VACATION_WORDS) && !holds(&PUBLIC_WORDS)
}

/// The only vacation task among `tasks`, which hold one once per project; `None` when there are
/// several or none.
fn preselected_task(tasks: &[(i64, String, String)]) -> Option<i64> {
    let mut fitting = tasks.iter().filter(|(_, name, _)| is_vacation(name));
    let first = fitting.next()?.0;
    fitting.all(|(id, ..)| *id == first).then_some(first)
}

/// Hours for reading, with at most two decimals.
fn hours_text(hours: f64) -> String {
    field_text((hours * 100.0).round() / 100.0)
}

/// What is wrong with a field. `Display` is the text the page shows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum WorkError {
    #[error("Enter the hours of a full-time week, for example 41 (at most {MOST_HOURS}).")]
    Week,
    #[error("Enter your pensum from 1 to 100.")]
    Pensum,
    #[error("Enter whole days from 0 to {MOST_DAYS}.")]
    Days,
}

/// Why the values cannot be saved. `Display` is the text the page shows.
#[derive(Debug, thiserror::Error)]
pub(super) enum ConfirmError {
    #[error(transparent)]
    Work(#[from] WorkError),
    #[error(transparent)]
    Start(#[from] StartError),
}

/// The values the page asks about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Work {
    pub week: f64,
    pub pensum: Percentage,
    pub days: u32,
}

impl Work {
    fn hours(&self) -> String {
        hours_text(self.week * self.pensum.share())
    }

    /// The sentences to confirm.
    pub(crate) fn sentences(&self) -> [String; 3] {
        let (week, pensum) = (hours_text(self.week), percentage_text(self.pensum));
        [
            format!("A full-time week is {week} hours."),
            format!(
                "Your pensum is {pensum} %, so you work {} hours a week.",
                self.hours()
            ),
            format!("You have {} vacation days a year.", self.days),
        ]
    }

    /// The same below the fields.
    pub(crate) fn line(&self) -> String {
        let (week, pensum) = (hours_text(self.week), percentage_text(self.pensum));
        format!(
            "You work {} h a week: {pensum} % of {week} h.",
            self.hours()
        )
    }

    /// The label of the button, which names what is confirmed.
    pub(crate) fn yes(&self) -> String {
        let pensum = percentage_text(self.pensum);
        format!("Yes, {pensum} % and {} h a week", self.hours())
    }
}

/// What the page says about the vacation task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VacationTask {
    /// It is known, or somebody decided to go on without.
    Told(String),
    /// Which one is it?
    Asked,
    /// There is no list to choose from, for this reason.
    NoList(String),
}

impl EasyHarvest {
    /// Opens the page with what is saved, or the usual values for somebody new.
    pub(super) fn open_work_page(&mut self) {
        self.setup.step = Some(SetupStep::Work);
        self.fill_work();
        self.preselect_task();
    }

    /// Forgets what was typed on the page.
    pub(super) fn fill_work(&mut self) {
        self.setup.is_changing = false;
        self.setup.task = TaskChoice::Open;
        self.setup.task_search.clear();
        self.setup.start = StartForm::default();
        self.setup.error = None;
    }

    pub(super) fn type_work(&mut self, change: impl FnOnce(&mut super::SetupState)) {
        change(&mut self.setup);
        self.setup.error = None;
    }

    /// Opens the fields, with the values of the sentences.
    pub(super) fn open_work_fields(&mut self) {
        let saved = self.saved_work();
        self.setup.is_changing = true;
        self.setup.week_input = field_text(saved.week);
        self.setup.pensum_input = percentage_text(saved.pensum);
        self.setup.days_input = saved.days.to_string();
        self.setup.error = None;
    }

    fn saved_work(&self) -> Work {
        Work {
            week: self.settings.total_weekly_hours,
            pensum: self.pensum_today(Person::Own),
            days: self.settings.total_holiday_days_per_year,
        }
    }

    /// Whether the page asks for the pensum. Somebody with a history changes it in its list, and
    /// while the history cannot be used nobody knows whether there is one.
    pub(crate) fn asks_for_pensum(&self) -> bool {
        self.setup.is_changing && self.has_no_own_pensum()
    }

    /// The values to confirm, or what is wrong with a field.
    pub(crate) fn work(&self) -> Result<Work, WorkError> {
        let saved = self.saved_work();
        if !self.setup.is_changing {
            return Ok(saved);
        }
        let setup = &self.setup;
        let week = typed::number(&setup.week_input)
            .filter(|week| *week >= 1.0 && *week <= MOST_HOURS)
            .ok_or(WorkError::Week)?;
        let pensum = if self.asks_for_pensum() {
            parse_percentage(&setup.pensum_input).ok_or(WorkError::Pensum)?
        } else {
            saved.pensum
        };
        let days = setup.days_input.trim().parse().ok();
        Ok(Work {
            week: field_value(&setup.week_input, week, saved.week),
            pensum,
            days: days
                .filter(|days| *days <= MOST_DAYS)
                .ok_or(WorkError::Days)?,
        })
    }

    /// Whether the values are asked for or shown for a last look, not those of another computer.
    fn confirms_work(&self) -> bool {
        self.setup.step.is_some_and(SetupStep::is_after_connection)
            && self.setup.reason != SetupReason::SecondComputer
    }

    /// The pensum on the page; `None` where it is not asked for and while the field is wrong.
    pub(in crate::app) fn shown_pensum(&self) -> Option<Percentage> {
        self.confirms_work()
            .then(|| self.work().ok())?
            .map(|work| work.pensum)
    }

    /// Says that a history has arrived with another pensum than the one `shown` before.
    pub(in crate::app) fn tell_other_pensum(&mut self, shown: Option<Percentage>) {
        let is_known = self.has_usable_history() && !self.has_no_own_pensum();
        let now = self.pensum_today(Person::Own);
        if let Some(before) = shown.filter(|before| is_known && *before != now)
            && self.confirms_work()
        {
            self.setup.error = Some(format!(
                "Your pensum is {} %, not {} %. Check the hours a week.",
                percentage_text(now),
                percentage_text(before)
            ));
        }
    }

    /// Chooses the vacation task when its name tells it.
    pub(super) fn preselect_task(&mut self) {
        let is_open = self.setup.step == Some(SetupStep::Work)
            && self.setup.task == TaskChoice::Open
            && !self.has_vacation_task();
        if is_open && let Some(id) = preselected_task(&self.settings_form.cached_task_list) {
            self.setup.task = TaskChoice::Task(id);
        }
    }

    /// Whether the settings have a vacation task already. One that is not in the list is from
    /// another account.
    fn has_vacation_task(&self) -> bool {
        let known = &self.settings.holiday_task_ids;
        let tasks = &self.settings_form.cached_task_list;
        !known.is_empty() && (tasks.is_empty() || tasks.iter().any(|(id, ..)| known.contains(id)))
    }

    pub(crate) fn vacation_task(&self) -> VacationTask {
        if self.has_vacation_task() {
            return VacationTask::Told(self.task_sentence(&self.settings.holiday_task_ids));
        }
        let is_without = self.setup.task == TaskChoice::NotInTheList;
        match self.missing_tasks() {
            Some(reason) if !is_without => return VacationTask::NoList(reason),
            // With the fields open the list is there to correct the answer.
            None if self.setup.is_changing => return VacationTask::Asked,
            _ => {}
        }
        match self.setup.task {
            TaskChoice::NotInTheList => VacationTask::Told(TASK_LATER.to_owned()),
            TaskChoice::Task(id) => VacationTask::Told(self.task_sentence(&[id])),
            TaskChoice::Open => VacationTask::Asked,
        }
    }

    /// What follows from the answer that no task in the list fits.
    pub(crate) fn without_task_note(&self) -> Option<&'static str> {
        (self.setup.task == TaskChoice::NotInTheList).then_some(TASK_LATER)
    }

    /// Names the tasks `ids`, with the project when it is only one.
    fn task_sentence(&self, ids: &[i64]) -> String {
        let tasks = self.vacation_task_matches("");
        let all = &self.settings_form.cached_task_list;
        let names = tasks.iter().filter(|(id, ..)| ids.contains(id));
        let names: Vec<_> = names
            .map(|(id, name, project)| {
                if all.iter().filter(|(other, ..)| other == id).count() == 1 {
                    format!("\"{name}\" ({})", project.replace(" — ", ", "))
                } else {
                    format!("\"{name}\"")
                }
            })
            .collect();
        if names.is_empty() {
            return TASK_STAYS.to_owned();
        }
        format!("You book vacation in Harvest on {}.", names.join(" and "))
    }

    /// Where vacation is booked, for the last page.
    pub(super) fn booked_on(&self) -> String {
        let chosen = match self.setup.task {
            _ if self.has_vacation_task() => self.settings.holiday_task_ids.clone(),
            TaskChoice::Task(id) => vec![id],
            // One that is not in the list any more, and nobody is asked for another.
            TaskChoice::Open if !self.settings.holiday_task_ids.is_empty() => {
                return TASK_STAYS.to_owned();
            }
            TaskChoice::NotInTheList | TaskChoice::Open => return TASK_LATER.to_owned(),
        };
        let tasks = self.vacation_task_matches("");
        let names = tasks.iter().filter(|(id, ..)| chosen.contains(id));
        let names: Vec<_> = names.map(|(_, name, _)| format!("\"{name}\"")).collect();
        if names.is_empty() {
            return TASK_STAYS.to_owned();
        }
        format!("You book them on {}.", names.join(" and "))
    }

    /// Whether the page with the values is open, which says itself why there are no tasks.
    pub(in crate::app) fn tells_missing_tasks(&self) -> bool {
        self.setup.step == Some(SetupStep::Work)
    }

    /// The tasks to choose from that match the search, those that fit by name first.
    pub(crate) fn vacation_task_choices(&self) -> Vec<&(i64, String, String)> {
        let mut tasks = self.vacation_task_matches(&self.setup.task_search);
        tasks.sort_by_key(|(_, name, _)| !is_vacation(name));
        tasks
    }

    /// Whether everything is answered, so that the values can be confirmed.
    pub(crate) fn can_confirm_work(&self) -> bool {
        self.client.is_some()
            && self.has_usable_history()
            && (self.has_vacation_task()
                || self.setup.task != TaskChoice::Open
                || self.is_start_question())
    }

    /// The values as they are saved.
    ///
    /// # Errors
    ///
    /// - A [`ConfirmError`] when a field is wrong or an answer is missing.
    pub(super) fn confirmed_profile(&self) -> Result<ValidatedProfile, ConfirmError> {
        let work = self.work()?;
        let (start, brought_along) = match self.settings.first_work_day {
            Some(start) if !self.is_start_question() => (start, None),
            _ => self.setup.start.validate(self.now.date())?,
        };
        let task = match self.setup.task {
            _ if self.has_vacation_task() => None,
            TaskChoice::Task(id) => Some(vec![id]),
            TaskChoice::NotInTheList => Some(Vec::new()),
            TaskChoice::Open => None,
        };
        Ok(ValidatedProfile {
            weekly_hours: work.week,
            first_pensum: Some(work.pensum),
            holidays: work.days,
            first_work_day: Some(start),
            vacation_task_ids: task,
            brought_along,
            carried: self.known_into(start.year()),
        })
    }

    /// Goes on with the values: to the question since when to count, or to the day page when that is
    /// known.
    pub(super) fn on_fits_me(&mut self) -> Task<Message> {
        if self.setup.step != Some(SetupStep::Work) || !self.can_confirm_work() {
            return Task::none();
        }
        self.setup.error = None;
        let (look, goes_on) = self.look_before_going_on();
        if !goes_on {
            return look;
        }
        if let Err(e) = self.work() {
            self.setup.error = Some(e.to_string());
            return look;
        }
        if self.settings.first_work_day.is_none() || self.is_start_question() {
            self.open_start_page();
            return look;
        }
        Task::batch([look, self.save_setup()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vacation_task_is_known_by_its_name_when_it_is_the_only_one() {
        let list = |tasks: &[(i64, &str)]| -> Vec<(i64, String, String)> {
            let tasks = tasks.iter();
            tasks
                .map(|&(id, name)| (id, name.to_owned(), "Aperture Science — Absences".into()))
                .collect()
        };
        for name in [
            "Vacation", "FERIEN", "Urlaub", "Congés", "Vacanze", "Holidays",
        ] {
            let tasks = list(&[(1, "Testing"), (7, name), (8, "Public holiday")]);
            assert_eq!(preselected_task(&tasks), Some(7), "{name}");
        }
        // Once per project.
        let twice = list(&[(7, "Vacation"), (7, "Vacation")]);
        assert_eq!(preselected_task(&twice), Some(7));
        assert_eq!(
            preselected_task(&list(&[(7, "Ferien"), (8, "Vacation")])),
            None
        );
        assert_eq!(
            preselected_task(&list(&[(8, "Feiertag Ferien"), (9, "Cake")])),
            None
        );
        assert_eq!(preselected_task(&[]), None);
    }
}
