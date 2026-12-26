use super::carryover_form::BroughtAlong;
use super::profile::parse_first_work_day;
use super::{EasyHarvest, Message, Page, Person, Task, Templates};
use crate::app::Topic;
use easy_harvest_core::carryover::YearStart;
use easy_harvest_core::holidays::{PublicHoliday, swiss_public_holidays};
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::state::employment::PLAUSIBLE_YEARS;
use easy_harvest_core::time::Date;
use easy_harvest_core::typed;

/// Which way `SettingsMsg::TemplateMoveUp` / `TemplateMoveDown` shifts a template.
#[derive(Clone, Copy)]
enum TemplateMove {
    Up,
    Down,
}

// ── Settings sub-state ──────────────────────────────────────────────────────

/// Which "Saved" confirmations the settings page currently shows.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SavedNotices {
    /// The profile section was saved.
    pub profile: bool,
    /// The data folder was saved.
    pub data_dir: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SettingsFormState {
    /// The full-time week.
    pub weekly_hours_input: String,
    pub holidays_input: String,
    pub first_work_day_input: String,
    pub saved: SavedNotices,
    pub profile_error: Option<String>,
    pub carryover_year_input: String,
    /// Vacation days.
    pub carryover_holiday_input: String,
    pub carryover_overtime_input: String,
    pub carryover_error: Option<String>,
    /// Set to the year being overwritten while waiting for the user to confirm.
    pub carryover_overwrite_confirm: Option<i32>,
    pub holiday_view_year: i32,
    pub cached_holidays: Vec<PublicHoliday>,
    pub holiday_task_query: String,
    pub data_dir_input: String,
    /// What the last change of the data folder did, when it was not a plain copy.
    pub data_dir_note: Option<String>,
    /// Why there is no log since the start.
    pub log_problem: Option<String>,
    /// Text field for `Settings::harvest_web_address`.
    pub web_address_input: String,
    pub web_address_error: Option<String>,
    /// Every task once per project it is used in: ID, name, customer with project.
    pub cached_task_list: Vec<(i64, String, String)>,
}

/// The most hours a week can have.
const HOURS_A_WEEK: f64 = 168.0;

/// Why the profile inputs were rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ProfileError {
    #[error("Invalid weekly hours (must be 1\u{2013}168)")]
    WeeklyHours,
    #[error("Invalid vacation days")]
    Holidays,
    #[error("Enter the day like 01.07.2026.")]
    FirstWorkDay,
    #[error("Write the year with four digits, for example 01.05.2025.")]
    FirstWorkDayYear,
    #[error("Enter a year from {} to {}.", PLAUSIBLE_YEARS.start(), PLAUSIBLE_YEARS.end())]
    FirstWorkDayRange,
    #[error("This day is more than a year away. Check the year.")]
    TooFarAhead,
}

/// Hours a week, with a point or a comma; `None` unless they are above 0 and fit into a week.
pub(super) fn parse_weekly_hours(text: &str) -> Option<f64> {
    let hours = typed::number(text)?;
    (hours > 0.0 && hours <= HOURS_A_WEEK).then_some(hours)
}

impl SettingsFormState {
    pub(crate) fn new(year: i32) -> Self {
        Self {
            holiday_view_year: year,
            cached_holidays: swiss_public_holidays(year),
            ..Default::default()
        }
    }

    /// Check the profile inputs and return the validated profile.
    ///
    /// # Errors
    ///
    /// - A message if the weekly hours are not a number above 0 up to 168, the holiday days are not a whole number up to 365, or the first work day is not empty and not a `DD.MM.YYYY` date in a plausible year.
    pub(crate) fn validate_profile(&self) -> Result<ValidatedProfile, ProfileError> {
        let weekly_hours =
            parse_weekly_hours(&self.weekly_hours_input).ok_or(ProfileError::WeeklyHours)?;
        let holidays: u32 = self
            .holidays_input
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&v| v <= 365)
            .ok_or(ProfileError::Holidays)?;
        let first_work_day = parse_first_work_day(&self.first_work_day_input)?;
        Ok(ValidatedProfile {
            weekly_hours,
            first_pensum: None,
            holidays,
            first_work_day,
            vacation_task_ids: None,
            brought_along: None,
            carried: None,
        })
    }
}

#[derive(Debug)]
pub(crate) struct ValidatedProfile {
    pub weekly_hours: f64,
    /// Where the facts of someone without one starts; any other pensum is changed in its list.
    pub first_pensum: Option<Percentage>,
    pub holidays: u32,
    pub first_work_day: Option<Date>,
    /// `None` leaves the chosen ones.
    pub vacation_task_ids: Option<Vec<i64>>,
    /// What was left before the first work day, as the setup asks for it.
    pub(crate) brought_along: Option<BroughtAlong>,
    /// What the year of the first work day starts with so far: see
    /// [`Employment::enter_first_work_day`].
    ///
    /// [`Employment::enter_first_work_day`]: easy_harvest_core::state::employment::Employment::enter_first_work_day
    pub(crate) carried: Option<YearStart>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TemplateFormState {
    pub open: bool,
    pub label: String,
    pub project_query: String,
    /// Project and task id of the choice; a position in the list would change with its order.
    pub project: Option<(i64, i64)>,
    pub hours: String,
    pub notes: String,
    pub error: Option<String>,
}

// ── Settings messages ───────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum SettingsMsg {
    Disconnect,
    WeeklyHoursChanged(String),
    HolidaysChanged(String),
    FirstWorkDayChanged(String),
    SaveProfile,
    CarryoverYearChanged(String),
    CarryoverHolidayChanged(String),
    CarryoverOvertimeChanged(String),
    CarryoverSave,
    /// Fills the form with a typed one.
    CarryoverEdit(i32),
    CarryoverDelete(i32),
    HolidayTaskToggle(i64),
    HolidayTaskQueryChanged(String),
    DataDirChanged(String),
    PickDataDir,
    DataDirPicked(Option<std::path::PathBuf>),
    SaveDataDir,
    AutostartToggle,
    HolidayViewYearPrev,
    HolidayViewYearNext,
    TemplateAddOpen,
    TemplateAddCancel,
    TemplateAddLabelChanged(String),
    TemplateAddProjectQueryChanged(String),
    TemplateAddProjectSelected(usize),
    TemplateAddHoursChanged(String),
    TemplateAddNotesChanged(String),
    TemplateAddSave,
    TemplateDelete(usize),
    TemplateMoveUp(usize),
    TemplateMoveDown(usize),

    /// Recalculate All: every year from the first one on.
    CarryoverReset,

    /// Toggle Team Lead Mode — shows/hides the Team tab and Team management
    /// section. Always an explicit user action — the per-project Harvest
    /// "manager" role is never auto-detected. Harvest Administrator access
    /// *is* company-wide and reliable, so it drives the dismissible hint
    /// (see `DismissAdminHint`) that suggests enabling this, rather than
    /// flipping it automatically.
    TeamLeadModeToggle,

    /// User dismissed the "you have Harvest Administrator access" hint
    /// without enabling Team Lead Mode. Persisted so it isn't shown again.
    DismissAdminHint,

    WebAddressChanged(String),
    /// Normalise and persist the Harvest web address field.
    SaveWebAddress,
}

impl EasyHarvest {
    pub(super) fn update_settings(&mut self, msg: SettingsMsg) -> Task<Message> {
        match msg {
            SettingsMsg::Disconnect => self.on_settings_disconnect(),

            SettingsMsg::WeeklyHoursChanged(v) => self.on_settings_weekly_hours_changed(v),

            SettingsMsg::HolidaysChanged(v) => self.on_settings_holidays_changed(v),

            SettingsMsg::FirstWorkDayChanged(v) => self.on_settings_first_work_day_changed(v),

            SettingsMsg::CarryoverYearChanged(v) => self.on_carryover_year_changed(v),

            SettingsMsg::CarryoverHolidayChanged(v) => {
                self.on_settings_carryover_holiday_changed(v)
            }

            SettingsMsg::CarryoverOvertimeChanged(v) => {
                self.on_settings_carryover_overtime_changed(v)
            }

            SettingsMsg::CarryoverSave => self.on_carryover_save(),

            SettingsMsg::CarryoverEdit(year) => self.on_carryover_edit(year),

            SettingsMsg::CarryoverDelete(year) => {
                self.on_carryover_delete(Person::Own, year);
                Task::none()
            }

            SettingsMsg::CarryoverReset => {
                self.on_carryover_reset(Person::Own);
                Task::none()
            }

            SettingsMsg::SaveProfile => self.on_settings_save_profile(),

            SettingsMsg::HolidayTaskToggle(task_id) => {
                self.on_settings_holiday_task_toggle(task_id)
            }

            SettingsMsg::HolidayTaskQueryChanged(v) => {
                self.on_settings_holiday_task_query_changed(v)
            }

            SettingsMsg::HolidayViewYearPrev => self.on_settings_holiday_view_year_prev(),

            SettingsMsg::HolidayViewYearNext => self.on_settings_holiday_view_year_next(),

            SettingsMsg::TemplateAddOpen => self.on_settings_template_add_open(),

            SettingsMsg::TemplateAddCancel => self.on_settings_template_add_cancel(),

            SettingsMsg::TemplateAddLabelChanged(v) => {
                self.on_settings_template_add_label_changed(v)
            }

            SettingsMsg::TemplateAddProjectQueryChanged(v) => {
                self.on_settings_template_add_project_query_changed(v)
            }

            SettingsMsg::TemplateAddProjectSelected(idx) => {
                self.on_settings_template_add_project_selected(idx)
            }

            SettingsMsg::TemplateAddHoursChanged(v) => {
                self.on_settings_template_add_hours_changed(v)
            }

            SettingsMsg::TemplateAddNotesChanged(v) => {
                self.on_settings_template_add_notes_changed(v)
            }

            SettingsMsg::TemplateAddSave => self.on_settings_template_add_save(),

            SettingsMsg::TemplateDelete(idx) => self.on_settings_template_delete(idx),

            SettingsMsg::TemplateMoveUp(idx) => {
                self.on_settings_template_move(TemplateMove::Up, idx)
            }

            SettingsMsg::TemplateMoveDown(idx) => {
                self.on_settings_template_move(TemplateMove::Down, idx)
            }

            SettingsMsg::DataDirChanged(v) => self.on_settings_data_dir_changed(v),

            SettingsMsg::PickDataDir => self.pick_data_folder(),

            SettingsMsg::DataDirPicked(maybe_path) => self.on_settings_data_dir_picked(maybe_path),

            SettingsMsg::SaveDataDir => self.on_settings_save_data_dir(),

            SettingsMsg::AutostartToggle => self.on_settings_autostart_toggle(),

            SettingsMsg::TeamLeadModeToggle => self.on_settings_team_lead_mode_toggle(),

            SettingsMsg::DismissAdminHint => self.on_settings_dismiss_admin_hint(),

            SettingsMsg::WebAddressChanged(v) => self.on_settings_web_address_changed(v),

            SettingsMsg::SaveWebAddress => self.on_settings_save_web_address(),
        }
    }

    fn on_settings_carryover_holiday_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.carryover_holiday_input = v;
        Task::none()
    }

    fn on_settings_carryover_overtime_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.carryover_overtime_input = v;
        Task::none()
    }

    fn on_settings_template_add_cancel(&mut self) -> Task<Message> {
        self.template_form.open = false;
        Task::none()
    }

    fn on_settings_template_add_label_changed(&mut self, v: String) -> Task<Message> {
        self.template_form.label = v;
        Task::none()
    }

    fn on_settings_template_add_hours_changed(&mut self, v: String) -> Task<Message> {
        self.template_form.hours = v;
        Task::none()
    }

    fn on_settings_template_add_notes_changed(&mut self, v: String) -> Task<Message> {
        self.template_form.notes = v;
        Task::none()
    }

    fn on_settings_weekly_hours_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.weekly_hours_input = v;
        self.settings_form.saved.profile = false;
        Task::none()
    }

    fn on_settings_holidays_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.holidays_input = v;
        self.settings_form.saved.profile = false;
        Task::none()
    }

    fn on_settings_first_work_day_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.first_work_day_input = v;
        self.settings_form.saved.profile = false;
        self.setup.error = None;
        Task::none()
    }

    fn on_settings_template_add_project_query_changed(&mut self, v: String) -> Task<Message> {
        self.template_form.project_query = v;
        self.template_form.project = None;
        Task::none()
    }

    fn on_settings_data_dir_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.data_dir_input = v;
        self.settings_form.saved.data_dir = false;
        self.settings_form.data_dir_note = None;
        self.forget_typed_folder();
        Task::none()
    }

    /// Hides the admin hint for good and saves the settings.
    fn on_settings_dismiss_admin_hint(&mut self) -> Task<Message> {
        self.change_settings_or_warn(|settings| settings.admin_hint_dismissed = true);
        Task::none()
    }

    /// Leaves the setup for the day page and loads it. While the user is not known yet the
    /// load waits for that answer, which loads the shown page.
    pub(super) fn open_day_page(&mut self) -> Task<Message> {
        self.page = Page::Day;
        self.pensum.close_lists();
        if self.harvest_user_id.is_some() {
            self.dispatch_page_load(&Page::Day)
        } else {
            Task::none()
        }
    }

    /// Validates and saves the profile.
    ///
    /// What other computers wrote is read first: a field that nobody has touched shows it then.
    fn on_settings_save_profile(&mut self) -> Task<Message> {
        let arrived = self.follow_other_computers_on_page();
        self.save_typed_profile();
        arrived
    }

    fn save_typed_profile(&mut self) {
        // Without the facts the fields for them are empty, and nobody has to fill them.
        if let Err(problem) = &self.pensum.facts {
            let problem = problem.notice();
            self.settings_form.profile_error = Some(format!("Save failed: {problem}"));
            return;
        }
        let profile = match self.typed_profile() {
            Ok(p) => p,
            Err(e) => {
                self.settings_form.profile_error = Some(e.to_string());
                return;
            }
        };
        match self.save_profile(&profile) {
            Ok(()) => {
                self.settings_form.saved.profile = true;
                self.settings_form.profile_error = None;
            }
            Err(e) => self.settings_form.profile_error = Some(format!("Save failed: {e}")),
        }
    }

    fn on_settings_holiday_view_year_prev(&mut self) -> Task<Message> {
        // guard against unbounded decrement — swiss_public_holidays
        // panics for very early years (e.g. year 0 in Easter algorithm).
        if self.settings_form.holiday_view_year > 2000 {
            self.settings_form.holiday_view_year -= 1;
            self.settings_form.cached_holidays =
                swiss_public_holidays(self.settings_form.holiday_view_year);
        }
        Task::none()
    }

    fn on_settings_holiday_view_year_next(&mut self) -> Task<Message> {
        self.settings_form.holiday_view_year += 1;
        self.settings_form.cached_holidays =
            swiss_public_holidays(self.settings_form.holiday_view_year);
        Task::none()
    }

    fn on_settings_template_add_open(&mut self) -> Task<Message> {
        self.template_form.open = true;
        self.template_form.label = String::new();
        self.template_form.project_query = String::new();
        self.template_form.project = None;
        self.template_form.hours = String::new();
        self.template_form.notes = String::new();
        self.template_form.error = None;
        Task::none()
    }

    fn on_settings_template_add_project_selected(&mut self, idx: usize) -> Task<Message> {
        if let Some(opt) = self.cached_project_options.get(idx) {
            self.template_form.project_query = format!(
                "{} \u{203a} {} \u{2014} {}",
                opt.client_name, opt.project_name, opt.task_name
            );
            self.template_form.project = Some((opt.project_id, opt.task_id));
        }
        Task::none()
    }

    /// Validates and saves the template; its form closes with the save.
    fn on_settings_template_add_save(&mut self) -> Task<Message> {
        let label = self.template_form.label.trim().to_owned();
        if label.is_empty() {
            self.template_form.error = Some("Please enter a name.".into());
            return Task::none();
        }
        let Some((project_id, task_id)) = self.template_form.project else {
            self.template_form.error = Some("Please select a project and task.".into());
            return Task::none();
        };
        let tpl = easy_harvest_core::state::templates::EntryTemplate {
            label,
            project_id,
            task_id,
            hours: self.template_form.hours.trim().to_owned(),
            notes: self.template_form.notes.trim().to_owned(),
        };
        self.template_form.error = None;
        self.template_form.open = !self.change_templates(|templates| templates.entries.push(tpl));
        Task::none()
    }

    /// Deletes the template.
    fn on_settings_template_delete(&mut self, idx: usize) -> Task<Message> {
        if idx < self.templates.entries.len() {
            self.change_templates(|templates| drop(templates.entries.remove(idx)));
        }
        Task::none()
    }

    /// Moves the template up or down one place.
    fn on_settings_template_move(&mut self, direction: TemplateMove, idx: usize) -> Task<Message> {
        let shift = |templates: &mut Templates| match direction {
            TemplateMove::Up => templates.move_up(idx),
            TemplateMove::Down => templates.move_down(idx),
        };
        // Nothing is saved for one that is at the end already.
        if shift(&mut Templates::clone(&self.templates)) {
            self.change_templates(|templates| {
                shift(templates);
            });
        }
        Task::none()
    }

    /// Enables or disables autostart in the OS and saves the setting on success.
    fn on_settings_autostart_toggle(&mut self) -> Task<Message> {
        let enabled = !self.settings.autostart;
        let result = if enabled {
            easy_harvest_platform::autostart::enable()
        } else {
            easy_harvest_platform::autostart::disable()
        };
        self.note_outcome(Topic::Autostart, "Autostart", &result);
        if result.is_ok() {
            self.settings.autostart = enabled;
            self.save_settings_or_warn();
        }
        Task::none()
    }

    /// Toggles team-lead mode, saves the settings and drops the cached project-tracking entries.
    fn on_settings_team_lead_mode_toggle(&mut self) -> Task<Message> {
        let is_on = !self.settings.team_lead_mode;
        if !self.change_settings_or_warn(|settings| settings.team_lead_mode = is_on) {
            return Task::none();
        }
        self.drop_entries_of_old_team();
        Task::none()
    }
}
