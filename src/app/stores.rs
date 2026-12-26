//! Reading and saving the stores of the data folder on behalf of the pages.

use crate::app::Notices;
use crate::app::Topic;
use crate::app::pensum::{Beside, BesideProblem, Changer};
use std::path::Path;

use super::{
    BillablePageState, EasyHarvest, Favorites, OvertimeAdjustmentStore, ProjectTrackingPageState,
    Templates, VacationPageState, WorkDayStore,
};
use easy_harvest_core::state::employment::Employments;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_store::io::{CorruptFile, LoadProblem};
use easy_harvest_store::tracked::Stored;
use easy_harvest_store::{NotTakenOver, StoreError, Tracked};

#[cfg(test)]
mod tests;

/// Notes in the log that a file was not looked at again. It says nothing new then, and the save will
/// report it.
pub(super) fn note_not_taken_over(result: Result<(), NotTakenOver>) {
    if let Err(e) = result {
        tracing::debug!(error = %e, "nothing was taken over from a file");
    }
}

/// Saves what `whose` change was in `store`; when its file was corrupt, `notices` names the backup.
///
/// # Errors
///
/// As [`Tracked::save`]: nothing was written, and `store` still holds the change.
pub(super) fn save_store<T: Stored>(
    store: &mut Tracked<T>,
    whose: Changer,
    data_dir: &Path,
    notices: &mut Notices,
) -> Result<(), StoreError> {
    note_saved(store.save(data_dir), whose, notices)
}

/// [`save_store`] when the user has asked for a new file.
///
/// # Errors
///
/// As [`Tracked::save_anew`]: nothing was written.
pub(super) fn save_store_anew<T: Stored>(
    store: &mut Tracked<T>,
    whose: Changer,
    data_dir: &Path,
    notices: &mut Notices,
) -> Result<(), StoreError> {
    note_saved(store.save_anew(data_dir), whose, notices)
}

fn note_saved(
    saved: Result<Option<CorruptFile>, StoreError>,
    whose: Changer,
    notices: &mut Notices,
) -> Result<(), StoreError> {
    let corrupt = saved.inspect_err(|e| notices.note_refusal(e, whose))?;
    notices.add_problems(corrupt.map(LoadProblem::Corrupt));
    Ok(())
}

/// The files with facts of a folder that cannot be used, by what their loads said.
pub(super) fn problems_beside(
    adjustments: Option<&LoadProblem>,
    team: Option<&LoadProblem>,
) -> impl Iterator<Item = BesideProblem> {
    let of = |file, problem: Option<&LoadProblem>| problem.map(|why| BesideProblem::new(file, why));
    let adjustments = of(Beside::Adjustments, adjustments);
    adjustments.into_iter().chain(of(Beside::Team, team))
}

impl EasyHarvest {
    /// The one way a store changes: the `change`, whose it is, is made on a copy, which is saved and only then takes
    /// the place of the one in memory. After an error the store stays as it was, and the banner
    /// has the line "`what`: cause" about `topic`, which goes with the next save that works.
    /// Returns whether it was saved.
    pub(super) fn change_store<T: Stored + Clone>(
        &mut self,
        whose: Changer,
        store: fn(&mut Self) -> &mut Tracked<T>,
        (topic, what): (Topic, &str),
        change: impl FnOnce(&mut T),
    ) -> bool {
        let mut next = store(self).clone();
        change(&mut next);
        let saved = save_store(&mut next, whose, &self.settings.data_dir, &mut self.notices);
        self.note_outcome(topic, what, &saved);
        let is_saved = saved.is_ok();
        if is_saved {
            *store(self) = next;
        }
        is_saved
    }

    /// The files from which this app has read facts. When one of them is missing now, it is away.
    pub(super) fn read_files_with_facts(&self) -> Vec<&'static str> {
        let has_seen_facts = self.pensum.facts.as_ref().is_ok_and(Tracked::has_seen_file);
        let files = [
            (Employments::FILE_NAME, has_seen_facts),
            (TeamSettings::FILE_NAME, self.team_settings.has_seen_file()),
            (
                OvertimeAdjustmentStore::FILE_NAME,
                self.overtime_adjustments.has_seen_file(),
            ),
        ];
        let read = files.into_iter().filter(|(_, has_seen)| *has_seen);
        read.map(|(name, _)| name).collect()
    }

    /// [`Self::change_store`] for the templates, whose overflow list follows. A question about one
    /// closes: it names a place, and the save can take in the list of another computer.
    pub(super) fn change_templates(&mut self, change: impl FnOnce(&mut Templates)) -> bool {
        self.close_template_question();
        let line = (Topic::Templates, "Failed to save templates");
        let is_saved = self.change_store(Changer::User, |app| &mut app.templates, line, change);
        self.refresh_template_overflow();
        is_saved
    }

    /// Replace every folder-backed store except the facts with the one read from `dir`
    /// and append a banner for any file that could not be used. The facts need these stores
    /// and the settings; the caller loads it afterwards, before anything is saved.
    pub(super) fn reload_stores_from(&mut self, dir: &Path) {
        let mut problems = Vec::new();
        let (store, problem) =
            WorkDayStore::load(dir, self.current_date.year(), self.current_date.month());
        self.show_opened_month(store, problem.is_some());
        problems.extend(problem);
        let (favorites, problem) = Tracked::<Favorites>::load(dir);
        self.favorites = favorites;
        problems.extend(problem);
        let (templates, problem) = Tracked::<Templates>::load(dir);
        self.set_templates(templates);
        problems.extend(problem);
        // Clear stale API-fetched data
        self.forget_assignments();
        self.entries.clear();
        self.day_loaded = None;
        self.vacation = VacationPageState {
            // It goes on; a change of the account has already cleared it.
            booking: self.vacation.booking,
            ..VacationPageState::new(self.current_date.year())
        };
        self.billable = BillablePageState::new(self.current_date.year());
        let (project_tracking, found) =
            ProjectTrackingPageState::new(dir, self.current_date.year());
        self.project_tracking = ProjectTrackingPageState {
            search: std::mem::take(&mut self.project_tracking.search),
            ..project_tracking
        };
        problems.extend(found);
        self.empty_overtime();
        // What is typed about a year is meant for the figures of the old folder.
        self.empty_carryover_form();
        // Forms, typed days and figures of members are about the people of the old folder.
        self.adjustment_forms.clear();
        self.team.first_work_day_inputs.clear();
        self.team.stats.clear();
        let (overtime_adjustments, problem) = Tracked::<OvertimeAdjustmentStore>::load(dir);
        self.overtime_adjustments = overtime_adjustments;
        let (team_settings, team_problem) = Tracked::<TeamSettings>::load(dir);
        self.team_settings = team_settings;
        self.pensum
            .set_beside(problems_beside(problem.as_ref(), team_problem.as_ref()));
        problems.extend(problem);
        problems.extend(team_problem);
        self.notices.add_problems(problems);
    }
}
