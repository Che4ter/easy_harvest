use super::account::Wait;
use super::booked_hours::YearBookings;
use super::pensum::{NewMember, PensumFormError};
use super::profile::{parse_first_work_day, parse_percentage, parse_start_day, percentage_text};
use super::settings::ProfileError;
use super::tasks::calculate_year;
use super::{
    AccountRequest, EasyHarvest, ListEntry, Load, Message, Page, Person, Task, YearBalance,
};
use crate::app::Topic;
use crate::app::pensum::Changer;
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::state::team::{TeamMember, TeamSettings};
use easy_harvest_core::stats::HolidayStats;
use easy_harvest_core::time::Date;
use easy_harvest_store::NotTakenOver;
use std::collections::HashMap;

mod directory;
mod places;
mod removed;

pub(super) use directory::DirectoryUser;

// ── Sub-state ────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub(crate) struct TeamMemberForm {
    pub name_input: String,
    pub id_input: String,
    /// The pensum the member's facts start with.
    pub percentage_input: String,
    pub error: Option<String>,
}

/// Prints no fields: they hold what the user types about a person.
impl std::fmt::Debug for TeamMemberForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TeamMemberForm").finish_non_exhaustive()
    }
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

impl TeamMemberForm {
    /// Whether it holds something of a member who is not added.
    pub(super) fn is_typed(&self) -> bool {
        let has_text = !self.name_input.trim().is_empty() || !self.id_input.trim().is_empty();
        has_text || parse_percentage(&self.percentage_input) != Some(Percentage::FULL)
    }
}

/// What the last answers said about the current year of a member.
#[derive(Debug, Clone, Default)]
pub(crate) struct TeamMemberStats {
    pub booked: Option<YearBookings>,
    pub error: Option<String>,
}

/// The figures on the card of a member.
#[derive(Debug, Clone)]
pub(crate) struct MemberFigures {
    pub balance: YearBalance,
    pub vacation: HolidayStats,
}

#[derive(Default)]
pub(crate) struct TeamPageState {
    pub add_form: TeamMemberForm,
    pub stats: HashMap<i64, TeamMemberStats>,
    pub first_work_day_inputs: HashMap<i64, String>,
    /// The IDs of the members in the order of their cards, also of those who were removed since.
    places: Vec<i64>,
    /// `stats` are of another day.
    pub stale: bool,

    /// The company's users; `None` until they are loaded.
    pub directory: Option<Vec<DirectoryUser>>,
    pub directory_error: Option<String>,
    /// Search text typed into the roster picker; also doubles as the
    /// "picker is open" signal (non-empty ⇒ suggestions are shown).
    pub directory_query: String,
}

/// Leaves out the list of the users and what is typed.
impl std::fmt::Debug for TeamPageState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TeamPageState").finish_non_exhaustive()
    }
}

impl TeamPageState {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

// ── Messages ─────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub(crate) enum TeamMsg {
    /// Re-fetch current-year stats for every roster member.
    Refresh,
    MemberStatsLoaded(i64, Result<YearBookings, String>),

    NameChanged(String),
    HarvestIdChanged(String),
    PercentageChanged(String),
    AddMember,
    RemoveMember(i64),
    /// Start read-only impersonation of a roster member. Navigates to the
    /// Day page and loads their data in the place of the lead's own.
    ImpersonationStart(i64),
    /// Exit impersonation and return to the team lead's own data. Does not
    /// force navigation — the lead stays on whatever page they were
    /// viewing — and loads the same three pages as `ImpersonationStart`.
    ImpersonationExit,
    FirstWorkDayInputChanged(i64, String),
    FirstWorkDaySave(i64),
    /// Auto-detect result for a newly added member's `first_work_day`,
    /// dispatched automatically right after `AddMember` — no manual button.
    FirstWorkDayDetected(i64, Result<Option<Date>, String>),

    /// Loads the list of the company's users again ("↺ Refresh directory").
    DirectoryRefresh,
    DirectoryLoaded(Result<Vec<DirectoryUser>, String>),
    DirectoryQueryChanged(String),
    /// User picked a directory entry — fills the add-member name/ID fields.
    DirectoryPick(i64),

    CarryoverDelete(i64, i32),
    CarryoverReset(i64),
}

/// Prints no message: many hold what the user types about a person.
impl std::fmt::Debug for TeamMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TeamMsg").finish_non_exhaustive()
    }
}

impl EasyHarvest {
    fn change_team_settings(
        &mut self,
        whose: Changer,
        change: impl FnOnce(&mut TeamSettings),
    ) -> bool {
        let line = (Topic::TeamSettings, "Failed to save team settings");
        self.change_team(whose, line, change)
    }

    pub(super) fn update_team(&mut self, msg: TeamMsg) -> Task<Message> {
        match msg {
            TeamMsg::Refresh => {
                self.read_past_years_of_team_again();
                self.on_team_refresh()
            }

            TeamMsg::MemberStatsLoaded(user_id, result) => {
                self.on_team_member_stats_loaded(user_id, result);
                Task::none()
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
                self.on_team_first_work_day_typed(id, v);
                Task::none()
            }

            TeamMsg::FirstWorkDaySave(id) => {
                // A field that nobody has typed in shows, and saves, what other computers wrote.
                let arrived = self.follow_other_computers_on_page();
                self.on_team_first_work_day_save(id);
                arrived
            }

            TeamMsg::FirstWorkDayDetected(id, result) => {
                self.on_team_first_work_day_detected(id, &result);
                Task::none()
            }

            TeamMsg::CarryoverDelete(id, year) => {
                let who = Person::Member(id);
                if self.is_still_in_team_or_warn(who) {
                    self.on_carryover_delete(who, year);
                }
                Task::none()
            }

            TeamMsg::CarryoverReset(id) => {
                let who = Person::Member(id);
                if self.is_still_in_team_or_warn(who) {
                    self.on_carryover_reset(who);
                }
                Task::none()
            }

            TeamMsg::DirectoryRefresh => self.load_directory(),

            TeamMsg::DirectoryLoaded(result) => {
                self.on_directory_loaded(result);
                Task::none()
            }

            TeamMsg::DirectoryQueryChanged(v) => {
                self.team.directory_query = v;
                Task::none()
            }

            TeamMsg::DirectoryPick(id) => {
                self.on_directory_pick(id);
                Task::none()
            }
        }
    }

    /// Reloads the statistics of every team member.
    pub(super) fn on_team_refresh(&mut self) -> Task<Message> {
        if self.client.is_none() {
            return Task::none();
        }
        self.team.stale = false;
        let members = self.team_settings.members.iter();
        let ids: Vec<_> = members.map(|m| m.harvest_user_id).collect();
        let cards = ids.into_iter().map(|id| self.load_team_member_stats(id));
        Task::batch(cards.collect::<Vec<_>>())
    }

    /// Asks again for the cards whose last answer was a failure.
    pub(super) fn load_failed_cards(&mut self) -> Task<Message> {
        let failed = self.team.stats.iter();
        let failed = failed.filter(|(_, stats)| stats.error.is_some());
        let failed: Vec<_> = failed.map(|(&id, _)| id).collect();
        let cards = failed.into_iter().map(|id| self.load_team_member_stats(id));
        Task::batch(cards.collect::<Vec<_>>())
    }

    fn on_team_member_stats_loaded(&mut self, id: i64, result: Result<YearBookings, String>) {
        let stats = self.team.stats.entry(id).or_default();
        match result {
            Ok(booked) => {
                stats.booked = Some(booked);
                stats.error = None;
            }
            Err(e) => stats.error = Some(e),
        }
    }

    /// The figures on the card of member `id`, up to today or the day the bookings are of. Those of
    /// another year say nothing about this one.
    pub(crate) fn member_figures(&self, id: i64) -> Load<MemberFigures> {
        let today = self.now.date();
        let stats = self.team.stats.get(&id);
        let booked = stats.and_then(|stats| stats.booked.as_ref());
        let booked = booked.filter(|booked| booked.year == today.year());
        let is_loading = self.is_running(AccountRequest::Member(id));
        Load::of(booked, is_loading).and_then(|booked| {
            let facts = self.year_of(Person::Member(id), today.year());
            facts.map(|facts| {
                let (balance, vacation) = {
                    let until = booked.count_until(today);
                    calculate_year(&booked.hours, &facts, until)
                };
                MemberFigures { balance, vacation }
            })
        })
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
        // Another computer can have added them: their entry must not be replaced then.
        let read = self.take_over_team();
        if self.team_settings.member(harvest_user_id).is_some() {
            self.team.add_form.error =
                Some("A team member with this Harvest user ID already exists.".into());
            return Task::none();
        }
        let Some(start) = parse_percentage(&self.team.add_form.percentage_input) else {
            self.team.add_form.error = Some(PensumFormError::Percentage.to_string());
            return Task::none();
        };
        let line = (Topic::TeamRoster, "Failed to save team roster");
        if let Err(NotTakenOver::Unreadable(_) | NotTakenOver::Damaged(_)) = &read {
            self.note_outcome(line.0, line.1, &read);
            return Task::none();
        }
        if !self.add_member((harvest_user_id, name), start, line) {
            return Task::none();
        }
        self.team.add_form = TeamMemberForm::default();
        self.drop_entries_of_old_team();
        Task::batch(vec![
            self.on_team_refresh(),
            self.detect_member_first_work_day(harvest_user_id),
        ])
    }

    /// Saves the facts of somebody new, who starts with the pensum `start`, and then the team with
    /// them. Returns whether both worked; the next try saves what is left.
    fn add_member(
        &mut self,
        (id, name): (i64, String),
        start: Percentage,
        line: (Topic, &str),
    ) -> bool {
        let (known, is_earlier) = match self.facts_of_new_member(id, start) {
            Ok(NewMember::Fresh(known)) => (known, false),
            Ok(NewMember::Earlier(known)) => (known, true),
            Err(e) => {
                self.warn_facts_not_saved(&Err(e), Changer::User);
                return false;
            }
        };
        if !is_earlier && !self.save_new_member(id, &known) {
            return false;
        }
        let today = self.now.date();
        let member = TeamMember::new(
            (id, name.clone()),
            self.settings.holiday_task_ids.clone(),
            &known,
            (today, self.settings.total_weekly_hours),
        );
        let is_saved = self.change_team(Changer::User, line, |team| {
            if team.members.is_empty() {
                team.employment_since = Some(today);
            }
            team.members.push(member);
        });
        if !is_saved {
            return false;
        }
        self.end_adding(id);
        let pensum = known.pensum.at(today);
        if is_earlier && pensum != start {
            let percent = percentage_text(pensum);
            self.notices.tell(
                Topic::EarlierEntries(id),
                format!("The earlier entries of {name} count again, with a pensum of {percent} %. Change it on their card if that is wrong."),
            );
        }
        true
    }

    /// Removes the member, and once that is saved everything of theirs; the view of them ends.
    fn on_team_remove_member(&mut self, id: i64) -> Task<Message> {
        self.close_delete_question(Person::Member(id), ListEntry::Member);
        let Some(member) = self.team_settings.member(id) else {
            return Task::none();
        };
        let what = format!("{} was not removed", member.display_name);
        let line = (Topic::MemberRemoval(id), what.as_str());
        if !self.change_team(Changer::User, line, |team| {
            team.members.retain(|m| m.harvest_user_id != id);
        }) {
            return Task::none();
        }
        // The whole team is in the file now.
        self.notices.remove(Topic::TeamSettings);
        self.forget_member(id);
        self.remove_entries_of([id]);
        self.leave_removed_member()
    }

    /// Switches to the member's data on the day page and reloads entries, statistics and vacation.
    fn on_team_impersonation_start(&mut self, id: i64) -> Task<Message> {
        self.page = Page::Day;
        self.date_picker.open = false;
        self.pensum.close_lists();
        self.show_data_of(Some(id))
    }

    /// Returns to the lead's own data and reloads entries, statistics and vacation.
    fn on_team_impersonation_exit(&mut self) -> Task<Message> {
        self.show_data_of(None)
    }

    /// Changes whose data is shown, the member's or with `None` the lead's own: closes what was
    /// open for the other person, drops what was loaded and loads it again.
    fn show_data_of(&mut self, member: Option<i64>) -> Task<Message> {
        self.clear_banner();
        self.load_data_of(member)
    }

    /// [`Self::show_data_of`] that keeps the lines of the banner.
    fn load_data_of(&mut self, member: Option<i64>) -> Task<Message> {
        self.impersonating = member;
        self.recompute_expected_hours();
        self.entry_form = None;
        self.close_day_question();
        self.vacation.form = None;
        self.running_since = None;
        self.entries.clear();
        self.empty_overtime();
        self.empty_vacation();
        Task::batch([
            self.load_day(Wait::Shown),
            self.load_stats(),
            self.load_vacation(Wait::Shown),
        ])
    }

    /// Keeps what is typed into "Counts from" of a member until it is what the field shows anyway.
    /// Another way to write the saved day stays: the field would change while it is typed in.
    fn on_team_first_work_day_typed(&mut self, id: i64, typed: String) {
        let saved = self.facts_of(Person::Member(id));
        let shown = saved.map(|known| known.first_work_day.map_or_default(Date::swiss));
        if shown.as_ref() == Some(&typed) {
            self.team.first_work_day_inputs.remove(&id);
        } else {
            self.team.first_work_day_inputs.insert(id, typed);
        }
    }

    /// Whether the field "Counts from" of a member says another day than the saved one.
    pub(super) fn is_member_start_day_typed(&self) -> bool {
        let typed = &self.team.first_work_day_inputs;
        self.team_settings.members.iter().any(|member| {
            let text = typed.get(&member.harvest_user_id);
            let saved = self.first_work_day(Person::Member(member.harvest_user_id));
            text.is_some_and(|text| parse_first_work_day(text).ok() != Some(saved))
        })
    }

    /// Saves the member's first work day. It can be changed but not emptied: without it nothing is
    /// carried into a new year.
    fn on_team_first_work_day_save(&mut self, id: i64) {
        let saved = self.first_work_day(Person::Member(id));
        // The field shows the saved day until something is typed.
        let typed = self.team.first_work_day_inputs.get(&id).cloned();
        let typed = typed.unwrap_or_else(|| saved.map_or_default(Date::swiss));
        let parsed = parse_start_day(&typed, self.now.date());
        let parsed = parsed.and_then(|day| match day {
            None if saved.is_some() => Err(ProfileError::FirstWorkDay),
            day => Ok(day),
        });
        self.note_outcome(Topic::MemberStartDay(id), "The day was not saved", &parsed);
        let Ok(day) = parsed else {
            return;
        };
        if !self.is_still_in_team_or_warn(Person::Member(id)) {
            return;
        }
        if day.is_none_or(|day| self.set_member_first_work_day(id, day)) {
            self.team.first_work_day_inputs.remove(&id);
        }
    }

    /// Stores the detected first work day of a member who has none yet; no entries yet is not an
    /// error.
    fn on_team_first_work_day_detected(&mut self, id: i64, result: &Result<Option<Date>, String>) {
        self.note_outcome(
            Topic::FirstWorkDayDetection(id),
            "Could not look up the start day in Harvest",
            result,
        );
        // Somebody who is just hired has booked nothing yet.
        if let Ok(Some(date)) = *result
            && self.is_still_in_team(Person::Member(id))
            && self.first_work_day(Person::Member(id)).is_none()
        {
            let is_saved = self.set_member_first_work_day(id, date);
            if !is_saved {
                // "Save" beside the field tries again. What is typed there stays.
                let field = self.team.first_work_day_inputs.entry(id);
                field.or_insert_with(|| date.swiss());
            }
        }
    }

    /// [`Self::change_store`] for one member of the team.
    pub(super) fn change_member(&mut self, id: i64, change: impl FnOnce(&mut TeamMember)) -> bool {
        self.change_team_settings(Changer::User, |team| {
            if let Some(member) = team.member_mut(id) {
                change(member);
            }
        })
    }
}
