//! The pensum history in the app: loading it, taking over the fields of older versions, saving
//! it, and the messages of its list.

pub(crate) use adopt::PensumState;
pub(super) use adopt::{FoundHistory, old_percentage};
use adopt::{HistoryProblem, adopt_missing, constant};
#[cfg(test)]
pub(super) use due::Inputs;
#[cfg(test)]
pub(super) use due::stale_from;
pub(super) use due::{
    AdjustmentsFile, JustRead, OtherFiles, old_carryover, remove_before_start, stale_after,
    start_over, typed_years, typed_years_of,
};
use due::{complete_notes, follow_changed_pensum, restore_typed};
pub(crate) use extra_vacation::ExtraVacationForm;
pub(crate) use extra_vacation::ExtraVacationMsg;
pub(crate) use form::{ListEntry, PensumFormError, Row};
pub(crate) use form::{ListedPensum, PensumEffect, PensumForm};
use old_fields::{changed_outside, old_share};
pub(super) use other_computers::Arrived;
pub(super) use take_back::HistoryBefore;

use super::profile::percentage_text;
use super::stores::{save_store, save_store_for_now};
use super::{CorrectionStep, EasyHarvest, Group, Message, Page, Person, SetupStep, Task, Topic};
use adopt::Changer;
use easy_harvest_core::pensum::{Percentage, StaleBooking};
use easy_harvest_core::state::pensum_history::{PensumHistory, PersonPensum};
use easy_harvest_core::time::Date;
use easy_harvest_store::{StoreError, Tracked};

mod adopt;
mod due;
mod extra_vacation;
mod form;
mod old_fields;
mod other_computers;
mod stored_facts;
mod take_back;
#[cfg(test)]
pub(super) mod tests;

macro_rules! history_unusable {
    () => {
        "Your pensum history could not be read, so no balance is shown."
    };
}

macro_rules! history_missing {
    () => {
        "Your pensum history is not in the data folder yet, probably because the folder is still syncing. No balance is shown until it is there."
    };
}

macro_rules! with_way_out {
    ($notice:expr) => {
        concat!($notice, " See Settings \u{2192} Pensum.")
    };
}

/// What is shown where the way out stands right below.
const HISTORY_UNUSABLE_HERE: &str = history_unusable!();
const HISTORY_MISSING_HERE: &str = history_missing!();

/// What is shown in place of a balance while the history cannot be used.
const HISTORY_UNUSABLE: &str = with_way_out!(history_unusable!());
/// The same when the file is not there, although this folder had one.
const HISTORY_MISSING: &str = with_way_out!(history_missing!());

/// How the line begins that says why no new history was started.
const NOT_STARTED: &str = "No new pensum history was started, because its file cannot be written: ";

/// Differences up to this are rounding: no one enters a pensum, days or hours this finely.
const TOLERANCE: f64 = 1e-6;

/// Why a change of the history was not saved; nothing was changed then.
#[derive(Debug, thiserror::Error)]
pub(super) enum HistorySaveError {
    /// What the file holds is not known, so nothing is written over it.
    #[error("{0}")]
    Unusable(&'static str),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Messages of the pensum list, its form and the notices.
#[derive(Debug, Clone)]
pub(crate) enum PensumMsg {
    /// Open the form for a new change.
    AddOpen(Person),
    /// Open the form for a row of the list.
    EditOpen(Person, Row),
    DateChanged(String),
    PercentageChanged(String),
    Save,
    /// Close the form.
    Cancel,
    /// Ask before the entry is deleted.
    DeleteAsk(Person, ListEntry),
    /// Close that question.
    DeleteCancel,
    Delete(Person, Date),
    /// Read the history file again.
    TryAgain,
    /// Replace a history that cannot be used by one made from the old fields.
    StartNew,
    /// Keep the history although an older version changed the person's pensum.
    IgnoreOutside(Person),
    /// The vacation with the old hours after a change of the person, with the number of the
    /// request.
    BookingsRead(Person, u64, Result<Vec<StaleBooking>, String>),
    ReadBookingsAgain(Person),
    /// Give the bookings of a group in the list of the signed-in user their new hours in Harvest.
    CorrectBookings(Group),
    /// The answer to one step of that correction, with the number of the request.
    CorrectionStep(u64, CorrectionStep),
    CloseFollowUp(Person),
}

pub(super) fn is_same(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE
}

pub(super) fn entry(history: &PensumHistory, who: Person) -> Option<&PersonPensum> {
    match who {
        Person::Own => history.own.as_ref(),
        Person::Member(id) => history.members.get(&id),
    }
}

fn everyone(history: &PensumHistory) -> Vec<Person> {
    let members = history.members.keys().map(|&id| Person::Member(id));
    members.chain([Person::Own]).collect()
}

pub(super) fn entry_mut(history: &mut PensumHistory, who: Person) -> Option<&mut PersonPensum> {
    match who {
        Person::Own => history.own.as_mut(),
        Person::Member(id) => history.members.get_mut(&id),
    }
}

impl EasyHarvest {
    /// The person's entry in the history; `None` while it cannot be used or has none.
    pub(super) fn person_pensum(&self, who: Person) -> Option<&PersonPensum> {
        entry(self.pensum.history.as_ref().ok()?, who)
    }

    pub(crate) fn has_usable_history(&self) -> bool {
        self.pensum.history.is_ok()
    }

    /// What to show in place of a balance; `None` while the history can be used.
    pub(crate) fn history_notice(&self) -> Option<&'static str> {
        self.pensum.banner()
    }

    /// [`Self::history_notice`] where the way out stands right below.
    pub(crate) fn history_notice_here(&self) -> Option<&'static str> {
        let problem = self.pensum.history.as_ref().err()?;
        Some(problem.notice_here())
    }

    /// Why the history cannot be used, for the settings page.
    pub(crate) fn history_problem(&self) -> Option<String> {
        self.pensum.history.as_ref().err().map(ToString::to_string)
    }

    /// Whether a new history starts only after a question: the missing one may be on its way.
    pub(crate) fn asks_before_new_history(&self) -> bool {
        matches!(self.pensum.history, Err(HistoryProblem::Missing))
    }

    /// Which lines the banner shows. The setup says itself what is wrong with the history.
    pub(super) fn shows_in_banner(&self) -> impl Fn(Topic) -> bool + use<> {
        let is_in_step = self.page == Page::Settings && self.setup.step == Some(SetupStep::Work);
        move |topic| !(is_in_step && topic == Topic::History)
    }

    /// The problems the banner shows.
    pub(super) fn banner_text(&self) -> Option<String> {
        self.notices.text_where(self.shows_in_banner())
    }

    /// Whether carryovers can be changed: that needs the history and real settings.
    pub(super) fn can_change_carryover(&self) -> bool {
        self.has_usable_history() && self.pensum.settings_known
    }

    /// The percentage in force today, as the forms show it.
    pub(crate) fn pensum_today(&self, who: Person) -> Percentage {
        self.work_hours(who).pensum.at(self.now.date())
    }

    /// The one way the history changes: adds who is missing, applies `change` and saves. Results
    /// after a year with another pensum are stale then; the caller starts the calculation. The old
    /// percentages follow at once in memory, except where something else changed them; the caller
    /// goes on with [`Self::update_old_fields`]. The entry of somebody who is not in the team stays
    /// as it is: the team file with them may still be on its way.
    ///
    /// # Errors
    ///
    /// The history stays as it was, in memory too:
    ///
    /// - [`HistorySaveError::Unusable`] while the history cannot be used.
    /// - [`HistorySaveError::Store`] when the save failed.
    pub(super) fn change_history(
        &mut self,
        change: impl FnOnce(&mut PensumHistory),
    ) -> Result<(), HistorySaveError> {
        self.change_history_with_files(|history, _| change(history))
            .map(|_| ())
    }

    /// The next change of the history is one the user makes; any other is the app's own.
    pub(super) fn by_user(&mut self) -> &mut Self {
        self.pensum.next_change = Changer::User;
        self
    }

    /// [`Self::change_history`] with a `change` that needs the other files as they are in memory.
    /// Returns what [`Self::take_back`] needs when a second file cannot be saved.
    ///
    /// # Errors
    ///
    /// As [`Self::change_history`].
    pub(super) fn change_history_with_files(
        &mut self,
        change: impl FnOnce(&mut PensumHistory, OtherFiles<'_>),
    ) -> Result<HistoryBefore, HistorySaveError> {
        let changer = std::mem::take(&mut self.pensum.next_change);
        self.pensum.last_change = changer;
        let (mut next, followers) = self.changed_history(change)?;
        let mut before = HistoryBefore::default();
        let history = self.pensum.history.as_ref();
        if history.is_ok_and(|history| *next != **history) {
            let dir = &self.settings.data_dir;
            before = save_store_for_now(&mut next, dir, &mut self.notices)?.into();
            // What the user could not save is over only with a change of theirs.
            self.notices.remove(Topic::HistorySave { by_user: false });
            if changer == Changer::User {
                self.notices.remove(Topic::HistorySave { by_user: true });
            }
            self.pensum.history = Ok(next);
            self.pensum.in_file = true;
        }
        for who in followers {
            self.copy_percentage(who);
        }
        Ok(before)
    }

    /// The history as [`Self::change_history`] saves it, and whose old percentage follows it.
    fn changed_history(
        &mut self,
        change: impl FnOnce(&mut PensumHistory, OtherFiles<'_>),
    ) -> Result<(Tracked<PensumHistory>, Vec<Person>), HistorySaveError> {
        let history = match &self.pensum.history {
            Ok(history) => history,
            Err(problem) => return Err(HistorySaveError::Unusable(problem.notice())),
        };
        let is_known = self.pensum.settings_known;
        let today = self.now.date();
        let mut next = history.clone();
        if is_known {
            let own_before = self.pensum.own_before.as_ref();
            adopt_missing(&mut next, own_before, &self.settings, &self.team_settings);
        }
        let adopted = next.clone();
        change(&mut next, self.other_files());
        let mut followers = Vec::new();
        for who in everyone(&next) {
            if is_known {
                restore_typed(&mut next, who, self.other_files());
            }
            if let (Some(before), Some(person), Some((current, old))) = (
                entry(&adopted, who),
                entry_mut(&mut next, who),
                old_carryover(who, &self.settings, &self.team_settings),
            ) {
                follow_changed_pensum(person, &before.pensum, current.first_work_day, old);
            }
            let share = old_share(who, &mut self.settings, &mut self.team_settings);
            let (Some(share), Some(person)) = (share, entry_mut(&mut next, who)) else {
                continue;
            };
            if who == Person::Own && !is_known {
                // The field holds a default, which says nothing about the file.
                followers.push(who);
            } else if changed_outside(person, *share, today).is_none() {
                person.mirrored = person.pensum.at(today);
                followers.push(who);
            }
        }
        Ok((next, followers))
    }

    /// Calls `read` on the app as it would be with other settings and another history, and puts
    /// both back; `None` while the history cannot be used. `read` changes them only in memory, the
    /// history with [`Self::change_history_in_memory`].
    pub(super) fn try_out<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let history = self.pensum.history.as_ref().ok()?.clone();
        let settings = self.settings.clone();
        let was_known = self.pensum.set_settings_known(true);
        let was_read = self.pensum.read;
        let result = read(self);
        self.pensum.read = was_read;
        self.pensum.set_settings_known(was_known);
        self.settings = settings;
        self.pensum.history = Ok(history);
        result
    }

    /// [`Self::change_history`] without a save, for [`Self::try_out`].
    pub(super) fn change_history_in_memory(
        &mut self,
        change: impl FnOnce(&mut PensumHistory, OtherFiles<'_>),
    ) {
        if let Ok((next, _)) = self.changed_history(change) {
            self.pensum.history = Ok(next);
        }
    }

    /// [`Self::change_history`]; an error is added to the error banner. Returns whether the
    /// change was saved.
    pub(super) fn change_history_or_warn(
        &mut self,
        change: impl FnOnce(&mut PensumHistory),
    ) -> bool {
        let saved = self.change_history(change);
        self.warn_history_not_saved(saved).is_some()
    }

    pub(super) fn other_files(&self) -> OtherFiles<'_> {
        OtherFiles {
            settings: &self.settings,
            team: &self.team_settings,
            adjustments: &self.overtime_adjustments,
            read: self.pensum.read,
        }
    }

    /// Adds an error to the error banner; returns what was saved.
    pub(super) fn warn_history_not_saved<T>(
        &mut self,
        saved: Result<T, HistorySaveError>,
    ) -> Option<T> {
        match saved {
            Ok(saved) => return Some(saved),
            Err(e @ HistorySaveError::Unusable(_)) => {
                self.notices.add(Topic::History, e.to_string());
            }
            Err(e) => {
                let text = format!("Failed to save the pensum history: {e}");
                let by_user = self.pensum.last_change == Changer::User;
                self.notices.tell(Topic::HistorySave { by_user }, text);
            }
        }
        None
    }

    /// Adds who is missing in the history, applies `change` and makes the old fields follow: for
    /// each load and each new day. Writes no file when nothing changed.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every save of a changed store.
    fn bring_pensum_up_to_date(&mut self, change: impl FnOnce(&mut PensumHistory, OtherFiles<'_>)) {
        if !self.has_usable_history() {
            return;
        }
        let saved = self.change_history_with_files(change);
        if self.warn_history_not_saved(saved).is_some() {
            self.copy_pensum_to_old_fields();
        }
    }

    fn load_pensum_state(&mut self) {
        self.end_correction();
        self.pensum = PensumState::load(&self.settings, self.pensum.settings_known);
    }

    /// Reads the history from the data folder of the settings.
    pub(super) fn reload_history(&mut self) {
        self.load_pensum_state();
        self.start_with_loaded_history();
    }

    /// Reads the history from the data folder without comparing its carryovers with the settings:
    /// those were read earlier and may be older.
    pub(super) fn load_history_uncompared(&mut self) {
        self.load_pensum_state();
        self.use_loaded_history(|_, _| {});
    }

    /// Reads the history from a folder that had no settings and got the current ones. Its own
    /// history is used; without one the user's entry goes along with the settings.
    pub(super) fn reload_history_for_kept_settings(&mut self) {
        let own = self.person_pensum(Person::Own).cloned();
        let since = self.settings.pensum_history_since;
        // It tells of the old folder. A history that was missed there is still missed.
        if self.has_usable_history() {
            self.settings.pensum_history_since = None;
        }
        self.load_pensum_state();
        self.pensum.own_before = own;
        self.follow_found_history();
        self.start_with_loaded_history();
        // An entry that could not be written is missed at the next start, not made up.
        if !self.pensum.in_file {
            self.settings.pensum_history_since = since;
        }
    }

    /// Puts today's pensum of the history into the old field of settings that were not in its folder:
    /// a difference is no change by anybody.
    pub(super) fn follow_found_history(&mut self) {
        if let Some(found) = self.person_pensum(Person::Own) {
            self.settings.work_percentage = found.pensum.at(self.now.date()).share();
        }
    }

    /// Uses the history loaded together with the settings and the team.
    ///
    /// Only for settings and a team that were just read: with older ones in memory the results of
    /// another computer would look outdated.
    pub(super) fn start_with_loaded_history(&mut self) {
        self.pensum.read = JustRead {
            settings: true,
            team: true,
            // Read once more, because that says how the file was found.
            adjustments: self.take_over_own_adjustments(),
        };
        let is_known = self.pensum.settings_known;
        self.use_loaded_history(|history, files| {
            for who in everyone(history).into_iter().filter(|_| is_known) {
                remove_before_start(history, who, files);
                complete_notes(history, who, files);
            }
        });
    }

    /// Uses the history just loaded with `change`, or says that it cannot be used.
    fn use_loaded_history(&mut self, change: impl FnOnce(&mut PensumHistory, OtherFiles<'_>)) {
        if let Some(banner) = self.pensum.banner() {
            self.notices.add(Topic::History, banner);
        }
        self.bring_pensum_up_to_date(change);
        self.fill_profile_form();
    }

    pub(super) fn update_pensum(&mut self, msg: PensumMsg) -> Task<Message> {
        match msg {
            PensumMsg::TryAgain | PensumMsg::StartNew if self.is_setup_open() => {
                let is_new = matches!(msg, PensumMsg::StartNew);
                return self.look_at_history_again(is_new);
            }
            PensumMsg::AddOpen(who) => self.open_new_pensum(who),
            PensumMsg::EditOpen(who, row) => self.open_pensum_row(who, row),
            PensumMsg::DateChanged(v) => self.type_in_pensum_form(|form| form.date_input = v),
            PensumMsg::PercentageChanged(v) => {
                self.type_in_pensum_form(|form| form.percentage_input = v);
            }
            PensumMsg::Save => return self.save_pensum_form(),
            PensumMsg::Cancel => self.pensum.edit = None,
            PensumMsg::DeleteCancel => self.pensum.question = None,
            PensumMsg::DeleteAsk(who, entry) => {
                self.pensum.question = Some((who, entry));
                self.pensum.asked = Some((who, entry, self.as_listed(who, entry)));
            }
            PensumMsg::Delete(who, date) => return self.delete_pensum_change(who, date),
            PensumMsg::TryAgain => {
                self.clear_history_banner();
                let typed = self.unsaved_profile();
                let shown = self.shown_pensum();
                let gone = std::mem::take(&mut self.pensum.gone);
                self.load_history_uncompared();
                self.remove_entries_of(gone);
                self.keep_unsaved_profile(typed);
                self.tell_other_pensum(shown);
                return self.show_with_history();
            }
            PensumMsg::StartNew => {
                self.clear_history_banner();
                self.close_delete_question(Person::Own, ListEntry::MissingHistory);
                self.start_new_history();
                return self.show_with_history();
            }
            PensumMsg::IgnoreOutside(who) => self.ignore_outside(who),
            PensumMsg::BookingsRead(who, number, found) => {
                return self.on_bookings_read(who, number, found);
            }
            PensumMsg::ReadBookingsAgain(who) => return self.read_bookings_again(who),
            PensumMsg::CorrectBookings(group) => return self.correct_bookings(&group),
            PensumMsg::CorrectionStep(number, step) => {
                return self.on_correction_step(number, step);
            }
            PensumMsg::CloseFollowUp(who) => self.close_follow_up(who),
        }
        Task::none()
    }

    /// Removes the lines about a history that cannot be used; what the user tries next says it
    /// again if it is still so.
    fn clear_history_banner(&mut self) {
        self.notices.remove(Topic::History);
        self.notices.remove(Topic::HistoryNotStarted);
    }

    /// The one place that may replace a history file that cannot be used: the user asked for
    /// it, and the store keeps a copy of a damaged file. Without a save nothing changes.
    fn start_new_history(&mut self) {
        if self.has_usable_history() {
            return;
        }
        let mut history = Tracked::<PensumHistory>::default();
        if self.pensum.settings_known {
            let own_before = self.pensum.own_before.as_ref();
            adopt_missing(
                &mut history,
                own_before,
                &self.settings,
                &self.team_settings,
            );
        }
        if let Err(e) = save_store(&mut history, &self.settings.data_dir, &mut self.notices) {
            self.notices.add(
                Topic::HistoryNotStarted,
                format!("{NOT_STARTED}{}", super::report(&e)),
            );
            return;
        }
        self.pensum.history = Ok(history);
        self.pensum.in_file = true;
        self.use_loaded_history(|_, _| {});
    }

    /// Shows the figures again after the history was loaded, and starts the calculations that
    /// waited for it. The other pages load when they are opened.
    fn show_with_history(&mut self) -> Task<Message> {
        self.recompute_expected_hours();
        self.recompute_vacation_summary();
        if !self.has_usable_history() || self.harvest_user_id.is_none() {
            return Task::none();
        }
        self.start_carryover_jobs()
    }

    /// Starts the history of a member who is about to be added, also when an earlier one with
    /// this id exists. Returns what [`Self::take_back`] needs, `None` when that could not be saved.
    pub(super) fn add_member_pensum(
        &mut self,
        id: i64,
        start: Percentage,
    ) -> Option<HistoryBefore> {
        // Another computer may have written an entry back: only a known one is replaced. A file
        // that cannot be used is a matter of the save.
        if let Err(e) = self.take_over_history() {
            tracing::warn!(error = %e, "could not read the pensum history again");
        }
        let saved = self.by_user().change_history_with_files(|history, _| {
            history.members.insert(id, constant(start));
        });
        self.warn_history_not_saved(saved)
    }

    /// Removes the history of members who were in the team and are not in its file any more. While
    /// the history cannot be used or saved, they are noted for the next time.
    pub(super) fn remove_entries_of(&mut self, gone: impl IntoIterator<Item = i64>) {
        self.pensum.gone.extend(gone);
        let team = &self.team_settings;
        self.pensum.gone.retain(|&id| team.member(id).is_none());
        if self.pensum.gone.is_empty() || !self.has_usable_history() {
            return;
        }
        let gone = self.pensum.gone.clone();
        if self.change_history_or_warn(|history| {
            history.members.retain(|id, _| !gone.contains(id));
        }) {
            self.pensum.gone.clear();
        }
    }
}
