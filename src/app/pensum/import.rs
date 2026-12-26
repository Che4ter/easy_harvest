//! Taking over who has no entry in `employment.json` from the fields of older versions. Nothing else
//! in the app reads those.

use std::path::Path;

use super::super::schema::FolderProblem;
use super::super::stores::note_not_taken_over;
use super::facts::{FactsProblem, OfFolder, PensumState, Stored, Trace};
use super::{Changer, EasyHarvest};
use easy_harvest_core::state::employment::{Employment, Employments, OldPerson};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_store::NotTakenOver;
use easy_harvest_store::employment::is_in;
use easy_harvest_store::schema::{self, FolderSchema};

/// Whether `dir` has a number, which is written with `employment.json`, or one that cannot be told.
pub(super) fn has_number(dir: &Path) -> bool {
    !matches!(schema::read(dir), Ok(FolderSchema::Missing))
}

impl OfFolder {
    /// Whether `employment.json` was in the folder before: its number or a mark says so.
    pub(super) fn expects_file(&self, settings: &Settings, team: &TeamSettings) -> bool {
        let is_marked = settings.employment_since.is_some() || team.employment_since.is_some();
        match self.trace {
            Trace::NumberOrMark => is_marked || has_number(&settings.data_dir),
            Trace::Mark => is_marked,
            Trace::Nothing => false,
        }
    }
}

/// The user as the fields of older versions in the `settings` say.
pub(in crate::app) fn imported_user(settings: &Settings) -> Employment {
    Employment::imported(&OldPerson::user(settings))
}

/// Makes an entry for everyone who has none from the fields of older versions. An entry that is there
/// stays as it is.
pub(in crate::app) fn import_missing(
    facts: &mut Employments,
    settings: &Settings,
    team: &TeamSettings,
) {
    facts.own.get_or_insert_with(|| imported_user(settings));
    for member in &team.members {
        let entry = facts.members.entry(member.harvest_user_id);
        let old = OldPerson::member(member, settings.total_weekly_hours);
        entry.or_insert_with(|| Employment::imported(&old));
    }
}

impl PensumState {
    /// Whether member `id` is to be taken over: they have no entry in `facts`. One they had since the
    /// start was deleted on another computer, whose team file follows.
    fn is_new(&self, facts: &Employments, id: i64) -> bool {
        !facts.members.contains_key(&id) && !self.of_folder.had_entry.contains(&id)
    }
}

impl EasyHarvest {
    /// What is known of the user, or what the import will make of the settings while they have no
    /// entry; `None` while the facts cannot be used.
    pub(in crate::app) fn own_or_imported(&self) -> Option<Employment> {
        let facts = self.pensum.usable().ok()?;
        let own = facts.own.clone();
        Some(own.unwrap_or_else(|| imported_user(&self.settings)))
    }

    /// Before each import: a file that this app has not seen yet can be on its way, and the number or
    /// a mark has come first. Then the facts are missing and nobody is taken over. The files with the
    /// marks are read again for that.
    pub(super) fn miss_expected_file(&mut self) {
        let dir = &self.settings.data_dir;
        let is_unseen = self.pensum.facts.is_ok() && self.pensum.stored == Stored::Nowhere;
        // One that is there and cannot be read, and a folder that is too new, refuse a save with
        // their own reason.
        let has_other_reason =
            || is_in(dir).unwrap_or(true) || FolderProblem::in_folder(dir).is_some();
        if !is_unseen || self.is_setup_open() || has_other_reason() {
            return;
        }
        if self.pensum.settings_known {
            self.take_over_settings();
        }
        note_not_taken_over(self.take_over_team());
        let of_folder = &self.pensum.of_folder;
        if of_folder.expects_file(&self.settings, &self.team_settings) {
            self.pensum.facts = Err(FactsProblem::Missing);
        }
    }

    /// Puts everyone who is new into `facts`. The team is read again before: somebody who was removed
    /// on another computer does not come back. While it cannot be read no member is taken over.
    pub(super) fn import_into(&mut self, facts: &mut Employments) {
        let is_new = |app: &Self, id| app.pensum.is_new(facts, id);
        let mut members = self.team_settings.members.iter();
        let mut joined = TeamSettings::default();
        if members.any(|member| is_new(self, member.harvest_user_id)) {
            let read = self.take_over_team();
            let is_known = matches!(read, Ok(()) | Err(NotTakenOver::Missing));
            note_not_taken_over(read);
            if is_known {
                let members = self.team_settings.members.iter();
                let members = members.filter(|member| is_new(self, member.harvest_user_id));
                joined.members = members.cloned().collect();
            }
        }
        import_missing(facts, &self.settings, &joined);
    }

    /// Takes over from the fields of older versions who has no entry yet, and looks whether an older
    /// version is still used. For each load and each look at the files; writes nothing when nothing
    /// is new. In the setup its last button does it.
    pub(super) fn bring_facts_up_to_date(&mut self) {
        let Ok(facts) = self.pensum.usable() else {
            return;
        };
        if !self.pensum.settings_known || self.is_setup_open() {
            return;
        }
        let mut members = self.team_settings.members.iter();
        let has_new = members.any(|member| self.pensum.is_new(facts, member.harvest_user_id));
        if facts.own.is_none() || has_new {
            let saved = self.save_facts(Changer::App, |_| {});
            self.warn_facts_not_saved(&saved, Changer::App);
        }
        self.follow_older_version();
    }
}
