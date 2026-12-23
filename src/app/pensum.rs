//! The pensum history in the app: loading it, taking over the fields of older versions, saving
//! it, and keeping a copy in those fields so that older versions work beside this one.

use std::collections::BTreeMap;

pub use adopt::PensumState;
pub(super) use adopt::old_percentage;
use adopt::{OldFieldsChanged, adopt_missing, constant};
use form::PensumEdit;
pub(crate) use form::{ListedPensum, PensumForm};
pub use form::{PensumFormError, Row};
use marks::mark_changed_pensum;
pub(super) use marks::{
    Basis, is_outdated, mark_everything, mark_from, mark_outdated, mark_superseded, old_carryover,
    typed_years,
};

use super::profile::percentage_text;
use super::startup::{append_banner_once, remove_banner_lines};
use super::stores::save_store;
use super::{CorrectionStep, EasyHarvest, Group, Message, Page, Person, Task, append_banner};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Percentage, StaleBooking, WorkHours};
use easy_harvest_core::state::pensum_history::{ComputedCarryover, PensumHistory, PersonPensum};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::Date;
use easy_harvest_store::{StoreError, Tracked};

mod adopt;
mod form;
mod marks;
#[cfg(test)]
pub(super) mod tests;

macro_rules! history_unusable {
    () => {
        "Your pensum history could not be read, so no balance is shown."
    };
}

/// What is shown where the way out stands right below.
pub(crate) const HISTORY_UNUSABLE_HERE: &str = history_unusable!();

/// What is shown in place of a balance while the history cannot be used.
pub(crate) const HISTORY_UNUSABLE: &str =
    concat!(history_unusable!(), " See Settings \u{2192} Pensum.");

/// How the line begins that says why no new history was started.
const NOT_STARTED: &str = "No new pensum history was started, because its file cannot be written: ";

/// Differences up to this are rounding: no one enters a pensum, days or hours this finely.
const TOLERANCE: f64 = 1e-6;

/// Why a change of the history was not saved; nothing was changed then.
#[derive(Debug, thiserror::Error)]
pub(super) enum HistorySaveError {
    /// What the file holds is not known, so nothing is written over it.
    #[error("{HISTORY_UNUSABLE}")]
    Unusable,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Messages of the pensum list, its form and the notices.
#[derive(Debug, Clone)]
pub enum PensumMsg {
    /// Open the form for a new change.
    AddOpen(Person),
    /// Open the form for a row of the list.
    EditOpen(Person, Row),
    DateChanged(String),
    PercentageChanged(String),
    Save,
    /// Close the form or the question before a deletion.
    Cancel,
    /// Ask before the change on the date is deleted.
    DeleteAsk(Person, Date),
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

fn entry(history: &PensumHistory, who: Person) -> Option<&PersonPensum> {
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

/// The percentage in the old field `share` when neither this app nor one that has not caught up
/// with the latest change wrote it.
fn changed_outside(person: &PersonPensum, share: f64, today: Date) -> Option<Percentage> {
    let old = old_percentage(share);
    let pensum = &person.pensum;
    let latest = pensum.changes.range(..=today).next_back();
    let before_latest = latest.and_then(|(from, _)| from.add_days(-1));
    let is_ours = [
        Some(person.mirrored),
        Some(pensum.at(today)),
        before_latest.map(|date| pensum.at(date)),
    ]
    .into_iter()
    .flatten()
    .any(|ours| is_same(ours.share(), old.share()));
    (!is_ours).then_some(old)
}

/// The person's old percentage field; `None` for a member who does not exist.
fn old_share<'a>(
    who: Person,
    settings: &'a mut Settings,
    team: &'a mut TeamSettings,
) -> Option<&'a mut f64> {
    match who {
        Person::Own => Some(&mut settings.work_percentage),
        Person::Member(id) => Some(&mut team.member_mut(id)?.work_percentage),
    }
}

/// Makes the old carryover field hold the typed entries, a copy of every computed one, and the
/// zero of the first work year. Any other entry was calculated by an older version with today's
/// pensum and goes. An entry that already means the same stays as it is. Returns whether
/// anything changed.
///
/// Nothing changes while the computed ones wait to be calculated again: an older version may
/// have corrected the field.
fn copy_carryover(
    person: &PersonPensum,
    weekly: f64,
    first_work_day: Option<Date>,
    old: &mut BTreeMap<i32, YearCarryover>,
) -> bool {
    if person.recalculate_from.is_some() {
        return false;
    }
    let hours = WorkHours {
        weekly,
        pensum: person.pensum.clone(),
    };
    let mut computed = person.carryover.clone();
    if let Some(first) = first_work_day {
        computed.entry(first.year()).or_insert(ComputedCarryover {
            vacation_days: 0.0,
            overtime_hours: 0.0,
            adopted: false,
            vacation_days_per_year: None,
        });
    }
    let before = old.len();
    old.retain(|year, entry| entry.is_user_defined || computed.contains_key(year));
    let mut changed = old.len() != before;
    for (year, computed) in computed {
        let is_kept = old.get(&year).is_some_and(|entry| {
            entry.is_user_defined
                || (is_same(entry.vacation_days(year, &hours), computed.vacation_days)
                    && is_same(entry.overtime_hours, computed.overtime_hours))
        });
        if !is_kept {
            old.insert(year, YearCarryover::of_computed(year, computed, &hours));
            changed = true;
        }
    }
    changed
}

impl EasyHarvest {
    /// The person's entry in the history; `None` while it cannot be used or has none.
    pub(super) fn person_pensum(&self, who: Person) -> Option<&PersonPensum> {
        entry(self.pensum.history.as_ref().ok()?, who)
    }

    pub(crate) fn has_usable_history(&self) -> bool {
        self.pensum.history.is_ok()
    }

    /// Why the history cannot be used, for the settings page.
    pub(crate) fn history_problem(&self) -> Option<String> {
        self.pensum.history.as_ref().err().map(ToString::to_string)
    }

    /// The problems the banner shows. The profile step of the wizard says itself what is wrong
    /// with the history.
    pub(super) fn banner_text(&self) -> Option<String> {
        let banner = self.error_banner.as_deref()?;
        let is_in_step = self.page == Page::Settings && self.wizard_step == 2;
        let lines = banner.lines();
        let shown: Vec<_> = lines
            .filter(|&line| !(is_in_step && line == HISTORY_UNUSABLE))
            .collect();
        (!shown.is_empty()).then(|| shown.join("\n"))
    }

    /// Whether carryovers can be changed: that needs the history and real settings.
    pub(super) fn can_change_carryover(&self) -> bool {
        self.has_usable_history() && self.pensum.settings_known
    }

    /// The percentage in force today, as the forms show it.
    pub(crate) fn pensum_today(&self, who: Person) -> Percentage {
        self.work_hours(who).pensum.at(self.now.date())
    }

    /// The pensum an older version wrote into the old field, until the user has dealt with it.
    pub(crate) fn pensum_changed_outside(&self, who: Person) -> Option<Percentage> {
        let person = self.person_pensum(who)?;
        let share = match who {
            Person::Own if self.pensum.settings_known => self.settings.work_percentage,
            Person::Own => return None,
            Person::Member(id) => self.team_settings.member(id)?.work_percentage,
        };
        changed_outside(person, share, self.now.date())
    }

    /// The one way the history changes: adds who is missing, applies `change` and saves. A changed
    /// pensum marks the years it affects; the caller starts the calculation. The old
    /// percentages follow at once in memory, except where something else changed them; the
    /// caller goes on with [`Self::update_old_fields`].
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
        let Ok(history) = &self.pensum.history else {
            return Err(HistorySaveError::Unusable);
        };
        let is_known = self.pensum.settings_known;
        let today = self.now.date();
        let mut next = history.clone();
        if is_known {
            let own_before = self.pensum.own_before.as_ref();
            adopt_missing(&mut next, own_before, &self.settings, &self.team_settings);
        }
        change(&mut next);
        let mut followers = Vec::new();
        for who in everyone(&next) {
            if let (Some(before), Some(person), Some((current, old))) = (
                entry(history, who),
                entry_mut(&mut next, who),
                old_carryover(who, &self.settings, &self.team_settings),
            ) {
                mark_changed_pensum(person, &before.pensum, current.first_work_day, old);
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
        if *next != **history {
            save_store(&mut next, &self.settings.data_dir, &mut self.error_banner)?;
            self.pensum.history = Ok(next);
            self.pensum.in_file = true;
        }
        for who in followers {
            self.copy_percentage(who);
        }
        Ok(())
    }

    /// Makes the old percentage field hold today's pensum, in memory.
    fn copy_percentage(&mut self, who: Person) {
        let Some(in_force) = self
            .person_pensum(who)
            .map(|p| p.pensum.at(self.now.date()))
        else {
            return;
        };
        let Some(share) = old_share(who, &mut self.settings, &mut self.team_settings) else {
            return;
        };
        if is_same(old_percentage(*share).share(), in_force.share()) {
            return;
        }
        *share = in_force.share();
        if who != Person::Own || self.pensum.settings_known {
            self.mark_old_fields_unsaved(who);
        }
    }

    /// [`Self::change_history`]; an error is added to the error banner. Returns whether the
    /// change was saved.
    pub(super) fn change_history_or_warn(
        &mut self,
        change: impl FnOnce(&mut PensumHistory),
    ) -> bool {
        let saved = self.change_history(change);
        self.warn_history_not_saved(saved)
    }

    /// Changes the marks with `mark`, which gets the settings and the team in memory. Returns
    /// `false` when that could not be saved.
    pub(super) fn mark_carryovers(
        &mut self,
        mark: impl FnOnce(&mut PensumHistory, &Settings, &TeamSettings),
    ) -> bool {
        // Defaults in place of unknown settings say nothing about the carryovers.
        let is_known = self.pensum.settings_known;
        let (settings, team) = (self.settings.clone(), self.team_settings.clone());
        self.change_history_or_warn(|history| {
            if is_known {
                mark(history, &settings, &team);
            }
        })
    }

    /// Adds an error to the error banner; returns whether there was none.
    pub(super) fn warn_history_not_saved(&mut self, saved: Result<(), HistorySaveError>) -> bool {
        let text = match saved {
            Ok(()) => return true,
            Err(e @ HistorySaveError::Unusable) => e.to_string(),
            Err(e) => format!("Failed to save the pensum history: {e}"),
        };
        append_banner_once(&mut self.error_banner, &text);
        false
    }

    /// Copies the computed carryover into the fields older versions read, in hours and in memory,
    /// and notes since when the history has a file. Returns which files have to be saved for
    /// this and for the percentages.
    pub(super) fn update_old_fields(&mut self) -> OldFieldsChanged {
        let Ok(history) = &self.pensum.history else {
            return OldFieldsChanged::default();
        };
        let is_known = self.pensum.settings_known;
        let settings = &mut self.settings;
        let weekly = settings.total_weekly_hours;
        let unsaved = &mut self.pensum.unsaved;
        if self.pensum.in_file && settings.pensum_history_since.is_none() {
            settings.pensum_history_since = Some(self.now.date());
            unsaved.settings |= is_known;
        }
        if let Some(own) = &history.own {
            let start = settings.first_work_day;
            let is_changed = copy_carryover(own, weekly, start, &mut settings.carryover);
            unsaved.settings |= is_changed && is_known;
        }
        // Without the real full-time week the hours of a member's days are not known.
        let members = self.team_settings.members.iter_mut().filter(|_| is_known);
        for member in members {
            if let Some(person) = history.members.get(&member.harvest_user_id) {
                let start = member.first_work_day;
                unsaved.team |= copy_carryover(person, weekly, start, &mut member.carryover);
            }
        }
        std::mem::take(unsaved)
    }

    /// Has the file with the old fields of `who` saved by the next
    /// [`Self::copy_pensum_to_old_fields`], for a change that is not a copy.
    pub(super) fn mark_old_fields_unsaved(&mut self, who: Person) {
        match who {
            Person::Own => self.pensum.unsaved.settings = true,
            Person::Member(_) => self.pensum.unsaved.team = true,
        }
    }

    /// [`Self::update_old_fields`], and saves the files that changed.
    pub(super) fn copy_pensum_to_old_fields(&mut self) {
        let changed = self.update_old_fields();
        if changed.settings {
            self.save_settings_or_warn();
        }
        if changed.team {
            self.save_team_or_warn();
        }
    }

    /// Adds who is missing in the history, applies `change` and makes the old fields follow: for
    /// each load and each new day. Writes no file when nothing changed.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every save of a changed store.
    fn bring_pensum_up_to_date(&mut self, change: impl FnOnce(&mut PensumHistory)) {
        if self.has_usable_history() && self.change_history_or_warn(change) {
            self.copy_pensum_to_old_fields();
        }
    }

    /// Reads the history from the data folder of the settings.
    pub(super) fn reload_history(&mut self) {
        self.pensum = PensumState::load(&self.settings, self.pensum.settings_known);
        self.start_with_loaded_history();
    }

    /// Reads the history from the data folder without comparing its carryovers with the settings:
    /// those were read earlier and may be older.
    pub(super) fn load_history_uncompared(&mut self) {
        self.pensum = PensumState::load(&self.settings, self.pensum.settings_known);
        self.use_loaded_history(|_| {});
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
        self.pensum = PensumState::load(&self.settings, self.pensum.settings_known);
        self.pensum.own_before = own;
        // The field comes from the other folder, so a difference is no change by anybody.
        if let Some(found) = self.person_pensum(Person::Own) {
            self.settings.work_percentage = found.pensum.at(self.now.date()).share();
        }
        self.start_with_loaded_history();
        // An entry that could not be written is missed at the next start, not made up.
        if !self.pensum.in_file {
            self.settings.pensum_history_since = since;
        }
    }

    /// Uses the history loaded together with the settings and the team: marks the carryovers that
    /// were calculated with others, because an older version or another computer changed them.
    ///
    /// Only for settings and a team that were just read: older ones in memory would mark what
    /// another computer has already calculated again.
    pub(super) fn start_with_loaded_history(&mut self) {
        let (settings, team) = (self.settings.clone(), self.team_settings.clone());
        let is_known = self.pensum.settings_known;
        self.use_loaded_history(|history| {
            for who in everyone(history).into_iter().filter(|_| is_known) {
                mark_outdated(history, who, &settings, &team);
            }
        });
    }

    /// Uses the history just loaded with `change`, or says that it cannot be used.
    fn use_loaded_history(&mut self, change: impl FnOnce(&mut PensumHistory)) {
        if let Some(banner) = self.pensum.banner() {
            append_banner_once(&mut self.error_banner, &banner);
        }
        self.bring_pensum_up_to_date(change);
        self.fill_profile_form();
    }

    /// After the date moved forward from `previous`: a planned change may be in force now.
    pub(super) fn follow_pensum_since(&mut self, previous: Date) {
        let before = self.work_hours(Person::Own).pensum.at(previous);
        self.take_over_team();
        self.bring_pensum_up_to_date(|_| {});
        // The wizard shows the hours of the pensum that was in force before.
        if self.wizard_step == 2 && self.pensum_today(Person::Own) != before {
            self.fill_profile_form();
        }
    }

    /// After a save that also read what others wrote: an old field changed by nobody here may
    /// come from this version on another computer, which wrote the history first.
    pub(super) fn reread_history_if_changed_outside(&mut self) {
        let members = self.team_settings.members.iter();
        let mut people = members
            .map(|m| Person::Member(m.harvest_user_id))
            .chain([Person::Own]);
        if !people.any(|who| self.pensum_changed_outside(who).is_some()) {
            return;
        }
        if let Err(e) = self.reread_history() {
            tracing::warn!(error = %e, "could not read the pensum history again");
        }
    }

    /// Takes over what other computers wrote into the history file.
    ///
    /// # Errors
    ///
    /// As [`Self::change_history`].
    pub(super) fn reread_history(&mut self) -> Result<(), HistorySaveError> {
        let Ok(history) = &mut self.pensum.history else {
            return Err(HistorySaveError::Unusable);
        };
        // Without a change of our own the save only takes over what the file holds.
        save_store(history, &self.settings.data_dir, &mut self.error_banner)?;
        Ok(())
    }

    pub(super) fn update_pensum(&mut self, msg: PensumMsg) -> Task<Message> {
        match msg {
            PensumMsg::AddOpen(who) => self.open_new_pensum(who),
            PensumMsg::EditOpen(who, row) => self.open_pensum_row(who, row),
            PensumMsg::DateChanged(v) => self.type_in_pensum_form(|form| form.date_input = v),
            PensumMsg::PercentageChanged(v) => {
                self.type_in_pensum_form(|form| form.percentage_input = v);
            }
            PensumMsg::Save => return self.save_pensum_form(),
            PensumMsg::Cancel => self.pensum.edit = None,
            PensumMsg::DeleteAsk(who, date) => {
                self.pensum.edit = Some(PensumEdit::DeleteQuestion(who, date));
            }
            PensumMsg::Delete(who, date) => return self.delete_pensum_change(who, date),
            PensumMsg::TryAgain => {
                self.clear_history_banner();
                self.load_history_uncompared();
                return self.show_with_history();
            }
            PensumMsg::StartNew => {
                self.clear_history_banner();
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
        remove_banner_lines(&mut self.error_banner, |line| {
            line == HISTORY_UNUSABLE || line.starts_with(NOT_STARTED)
        });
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
        if let Err(e) = save_store(
            &mut history,
            &self.settings.data_dir,
            &mut self.error_banner,
        ) {
            append_banner(
                &mut self.error_banner,
                format!("{NOT_STARTED}{}", super::report(&e)),
            );
            return;
        }
        self.pensum.history = Ok(history);
        self.pensum.in_file = true;
        self.use_loaded_history(|_| {});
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

    /// The history stays right, so the old field gets its pensum back.
    fn ignore_outside(&mut self, who: Person) {
        if self.pensum_changed_outside(who).is_none() || !self.is_still_in_team_or_warn(who) {
            return;
        }
        let share = self.pensum_today(who).share();
        match who {
            Person::Own => {
                self.settings.work_percentage = share;
                self.save_settings_or_warn();
            }
            Person::Member(id) => {
                if let Some(member) = self.team_settings.member_mut(id) {
                    member.work_percentage = share;
                }
                self.save_team_or_warn();
            }
        }
        self.bring_pensum_up_to_date(|_| {});
    }

    /// Starts the history of a member who is about to be added, also when an earlier one with
    /// this id exists. Returns `false` when that could not be saved.
    pub(super) fn add_member_pensum(&mut self, id: i64, start: Percentage) -> bool {
        // Another computer may have written an entry back: only a known one is replaced.
        let read = self.reread_history();
        self.warn_history_not_saved(read)
            && self.change_history_or_warn(|history| {
                history.members.insert(id, constant(start));
            })
    }

    /// Removes the history of a member who is not in the team file any more. An entry left in a
    /// history that cannot be used or saved is not shown, and adding the member replaces it.
    pub(super) fn remove_member_pensum(&mut self, id: i64) {
        if self.has_usable_history() {
            self.change_history_or_warn(|history| {
                history.members.remove(&id);
            });
        }
    }
}
