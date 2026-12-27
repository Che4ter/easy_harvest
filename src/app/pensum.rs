//! The facts of the user and the members in the app: loading them, taking over the fields of older
//! versions, saving them, and the messages of the pensum list.

pub(crate) use extra_vacation::ExtraVacationForm;
pub(crate) use extra_vacation::ExtraVacationMsg;
pub(crate) use facts::PensumState;
pub(super) use facts::{Beside, BesideProblem, Changer, FoundFacts};
use facts::{FactsProblem, OfFolder, Stored, Trace};
pub(crate) use form::{ListEntry, PensumFormError, Row};
pub(crate) use form::{ListedPensum, PensumEffect, PensumForm};
#[cfg(test)]
pub(super) use import::import_missing;
pub(super) use import::imported_user;

use super::profile::percentage_text;
use super::stores::{save_store, save_store_anew};
use super::{CorrectionStep, EasyHarvest, Group, Message, Page, Person, SetupStep, Task, Topic};
use easy_harvest_core::pensum::{Pensum, Percentage, StaleBooking};
use easy_harvest_core::state::employment::{DaysPerYear, Employment, Employments};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::time::Date;
use easy_harvest_store::tracked::Stored as _;
use easy_harvest_store::{NotTakenOver, StoreError, Tracked};
use std::collections::BTreeMap;

mod extra_vacation;
mod facts;
mod form;
mod import;
mod other_computers;
#[cfg(test)]
pub(super) mod tests;

macro_rules! facts_unusable {
    () => {
        "The file with your pensum and vacation days could not be read, so no balance is shown."
    };
}

macro_rules! facts_missing {
    () => {
        "The file with your pensum and vacation days is not in the data folder yet, probably because the folder is still syncing. No balance is shown until it is there."
    };
}

macro_rules! with_way_out {
    ($notice:expr) => {
        concat!($notice, " See Settings \u{2192} Pensum.")
    };
}

/// What is shown where the way out stands right below.
const FACTS_UNUSABLE_HERE: &str = facts_unusable!();
const FACTS_MISSING_HERE: &str = facts_missing!();

/// What is shown in place of a balance while the facts cannot be used.
const FACTS_UNUSABLE: &str = with_way_out!(facts_unusable!());
/// The same when the file is not there, although this folder had one.
const FACTS_MISSING: &str = with_way_out!(facts_missing!());

/// What is shown in place of the figures of somebody without an entry: their first save has failed.
const NOT_SAVED: &str = "The pensum and the vacation days are not saved in this folder yet. Open another page to try again.";

/// The same for a member whose entry has gone, although the team has them.
const REMOVED_THERE: &str =
    "Their entries were removed. Remove them here too, or remove and add them again.";

/// How the line begins that says why no new history was started.
const NOT_STARTED: &str = "No new history was started, because its file cannot be written: ";

/// What helps while the settings are defaults.
const NO_PROFILE: &str = "Save your work profile first.";

/// Differences up to this are rounding: no one enters a pensum, days or hours this finely.
const TOLERANCE: f64 = 1e-6;

/// The vacation days per year of somebody of whom nothing is known.
pub(super) const USUAL_VACATION_DAYS: u32 = 25;

/// Why a change of the facts was not saved; nothing was changed then.
#[derive(Debug, thiserror::Error)]
pub(super) enum FactsSaveError {
    /// What the file holds is not known, so nothing is written over it.
    #[error("{}", .0.notice())]
    Unusable(#[source] FactsProblem),
    /// Another computer may still be writing the file.
    #[error("the file employment.json is damaged")]
    Damaged,
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Nothing is known of the person while the settings are defaults.
    #[error("{}", NO_PROFILE)]
    NobodyKnown,
    /// The person has no entry, although the settings and the team know them.
    #[error("{0}")]
    NoEntry(&'static str),
}

/// What is known of somebody who is about to be added to the team.
pub(super) enum NewMember {
    Fresh(Employment),
    /// Their entry is still there and counts again.
    Earlier(Employment),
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
    /// Read the files again.
    TryAgain,
    /// Replace facts that cannot be used by those of the fields of older versions.
    StartNew,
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

pub(super) fn entry(facts: &Employments, who: Person) -> Option<&Employment> {
    match who {
        Person::Own => facts.own.as_ref(),
        Person::Member(id) => facts.members.get(&id),
    }
}

pub(super) fn entry_mut(facts: &mut Employments, who: Person) -> Option<&mut Employment> {
    match who {
        Person::Own => facts.own.as_mut(),
        Person::Member(id) => facts.members.get_mut(&id),
    }
}

impl EasyHarvest {
    /// What is known of `who`; `None` while the facts cannot be used, without an entry, and for
    /// somebody who is not in the team: their entry counts nowhere.
    pub(crate) fn facts_of(&self, who: Person) -> Option<&Employment> {
        if let Person::Member(id) = who {
            self.team_settings.member(id)?;
        }
        entry(self.pensum.usable().ok()?, who)
    }

    pub(crate) fn has_usable_facts(&self) -> bool {
        self.pensum.usable().is_ok()
    }

    /// What to show in place of a balance; `None` while the facts can be used.
    pub(crate) fn facts_notice(&self) -> Option<&'static str> {
        self.pensum.banner()
    }

    /// What to show in place of the figures of `who`; `None` while their facts are known.
    pub(crate) fn facts_notice_of(&self, who: Person) -> Option<&'static str> {
        let no_entry = || {
            self.facts_of(who)
                .is_none()
                .then(|| self.without_entry(who))
        };
        self.facts_notice().or_else(no_entry)
    }

    /// Why somebody has no entry although the facts can be used.
    fn without_entry(&self, who: Person) -> &'static str {
        match who {
            _ if !self.pensum.settings_known => NO_PROFILE,
            Person::Member(id) if self.pensum.of_folder.had_entry.contains(&id) => REMOVED_THERE,
            Person::Own | Person::Member(_) => NOT_SAVED,
        }
    }

    /// [`Self::without_entry`] for a change that was not saved.
    pub(super) fn no_entry(&self, who: Person) -> FactsSaveError {
        if self.pensum.settings_known {
            FactsSaveError::NoEntry(self.without_entry(who))
        } else {
            FactsSaveError::NobodyKnown
        }
    }

    /// [`Self::facts_notice`] where the way out stands right below.
    pub(crate) fn facts_notice_here(&self) -> Option<&'static str> {
        Some(self.pensum.usable().err()?.notice_here())
    }

    /// Why the facts cannot be used, for the settings page.
    pub(crate) fn facts_problem(&self) -> Option<String> {
        self.pensum
            .usable()
            .err()
            .map(|problem| problem.to_string())
    }

    /// Whether new facts are a way out: they cannot take the place of another file.
    pub(crate) fn can_start_new_facts(&self) -> bool {
        self.pensum.facts.is_err()
    }

    /// Whether a new history starts only after a question: the missing one may be on its way.
    pub(crate) fn asks_before_new_facts(&self) -> bool {
        matches!(self.pensum.facts, Err(FactsProblem::Missing))
    }

    /// Which lines the banner shows. The setup says itself what is wrong with the facts, and conflict
    /// copies can be those of the folder before.
    pub(super) fn shows_in_banner(&self) -> impl Fn(Topic) -> bool + use<> {
        let is_in_step = self.page == Page::Settings && self.setup.step == Some(SetupStep::Work);
        let is_setup = self.is_setup_open();
        move |topic| match topic {
            Topic::Facts => !is_in_step,
            Topic::ConflictCopies => !is_setup,
            _ => true,
        }
    }

    /// The problems the banner shows.
    pub(super) fn banner_text(&self) -> Option<String> {
        self.notices.text_where(self.shows_in_banner())
    }

    /// Whether carryovers can be changed: that needs the facts and real settings.
    pub(super) fn can_change_carryover(&self) -> bool {
        self.has_usable_facts() && self.pensum.settings_known
    }

    /// The percentage in force today, as the forms show it; `None` while it is not known.
    pub(crate) fn pensum_today(&self, who: Person) -> Option<Percentage> {
        Some(self.work_hours(who)?.pensum.at(self.now.date()))
    }

    /// The one way the facts change: takes over what other computers wrote, adds who has no entry
    /// yet, applies `edit` and saves. The file is read right before, so nobody is taken over from
    /// an older version twice, and `edit` sees what was entered elsewhere meanwhile. Only what is
    /// saved is in memory afterwards.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every save of a changed store.
    ///
    /// # Errors
    ///
    /// The facts stay as they are in their file:
    ///
    /// - [`FactsSaveError::Unusable`] while they cannot be used.
    /// - [`FactsSaveError::Damaged`] when the file is not whole now.
    /// - [`FactsSaveError::Store`] when it cannot be read now, or the save failed.
    pub(super) fn save_facts(
        &mut self,
        whose: Changer,
        edit: impl FnOnce(&mut Employments),
    ) -> Result<(), FactsSaveError> {
        let was_typed = self.typed_fields();
        let saved = self.save_facts_only(whose, edit);
        self.follow_profile(was_typed);
        self.recompute_expected_hours();
        saved
    }

    /// [`Self::save_facts`] before anything follows it.
    fn save_facts_only(
        &mut self,
        whose: Changer,
        edit: impl FnOnce(&mut Employments),
    ) -> Result<(), FactsSaveError> {
        let mut next = self.facts_before_save(whose)?;
        if self.pensum.settings_known {
            self.import_into(&mut next);
        }
        edit(&mut next);
        if self.pensum.usable().is_ok_and(|facts| **facts == *next) {
            return Ok(());
        }
        let dir = &self.settings.data_dir;
        let had_number = import::has_number(dir);
        let save = if self.pensum.stored == Stored::NotInTheirFile {
            save_store_anew
        } else {
            save_store
        };
        if let Err(e) = save(&mut next, whose, dir, &mut self.notices) {
            let is_first = self.pensum.stored == Stored::Nowhere && !had_number;
            if is_first && import::has_number(dir) {
                self.pensum.of_folder.trace = Trace::Mark;
            }
            return Err(e.into());
        }
        // What the user could not save is over only with a change of theirs.
        self.notices.remove(Topic::FactsSave { by_user: false });
        if whose == Changer::User {
            self.notices.remove(Topic::FactsSave { by_user: true });
        }
        self.pensum.is_new_file |= self.pensum.stored != Stored::InFile;
        self.pensum.stored = Stored::InFile;
        self.pensum.facts = Ok(next);
        Ok(())
    }

    /// The facts with what other computers wrote until now, for a save that is next.
    ///
    /// # Errors
    ///
    /// As [`Self::save_facts`] before it writes.
    pub(super) fn facts_before_save(
        &mut self,
        whose: Changer,
    ) -> Result<Tracked<Employments>, FactsSaveError> {
        let taken_over = self.take_over_facts();
        self.miss_expected_file();
        let facts = self.pensum.usable();
        let facts = facts.map_err(FactsSaveError::Unusable)?;
        match taken_over {
            // A save waits for a file that is away.
            Ok(()) | Err(NotTakenOver::Missing) => Ok(facts.clone()),
            Err(NotTakenOver::Unreadable(e)) => {
                self.notices.note_refusal(&e, whose);
                Err(e.into())
            }
            Err(NotTakenOver::Damaged(_)) => Err(FactsSaveError::Damaged),
        }
    }

    /// Saves an `edit` the user makes of what is known of `who`, and only then changes what is in
    /// memory.
    ///
    /// # Errors
    ///
    /// Nothing has changed then:
    ///
    /// - As [`Self::save_facts`].
    /// - [`FactsSaveError::NobodyKnown`] when they are not in the team, or nothing is known of anybody.
    /// - [`FactsSaveError::NoEntry`] when there is no entry of `who`.
    pub(super) fn change_facts(
        &mut self,
        who: Person,
        edit: impl FnOnce(&mut Employment),
    ) -> Result<(), FactsSaveError> {
        if let Person::Member(id) = who
            && self.team_settings.member(id).is_none()
        {
            return Err(FactsSaveError::NobodyKnown);
        }
        let mut is_known = false;
        self.save_facts(Changer::User, |facts| {
            if let Some(known) = entry_mut(facts, who) {
                is_known = true;
                edit(known);
            }
        })?;
        if is_known {
            Ok(())
        } else {
            Err(self.no_entry(who))
        }
    }

    /// [`Self::change_facts`]; an error is added to the error banner. Returns whether the change was
    /// saved.
    pub(super) fn change_facts_or_warn(
        &mut self,
        who: Person,
        edit: impl FnOnce(&mut Employment),
    ) -> bool {
        let saved = self.change_facts(who, edit);
        self.warn_facts_not_saved(&saved, Changer::User);
        saved.is_ok()
    }

    /// Adds an error of a save of `whose` change to the error banner.
    pub(super) fn warn_facts_not_saved(
        &mut self,
        saved: &Result<(), FactsSaveError>,
        whose: Changer,
    ) {
        match saved {
            Ok(()) => {}
            Err(e @ FactsSaveError::Unusable(_)) => self.notices.add(Topic::Facts, e.to_string()),
            Err(e) => {
                let text = format!("Failed to save employment.json: {e}");
                let by_user = whose == Changer::User;
                self.notices.tell(Topic::FactsSave { by_user }, text);
            }
        }
    }

    /// Reads the facts anew, with what is known `of_folder`. What was told of the files beside them
    /// stays with its lines.
    fn load_pensum_state(&mut self, of_folder: OfFolder) {
        self.end_correction();
        let beside = std::mem::take(&mut self.pensum.beside);
        let told_losses = std::mem::take(&mut self.pensum.told_losses);
        let is_known = self.pensum.settings_known;
        let (settings, team) = (&self.settings, &self.team_settings);
        self.pensum = PensumState::load_of(of_folder, settings, team, is_known);
        self.pensum.beside = beside;
        self.pensum.told_losses = told_losses;
        // Their own file was read just now, and what is wrong with it has a line of its own.
        self.tell_loss(Employments::FILE_NAME, false);
    }

    /// Reads the facts from the data folder of the settings.
    pub(super) fn reload_facts(&mut self) {
        self.load_pensum_state(OfFolder::default());
        self.start_with_loaded_facts();
    }

    /// Uses the facts just loaded, or says that they cannot be used.
    pub(super) fn start_with_loaded_facts(&mut self) {
        if let Some(banner) = self.pensum.banner() {
            self.notices.add(Topic::Facts, banner);
        }
        self.bring_facts_up_to_date();
        self.follow_conflict_copies();
        self.fill_profile_form();
    }

    pub(super) fn update_pensum(&mut self, msg: PensumMsg) -> Task<Message> {
        match msg {
            PensumMsg::TryAgain | PensumMsg::StartNew if self.is_setup_open() => {
                let is_new = matches!(msg, PensumMsg::StartNew);
                return self.look_at_file_again(is_new);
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
                self.clear_facts_banner();
                let typed = self.unsaved_profile();
                let shown = self.shown_pensum();
                let removed = std::mem::take(&mut self.pensum.removed);
                self.look_beside_again();
                self.pensum.note_entries();
                let of_folder = std::mem::take(&mut self.pensum.of_folder);
                self.load_pensum_state(of_folder);
                self.start_with_loaded_facts();
                self.remove_entries_of(removed);
                self.keep_unsaved_profile(typed);
                self.tell_other_pensum(shown);
                self.recompute_expected_hours();
            }
            PensumMsg::StartNew => {
                self.clear_facts_banner();
                self.close_delete_question(Person::Own, ListEntry::MissingFacts);
                self.start_new_facts();
                self.recompute_expected_hours();
            }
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

    /// Removes the lines about facts that cannot be used; what the user tries next says it
    /// again if it is still so.
    fn clear_facts_banner(&mut self) {
        self.notices.remove(Topic::Facts);
        self.notices.remove(Topic::FactsNotStarted);
    }

    /// The one place that may replace a file that cannot be used: the user asked for
    /// it, and the store keeps a copy of the file. Without a save nothing changes.
    fn start_new_facts(&mut self) {
        if self.pensum.facts.is_ok() {
            return;
        }
        let mut facts = Tracked::<Employments>::default();
        if self.pensum.settings_known && self.pensum.beside.is_empty() {
            import::import_missing(&mut facts, &self.settings, &self.team_settings);
        }
        if let Err(e) = save_store_anew(
            &mut facts,
            Changer::User,
            &self.settings.data_dir,
            &mut self.notices,
        ) {
            self.notices.add(
                Topic::FactsNotStarted,
                format!("{NOT_STARTED}{}", super::report(&e)),
            );
            return;
        }
        self.pensum.facts = Ok(facts);
        self.pensum.stored = Stored::InFile;
        self.pensum.is_new_file = true;
        // They were in the file before. Nobody has removed them from this one.
        self.pensum.of_folder.had_entry.clear();
        self.start_with_loaded_facts();
    }

    /// What is known of a member who is about to be added: their entry when only the team of an older
    /// version lost them, else a new one with `start`, also in place of one that an "Add" here has
    /// saved without the team.
    ///
    /// # Errors
    ///
    /// As [`Self::facts_before_save`].
    pub(super) fn facts_of_new_member(
        &mut self,
        id: i64,
        start: Percentage,
    ) -> Result<NewMember, FactsSaveError> {
        let facts = self.facts_before_save(Changer::User)?;
        let of_folder = &self.pensum.of_folder;
        let is_from_here = |entry: &&Employment| {
            of_folder.removed_here.contains(&id) || of_folder.half_added.get(&id) == Some(*entry)
        };
        if let Some(entry) = facts.members.get(&id).filter(|entry| !is_from_here(entry)) {
            return Ok(NewMember::Earlier(entry.clone()));
        }
        let year = self.now.date().year();
        let own = self.facts_of(Person::Own);
        let days = own.map_or(USUAL_VACATION_DAYS, |own| {
            own.vacation_days_per_year.of_year(year)
        });
        Ok(NewMember::Fresh(Employment {
            first_work_day: None,
            pensum: Pensum::constant(start),
            vacation_days_per_year: DaysPerYear::constant(days),
            extra_vacation: ExtraVacationDays::default(),
            figures: BTreeMap::new(),
        }))
    }

    /// Saves the entry of a member who gets into the team next. Returns whether that worked.
    pub(super) fn save_new_member(&mut self, id: i64, known: &Employment) -> bool {
        let saved = self.save_facts(Changer::User, |facts| {
            facts.members.insert(id, known.clone());
        });
        self.warn_facts_not_saved(&saved, Changer::User);
        if saved.is_ok() {
            self.pensum.removed.remove(&id);
            self.pensum.of_folder.half_added.insert(id, known.clone());
        }
        saved.is_ok()
    }

    /// Member `id` is in both files now.
    pub(super) fn end_adding(&mut self, id: i64) {
        self.pensum.of_folder.half_added.remove(&id);
        self.pensum.of_folder.removed_here.remove(&id);
    }

    /// Deletes the entries of members who were removed here. While the facts cannot be used or
    /// saved, they are noted for the next look at the files.
    pub(super) fn remove_entries_of(&mut self, removed: impl IntoIterator<Item = i64>) {
        for id in removed {
            self.pensum.removed.insert(id);
            self.pensum.of_folder.removed_here.insert(id);
        }
        let team = &self.team_settings;
        self.pensum.removed.retain(|&id| team.member(id).is_none());
        if self.pensum.removed.is_empty() || !self.has_usable_facts() {
            return;
        }
        let removed = self.pensum.removed.clone();
        let saved = self.save_facts(Changer::App, |facts| {
            facts.members.retain(|id, _| !removed.contains(id));
        });
        self.warn_facts_not_saved(&saved, Changer::App);
        if saved.is_ok() {
            self.pensum.removed.clear();
        }
    }
}
