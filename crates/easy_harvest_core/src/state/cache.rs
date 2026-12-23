use serde::{Deserialize, Serialize};

use crate::models::ProjectAssignment;
use crate::time::Timestamp;

/// Cache entries older than this many seconds are stale.
const TTL_SECONDS: i64 = 24 * 60 * 60;

fn is_fresh(fetched_at: Timestamp, now: Timestamp) -> bool {
    now.seconds_since(fetched_at) < TTL_SECONDS
}

/// Cached list of project assignments with a 24-hour TTL.
///
/// The cache lives at `<data_dir>/cache/project_assignments.json`.
///
/// # Typical usage
///
/// ```ignore
/// let assignments = match store::cache::load_projects(&data_dir) {
///     Some(c) if c.is_valid(&owner, now) => c.assignments,
///     _ => {
///         let fresh = client.list_all_my_project_assignments().await?;
///         let cache = ProjectCache::new(fresh.clone(), owner, now);
///         store::cache::save_projects(&cache, &data_dir).ok();
///         fresh
///     }
/// };
/// ```
#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectCache {
    pub assignments: Vec<ProjectAssignment>,
    pub fetched_at: Timestamp,
    /// Missing in the files of versions before 1.14.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<CacheOwner>,
}

/// Whose assignments a cache holds. Computers with the same data folder can use different accounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheOwner {
    pub account_id: String,
    pub user_id: i64,
}

impl ProjectCache {
    /// Create a new cache of `owner` stamped with `now`.
    pub fn new(assignments: Vec<ProjectAssignment>, owner: CacheOwner, now: Timestamp) -> Self {
        Self {
            assignments,
            fetched_at: now,
            owner: Some(owner),
        }
    }

    /// Returns `true` if the cache is of `owner` and younger than 24 hours at `now`.
    pub fn is_valid(&self, owner: &CacheOwner, now: Timestamp) -> bool {
        self.is_of(owner) && is_fresh(self.fetched_at, now)
    }

    /// Whether the cache is of `owner`; `false` when it does not say whose it is.
    pub fn is_of(&self, owner: &CacheOwner) -> bool {
        self.owner.as_ref() == Some(owner)
    }
}

/// Sample cache contents for the tests of this crate and, with feature `test-utils`, of
/// dependent crates.
#[cfg(any(test, feature = "test-utils"))]
pub mod test_data {
    use super::CacheOwner;
    use crate::models::{ClientRef, ProjectAssignment, ProjectRef, ProjectTaskAssignment, TaskRef};

    /// User 1 of the account "1".
    pub fn owner() -> CacheOwner {
        CacheOwner {
            account_id: "1".into(),
            user_id: 1,
        }
    }

    /// One active assignment: project "Alpha" of client "Acme" with the billable task "Dev".
    pub fn assignments() -> Vec<ProjectAssignment> {
        vec![ProjectAssignment {
            id: 1,
            project: ProjectRef {
                id: 10,
                name: "Alpha".into(),
                code: None,
            },
            client: ClientRef {
                id: 20,
                name: "Acme".into(),
            },
            is_active: true,
            is_project_manager: false,
            budget: None,
            task_assignments: vec![ProjectTaskAssignment {
                id: 100,
                task: TaskRef {
                    id: 200,
                    name: "Dev".into(),
                },
                is_active: true,
                billable: Some(true),
            }],
        }]
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::test_data::{assignments as dummy_assignments, owner};
    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_unix_seconds(seconds).unwrap()
    }

    #[test]
    fn test_new_cache_is_stamped_with_now_and_valid() {
        let cache = ProjectCache::new(dummy_assignments(), owner(), at(1_000_000));
        assert_eq!(cache.fetched_at, at(1_000_000));
        assert!(cache.is_valid(&owner(), at(1_000_000)));
    }

    #[test]
    fn test_cache_freshness_boundary_is_exactly_24_hours() {
        let cache = ProjectCache::new(dummy_assignments(), owner(), at(1_000_000));
        assert!(cache.is_valid(&owner(), at(1_000_000 + 86_399)));
        assert!(!cache.is_valid(&owner(), at(1_000_000 + 86_400)));
    }

    #[test]
    fn test_stale_cache_is_invalid() {
        let cache = ProjectCache::new(dummy_assignments(), owner(), at(0));
        assert!(!cache.is_valid(&owner(), at(1_000_000)));
    }

    #[test]
    fn test_only_the_owner_can_use_a_cache() {
        let now = at(1_000_000);
        let mut cache = ProjectCache::new(dummy_assignments(), owner(), now);
        let other_user = CacheOwner {
            user_id: 2,
            ..owner()
        };
        let other_account = CacheOwner {
            account_id: "2".into(),
            ..owner()
        };
        assert!(!cache.is_valid(&other_user, now) && !cache.is_valid(&other_account, now));
        cache.owner = None;
        assert!(!cache.is_valid(&owner(), now));
    }
}
