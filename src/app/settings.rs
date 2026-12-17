use super::{
    BillablePageState, BootstrapConfig, EasyHarvest, Favorites, HarvestClient, Message,
    OvertimeAdjustmentStore, Page, ProjectTrackingPageState, Task, Templates, VacationPageState,
};
use crate::holidays::{PublicHoliday, swiss_public_holidays};
use crate::secret::ApiToken;
use crate::store::token;
use crate::time::Date;

/// Which way `SettingsMsg::TemplateMoveUp` / `TemplateMoveDown` shifts a template.
#[derive(Clone, Copy)]
enum TemplateMove {
    Up,
    Down,
}

/// Format an f64 for display in numeric fields: one decimal, trailing zeros stripped.
fn fmt_hours(v: f64) -> String {
    let s = format!("{v:.1}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// ── Settings sub-state ──────────────────────────────────────────────────────

/// Which "Saved" confirmations the settings page currently shows.
#[derive(Debug, Clone, Copy, Default)]
pub struct SavedNotices {
    /// The profile section was saved.
    pub profile: bool,
    /// The data folder was saved.
    pub data_dir: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SettingsFormState {
    pub token_input: ApiToken,
    pub account_input: String,
    pub connecting: bool,
    pub error: Option<String>,
    pub weekly_hours_input: String,
    pub percentage_input: String,
    pub holidays_input: String,
    pub first_work_day_input: String,
    pub saved: SavedNotices,
    pub profile_error: Option<String>,
    pub carryover_year_input: String,
    pub carryover_holiday_input: String,
    pub carryover_overtime_input: String,
    pub carryover_error: Option<String>,
    /// Set to the year being overwritten while waiting for the user to confirm.
    pub carryover_overwrite_confirm: Option<i32>,
    pub holiday_view_year: i32,
    pub cached_holidays: Vec<PublicHoliday>,
    pub holiday_task_query: String,
    pub data_dir_input: String,
    /// Text field for `Settings::harvest_web_address`.
    pub web_address_input: String,
    /// Cached deduped task list for `holiday_tasks_section`: (`task_id`, `task_name`, context).
    pub cached_task_list: Vec<(i64, String, String)>,
    /// True once the user has manually edited the weekly hours field in the wizard,
    /// preventing pensum changes from overwriting it.
    pub wizard_hours_manual: bool,
}

/// Why the profile inputs were rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("Invalid weekly hours (must be 1\u{2013}168)")]
    WeeklyHours,
    #[error("Invalid percentage (1\u{2013}100)")]
    Percentage,
    #[error("Invalid holiday days")]
    Holidays,
    #[error("Invalid first work day \u{2014} use DD.MM.YYYY")]
    FirstWorkDay,
}

/// Why the carryover inputs were rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub enum CarryoverError {
    #[error("Invalid year (2000\u{2013}2100)")]
    Year,
    #[error("Invalid vacation hours")]
    HolidayHours,
    #[error("Invalid overtime hours")]
    OvertimeHours,
}

impl SettingsFormState {
    pub fn new(year: i32) -> Self {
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
    /// - A message if the weekly hours are not a number above 0 up to 168, the percentage is not above 0 up to 100, the holiday days are not a whole number up to 365, or the first work day is not empty and not a `DD.MM.YYYY` date.
    pub fn validate_profile(&self) -> Result<ValidatedProfile, ProfileError> {
        let weekly_hours: f64 = self
            .weekly_hours_input
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|&v: &f64| v > 0.0 && v <= 168.0)
            .ok_or(ProfileError::WeeklyHours)?;
        let percentage: f64 = self
            .percentage_input
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|&v| v > 0.0 && v <= 100.0)
            .map(|v| v / 100.0)
            .ok_or(ProfileError::Percentage)?;
        let holidays: u32 = self
            .holidays_input
            .parse::<u32>()
            .ok()
            .filter(|&v| v <= 365)
            .ok_or(ProfileError::Holidays)?;
        let raw = self.first_work_day_input.trim();
        let first_work_day = if raw.is_empty() {
            None
        } else {
            Some(Date::parse_swiss(raw).ok_or(ProfileError::FirstWorkDay)?)
        };
        Ok(ValidatedProfile {
            weekly_hours,
            percentage,
            holidays,
            first_work_day,
        })
    }

    /// Check the carryover inputs and return the validated carryover.
    ///
    /// # Errors
    ///
    /// - A message if the year is not a whole number from 2000 to 2100, or the vacation or overtime hours are not finite numbers.
    pub fn validate_carryover(&self) -> Result<ValidatedCarryover, CarryoverError> {
        let year: i32 = self
            .carryover_year_input
            .trim()
            .parse()
            .ok()
            .filter(|y: &i32| (2000..=2100).contains(y))
            .ok_or(CarryoverError::Year)?;
        // M2-F3: reject non-finite values (NaN / Infinity) — they would silently
        // corrupt carryover calculations downstream.
        let holiday_hours: f64 = self
            .carryover_holiday_input
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or(CarryoverError::HolidayHours)?;
        let overtime_hours: f64 = self
            .carryover_overtime_input
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or(CarryoverError::OvertimeHours)?;
        Ok(ValidatedCarryover {
            year,
            holiday_hours,
            overtime_hours,
        })
    }
}

#[derive(Debug)]
pub struct ValidatedProfile {
    pub weekly_hours: f64,
    pub percentage: f64,
    pub holidays: u32,
    pub first_work_day: Option<Date>,
}

#[derive(Debug)]
pub struct ValidatedCarryover {
    pub year: i32,
    pub holiday_hours: f64,
    pub overtime_hours: f64,
}

#[derive(Debug, Clone, Default)]
pub struct TemplateFormState {
    pub open: bool,
    pub label: String,
    pub project_query: String,
    pub project_idx: Option<usize>,
    pub hours: String,
    pub notes: String,
    pub error: Option<String>,
}

// ── Settings messages ───────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum SettingsMsg {
    Disconnect,
    WizardNext,
    WizardBack,
    WizardUseDefault,
    TokenChanged(ApiToken),
    AccountIdChanged(String),
    Save,
    Connected(Result<String, String>),
    WeeklyHoursChanged(String),
    PercentageChanged(String),
    HolidaysChanged(String),
    FirstWorkDayChanged(String),
    SaveProfile,
    CarryoverYearChanged(String),
    CarryoverHolidayChanged(String),
    CarryoverOvertimeChanged(String),
    CarryoverSave,
    CarryoverConfirmOverwrite,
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

    /// Wizard step 2: pensum changed — auto-update weekly hours unless manually set.
    WizardPensumChanged(String),
    /// Wizard step 2: user manually edited weekly hours — stops auto-calc.
    WizardWeeklyHoursChanged(String),
    /// Wizard step 2: validate, save profile, and navigate to the Day view.
    WizardProfileContinue,

    /// Kick off background stats-fetch for every past year whose carryover[year+1] is
    /// still missing.  Triggered automatically on startup and by the Reset button.
    CarryoverSyncStart,
    /// Background carryover fetch for one year completed. Carries the
    /// `carryover_sync_gen` the chain was launched with so a response from a
    /// chain superseded by a newer `CarryoverReset` can be discarded instead
    /// of reinserting stale data.
    CarryoverSyncLoaded(
        u64,
        i32,
        Result<(crate::stats::YearBalance, crate::stats::HolidayStats), String>,
    ),
    /// Clear all auto-computed carryover entries, re-seed, and re-run `CarryoverSyncStart`.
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
    /// Save settings and surface any error via the error banner.
    fn save_settings_or_warn(&mut self) {
        if let Err(e) = crate::store::settings::save(&self.settings) {
            self.error_banner = Some(format!("Failed to save settings: {e}"));
        }
    }

    /// Replace every folder-backed store with the one read from `dir` and
    /// append a corrupt-file banner for any file that had to be reset.
    pub(super) fn reload_stores_from(&mut self, dir: &std::path::Path) {
        let mut corrupt = Vec::new();
        let (store, c) = crate::store::persistence::WorkDayStore::load(
            dir,
            self.current_date.year(),
            self.current_date.month(),
        );
        self.work_day_store = store;
        corrupt.extend(c);
        let (favorites, c) = Favorites::load(dir);
        self.favorites = favorites;
        corrupt.extend(c);
        let (templates, c) = Templates::load(dir);
        self.set_templates(templates);
        corrupt.extend(c);
        self.recompute_project_options();
        // Clear stale API-fetched data
        self.assignments.clear();
        self.entries.clear();
        self.vacation = VacationPageState::new(self.current_date.year());
        self.billable = BillablePageState::new(self.current_date.year());
        let (project_tracking, c) =
            ProjectTrackingPageState::new(dir, self.current_date.year(), self.now.date());
        self.project_tracking = project_tracking;
        corrupt.extend(c);
        self.year_balance = None;
        self.holiday_stats = None;
        let (overtime_adjustments, c) = OvertimeAdjustmentStore::load(dir);
        self.overtime_adjustments = overtime_adjustments;
        corrupt.extend(c);
        self.overtime_adj_form = None;
        let (team_settings, c) = crate::state::team::TeamSettings::load(dir);
        self.team_settings = team_settings;
        corrupt.extend(c);
        if let Some(banner) = crate::store::io::corrupt_banner(&corrupt) {
            super::append_banner(&mut self.error_banner, banner);
        }
    }

    pub(super) fn update_settings(&mut self, msg: SettingsMsg) -> Task<Message> {
        match msg {
            SettingsMsg::Disconnect => self.on_settings_disconnect(),

            SettingsMsg::WizardNext => self.on_settings_wizard_next(),

            SettingsMsg::WizardBack => self.on_settings_wizard_back(),

            SettingsMsg::WizardUseDefault => self.on_settings_wizard_use_default(),

            SettingsMsg::TokenChanged(t) => self.on_settings_token_changed(t),

            SettingsMsg::AccountIdChanged(a) => self.on_settings_account_id_changed(a),

            SettingsMsg::Save => self.on_settings_save(),

            SettingsMsg::Connected(result) => self.on_settings_connected(result),

            SettingsMsg::WizardPensumChanged(v) => self.on_settings_wizard_pensum_changed(v),

            SettingsMsg::WizardWeeklyHoursChanged(v) => {
                self.on_settings_wizard_weekly_hours_changed(v)
            }

            SettingsMsg::WizardProfileContinue => self.on_settings_wizard_profile_continue(),

            SettingsMsg::WeeklyHoursChanged(v) => self.on_settings_weekly_hours_changed(v),

            SettingsMsg::PercentageChanged(v) => self.on_settings_percentage_changed(v),

            SettingsMsg::HolidaysChanged(v) => self.on_settings_holidays_changed(v),

            SettingsMsg::FirstWorkDayChanged(v) => self.on_settings_first_work_day_changed(v),

            SettingsMsg::CarryoverYearChanged(v) => self.on_settings_carryover_year_changed(v),

            SettingsMsg::CarryoverHolidayChanged(v) => {
                self.on_settings_carryover_holiday_changed(v)
            }

            SettingsMsg::CarryoverOvertimeChanged(v) => {
                self.on_settings_carryover_overtime_changed(v)
            }

            SettingsMsg::CarryoverSave => self.on_settings_carryover_save(),

            SettingsMsg::CarryoverConfirmOverwrite => {
                // Alias: re-dispatch CarryoverSave with the confirm flag already set.
                // The confirm flag was already set by the first CarryoverSave attempt,
                // so this message is only here for potential future explicit confirm buttons.
                Task::done(Message::Settings(SettingsMsg::CarryoverSave))
            }

            SettingsMsg::CarryoverDelete(year) => self.on_settings_carryover_delete(year),

            SettingsMsg::CarryoverReset => self.on_settings_carryover_reset(),

            SettingsMsg::CarryoverSyncStart => self.on_settings_carryover_sync_start(),

            SettingsMsg::CarryoverSyncLoaded(r#gen, year, result) => {
                self.on_settings_carryover_sync_loaded(r#gen, year, result)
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

            SettingsMsg::PickDataDir => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Choose data folder")
                        .pick_folder()
                        .await
                        .map(|h| h.path().to_path_buf())
                },
                |result| Message::Settings(SettingsMsg::DataDirPicked(result)),
            ),

            SettingsMsg::DataDirPicked(maybe_path) => self.on_settings_data_dir_picked(maybe_path),

            SettingsMsg::SaveDataDir => self.on_settings_save_data_dir(),

            SettingsMsg::AutostartToggle => self.on_settings_autostart_toggle(),

            SettingsMsg::TeamLeadModeToggle => self.on_settings_team_lead_mode_toggle(),

            SettingsMsg::DismissAdminHint => self.on_settings_dismiss_admin_hint(),

            SettingsMsg::WebAddressChanged(v) => self.on_settings_web_address_changed(v),

            SettingsMsg::SaveWebAddress => self.on_settings_save_web_address(),
        }
    }

    fn on_settings_token_changed(&mut self, t: ApiToken) -> Task<Message> {
        self.settings_form.token_input = t;
        Task::none()
    }

    fn on_settings_account_id_changed(&mut self, a: String) -> Task<Message> {
        self.settings_form.account_input = a;
        Task::none()
    }

    fn on_settings_carryover_holiday_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.carryover_holiday_input = v;
        Task::none()
    }

    fn on_settings_carryover_overtime_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.carryover_overtime_input = v;
        Task::none()
    }

    fn on_settings_holiday_task_query_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.holiday_task_query = v;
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

    fn on_settings_web_address_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.web_address_input = v;
        Task::none()
    }

    fn on_settings_weekly_hours_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.weekly_hours_input = v;
        self.settings_form.saved.profile = false;
        Task::none()
    }

    fn on_settings_percentage_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.percentage_input = v;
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
        Task::none()
    }

    fn on_settings_template_add_project_query_changed(&mut self, v: String) -> Task<Message> {
        self.template_form.project_query = v;
        self.template_form.project_idx = None;
        Task::none()
    }

    fn on_settings_data_dir_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.data_dir_input = v;
        self.settings_form.saved.data_dir = false;
        Task::none()
    }

    /// Hides the admin hint for good and saves the settings.
    fn on_settings_dismiss_admin_hint(&mut self) -> Task<Message> {
        self.settings.admin_hint_dismissed = true;
        self.save_settings_or_warn();
        Task::none()
    }

    /// Clears the token and all per-account state, then returns to the setup wizard.
    fn on_settings_disconnect(&mut self) -> Task<Message> {
        // Clear token from the credential store and any legacy file.
        let clear_result = token::clear(&*self.credentials, &self.settings.data_dir);
        self.settings.account_id = String::new();
        self.reset_unsubmitted();
        self.save_settings_or_warn();
        self.client = None;
        self.harvest_user_id = None;
        self.assignments.clear();
        self.assignments.shrink_to_fit();
        self.entries.clear();
        self.entries.shrink_to_fit();
        let cur_today = self.now.date();
        let cur_year = cur_today.year();
        self.vacation = VacationPageState::new(cur_year);
        self.billable = BillablePageState::new(cur_year);
        let (project_tracking, corrupt) =
            ProjectTrackingPageState::new(&self.settings.data_dir, cur_year, cur_today);
        self.project_tracking = project_tracking;
        self.template_form = TemplateFormState::default();
        self.year_balance = None;
        self.holiday_stats = None;
        self.overtime_adj_form = None;
        self.entry_form = None;
        self.pending_delete = None;
        self.set_templates(Templates::default());
        self.cached_project_options = Vec::new();
        self.team.stats.clear();
        // A failed removal stays in the persistent token notice; the
        // transient banner carries only the corrupt-file report.
        self.error_banner =
            crate::store::io::corrupt_banner(&corrupt.into_iter().collect::<Vec<_>>());
        self.token_notice = clear_result.err().map(|e| super::report(&e));
        self.loading = false;
        self.entries_gen = 0;
        self.vacation_gen = 0;
        self.billable_gen = 0;
        self.stats_gen = 0;
        self.project_tracking_gen = 0;
        self.team.r#gen = 0;
        // Determine wizard step: skip data-folder step if bootstrap exists.
        self.wizard_step = u8::from(BootstrapConfig::config_path().exists());
        self.page = Page::Settings;
        Task::none()
    }

    /// Saves the chosen data folder as bootstrap config and advances to the credentials step.
    fn on_settings_wizard_next(&mut self) -> Task<Message> {
        // Save the chosen data folder and advance to credentials step.
        let new_dir = std::path::PathBuf::from(self.settings_form.data_dir_input.trim());
        if let Err(e) = (BootstrapConfig {
            data_dir: new_dir.clone(),
        })
        .save()
        {
            self.error_banner = Some(format!("Failed to save bootstrap config: {e}"));
        }
        if new_dir != self.settings.data_dir {
            self.settings.data_dir = new_dir;
            self.save_settings_or_warn();
        }
        self.wizard_step = 1;
        Task::none()
    }

    /// Goes back one wizard step; from the profile step it skips to the day page.
    fn on_settings_wizard_back(&mut self) -> Task<Message> {
        if self.wizard_step == 2 {
            // "Skip for now" — exit the profile step without saving.
            self.wizard_step = 1;
            self.page = Page::Day;
        } else {
            self.wizard_step = 0;
            self.settings_form.data_dir_input = self.settings.data_dir.display().to_string();
        }
        Task::none()
    }

    /// Selects the default data folder and continues.
    fn on_settings_wizard_use_default(&mut self) -> Task<Message> {
        self.settings_form.data_dir_input = crate::store::bootstrap::default_data_dir()
            .display()
            .to_string();
        Task::done(Message::Settings(SettingsMsg::WizardNext))
    }

    /// Verifies the token and account ID by fetching the current user.
    fn on_settings_save(&mut self) -> Task<Message> {
        let token = self.settings_form.token_input.trimmed();
        let account_id = self.settings_form.account_input.trim().to_string();
        if token.is_empty() || account_id.is_empty() {
            self.settings_form.error = Some("Token and Account ID are required".into());
            return Task::none();
        }
        self.settings_form.connecting = true;
        self.settings_form.error = None;
        let client = match HarvestClient::new(&token, &account_id) {
            Ok(c) => c,
            Err(e) => {
                self.settings_form.connecting = false;
                self.settings_form.error = Some(format!("Failed to create HTTP client: {e}"));
                return Task::none();
            }
        };
        Task::perform(
            async move {
                client
                    .get_current_user()
                    .await
                    .map(|u| format!("{} {}", u.first_name, u.last_name))
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Settings(SettingsMsg::Connected(result)),
        )
    }

    /// Stores the token and account ID, starts loading the user and moves on to the profile step.
    fn on_settings_connected(&mut self, result: Result<String, String>) -> Task<Message> {
        self.settings_form.connecting = false;
        match result {
            Ok(_) => {
                let token = self.settings_form.token_input.trimmed();
                let account_id = self.settings_form.account_input.trim().to_string();
                // On failure the client below still uses the token for
                // this session; the notice says so until it is fixed.
                self.token_notice =
                    token::save(&*self.credentials, &token, &self.settings.data_dir)
                        .err()
                        .map(|e| super::report(&e));
                self.settings.account_id.clone_from(&account_id);
                self.save_settings_or_warn();
                let client = match HarvestClient::new(&token, &account_id) {
                    Ok(c) => c,
                    Err(e) => {
                        self.settings_form.error =
                            Some(format!("Failed to create HTTP client: {e}"));
                        return Task::none();
                    }
                };
                self.client = Some(client);
                self.loading = true;
                // Load the user ID first; once resolved, CurrentUserLoaded
                // will dispatch load_entries_task + load_assignments_task
                // so every request is filtered to the current user.
                self.harvest_user_id = None;
                let task = self.load_current_user_task();
                // Pre-fill wizard profile form from current settings defaults.
                let eff = self.settings.total_weekly_hours * self.settings.work_percentage;
                let pct = self.settings.work_percentage * 100.0;
                self.settings_form.weekly_hours_input = fmt_hours(eff);
                self.settings_form.percentage_input = fmt_hours(pct);
                self.settings_form.first_work_day_input =
                    self.settings.first_work_day.map_or_default(Date::swiss);
                self.settings_form.holidays_input =
                    self.settings.total_holiday_days_per_year.to_string();
                self.settings_form.wizard_hours_manual = false;
                self.settings_form.profile_error = None;
                self.wizard_step = 2;
                task
            }
            Err(e) => {
                self.settings_form.error = Some(e);
                Task::none()
            }
        }
    }

    /// Recomputes the weekly hours from the pensum unless they were typed by hand.
    fn on_settings_wizard_pensum_changed(&mut self, v: String) -> Task<Message> {
        if !self.settings_form.wizard_hours_manual
            && let Ok(pct) = v.replace(',', ".").parse::<f64>()
            && pct > 0.0
        {
            let full_time = self.settings.total_weekly_hours;
            self.settings_form.weekly_hours_input = fmt_hours(full_time * pct / 100.0);
        }
        self.settings_form.percentage_input = v;
        self.settings_form.profile_error = None;
        Task::none()
    }

    fn on_settings_wizard_weekly_hours_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.wizard_hours_manual = true;
        self.settings_form.weekly_hours_input = v;
        self.settings_form.profile_error = None;
        Task::none()
    }

    /// Validates and saves the profile, leaves the wizard and resets the carryover if the first work day changed.
    fn on_settings_wizard_profile_continue(&mut self) -> Task<Message> {
        let Some(pensum) = self
            .settings_form
            .percentage_input
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|&v| v > 0.0 && v <= 100.0)
        else {
            self.settings_form.profile_error = Some("Pensum must be between 1 and 100.".into());
            return Task::none();
        };
        let Some(eff_hours) = self
            .settings_form
            .weekly_hours_input
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|&v| v > 0.0 && v <= 168.0)
        else {
            self.settings_form.profile_error =
                Some("Weekly hours must be a positive number.".into());
            return Task::none();
        };
        let raw_fwd = self.settings_form.first_work_day_input.trim().to_string();
        let first_work_day = if raw_fwd.is_empty() {
            None
        } else if let Some(d) = Date::parse_swiss(&raw_fwd) {
            Some(d)
        } else {
            self.settings_form.profile_error =
                Some("Invalid first work day — use DD.MM.YYYY.".into());
            return Task::none();
        };
        let work_percentage = pensum / 100.0;
        let total_weekly_hours = eff_hours / work_percentage;
        if total_weekly_hours > 168.0 {
            self.settings_form.profile_error = Some(format!(
                "At {pensum}% pensum, {eff_hours}h/week implies {total_weekly_hours:.1}h full-time, which exceeds the 168h maximum."
            ));
            return Task::none();
        }
        let Some(holidays) = self
            .settings_form
            .holidays_input
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&v| v <= 365)
        else {
            self.settings_form.profile_error =
                Some("Vacation days must be a whole number (0–365).".into());
            return Task::none();
        };
        let fwd_changed = self.settings.first_work_day != first_work_day;
        self.settings.total_weekly_hours = total_weekly_hours;
        self.settings.work_percentage = work_percentage;
        self.settings.first_work_day = first_work_day;
        self.settings.total_holiday_days_per_year = holidays;
        let web_address =
            crate::unsubmitted::normalize_web_address(&self.settings_form.web_address_input);
        self.settings_form.web_address_input = web_address.clone().unwrap_or_default();
        self.settings.harvest_web_address = web_address;
        // Sync form inputs so the Settings page shows the correct values.
        self.settings_form.weekly_hours_input = fmt_hours(total_weekly_hours);
        self.settings_form.percentage_input = fmt_hours(pensum);
        self.settings_form.first_work_day_input =
            self.settings.first_work_day.map_or_default(Date::swiss);
        if let Err(e) = crate::store::settings::save(&self.settings) {
            self.settings_form.profile_error = Some(format!("Save failed: {e}"));
            return Task::none();
        }
        self.recompute_expected_hours();
        self.recompute_vacation_summary();
        self.wizard_step = 1; // clear wizard flag (client is set, so step 1 never shows)
        self.page = Page::Day;
        if fwd_changed {
            self.update_settings(SettingsMsg::CarryoverReset)
        } else {
            Task::none()
        }
    }

    fn on_settings_carryover_year_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.carryover_year_input = v;
        // Reset the overwrite-confirm state when the year changes.
        self.settings_form.carryover_overwrite_confirm = None;
        self.settings_form.carryover_error = None;
        Task::none()
    }

    /// Adds a user-defined carryover for the year; an existing year needs a second press to overwrite.
    fn on_settings_carryover_save(&mut self) -> Task<Message> {
        let validated = match self.settings_form.validate_carryover() {
            Ok(v) => v,
            Err(e) => {
                self.settings_form.carryover_error = Some(e.to_string());
                return Task::none();
            }
        };
        // If an entry for this year already exists, ask for confirmation
        // instead of silently overwriting.
        if self.settings.carryover.contains_key(&validated.year)
            && self.settings_form.carryover_overwrite_confirm != Some(validated.year)
        {
            self.settings_form.carryover_overwrite_confirm = Some(validated.year);
            self.settings_form.carryover_error = Some(format!(
                "A carryover entry for {} already exists. Press Add again to overwrite.",
                validated.year
            ));
            return Task::none();
        }
        self.settings_form.carryover_overwrite_confirm = None;
        self.settings.carryover.insert(
            validated.year,
            crate::holidays::YearCarryover {
                holiday_hours: validated.holiday_hours,
                overtime_hours: validated.overtime_hours,
                legacy_holiday_days: 0.0,
                // Mark as user-defined so CarryoverReset preserves it and
                // CarryoverSyncLoaded does not overwrite it.
                is_user_defined: true,
            },
        );
        match crate::store::settings::save(&self.settings) {
            Ok(()) => {
                self.settings_form.carryover_year_input.clear();
                self.settings_form.carryover_holiday_input.clear();
                self.settings_form.carryover_overtime_input.clear();
                self.settings_form.carryover_error = None;
                self.recompute_vacation_summary();
            }
            Err(e) => {
                self.settings_form.carryover_error = Some(format!("Save failed: {e}"));
            }
        }
        Task::none()
    }

    /// Removes the year's carryover and saves the settings.
    fn on_settings_carryover_delete(&mut self, year: i32) -> Task<Message> {
        self.settings.carryover.remove(&year);
        self.save_settings_or_warn();
        self.recompute_vacation_summary();
        Task::none()
    }

    /// Drops the auto-computed carryovers and restarts the background sync.
    fn on_settings_carryover_reset(&mut self) -> Task<Message> {
        // Keep only user-defined entries; clear all auto-computed ones.
        self.settings.carryover.retain(|_, v| v.is_user_defined);
        // Re-seed the first-year zero entry so the auto-compute chain has a
        // known starting point — but only if it doesn't already exist as
        // a user-defined entry.
        if let Some(fwd) = self.settings.first_work_day {
            self.settings.carryover.entry(fwd.year()).or_default();
        }
        self.save_settings_or_warn();
        self.recompute_vacation_summary();
        // Starting a fresh chain invalidates any chain already in flight.
        self.carryover_sync_gen += 1;
        // Re-run background sync for all past years.
        self.update_settings(SettingsMsg::CarryoverSyncStart)
    }

    /// Starts loading the first year without a carryover; later years chain from each result.
    fn on_settings_carryover_sync_start(&mut self) -> Task<Message> {
        let current_year = self.now.date().year();
        let Some(fwd) = self.settings.first_work_day else {
            return Task::none();
        };
        let start = fwd.year();
        // Years must be loaded sequentially: carryover[N] depends on the
        // computed result of year N-1.  Fire only the first missing year;
        // CarryoverSyncLoaded will chain to the next one when it arrives.
        if let Some(first_missing) = crate::stats::first_missing_carryover_year(
            &self.settings.carryover,
            start,
            current_year,
        ) {
            self.load_carryover_sync_task(first_missing, self.carryover_sync_gen)
        } else {
            Task::none()
        }
    }

    /// Stores the next year's carryover unless the user defined it, then continues the chain.
    fn on_settings_carryover_sync_loaded(
        &mut self,
        r#gen: u64,
        year: i32,
        result: Result<(crate::stats::YearBalance, crate::stats::HolidayStats), String>,
    ) -> Task<Message> {
        if r#gen != self.carryover_sync_gen {
            // Superseded by a newer CarryoverReset — discard.
            return Task::none();
        }
        let next = year + 1;
        match result {
            Ok((balance, holidays)) => {
                // M1-F2/M2-F4: skip overwrite when the user has manually
                // defined a carryover for `next` — preserve their value.
                let user_defined = self
                    .settings
                    .carryover
                    .get(&next)
                    .is_some_and(|c| c.is_user_defined);
                if !user_defined {
                    let epd = self.settings.expected_hours_per_day();
                    self.settings.carryover.insert(
                        next,
                        crate::holidays::YearCarryover {
                            overtime_hours: balance.total_balance,
                            holiday_hours: holidays.days_remaining * epd,
                            ..Default::default()
                        },
                    );
                    self.save_settings_or_warn();
                    self.recompute_vacation_summary();
                }
            }
            Err(_e) => {
                // M1-F1: insert a zero-value tombstone so CarryoverSyncStart
                // does not loop on this year indefinitely.  Without the
                // tombstone the chain re-fires for the same year forever.
                // Only insert if no entry already exists (don't overwrite
                // a user-defined value with a zero tombstone).
                if let std::collections::btree_map::Entry::Vacant(e) =
                    self.settings.carryover.entry(next)
                {
                    e.insert(crate::holidays::YearCarryover::default());
                    self.save_settings_or_warn();
                }
            }
        }
        // Chain to the next missing year (if any).
        self.update_settings(SettingsMsg::CarryoverSyncStart)
    }

    /// Saves the profile; resets the personal carryover if the first work day changed and the team carryovers if the weekly hours changed.
    fn on_settings_save_profile(&mut self) -> Task<Message> {
        let profile = match self.settings_form.validate_profile() {
            Ok(p) => p,
            Err(e) => {
                self.settings_form.profile_error = Some(e.to_string());
                return Task::none();
            }
        };
        let fwd_changed = self.settings.first_work_day != profile.first_work_day;
        let weekly_hours_changed =
            self.settings.total_weekly_hours.to_bits() != profile.weekly_hours.to_bits();
        self.settings.total_weekly_hours = profile.weekly_hours;
        self.settings.work_percentage = profile.percentage;
        self.settings.total_holiday_days_per_year = profile.holidays;
        self.settings.first_work_day = profile.first_work_day;
        match crate::store::settings::save(&self.settings) {
            Ok(()) => {
                self.settings_form.saved.profile = true;
                self.settings_form.profile_error = None;
                self.recompute_expected_hours();
                self.recompute_vacation_summary();
            }
            Err(e) => {
                self.settings_form.profile_error = Some(format!("Save failed: {e}"));
            }
        }
        let personal_reset = fwd_changed.then(|| {
            // Re-seed and re-sync so any carryover entries computed before
            // first_work_day was configured (or for a different start date)
            // don't carry incorrect values forward.
            self.update_settings(SettingsMsg::CarryoverReset)
        });
        let team_reset = weekly_hours_changed.then(|| {
            // Every team member's stored carryover was computed using
            // this weekly-hours value as their baseline — see
            // `reset_all_team_carryovers`.
            self.reset_all_team_carryovers()
        });
        match (personal_reset, team_reset) {
            (Some(a), Some(b)) => Task::batch([a, b]),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => Task::none(),
        }
    }

    /// Adds or removes the holiday task and saves the settings.
    fn on_settings_holiday_task_toggle(&mut self, task_id: i64) -> Task<Message> {
        if self.settings.holiday_task_ids.contains(&task_id) {
            self.settings.holiday_task_ids.retain(|&id| id != task_id);
        } else {
            self.settings.holiday_task_ids.push(task_id);
            self.settings_form.holiday_task_query.clear();
        }
        self.save_settings_or_warn();
        Task::none()
    }

    fn on_settings_holiday_view_year_prev(&mut self) -> Task<Message> {
        // M2-F6: guard against unbounded decrement — swiss_public_holidays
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
        self.template_form.project_idx = None;
        self.template_form.hours = String::new();
        self.template_form.notes = String::new();
        self.template_form.error = None;
        Task::none()
    }

    fn on_settings_template_add_project_selected(&mut self, idx: usize) -> Task<Message> {
        let opts = self.cached_project_options.clone();
        if let Some(opt) = opts.get(idx) {
            self.template_form.project_query = format!(
                "{} \u{203a} {} \u{2014} {}",
                opt.client_name, opt.project_name, opt.task_name
            );
            self.template_form.project_idx = Some(idx);
        }
        Task::none()
    }

    /// Validates and appends the template, then saves the templates file.
    fn on_settings_template_add_save(&mut self) -> Task<Message> {
        let label = self.template_form.label.trim().to_owned();
        if label.is_empty() {
            self.template_form.error = Some("Please enter a name.".into());
            return Task::none();
        }
        let Some(idx) = self.template_form.project_idx else {
            self.template_form.error = Some("Please select a project and task.".into());
            return Task::none();
        };
        let opts = self.cached_project_options.clone();
        let Some(opt) = opts.get(idx) else {
            self.template_form.error = Some("Project not found.".into());
            return Task::none();
        };
        let tpl = crate::state::templates::EntryTemplate {
            label,
            project_id: opt.project_id,
            task_id: opt.task_id,
            hours: self.template_form.hours.trim().to_owned(),
            notes: self.template_form.notes.trim().to_owned(),
        };
        self.templates.entries.push(tpl);
        self.refresh_template_overflow();
        if let Err(e) = self.templates.save(&self.settings.data_dir) {
            self.error_banner = Some(format!("Failed to save template: {e}"));
        }
        self.template_form.open = false;
        Task::none()
    }

    /// Removes the template and saves the templates file.
    fn on_settings_template_delete(&mut self, idx: usize) -> Task<Message> {
        if idx < self.templates.entries.len() {
            self.templates.entries.remove(idx);
            self.refresh_template_overflow();
            if let Err(e) = self.templates.save(&self.settings.data_dir) {
                self.error_banner = Some(format!("Failed to save templates: {e}"));
            }
        }
        Task::none()
    }

    /// Moves the template up or down one place and saves the templates file.
    fn on_settings_template_move(&mut self, direction: TemplateMove, idx: usize) -> Task<Message> {
        let moved = match direction {
            TemplateMove::Up => self.templates.move_up(idx),
            TemplateMove::Down => self.templates.move_down(idx),
        };
        if moved {
            self.refresh_template_overflow();
            if let Err(e) = self.templates.save(&self.settings.data_dir) {
                self.error_banner = Some(format!("Failed to save templates: {e}"));
            }
        }
        Task::none()
    }

    fn on_settings_data_dir_picked(
        &mut self,
        maybe_path: Option<std::path::PathBuf>,
    ) -> Task<Message> {
        if let Some(path) = maybe_path {
            self.settings_form.data_dir_input = path.display().to_string();
        }
        Task::none()
    }

    /// Points the bootstrap config at the new folder, copies the data files, reloads the stores and refetches the entries.
    fn on_settings_save_data_dir(&mut self) -> Task<Message> {
        let new_dir = std::path::PathBuf::from(self.settings_form.data_dir_input.trim());
        if new_dir == self.settings.data_dir {
            self.settings_form.saved.data_dir = true;
            return Task::none();
        }
        // Write bootstrap pointer
        if let Err(e) = (BootstrapConfig {
            data_dir: new_dir.clone(),
        })
        .save()
        {
            self.error_banner = Some(format!("Failed to save bootstrap config: {e}"));
        }
        // The token lives in the OS credential store, which does not
        // depend on the data folder, so there is nothing to copy.
        // Copy all other data files so the folder change is non-destructive.
        let old_dir = self.settings.data_dir.clone();
        let migrate_errors = migrate_data_files(&old_dir, &new_dir);
        if !migrate_errors.is_empty() {
            let lines: Vec<String> = migrate_errors
                .iter()
                .map(|e| migration_error_text(&new_dir, e))
                .collect();
            self.error_banner = Some(format!(
                "Data folder migration: some files could not be copied — {}",
                lines.join("; ")
            ));
        }
        // Move to new data dir
        self.settings.data_dir.clone_from(&new_dir);
        self.save_settings_or_warn();
        self.reload_stores_from(&new_dir);
        self.settings_form.saved.data_dir = true;
        if self.client.is_some() {
            self.loading = true;
            self.entries_gen += 1;
            self.assignments_gen += 1;
            Task::batch([self.load_entries_task(), self.load_assignments_task()])
        } else {
            Task::none()
        }
    }

    /// Enables or disables autostart in the OS and saves the setting on success.
    fn on_settings_autostart_toggle(&mut self) -> Task<Message> {
        let enabled = !self.settings.autostart;
        let result = if enabled {
            crate::autostart::enable()
        } else {
            crate::autostart::disable()
        };
        match result {
            Ok(()) => {
                self.settings.autostart = enabled;
                self.save_settings_or_warn();
            }
            Err(e) => {
                self.error_banner = Some(format!("Autostart: {e}"));
            }
        }
        Task::none()
    }

    /// Toggles team-lead mode, saves the settings and drops the cached project-tracking entries.
    fn on_settings_team_lead_mode_toggle(&mut self) -> Task<Message> {
        self.settings.team_lead_mode = !self.settings.team_lead_mode;
        self.save_settings_or_warn();
        self.invalidate_project_tracking_entries();
        Task::none()
    }

    /// Normalises the Harvest web address and saves the settings.
    fn on_settings_save_web_address(&mut self) -> Task<Message> {
        let addr = crate::unsubmitted::normalize_web_address(&self.settings_form.web_address_input);
        self.settings_form.web_address_input = addr.clone().unwrap_or_default();
        self.settings.harvest_web_address = addr;
        self.save_settings_or_warn();
        Task::none()
    }
}

// ── Data-folder migration helper ──────────────────────────────────────────────

/// Copy all known data files from `old_dir` to `new_dir` so that a folder
/// change is non-destructive.  Files that do not exist in the old location are
/// skipped silently.  Existing files in `new_dir` are overwritten so the old
/// data always wins.
///
/// Returns a list of human-readable error strings for any file that could not
/// be copied so the caller can surface them to the user.
fn migrate_data_files(
    old_dir: &std::path::Path,
    new_dir: &std::path::Path,
) -> Vec<crate::store::StoreError> {
    use crate::store::StoreError;
    let mut errors: Vec<StoreError> = Vec::new();

    // Ensure the destination exists before attempting any copies.
    if let Err(e) = crate::store::io::create_dir(new_dir) {
        errors.push(e);
        return errors;
    }

    let files = [
        "favorites.json",
        "templates.json",
        "overtime_adjustments.json",
        "project_budgets.json",
        "team_settings.json",
    ];
    for name in &files {
        let src = old_dir.join(name);
        let dst = new_dir.join(name);
        if src.exists()
            && let Err(source) = std::fs::copy(&src, &dst)
        {
            errors.push(StoreError::Copy {
                from: src,
                to: dst,
                source,
            });
        }
    }

    // Copy the work_days/ directory recursively.
    let src_wd = old_dir.join("work_days");
    if src_wd.is_dir() {
        let dst_wd = new_dir.join("work_days");
        if let Err(e) = crate::store::io::create_dir(&dst_wd) {
            errors.push(e);
        } else if let Ok(entries) = std::fs::read_dir(&src_wd) {
            for entry in entries.flatten() {
                let src_file = entry.path();
                if src_file.is_file()
                    && let Some(name) = src_file.file_name()
                {
                    let dst_file = dst_wd.join(name);
                    if let Err(source) = std::fs::copy(&src_file, &dst_file) {
                        errors.push(StoreError::Copy {
                            from: src_file,
                            to: dst_file,
                            source,
                        });
                    }
                }
            }
        }
    }

    // Copy the cache/ directory — best-effort, not reported as error since it
    // is just a download cache that will be refreshed on next API call.
    let src_cache = old_dir.join("cache");
    if src_cache.is_dir() {
        let dst_cache = new_dir.join("cache");
        if std::fs::create_dir_all(&dst_cache).is_ok()
            && let Ok(entries) = std::fs::read_dir(&src_cache)
        {
            for entry in entries.flatten() {
                let src_file = entry.path();
                if src_file.is_file()
                    && let Some(name) = src_file.file_name()
                {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "the cache is downloaded again on the next API call"
                    )]
                    let _ = std::fs::copy(&src_file, dst_cache.join(name));
                }
            }
        }
    }

    errors
}

/// Render one migration error as a banner line: the cause's text with the
/// prefix naming the file (its path below `new_dir`, joined with `/`) or the
/// failed directory step.
fn migration_error_text(new_dir: &std::path::Path, e: &crate::store::StoreError) -> String {
    use crate::store::StoreError;
    let text = super::report(e);
    match e {
        StoreError::Write { path, .. } if path == new_dir => {
            format!("create destination directory: {text}")
        }
        StoreError::Write { path, .. } if *path == new_dir.join("work_days") => {
            format!("work_days/ (mkdir): {text}")
        }
        StoreError::Copy { to, .. } => {
            let rel = to.strip_prefix(new_dir).unwrap_or(to);
            let name: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            format!("{}: {text}", name.join("/"))
        }
        // Unreachable by construction: `migrate_data_files` only produces the
        // `Write` and `Copy` cases above.
        _ => text,
    }
}

#[cfg(test)]
mod migration_tests {
    use super::{migrate_data_files, migration_error_text};

    fn texts(old: &std::path::Path, new: &std::path::Path) -> Vec<String> {
        migrate_data_files(old, new)
            .iter()
            .map(|e| migration_error_text(new, e))
            .collect()
    }

    #[test]
    fn copy_failures_are_prefixed_with_the_path_below_the_new_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        std::fs::create_dir_all(old.join("work_days")).unwrap();
        std::fs::write(old.join("favorites.json"), "{}").unwrap();
        std::fs::write(old.join("work_days").join("2026-01.json"), "{}").unwrap();
        // A directory where the file belongs makes each copy fail.
        std::fs::create_dir_all(new.join("favorites.json")).unwrap();
        std::fs::create_dir_all(new.join("work_days").join("2026-01.json")).unwrap();

        let want_fav = std::fs::copy(old.join("favorites.json"), new.join("favorites.json"))
            .unwrap_err()
            .to_string();
        let want_wd = std::fs::copy(
            old.join("work_days").join("2026-01.json"),
            new.join("work_days").join("2026-01.json"),
        )
        .unwrap_err()
        .to_string();
        assert_eq!(
            texts(&old, &new),
            vec![
                format!("favorites.json: {want_fav}"),
                format!("work_days/2026-01.json: {want_wd}"),
            ]
        );
    }

    #[test]
    fn directory_failures_have_their_own_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        std::fs::create_dir_all(old.join("work_days")).unwrap();

        // The new folder is a file: it cannot be created.
        let blocked = tmp.path().join("blocked");
        std::fs::write(&blocked, "x").unwrap();
        let want = std::fs::create_dir_all(&blocked).unwrap_err().to_string();
        assert_eq!(
            texts(&old, &blocked),
            vec![format!("create destination directory: {want}")]
        );

        // `work_days` in the new folder is a file: the subfolder cannot be created.
        let new = tmp.path().join("new");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("work_days"), "x").unwrap();
        let want = std::fs::create_dir_all(new.join("work_days"))
            .unwrap_err()
            .to_string();
        assert_eq!(
            texts(&old, &new),
            vec![format!("work_days/ (mkdir): {want}")]
        );
    }
}
