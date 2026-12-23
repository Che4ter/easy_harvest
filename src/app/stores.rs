//! Reading and saving the stores of the data folder on behalf of the pages.

use std::path::Path;

use super::{
    BillablePageState, EasyHarvest, ProjectTrackingPageState, VacationPageState, WorkDayStore,
    append_problem_banner,
};
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::tracked::Stored;
use easy_harvest_store::{self as store, StoreError, Tracked};

/// Saves what changed in `store`; when its file was corrupt, `banner` names the backup.
///
/// # Errors
///
/// As [`Tracked::save`]: nothing was written, and `store` still holds the change.
pub(super) fn save_store<T: Stored>(
    store: &mut Tracked<T>,
    data_dir: &Path,
    banner: &mut Option<String>,
) -> Result<(), StoreError> {
    let corrupt = store.save(data_dir)?;
    append_problem_banner(banner, corrupt.map(LoadProblem::Corrupt));
    Ok(())
}

impl EasyHarvest {
    /// Saves the templates and rebuilds their overflow list, also after a failure; the banner
    /// says why nothing was saved.
    pub(super) fn save_templates_or_warn(&mut self) {
        if let Err(e) = save_store(
            &mut self.templates,
            &self.settings.data_dir,
            &mut self.error_banner,
        ) {
            self.error_banner = Some(format!("Failed to save templates: {e}"));
        }
        self.refresh_template_overflow();
    }

    /// Replace every folder-backed store except the pensum history with the one read from `dir`
    /// and append a banner for any file that could not be used. The history needs these stores
    /// and the settings; the caller loads it afterwards, before anything is saved.
    pub(super) fn reload_stores_from(&mut self, dir: &Path) {
        let mut problems = Vec::new();
        let (store, problem) =
            WorkDayStore::load(dir, self.current_date.year(), self.current_date.month());
        self.work_day_store = store;
        problems.extend(problem);
        let (favorites, problem) = store::favorites::load(dir);
        self.favorites = favorites;
        problems.extend(problem);
        let (templates, problem) = store::templates::load(dir);
        self.set_templates(templates);
        problems.extend(problem);
        // Clear stale API-fetched data
        self.forget_assignments();
        self.entries.clear();
        self.vacation = VacationPageState {
            // It goes on; a change of the account has already cleared it.
            booking: self.vacation.booking,
            ..VacationPageState::new(self.current_date.year())
        };
        self.billable = BillablePageState::new(self.current_date.year());
        let (project_tracking, found) =
            ProjectTrackingPageState::new(dir, self.current_date.year(), self.now.date());
        self.project_tracking = ProjectTrackingPageState {
            search: std::mem::take(&mut self.project_tracking.search),
            ..project_tracking
        };
        problems.extend(found);
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        let (overtime_adjustments, problem) = store::overtime_adjustments::load(dir);
        self.overtime_adjustments = overtime_adjustments;
        problems.extend(problem);
        self.overtime_adj_form = None;
        let (team_settings, problem) = store::team::load(dir);
        self.team_settings = team_settings;
        problems.extend(problem);
        append_problem_banner(&mut self.error_banner, problems);
    }
}
