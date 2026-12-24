//! The project assignments the booking pages list.

use super::tasks::{load_project_cache, save_project_cache};
use super::{EasyHarvest, ProjectCache};
use easy_harvest_core::models::ProjectAssignment;
use easy_harvest_core::state::cache::CacheOwner;
use easy_harvest_core::time::Timestamp;
use easy_harvest_harvest::client::HarvestClient;

#[cfg(test)]
mod tests;

/// What came of asking Harvest for the project assignments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum AssignmentsLoad {
    /// There is no answer yet.
    #[default]
    Waiting,
    /// The assignments are those of the last answer.
    Loaded,
    /// They could not be loaded, for this reason.
    Failed(String),
}

/// The project assignments of `owner`: the cache first (24-hour TTL) unless `force`, else Harvest,
/// whose answer is cached again. The cache is read and written on the blocking pool, and not at all
/// without a known `owner`.
pub(super) async fn from_cache_or_api(
    client: HarvestClient,
    data_dir: std::path::PathBuf,
    owner: Option<CacheOwner>,
    now: Timestamp,
    force: bool,
) -> Result<Vec<ProjectAssignment>, String> {
    if !force
        && let Some(owner) = &owner
        && let Some(cache) = load_project_cache(data_dir.clone()).await
        && cache.is_valid(owner, now)
    {
        return Ok(cache.assignments);
    }
    let assignments = client
        .list_all_my_project_assignments()
        .await
        .map_err(|e| super::report(&e))?;
    if let Some(owner) = owner {
        let cache = ProjectCache::new(assignments.clone(), owner, now);
        save_project_cache(cache, data_dir).await;
    }
    Ok(assignments)
}

impl EasyHarvest {
    /// Forgets the assignments and the lists made of them, until Harvest answers again.
    pub(super) fn forget_assignments(&mut self) {
        self.assignments.clear();
        self.assignments_load = AssignmentsLoad::Waiting;
        self.recompute_project_options();
        self.recompute_task_list();
    }

    /// Why there is no task to choose; `None` when there is one.
    pub(crate) fn missing_tasks(&self) -> Option<String> {
        if !self.settings_form.cached_task_list.is_empty() {
            return None;
        }
        Some(match &self.assignments_load {
            AssignmentsLoad::Waiting => "Loading your tasks from Harvest…".to_owned(),
            AssignmentsLoad::Loaded => {
                "No projects are assigned to you in Harvest. Ask your project lead.".to_owned()
            }
            AssignmentsLoad::Failed(why) => format!("The tasks could not be loaded: {why}"),
        })
    }
}
