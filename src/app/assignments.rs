//! The project assignments the booking pages list.

use super::ProjectCache;
use super::tasks::{load_project_cache, save_project_cache};
use easy_harvest_core::models::ProjectAssignment;
use easy_harvest_core::time::Timestamp;
use easy_harvest_harvest::client::HarvestClient;

/// The project assignments: the cache first (24-hour TTL) unless `force`, else Harvest, whose answer
/// is cached again. The cache is read and written on the blocking pool.
pub(super) async fn from_cache_or_api(
    client: HarvestClient,
    data_dir: std::path::PathBuf,
    now: Timestamp,
    force: bool,
) -> Result<Vec<ProjectAssignment>, String> {
    if !force
        && let Some(cache) = load_project_cache(data_dir.clone()).await
        && cache.is_valid(now)
    {
        return Ok(cache.assignments);
    }
    let assignments = client
        .list_all_my_project_assignments()
        .await
        .map_err(|e| super::report(&e))?;
    save_project_cache(ProjectCache::new(assignments.clone(), now), data_dir).await;
    Ok(assignments)
}
