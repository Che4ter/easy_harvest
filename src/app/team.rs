use super::account::AccountRequest;
use super::pensum::PensumFormError;
use super::profile::{parse_first_work_day, parse_percentage, percentage_text};
use super::{
    EasyHarvest, HolidayStats, Message, OvertimeAdjustmentForm, OvertimeAdjustmentStore, Page,
    Person, Task, YearBalance,
};
use easy_harvest_core::models::User;
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::state::{cache::UserDirectoryCache, team::TeamMember};
use easy_harvest_core::time::Date;
use easy_harvest_store as store;
use std::collections::{BTreeMap, HashMap};

mod removed;

// ── Sub-state ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct TeamMemberForm {
    pub name_input: String,
    pub id_input: String,
    /// The pensum the member's history starts with.
    pub percentage_input: String,
    pub error: Option<String>,
}

impl Default for TeamMemberForm {
    fn default() -> Self {
        Self {
            name_input: String::new(),
            id_input: String::new(),
            percentage_input: percentage_text(Percentage::FULL),
            error: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TeamMemberStats {
    /// The number of the newest request; an earlier one may answer later.
    request: u64,
    pub year_balance: Option<YearBalance>,
    pub holiday_stats: Option<HolidayStats>,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct TeamPageState {
    pub add_form: TeamMemberForm,
    pub stats: HashMap<i64, TeamMemberStats>,
    pub adjustment_forms: HashMap<i64, OvertimeAdjustmentForm>,
    pub first_work_day_inputs: HashMap<i64, String>,
    /// The number of the last request for a member's card. Only goes up.
    pub last_card_request: u64,

    /// Company user directory for the "add member" roster picker.
    /// Populated from `UserDirectoryCache` (or a live fetch) on first use of
    /// the Team page — empty and unused for non-admin accounts.
    pub directory: Vec<User>,
    pub directory_loading: bool,
    pub directory_error: Option<String>,
    /// Search text typed into the roster picker; also doubles as the
    /// "picker is open" signal (non-empty ⇒ suggestions are shown).
    pub directory_query: String,
}

impl TeamPageState {
    pub fn new() -> Self {
        Self::default()
    }
}

// ── Messages ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum TeamMsg {
    /// Re-fetch current-year stats for every roster member.
    Refresh,
    /// With the number of the request.
    MemberStatsLoaded(u64, i64, Result<(YearBalance, HolidayStats), String>),

    NameChanged(String),
    HarvestIdChanged(String),
    PercentageChanged(String),
    AddMember,
    RemoveMember(i64),
    /// Start read-only impersonation of a roster member. Navigates to the
    /// Day page and bumps `entries_gen`/`stats_gen`/`vacation_gen` so any
    /// in-flight fetch for the team lead's own identity is discarded when
    /// it resolves. Deliberately does not bump `assignments_gen`,
    /// `billable_gen`, or `project_tracking_gen` — see Global Constraints.
    ImpersonationStart(i64),
    /// Exit impersonation and return to the team lead's own data. Does not
    /// force navigation — the lead stays on whatever page they were
    /// viewing. Bumps the same three generation counters as `ImpersonationStart`.
    ImpersonationExit,
    FirstWorkDayInputChanged(i64, String),
    FirstWorkDaySave(i64),
    /// Auto-detect result for a newly added member's `first_work_day`,
    /// dispatched automatically right after `AddMember` — no manual button.
    FirstWorkDayDetected(i64, Result<Option<Date>, String>),

    /// Load the company user directory if it isn't already loaded this
    /// session, preferring a fresh disk cache over a live fetch. No-op for
    /// non-admin accounts. Dispatched whenever the Team page loads.
    DirectoryEnsureLoaded,
    /// Force a live re-fetch, bypassing the cache ("↺ Refresh directory").
    DirectoryRefresh,
    DirectoryLoaded(Result<Vec<User>, String>),
    DirectoryQueryChanged(String),
    /// User picked a directory entry — fills the add-member name/ID fields.
    DirectoryPick(i64),

    CarryoverDelete(i64, i32),
    CarryoverReset(i64),

    AdjShowForm(i64),
    AdjHideForm(i64),
    AdjDateChanged(i64, String),
    AdjHoursChanged(i64, String),
    AdjReasonChanged(i64, String),
    AdjSubmit(i64),
    AdjDelete(i64, u64),
}

impl EasyHarvest {
    /// Returns `true` on success, so mutating handlers that need to roll
    /// back an in-memory change on failure (rather than leave displayed data
    /// diverged from disk) can check it.
    pub(super) fn save_team_or_warn(&mut self) -> bool {
        match self.save_team() {
            Ok(()) => {
                self.reread_history_if_changed_outside();
                true
            }
            Err(e) => {
                self.error_banner = Some(format!("Failed to save team settings: {e}"));
                false
            }
        }
    }

    pub(super) fn update_team(&mut self, msg: TeamMsg) -> Task<Message> {
        match msg {
            TeamMsg::Refresh => self.on_team_refresh(),

            TeamMsg::MemberStatsLoaded(request, user_id, result) => {
                self.on_team_member_stats_loaded(request, user_id, result)
            }

            TeamMsg::NameChanged(v) => {
                self.team.add_form.name_input = v;
                self.team.add_form.error = None;
                Task::none()
            }

            TeamMsg::HarvestIdChanged(v) => {
                self.team.add_form.id_input = v;
                self.team.add_form.error = None;
                Task::none()
            }

            TeamMsg::PercentageChanged(v) => {
                self.team.add_form.percentage_input = v;
                self.team.add_form.error = None;
                Task::none()
            }

            TeamMsg::AddMember => self.on_team_add_member(),

            TeamMsg::RemoveMember(id) => self.on_team_remove_member(id),

            TeamMsg::ImpersonationStart(id) => self.on_team_impersonation_start(id),

            TeamMsg::ImpersonationExit => self.on_team_impersonation_exit(),

            TeamMsg::FirstWorkDayInputChanged(id, v) => {
                self.team.first_work_day_inputs.insert(id, v);
                Task::none()
            }

            TeamMsg::FirstWorkDaySave(id) => self.on_team_first_work_day_save(id),

            TeamMsg::FirstWorkDayDetected(id, result) => {
                self.on_team_first_work_day_detected(id, result)
            }

            TeamMsg::CarryoverDelete(id, year) => {
                let who = Person::Member(id);
                if !self.is_still_in_team_or_warn(who) {
                    return Task::none();
                }
                self.on_carryover_delete(who, year)
            }

            TeamMsg::CarryoverReset(id) => {
                let who = Person::Member(id);
                if !self.is_still_in_team_or_warn(who) {
                    return Task::none();
                }
                self.on_carryover_reset(who)
            }

            TeamMsg::AdjShowForm(id) => self.on_team_adj_show_form(id),

            TeamMsg::AdjHideForm(id) => {
                self.team.adjustment_forms.remove(&id);
                Task::none()
            }

            TeamMsg::AdjDateChanged(id, v) => self.on_team_adj_date_changed(id, v),

            TeamMsg::AdjHoursChanged(id, v) => self.on_team_adj_hours_changed(id, v),

            TeamMsg::AdjReasonChanged(id, v) => self.on_team_adj_reason_changed(id, v),

            TeamMsg::AdjSubmit(id) => self.on_team_adj_submit(id),

            TeamMsg::AdjDelete(id, adj_id) => self.on_team_adj_delete(id, adj_id),

            TeamMsg::DirectoryEnsureLoaded => self.on_team_directory_ensure_loaded(),

            TeamMsg::DirectoryRefresh => self.on_team_directory_refresh(),

            TeamMsg::DirectoryLoaded(result) => self.on_team_directory_loaded(result),

            TeamMsg::DirectoryQueryChanged(v) => {
                self.team.directory_query = v;
                Task::none()
            }

            TeamMsg::DirectoryPick(id) => self.on_team_directory_pick(id),
        }
    }

    /// Reloads the statistics of every team member.
    fn on_team_refresh(&mut self) -> Task<Message> {
        if self.client.is_none() {
            return Task::none();
        }
        let members = self.team_settings.members.iter();
        let ids: Vec<_> = members.map(|m| m.harvest_user_id).collect();
        let cards = ids.into_iter().map(|id| self.load_member_card(id));
        Task::batch(cards.collect::<Vec<_>>())
    }

    /// Loads the card of member `id`; an earlier request for it does not count any more.
    pub(super) fn load_member_card(&mut self, id: i64) -> Task<Message> {
        self.team.last_card_request += 1;
        let request = self.team.last_card_request;
        let card = self.team.stats.entry(id).or_default();
        card.loading = true;
        card.request = request;
        self.load_team_member_stats_task(id, request)
    }

    fn on_team_member_stats_loaded(
        &mut self,
        request: u64,
        user_id: i64,
        result: Result<(YearBalance, HolidayStats), String>,
    ) -> Task<Message> {
        let card = self.team.stats.get_mut(&user_id);
        let Some(entry) = card.filter(|card| card.request == request) else {
            return Task::none();
        };
        entry.loading = false;
        match result {
            Ok((balance, holidays)) => {
                entry.year_balance = Some(balance);
                entry.holiday_stats = Some(holidays);
                entry.error = None;
            }
            Err(e) => entry.error = Some(e),
        }
        Task::none()
    }

    /// Validates and saves a new roster member, then refreshes the team and detects their first work day.
    fn on_team_add_member(&mut self) -> Task<Message> {
        let name = self.team.add_form.name_input.trim().to_string();
        if name.is_empty() {
            self.team.add_form.error = Some("Enter a name.".into());
            return Task::none();
        }
        let id_str = self.team.add_form.id_input.trim().to_string();
        let harvest_user_id: i64 = match id_str.parse() {
            Ok(v) if v > 0 => v,
            _ => {
                self.team.add_form.error =
                    Some("Enter a valid Harvest user ID (positive number).".into());
                return Task::none();
            }
        };
        if self.team_settings.member(harvest_user_id).is_some() {
            self.team.add_form.error =
                Some("A team member with this Harvest user ID already exists.".into());
            return Task::none();
        }
        let Some(start) = parse_percentage(&self.team.add_form.percentage_input) else {
            self.team.add_form.error = Some(PensumFormError::Percentage.to_string());
            return Task::none();
        };
        if !self.add_member_pensum(harvest_user_id, start) {
            return Task::none();
        }
        self.team_settings.members.push(TeamMember {
            harvest_user_id,
            display_name: name,
            work_percentage: start.share(),
            total_holiday_days_per_year: self.settings.total_holiday_days_per_year,
            holiday_task_ids: self.settings.holiday_task_ids.clone(),
            first_work_day: None,
            carryover: BTreeMap::new(),
            overtime_adjustments: OvertimeAdjustmentStore::default(),
        });
        if let Err(e) = self.save_team() {
            self.team_settings
                .members
                .retain(|m| m.harvest_user_id != harvest_user_id);
            self.error_banner = Some(format!("Failed to save team roster: {e}"));
            self.remove_member_pensum(harvest_user_id);
            return Task::none();
        }
        self.team.add_form = TeamMemberForm::default();
        self.invalidate_project_tracking_entries();
        Task::batch(vec![
            Task::done(Message::Team(TeamMsg::Refresh)),
            self.detect_member_first_work_day_task(harvest_user_id),
        ])
    }

    /// Removes the member and their cached state, leaving impersonation if it was theirs.
    fn on_team_remove_member(&mut self, id: i64) -> Task<Message> {
        self.team_settings
            .members
            .retain(|m| m.harvest_user_id != id);
        self.forget_member(id);
        // Delegate to the real exit path: clearing the flag alone would
        // leave the removed member's cached entries, vacation and stats
        // on screen with no read-only banner and every mutation control
        // re-enabled. `ImpersonationExit` is keyed purely off
        // `self.impersonating` and never reads the roster, so running it
        // here — after the member is gone, before the save — is safe. It
        // must run *before* `save_team_or_warn`, because it clears
        // `error_banner` and would otherwise swallow a save failure.
        let exit =
            (self.impersonating == Some(id)).then(|| self.update_team(TeamMsg::ImpersonationExit));
        // The history last: a member who comes back because this failed keeps all changes.
        if self.save_team_or_warn() {
            self.remove_member_pensum(id);
        }
        exit.unwrap_or_else(Task::none)
    }

    /// Switches to the member's data on the day page and reloads entries, statistics and vacation.
    fn on_team_impersonation_start(&mut self, id: i64) -> Task<Message> {
        self.impersonating = Some(id);
        self.recompute_expected_hours();
        self.page = Page::Day;
        self.date_picker.open = false;
        self.pensum.edit = None;
        self.entry_form = None;
        self.pending_delete = None;
        self.overtime_adj_form = None;
        self.vacation.form = None;
        self.error_banner = None;
        self.entries.clear();
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.vacation.entries.clear();
        self.vacation.entries.shrink_to_fit();
        self.vacation.summary = None;
        self.entries_gen += 1;
        self.stats_gen += 1;
        self.vacation_gen += 1;
        self.loading = true;
        Task::batch([
            self.load_entries_task(),
            self.load_stats_task(),
            self.load_vacation_task(),
        ])
    }

    /// Returns to the lead's own data and reloads entries, statistics and vacation.
    fn on_team_impersonation_exit(&mut self) -> Task<Message> {
        self.impersonating = None;
        self.recompute_expected_hours();
        self.entry_form = None;
        self.pending_delete = None;
        self.overtime_adj_form = None;
        self.vacation.form = None;
        self.error_banner = None;
        self.entries.clear();
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.vacation.entries.clear();
        self.vacation.entries.shrink_to_fit();
        self.vacation.summary = None;
        self.entries_gen += 1;
        self.stats_gen += 1;
        self.vacation_gen += 1;
        self.loading = true;
        Task::batch([
            self.load_entries_task(),
            self.load_stats_task(),
            self.load_vacation_task(),
        ])
    }

    /// Saves the member's first work day.
    fn on_team_first_work_day_save(&mut self, id: i64) -> Task<Message> {
        // Falls back to the member's stored value (formatted the same way the
        // field displays it) when nothing was typed, so clicking Save without
        // editing the field doesn't wipe an already-set first work day.
        let raw = self
            .team
            .first_work_day_inputs
            .get(&id)
            .cloned()
            .unwrap_or_else(|| {
                self.team_settings
                    .member(id)
                    .and_then(|m| m.first_work_day)
                    .map_or_default(Date::swiss)
            });
        let parsed = match parse_first_work_day(&raw) {
            Ok(date) => date,
            Err(e) => {
                self.error_banner = Some(format!("{e}."));
                return Task::none();
            }
        };
        if !self.is_still_in_team_or_warn(Person::Member(id)) {
            return Task::none();
        }
        self.set_member_first_work_day(id, parsed)
    }

    /// Stores the detected first work day; no entries yet is not an error.
    fn on_team_first_work_day_detected(
        &mut self,
        id: i64,
        result: Result<Option<Date>, String>,
    ) -> Task<Message> {
        match result {
            Ok(Some(date)) if self.is_still_in_team(Person::Member(id)) => {
                self.set_member_first_work_day(id, Some(date))
            }
            // No entries yet — expected for a brand-new hire, not an error.
            Ok(_) => Task::none(),
            Err(e) => {
                self.error_banner = Some(format!("Auto-detect first work day failed: {e}"));
                Task::none()
            }
        }
    }

    fn on_team_adj_show_form(&mut self, id: i64) -> Task<Message> {
        self.team
            .adjustment_forms
            .insert(id, OvertimeAdjustmentForm::default());
        Task::none()
    }

    fn on_team_adj_date_changed(&mut self, id: i64, v: String) -> Task<Message> {
        if let Some(f) = self.team.adjustment_forms.get_mut(&id) {
            f.date_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_team_adj_hours_changed(&mut self, id: i64, v: String) -> Task<Message> {
        if let Some(f) = self.team.adjustment_forms.get_mut(&id) {
            f.hours_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_team_adj_reason_changed(&mut self, id: i64, v: String) -> Task<Message> {
        if let Some(f) = self.team.adjustment_forms.get_mut(&id) {
            f.reason_input = v;
            f.error = None;
        }
        Task::none()
    }

    /// Saves an overtime adjustment on the member, undoing it if the save fails, and refreshes the team.
    fn on_team_adj_submit(&mut self, id: i64) -> Task<Message> {
        let current_year = self.now.date().year();
        let Some(form) = self.team.adjustment_forms.get(&id).cloned() else {
            return Task::none();
        };
        let validated = match form.validate(current_year) {
            Ok(v) => v,
            Err(e) => {
                if let Some(f) = self.team.adjustment_forms.get_mut(&id) {
                    f.error = Some(e.to_string());
                }
                return Task::none();
            }
        };
        if !self.is_still_in_team_or_warn(Person::Member(id)) {
            return Task::none();
        }
        let adj_year = validated.date.year();
        if !self.mark_adjusted_year(Person::Member(id), adj_year) {
            return Task::none();
        }
        if let Some(member) = self.team_settings.member_mut(id) {
            let adj_id = member.overtime_adjustments.next_id;
            member.overtime_adjustments.next_id += 1;
            member
                .overtime_adjustments
                .adjustments_for_mut(adj_year)
                .push(OvertimeAdjustment {
                    id: adj_id,
                    date: validated.date.iso(),
                    hours: validated.hours,
                    reason: validated.reason,
                });
            if !self.save_team_or_warn() {
                // Roll back so displayed data matches disk, and leave the
                // form open so the lead can retry instead of it silently
                // closing on a failed save.
                if let Some(member) = self.team_settings.member_mut(id) {
                    member
                        .overtime_adjustments
                        .adjustments_for_mut(adj_year)
                        .retain(|a| a.id != adj_id);
                }
                return Task::none();
            }
        }
        self.team.adjustment_forms.remove(&id);
        self.follow_adjusted_year(
            Person::Member(id),
            adj_year,
            Message::Team(TeamMsg::Refresh),
        )
    }

    /// Deletes the member's overtime adjustment, restoring it if the save fails, and refreshes the
    /// team. Right after midnight on 31 December the card still shows those of last year.
    fn on_team_adj_delete(&mut self, id: i64, adj_id: u64) -> Task<Message> {
        if !self.is_still_in_team_or_warn(Person::Member(id)) {
            return Task::none();
        }
        let years = self
            .team_settings
            .member(id)
            .map(|m| &m.overtime_adjustments.years);
        let found = years.into_iter().flatten().rev().find_map(|(&year, all)| {
            let adjustment = all.iter().find(|a| a.id == adj_id)?;
            Some((year, adjustment.clone()))
        });
        let Some((year, removed)) = found else {
            // Another computer deleted it.
            return Task::done(Message::Team(TeamMsg::Refresh));
        };
        if !self.mark_adjusted_year(Person::Member(id), year) {
            return Task::none();
        }
        if let Some(member) = self.team_settings.member_mut(id) {
            member
                .overtime_adjustments
                .adjustments_for_mut(year)
                .retain(|a| a.id != adj_id);
        }
        if !self.save_team_or_warn() {
            // Roll back so displayed data matches disk.
            if let Some(member) = self.team_settings.member_mut(id) {
                member
                    .overtime_adjustments
                    .adjustments_for_mut(year)
                    .push(removed);
            }
            return Task::none();
        }
        self.follow_adjusted_year(Person::Member(id), year, Message::Team(TeamMsg::Refresh))
    }

    /// Loads the user directory from the cache or from Harvest, for admins only.
    fn on_team_directory_ensure_loaded(&mut self) -> Task<Message> {
        if !self.harvest_user_is_admin {
            return Task::none();
        }
        if !self.team.directory.is_empty() {
            return Task::none();
        }
        if let Some(cache) = store::cache::load_user_directory(&self.settings.data_dir)
            && cache.is_valid(self.now_stamp)
        {
            self.team.directory = cache.users;
            return Task::none();
        }
        if self.client.is_none() {
            return Task::none();
        }
        self.team.directory_loading = true;
        self.team.directory_error = None;
        let task = self.load_team_directory_task();
        self.for_account(AccountRequest::Directory, task)
    }

    /// Reloads the user directory from Harvest, bypassing the cache.
    fn on_team_directory_refresh(&mut self) -> Task<Message> {
        if !self.harvest_user_is_admin || self.client.is_none() {
            return Task::none();
        }
        self.team.directory_loading = true;
        self.team.directory_error = None;
        let task = self.load_team_directory_task();
        self.for_account(AccountRequest::Directory, task)
    }

    /// Stores the user directory and writes it to the cache file.
    fn on_team_directory_loaded(&mut self, result: Result<Vec<User>, String>) -> Task<Message> {
        self.team.directory_loading = false;
        match result {
            Ok(users) => {
                self.team.directory_error = None;
                let cache = UserDirectoryCache::new(users.clone(), self.now_stamp);
                if let Err(e) = store::cache::save_user_directory(&cache, &self.settings.data_dir) {
                    self.error_banner = Some(format!("Failed to cache user directory: {e}"));
                }
                self.team.directory = users;
            }
            Err(e) => self.team.directory_error = Some(e),
        }
        Task::none()
    }

    /// Prefills the add-member form from the picked directory user.
    fn on_team_directory_pick(&mut self, id: i64) -> Task<Message> {
        if let Some(user) = self.team.directory.iter().find(|u| u.id == id) {
            self.team.add_form.name_input = format!("{} {}", user.first_name, user.last_name);
            self.team.add_form.id_input = user.id.to_string();
            self.team.add_form.error = None;
        }
        self.team.directory_query = String::new();
        Task::none()
    }
}
