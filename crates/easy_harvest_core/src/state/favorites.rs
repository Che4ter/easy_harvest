use crate::search::{Search, SearchText};
use serde::{Deserialize, Serialize};

use crate::models::ProjectAssignment;

// ---------------------------------------------------------------------------
// Stored data
// ---------------------------------------------------------------------------

/// Per project+task usage record.  Serialised into `favorites.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct UsageEntry {
    pub project_id: i64,
    pub task_id: i64,
    /// Says nothing. It stays in the file because v1.13.0 cannot read an entry without it.
    is_pinned: bool,
    pub use_count: u32,
}

/// Usage frequency store, persisted at `<data_dir>/favorites.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Favorites {
    entries: Vec<UsageEntry>,
}

// ---------------------------------------------------------------------------
// Display-ready output
// ---------------------------------------------------------------------------

/// A fully resolved, display-ready entry for the project/task picker.
///
/// Produced by [`Favorites::sorted_options`], sorted so that:
/// 1. Used entries come first (by `use_count` desc, then alphabetical).
/// 2. Never-used entries last (alphabetical).
#[derive(Debug, Clone)]
pub struct ProjectOption {
    pub project_id: i64,
    pub task_id: i64,
    pub client_name: String,
    pub project_name: String,
    pub task_name: String,
    pub use_count: u32,
    /// Pre-formatted for search: `"ClientName > ProjectName — TaskName"`.
    pub search_text: String,
    /// Lowercase of `search_text`, pre-computed for the order of the suggestions.
    pub search_text_lower: String,
    /// `search_text` made ready for a [`Search`], so that no key press does it again.
    pub search: SearchText,
}

impl ProjectOption {
    /// Whether `search` finds the search text: every word, in any order, whatever its case and
    /// accents. An empty one matches everything.
    pub fn matches_query(&self, search: &Search) -> bool {
        search.matches(&self.search)
    }
}

// ---------------------------------------------------------------------------
// Favorites impl
// ---------------------------------------------------------------------------

impl Favorites {
    fn find_mut(&mut self, project_id: i64, task_id: i64) -> Option<&mut UsageEntry> {
        self.entries
            .iter_mut()
            .find(|e| e.project_id == project_id && e.task_id == task_id)
    }

    /// Record a booking — increments `use_count` for the given project+task.
    /// Creates a new entry if none exists yet.
    pub fn record_use(&mut self, project_id: i64, task_id: i64) {
        if let Some(e) = self.find_mut(project_id, task_id) {
            e.use_count += 1;
        } else {
            self.entries.push(UsageEntry {
                project_id,
                task_id,
                is_pinned: false,
                use_count: 1,
            });
        }
    }

    /// Return all active project+task combos as sorted [`ProjectOption`]s.
    ///
    /// Only active project assignments and active task assignments are included.
    pub fn sorted_options(&self, assignments: &[ProjectAssignment]) -> Vec<ProjectOption> {
        let mut options: Vec<ProjectOption> = assignments
            .iter()
            .filter(|pa| pa.is_active)
            .flat_map(|pa| {
                pa.task_assignments
                    .iter()
                    .filter(|ta| ta.is_active)
                    .map(move |ta| {
                        let usage = self
                            .entries
                            .iter()
                            .find(|e| e.project_id == pa.project.id && e.task_id == ta.task.id);

                        let search_text = format!(
                            "{} > {} — {}",
                            pa.client.name, pa.project.name, ta.task.name
                        );
                        let search_text_lower = search_text.to_lowercase();
                        let search = SearchText::new([search_text.as_str()]);

                        ProjectOption {
                            project_id: pa.project.id,
                            task_id: ta.task.id,
                            client_name: pa.client.name.clone(),
                            project_name: pa.project.name.clone(),
                            task_name: ta.task.name.clone(),
                            use_count: usage.map_or(0, |e| e.use_count),
                            search_text,
                            search_text_lower,
                            search,
                        }
                    })
            })
            .collect();

        options.sort_by(|a, b| {
            // Higher use_count first
            b.use_count
                .cmp(&a.use_count)
                // Alphabetical tiebreak
                .then_with(|| a.search_text.cmp(&b.search_text))
        });

        options
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ClientRef, ProjectRef, ProjectTaskAssignment, TaskRef};

    fn make_assignments() -> Vec<ProjectAssignment> {
        vec![
            ProjectAssignment {
                id: 1,
                project: ProjectRef {
                    id: 10,
                    name: "Website".into(),
                    code: None,
                },
                client: ClientRef {
                    id: 1,
                    name: "Acme".into(),
                },
                is_active: true,
                is_project_manager: false,
                budget: None,
                task_assignments: vec![
                    ProjectTaskAssignment {
                        id: 100,
                        task: TaskRef {
                            id: 200,
                            name: "Backend".into(),
                        },
                        is_active: true,
                        billable: Some(true),
                    },
                    ProjectTaskAssignment {
                        id: 101,
                        task: TaskRef {
                            id: 201,
                            name: "Frontend".into(),
                        },
                        is_active: true,
                        billable: Some(true),
                    },
                ],
            },
            ProjectAssignment {
                id: 2,
                project: ProjectRef {
                    id: 11,
                    name: "App".into(),
                    code: None,
                },
                client: ClientRef {
                    id: 2,
                    name: "Beta Corp".into(),
                },
                is_active: true,
                is_project_manager: false,
                budget: None,
                task_assignments: vec![ProjectTaskAssignment {
                    id: 102,
                    task: TaskRef {
                        id: 202,
                        name: "Dev".into(),
                    },
                    is_active: true,
                    billable: Some(true),
                }],
            },
        ]
    }

    #[test]
    fn test_record_use_creates_entry() {
        let mut fav = Favorites::default();
        fav.record_use(10, 200);
        assert_eq!(fav.entries[0].use_count, 1);
        assert_eq!(fav.entries[0].project_id, 10);
    }

    #[test]
    fn test_record_use_increments_count() {
        let mut fav = Favorites::default();
        fav.record_use(10, 200);
        fav.record_use(10, 200);
        fav.record_use(10, 200);
        assert_eq!(fav.entries[0].use_count, 3);
    }

    /// No version could set a pin, so it counts for nothing. The key stays in the file: v1.13.0
    /// takes a file without it for a damaged one.
    #[test]
    fn a_pin_in_a_file_is_kept_and_changes_no_order() {
        let mut file = serde_json::json!({"entries": [
            {"project_id": 10, "task_id": 200, "is_pinned": true, "use_count": 1},
            {"project_id": 11, "task_id": 202, "is_pinned": false, "use_count": 2},
        ]});
        let mut fav: Favorites = serde_json::from_value(file.clone()).unwrap();
        let opts = fav.sorted_options(&make_assignments());
        let names: Vec<&str> = opts.iter().map(|o| o.task_name.as_str()).collect();
        assert_eq!(names, ["Dev", "Backend", "Frontend"]);

        assert_eq!(serde_json::to_value(&fav).unwrap(), file);
        fav.record_use(10, 201);
        let added = serde_json::json!(
            {"project_id": 10, "task_id": 201, "is_pinned": false, "use_count": 1}
        );
        file["entries"].as_array_mut().unwrap().push(added);
        assert_eq!(serde_json::to_value(&fav).unwrap(), file);
    }

    #[test]
    fn test_sorted_options_use_count_before_alphabetical() {
        let assignments = make_assignments();
        let mut fav = Favorites::default();
        // "Dev" used twice; "Frontend" used once
        fav.record_use(11, 202);
        fav.record_use(11, 202);
        fav.record_use(10, 201);

        let opts = fav.sorted_options(&assignments);
        // Dev (count=2) should come before Frontend (count=1)
        let dev_pos = opts.iter().position(|o| o.task_name == "Dev").unwrap();
        let fe_pos = opts.iter().position(|o| o.task_name == "Frontend").unwrap();
        assert!(dev_pos < fe_pos);
    }

    #[test]
    fn test_sorted_options_alphabetical_for_unused() {
        let assignments = make_assignments();
        let fav = Favorites::default();
        let opts = fav.sorted_options(&assignments);
        // All use_count=0 → alphabetical by search_text
        let texts: Vec<&str> = opts.iter().map(|o| o.search_text.as_str()).collect();
        let mut sorted = texts.clone();
        sorted.sort_unstable();
        assert_eq!(texts, sorted);
    }

    #[test]
    fn test_matches_query_case_insensitive() {
        let opt = ProjectOption {
            project_id: 10,
            task_id: 200,
            client_name: "Acme".into(),
            project_name: "Website".into(),
            task_name: "Backend".into(),
            use_count: 0,
            search_text: "Acme > Website — Backend".into(),
            search_text_lower: "acme > website — backend".into(),
            search: SearchText::new(["Acme > Website — Backend"]),
        };
        assert!(opt.matches_query(&Search::new("acme")));
        assert!(opt.matches_query(&Search::new("BACKEND")));
        assert!(opt.matches_query(&Search::new("")));
        assert!(!opt.matches_query(&Search::new("xyz")));
    }

    #[test]
    fn test_inactive_assignments_excluded() {
        let mut assignments = make_assignments();
        assignments[0].is_active = false;

        let fav = Favorites::default();
        let opts = fav.sorted_options(&assignments);
        // Only the second project's tasks should appear
        assert!(opts.iter().all(|o| o.project_id == 11));
    }

    #[test]
    fn test_inactive_task_assignment_excluded() {
        // Project is active, but one of its task assignments is inactive.
        // Only the active task should appear in sorted_options.
        let mut assignments = make_assignments();
        assignments[0].task_assignments[1].is_active = false; // deactivate "Frontend"

        let fav = Favorites::default();
        let opts = fav.sorted_options(&assignments);
        assert!(
            opts.iter().all(|o| o.task_name != "Frontend"),
            "inactive task assignment must be excluded"
        );
        assert!(
            opts.iter().any(|o| o.task_name == "Backend"),
            "active task must still appear"
        );
    }

    #[test]
    fn test_matches_query_multi_token_all_must_match() {
        let opt = ProjectOption {
            project_id: 10,
            task_id: 200,
            client_name: "Acme".into(),
            project_name: "Website".into(),
            task_name: "Backend".into(),
            use_count: 0,
            search_text: "Acme > Website — Backend".into(),
            search_text_lower: "acme > website — backend".into(),
            search: SearchText::new(["Acme > Website — Backend"]),
        };
        // Both tokens present → match.
        assert!(opt.matches_query(&Search::new("acme backend")));
        // Only one of two tokens present → no match.
        assert!(!opt.matches_query(&Search::new("acme xyz")));
        // Three tokens, all present → match.
        assert!(opt.matches_query(&Search::new("acme website backend")));
    }

    #[test]
    fn test_matches_query_partial_substring() {
        let opt = ProjectOption {
            project_id: 10,
            task_id: 200,
            client_name: "Acme".into(),
            project_name: "Website".into(),
            task_name: "Backend".into(),
            use_count: 0,
            search_text: "Acme > Website — Backend".into(),
            search_text_lower: "acme > website — backend".into(),
            search: SearchText::new(["Acme > Website — Backend"]),
        };
        // Partial / substring match is supported.
        assert!(opt.matches_query(&Search::new("acm")));
        assert!(opt.matches_query(&Search::new("ack"))); // "Backend" contains "ack"
        assert!(!opt.matches_query(&Search::new("acmez"))); // no match when substring not present
    }
}
