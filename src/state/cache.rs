use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::harvest::models::{ProjectAssignment, User};
use crate::time::Timestamp;

/// Cache entries older than this many seconds are stale.
const TTL_SECONDS: i64 = 24 * 60 * 60;

/// The one wall-clock read of this module; it moves behind the clock in Task 22.
fn clock_read() -> Timestamp {
    Timestamp::from_chrono(chrono::Utc::now())
}

fn is_fresh(fetched_at: Timestamp) -> bool {
    clock_read().seconds_since(fetched_at) < TTL_SECONDS
}

/// Cached list of project assignments with a 24-hour TTL.
///
/// The cache lives at `<data_dir>/cache/project_assignments.json`.
///
/// # Typical usage
///
/// ```ignore
/// let assignments = match ProjectCache::load(&data_dir) {
///     Some(c) if c.is_valid() => c.assignments,
///     _ => {
///         let fresh = client.list_all_my_project_assignments().await?;
///         ProjectCache::new(fresh.clone()).save(&data_dir).ok();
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
    /// Create a new cache stamped with the current UTC time.
    pub fn new(assignments: Vec<ProjectAssignment>) -> Self {
        Self {
            assignments,
            fetched_at: clock_read(),
        }
    }

    /// Returns `true` if the cache is younger than 24 hours.
    pub fn is_valid(&self) -> bool {
        is_fresh(self.fetched_at)
    }

    /// Load from disk.  Returns `None` if the file is missing or cannot be parsed.
    pub fn load(data_dir: &Path) -> Option<Self> {
        let path = data_dir.join("cache").join("project_assignments.json");
        super::io::load_json(&path).into_parts().0
    }

    /// Persist to `<data_dir>/cache/project_assignments.json`.
    ///
    /// # Errors
    ///
    /// - Returns [`super::StoreError::Write`] from creating the directory or the atomic write of the file, or [`super::StoreError::Serialize`] when the value cannot be turned into JSON.
    pub fn save(&self, data_dir: &Path) -> Result<(), super::StoreError> {
        let dir = data_dir.join("cache");
        super::io::create_dir(&dir)?;
        let path = dir.join("project_assignments.json");
        let json = super::io::to_json(&path, self)?;
        super::io::atomic_write(&path, &json)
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
    /// Create a new cache stamped with the current UTC time.
    pub fn new(users: Vec<User>) -> Self {
        Self {
            users,
            fetched_at: clock_read(),
        }
    }

    /// Returns `true` if the cache is younger than 24 hours.
    pub fn is_valid(&self) -> bool {
        is_fresh(self.fetched_at)
    }

    /// Load from disk.  Returns `None` if the file is missing or cannot be parsed.
    pub fn load(data_dir: &Path) -> Option<Self> {
        let path = data_dir.join("cache").join("company_users.json");
        super::io::load_json(&path).into_parts().0
    }

    /// Persist to `<data_dir>/cache/company_users.json`.
    ///
    /// # Errors
    ///
    /// - Returns [`super::StoreError::Write`] from creating the directory or the atomic write of the file, or [`super::StoreError::Serialize`] when the value cannot be turned into JSON.
    pub fn save(&self, data_dir: &Path) -> Result<(), super::StoreError> {
        let dir = data_dir.join("cache");
        super::io::create_dir(&dir)?;
        let path = dir.join("company_users.json");
        let json = super::io::to_json(&path, self)?;
        super::io::atomic_write(&path, &json)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harvest::models::{ClientRef, ProjectRef, ProjectTaskAssignment, TaskRef};

    fn dummy_assignments() -> Vec<ProjectAssignment> {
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

    #[test]
    fn test_new_cache_is_valid() {
        let cache = ProjectCache::new(dummy_assignments());
        assert!(cache.is_valid());
    }

    #[test]
    fn test_stale_cache_is_invalid() {
        let mut cache = ProjectCache::new(dummy_assignments());
        // Far older than the TTL.
        cache.fetched_at = Timestamp::from_unix_seconds(0).unwrap();
        assert!(!cache.is_valid());
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ProjectCache::new(dummy_assignments());
        cache.save(dir.path()).expect("save failed");

        let loaded = ProjectCache::load(dir.path()).expect("load returned None");
        assert_eq!(loaded.assignments.len(), 1);
        assert_eq!(loaded.assignments[0].project.name, "Alpha");
        assert!(loaded.is_valid());
    }

    #[test]
    fn test_load_returns_none_for_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(ProjectCache::load(dir.path()).is_none());
    }

    fn dummy_users() -> Vec<User> {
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

    #[test]
    fn test_new_user_directory_cache_is_valid() {
        let cache = UserDirectoryCache::new(dummy_users());
        assert!(cache.is_valid());
    }

    #[test]
    fn test_stale_user_directory_cache_is_invalid() {
        let mut cache = UserDirectoryCache::new(dummy_users());
        cache.fetched_at = Timestamp::from_unix_seconds(0).unwrap();
        assert!(!cache.is_valid());
    }

    #[test]
    fn test_user_directory_cache_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = UserDirectoryCache::new(dummy_users());
        cache.save(dir.path()).expect("save failed");

        let loaded = UserDirectoryCache::load(dir.path()).expect("load returned None");
        assert_eq!(loaded.users.len(), 1);
        assert_eq!(loaded.users[0].email, "ada@example.com");
        assert!(loaded.is_valid());
    }

    #[test]
    fn test_user_directory_cache_load_returns_none_for_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(UserDirectoryCache::load(dir.path()).is_none());
    }
}
