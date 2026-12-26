//! A version before 1.14 that is still used with the data folder. It does not know the mark
//! `employment_since` and drops it from each file it saves: that is how the app notices.

use super::pensum::Changer;
use super::{EasyHarvest, Topic};

#[cfg(test)]
pub(super) mod tests;

const STILL_USED: &str = "An older version of Easy Harvest is still used with this folder. Update it on your other computers. What is changed there in pensum, start day, vacation days or carryover does not count here, and it can undo changes of the full-time week, the vacation tasks, corrections and the team.";

impl EasyHarvest {
    /// Says that an older version has saved here since the last look, until the user closes the line.
    /// Without the first mark this version notes it itself: it has just written one of the files.
    pub(super) fn follow_older_version(&mut self) {
        if !self.pensum.has_facts_in_file() || self.has_marks() {
            self.notices.remove(Topic::OlderVersion);
        } else if self.pensum.is_new_file {
            self.note_marks();
        } else if !self.notices.is_told(Topic::OlderVersion, STILL_USED) {
            self.notices.add(Topic::OlderVersion, STILL_USED);
        }
    }

    /// The user has read the line. The next save of an older version is told again.
    pub(super) fn close_older_version(&mut self) {
        self.note_marks();
        self.notices.forget_closed(Topic::OlderVersion);
    }

    fn has_marks(&self) -> bool {
        let team = &self.team_settings;
        let is_noted_in_team = team.members.is_empty() || team.employment_since.is_some();
        self.settings.employment_since.is_some() && is_noted_in_team
    }

    /// Notes in the settings and in the team that `employment.json` holds the facts, so that the next
    /// save of an older version is noticed.
    fn note_marks(&mut self) {
        let today = self.now.date();
        if self.settings.employment_since.is_none() {
            let saved = self.change_settings(Changer::App, |settings| {
                settings.employment_since = Some(today);
            });
            if let Err(e) = &saved {
                self.warn_settings_not_saved(e);
            }
        }
        let team = &self.team_settings;
        if !team.members.is_empty() && team.employment_since.is_none() {
            let line = (Topic::TeamSettings, "Failed to save team settings");
            self.change_team(Changer::App, line, |team| {
                team.employment_since = Some(today);
            });
        }
        if self.has_marks() {
            self.pensum.is_new_file = false;
        }
    }
}
