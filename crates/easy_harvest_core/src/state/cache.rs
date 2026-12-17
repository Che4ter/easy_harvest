use serde::{Deserialize, Serialize};

use crate::models::{ProjectAssignment, User};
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
///     Some(c) if c.is_valid(now) => c.assignments,
///     _ => {
///         let fresh = client.list_all_my_project_assignments().await?;
///         store::cache::save_projects(&ProjectCache::new(fresh.clone(), now), &data_dir).ok();
///         fresh
///     }
/// };
/// ```
#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectCache {
    pub assignments: Vec<ProjectAssignment>,
    pub fetched_at: Timestamp,
}

impl ProjectCache {
    /// Create a new cache stamped with `now`.
    pub fn new(assignments: Vec<ProjectAssignment>, now: Timestamp) -> Self {
        Self {
            assignments,
            fetched_at: now,
        }
    }

    /// Returns `true` if the cache is younger than 24 hours at `now`.
    pub fn is_valid(&self, now: Timestamp) -> bool {
        is_fresh(self.fetched_at, now)
    }
}

/// Cached company user directory (`GET /v2/users`) with a 24-hour TTL.
///
/// Only populated for accounts with Harvest Administrator access — the
/// underlying endpoint 403s otherwise. Lives at
/// `<data_dir>/cache/company_users.json`.
#[derive(Debug, Serialize, Deserialize)]
pub struct UserDirectoryCache {
    pub users: Vec<User>,
    pub fetched_at: Timestamp,
}

impl UserDirectoryCache {
    /// Create a new cache stamped with `now`.
    pub fn new(users: Vec<User>, now: Timestamp) -> Self {
        Self {
            users,
            fetched_at: now,
        }
    }

    /// Returns `true` if the cache is younger than 24 hours at `now`.
    pub fn is_valid(&self, now: Timestamp) -> bool {
        is_fresh(self.fetched_at, now)
    }
}

/// Sample cache contents for the tests of this crate and, with feature `test-utils`, of
/// dependent crates.
#[cfg(any(test, feature = "test-utils"))]
pub mod test_data {
    use crate::models::{
        ClientRef, ProjectAssignment, ProjectRef, ProjectTaskAssignment, TaskRef, User,
    };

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

    /// One active user, Ada Lovelace (`ada@example.com`).
    pub fn users() -> Vec<User> {
        vec![User {
            id: 1,
            first_name: "Ada".into(),
            last_name: "Lovelace".into(),
            email: "ada@example.com".into(),
            weekly_capacity: Some(144_000),
            is_admin: false,
            is_active: true,
        }]
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::test_data::{assignments as dummy_assignments, users as dummy_users};
    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_unix_seconds(seconds).unwrap()
    }

    #[test]
    fn test_new_cache_is_stamped_with_now_and_valid() {
        let cache = ProjectCache::new(dummy_assignments(), at(1_000_000));
        assert_eq!(cache.fetched_at, at(1_000_000));
        assert!(cache.is_valid(at(1_000_000)));
    }

    #[test]
    fn test_cache_freshness_boundary_is_exactly_24_hours() {
        let cache = ProjectCache::new(dummy_assignments(), at(1_000_000));
        assert!(cache.is_valid(at(1_000_000 + 86_399)));
        assert!(!cache.is_valid(at(1_000_000 + 86_400)));
    }

    #[test]
    fn test_stale_cache_is_invalid() {
        let cache = ProjectCache::new(dummy_assignments(), at(0));
        assert!(!cache.is_valid(at(1_000_000)));
    }

    #[test]
    fn test_new_user_directory_cache_is_stamped_with_now_and_valid() {
        let cache = UserDirectoryCache::new(dummy_users(), at(2_000_000));
        assert_eq!(cache.fetched_at, at(2_000_000));
        assert!(cache.is_valid(at(2_000_000)));
    }

    #[test]
    fn test_user_directory_cache_freshness_boundary_is_exactly_24_hours() {
        let cache = UserDirectoryCache::new(dummy_users(), at(2_000_000));
        assert!(cache.is_valid(at(2_000_000 + 86_399)));
        assert!(!cache.is_valid(at(2_000_000 + 86_400)));
    }

    #[test]
    fn test_stale_user_directory_cache_is_invalid() {
        let cache = UserDirectoryCache::new(dummy_users(), at(0));
        assert!(!cache.is_valid(at(2_000_000)));
    }
}
