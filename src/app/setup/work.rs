//! The page with the usual working hours: sentences to confirm, and the fields for whoever they do
//! not fit.

use super::{SetupStep, TaskChoice};
use crate::app::profile::{field_text, field_value, parse_percentage, parse_start_day};
use crate::app::settings::ProfileError;
use crate::app::{EasyHarvest, Message, Person, Task, ValidatedProfile, percentage_text, report};
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::time::Date;

/// The most hours of a full-time week.
const MOST_HOURS: f64 = 60.0;

/// The most vacation days a year.
const MOST_DAYS: u32 = 60;

const WRONG_WEEK: &str = "Enter the hours of a full-time week, for example 41 (at most 60).";
const WRONG_PENSUM: &str = "Enter your pensum from 1 to 100.";
const WRONG_DAYS: &str = "Enter whole days from 0 to 60.";
const TASK_LATER: &str = "Choose your vacation task later in Settings \u{2192} Vacation task.";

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

/// A number typed with a point or a comma.
fn typed_number(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok()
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
        self.setup.error = None;
        let start = self.settings.first_work_day.map_or_default(Date::swiss);
        self.settings_form.first_work_day_input = start;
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
        if self.setup.task == TaskChoice::NotInTheList {
            // Shows the list again.
            self.setup.task = TaskChoice::Open;
        }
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
    pub(crate) fn work(&self) -> Result<Work, &'static str> {
        let saved = self.saved_work();
        if !self.setup.is_changing {
            return Ok(saved);
        }
        let setup = &self.setup;
        let week = typed_number(&setup.week_input)
            .filter(|week| *week >= 1.0 && *week <= MOST_HOURS)
            .ok_or(WRONG_WEEK)?;
        let pensum = if self.asks_for_pensum() {
            parse_percentage(&setup.pensum_input).ok_or(WRONG_PENSUM)?
        } else {
            saved.pensum
        };
        let days = setup.days_input.trim().parse().ok();
        Ok(Work {
            week: field_value(&setup.week_input, week, saved.week),
            pensum,
            days: days.filter(|days| *days <= MOST_DAYS).ok_or(WRONG_DAYS)?,
        })
    }

    /// The pensum on the page; `None` on every other one and while the field is wrong.
    pub(in crate::app) fn shown_pensum(&self) -> Option<Percentage> {
        let is_here = self.setup.step == Some(SetupStep::Work);
        is_here.then(|| self.work().ok())?.map(|work| work.pensum)
    }

    /// Says that a history has arrived with another pensum than the one `shown` before.
    pub(in crate::app) fn tell_other_pensum(&mut self, shown: Option<Percentage>) {
        let is_known = self.has_usable_history() && !self.has_no_own_pensum();
        let now = self.pensum_today(Person::Own);
        if let Some(before) = shown.filter(|before| is_known && *before != now)
            && self.setup.step == Some(SetupStep::Work)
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
        if self.setup.task == TaskChoice::NotInTheList {
            return VacationTask::Told(TASK_LATER.to_owned());
        }
        if let Some(reason) = self.missing_tasks() {
            return VacationTask::NoList(reason);
        }
        match self.setup.task {
            TaskChoice::Task(id) if !self.setup.is_changing => {
                VacationTask::Told(self.task_sentence(&[id]))
            }
            _ => VacationTask::Asked,
        }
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
            return "Your vacation task stays as it is.".to_owned();
        }
        format!("You book vacation in Harvest on {}.", names.join(" and "))
    }

    /// Whether the page with the values is open, which says itself why there are no tasks.
    pub(in crate::app) fn tells_missing_tasks(&self) -> bool {
        self.setup.step == Some(SetupStep::Work)
    }

    /// The tasks to choose from, those that fit by name first.
    pub(crate) fn vacation_task_choices(&self) -> Vec<&(i64, String, String)> {
        let mut tasks = self.vacation_task_matches("");
        tasks.sort_by_key(|(_, name, _)| !is_vacation(name));
        tasks
    }

    /// Whether everything is answered, so that the values can be confirmed.
    pub(crate) fn can_confirm_work(&self) -> bool {
        self.client.is_some()
            && self.has_usable_history()
            && (self.has_vacation_task() || self.setup.task != TaskChoice::Open)
    }

    /// The values as they are saved.
    fn confirmed_profile(&self) -> Result<ValidatedProfile, String> {
        let work = self.work().map_err(str::to_owned)?;
        let start = parse_start_day(&self.settings_form.first_work_day_input, self.now.date())
            .and_then(|day| day.ok_or(ProfileError::FirstWorkDay))
            .map_err(|e| e.to_string())?;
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
        })
    }

    /// Saves the values and opens the day page. In the setup this is the first write into the data
    /// folder, so it is looked at once more just before.
    pub(super) fn on_fits_me(&mut self) -> Task<Message> {
        if self.setup.step != Some(SetupStep::Work) || !self.can_confirm_work() {
            return Task::none();
        }
        self.setup.error = None;
        let is_setup = self.is_setup_open();
        let look = if is_setup {
            if self.is_waiting_for_folder() {
                return Task::none();
            }
            let look = self.look_into_folder_now();
            if self.setup.error.is_none() && self.setup.step == Some(SetupStep::Work) {
                self.setup.error = self.setup_folder_problem();
            }
            if self.setup.step != Some(SetupStep::Work)
                || self.setup.error.is_some()
                || !self.can_confirm_work()
            {
                return look;
            }
            look
        } else {
            Task::none()
        };
        let profile = match self.confirmed_profile() {
            Ok(profile) => profile,
            Err(text) => {
                self.setup.error = Some(text);
                return look;
            }
        };
        if is_setup && let Err(e) = self.keep_found_history() {
            self.setup.error = Some(format!("Save failed: {}", report(&e)));
            return look;
        }
        let tasks = self.settings.holiday_task_ids.clone();
        // From here on the folder is written.
        let step = self.setup.step.take();
        let jobs = match self.store_profile(&profile) {
            Ok(jobs) => jobs,
            Err(e) => {
                self.setup.step = step;
                self.setup.error = Some(format!("Save failed: {e}"));
                return look;
            }
        };
        if is_setup {
            // The start below begins them again, with everything that is in the folder.
            drop(jobs);
            self.carryover_jobs.stop_all();
            return self.start_with_folder();
        }
        self.setup.is_changing = false;
        self.fill_profile_form();
        let jobs = if self.settings.holiday_task_ids == tasks {
            jobs
        } else {
            Task::batch([jobs, self.start_jobs_with_own_tasks()])
        };
        Task::batch([self.open_day_page(), jobs])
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
