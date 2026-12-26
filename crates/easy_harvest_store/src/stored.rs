//! The stores that are a whole file of the data folder each, loaded with `Tracked::load`.

use super::tracked::Stored;
use easy_harvest_core::state::favorites::Favorites;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::project_budgets::ProjectBudgetStore;
use easy_harvest_core::state::project_tracking_layout::ProjectTrackingLayout;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::state::templates::Templates;

impl Stored for Favorites {
    const FILE_NAME: &'static str = "favorites.json";
}

impl Stored for Templates {
    const FILE_NAME: &'static str = "templates.json";
}

impl Stored for OvertimeAdjustmentStore {
    const FILE_NAME: &'static str = "overtime_adjustments.json";
}

impl Stored for ProjectBudgetStore {
    const FILE_NAME: &'static str = "project_budgets.json";
}

impl Stored for ProjectTrackingLayout {
    const FILE_NAME: &'static str = "project_tracking_layout.json";
}

impl Stored for TeamSettings {
    const FILE_NAME: &'static str = "team_settings.json";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tracked;
    use crate::io::LoadProblem;

    mod favorites {
        use super::*;
        use crate::io::CorruptFile;

        #[test]
        fn test_save_and_load_roundtrip() {
            let dir = tempfile::tempdir().expect("tempdir");
            let mut fav = Favorites::default();
            fav.record_use(10, 200);
            fav.record_use(10, 200);
            fav.record_use(11, 202);
            Tracked::from(fav).save(dir.path()).expect("save failed");

            // `entries` is private to core: read the loaded value through its JSON form.
            let loaded = serde_json::to_value(&*Tracked::<Favorites>::load(dir.path()).0).unwrap();
            let entries = loaded["entries"].as_array().unwrap();
            assert_eq!(entries.len(), 2);
            let backend = entries.iter().find(|e| e["task_id"] == 200).unwrap();
            assert_eq!(backend["use_count"], 2);
            let dev = entries.iter().find(|e| e["task_id"] == 202).unwrap();
            assert_eq!(dev["use_count"], 1);
        }

        #[test]
        fn test_load_returns_default_for_missing_file() {
            let dir = tempfile::tempdir().expect("tempdir");
            let fav = serde_json::to_value(&*Tracked::<Favorites>::load(dir.path()).0).unwrap();
            assert_eq!(fav["entries"], serde_json::json!([]));
        }

        #[test]
        fn load_reports_a_corrupt_file_and_its_backup() {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("favorites.json");
            std::fs::write(&file, b"not json").unwrap();
            let (_, corrupt) = Tracked::<Favorites>::load(dir.path());
            let Some(LoadProblem::Corrupt(corrupt)) = corrupt else {
                panic!("expected a corrupt report");
            };
            assert_eq!(
                corrupt,
                CorruptFile {
                    file,
                    backup: Some(dir.path().join("favorites.json.corrupt")),
                }
            );
        }

        #[test]
        fn load_of_a_missing_file_reports_nothing() {
            let dir = tempfile::tempdir().unwrap();
            assert!(Tracked::<Favorites>::load(dir.path()).1.is_none());
        }

        #[test]
        fn save_into_a_data_dir_that_is_a_file_is_an_error_naming_it() {
            let dir = tempfile::tempdir().unwrap();
            let data_dir = dir.path().join("data");
            std::fs::write(&data_dir, b"x").unwrap();
            let err = Tracked::from(Favorites::default())
                .save(&data_dir)
                .unwrap_err();
            assert!(matches!(err, crate::StoreError::FolderMissing { .. }));
            assert_eq!(err.path(), Some(data_dir.as_path()));
        }
    }

    mod templates {
        use super::*;
        use easy_harvest_core::state::templates::EntryTemplate;

        #[test]
        fn load_returns_empty_for_missing_file() {
            let dir = tempfile::tempdir().unwrap();
            let t = Tracked::<Templates>::load(dir.path()).0;
            assert!(t.entries.is_empty());
        }

        #[test]
        fn save_load_roundtrip() {
            let dir = tempfile::tempdir().unwrap();
            let mut t = Templates::default();
            t.entries.push(EntryTemplate {
                label: "Travel Luzern-Olten".into(),
                project_id: 42,
                task_id: 7,
                hours: "1:30".into(),
                notes: "Return ticket".into(),
            });
            t.entries.push(EntryTemplate {
                label: "Weekly sync".into(),
                project_id: 10,
                task_id: 3,
                hours: String::new(),
                notes: String::new(),
            });
            Tracked::from(t).save(dir.path()).unwrap();

            let loaded = Tracked::<Templates>::load(dir.path()).0;
            assert_eq!(loaded.entries.len(), 2);
            assert_eq!(loaded.entries[0].label, "Travel Luzern-Olten");
            assert_eq!(loaded.entries[0].project_id, 42);
            assert_eq!(loaded.entries[0].hours, "1:30");
            assert_eq!(loaded.entries[1].label, "Weekly sync");
            assert!(loaded.entries[1].notes.is_empty());
        }

        #[test]
        fn save_overwrites_previous_content() {
            let dir = tempfile::tempdir().unwrap();
            let mut t = Templates::default();
            t.entries.push(EntryTemplate {
                label: "Old".into(),
                project_id: 1,
                task_id: 1,
                hours: String::new(),
                notes: String::new(),
            });
            Tracked::from(t).save(dir.path()).unwrap();

            let mut t2 = Templates::default();
            t2.entries.push(EntryTemplate {
                label: "New".into(),
                project_id: 2,
                task_id: 2,
                hours: String::new(),
                notes: String::new(),
            });
            let mut saved = Tracked::<Templates>::load(dir.path()).0;
            *saved = t2;
            saved.save(dir.path()).unwrap();

            let loaded = Tracked::<Templates>::load(dir.path()).0;
            assert_eq!(loaded.entries.len(), 1);
            assert_eq!(loaded.entries[0].label, "New");
        }
    }

    mod overtime_adjustments {
        use std::collections::BTreeMap;

        use super::*;
        use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;

        #[test]
        fn save_load_roundtrip() {
            let dir = tempfile::tempdir().unwrap();
            let mut store = OvertimeAdjustmentStore {
                next_id: 3,
                years: BTreeMap::new(),
            };
            store.adjustments_for_mut(2026).push(OvertimeAdjustment {
                id: 1,
                date: "2026-01-15".into(),
                hours: -10.0,
                reason: "Hours payout".into(),
            });
            Tracked::from(store).save(dir.path()).unwrap();

            let loaded = Tracked::<OvertimeAdjustmentStore>::load(dir.path()).0;
            assert_eq!(loaded.next_id, 3);
            assert_eq!(loaded.adjustments_for(2026).len(), 1);
            assert_eq!(loaded.adjustments_for(2026)[0].reason, "Hours payout");
        }
    }

    mod project_budgets {
        use super::*;
        use crate::io::CorruptFile;
        use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

        #[test]
        fn save_load_roundtrip() {
            let dir = tempfile::tempdir().unwrap();
            let mut store = ProjectBudgetStore::default();
            store.budgets_for_mut(2025).push(ProjectBudget {
                id: 1,
                name: "Alpha".into(),
                budget_hours: 50.0,
                project_ids: vec![10],
                task_ids: vec![20, 30],
                scope: BudgetScope::Me,
            });
            store.budgets_for_mut(2026).push(ProjectBudget {
                id: 2,
                name: "Beta".into(),
                budget_hours: 200.0,
                project_ids: vec![11, 12],
                task_ids: vec![],
                scope: BudgetScope::Me,
            });
            store.next_id = 3;
            Tracked::from(store).save(dir.path()).unwrap();

            let loaded = Tracked::<ProjectBudgetStore>::load(dir.path()).0;
            assert_eq!(loaded.next_id, 3);
            assert_eq!(loaded.budgets_for(2025).len(), 1);
            assert_eq!(loaded.budgets_for(2025)[0].name, "Alpha");
            assert_eq!(loaded.budgets_for(2026).len(), 1);
            assert_eq!(loaded.budgets_for(2026)[0].project_ids, vec![11, 12]);
        }

        #[test]
        fn load_reports_a_corrupt_file_and_its_backup() {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("project_budgets.json");
            std::fs::write(&file, b"not json").unwrap();
            let (store, corrupt) = Tracked::<ProjectBudgetStore>::load(dir.path());
            assert!(store.budgets_for(2026).is_empty());
            let Some(LoadProblem::Corrupt(corrupt)) = corrupt else {
                panic!("expected a corrupt report");
            };
            assert_eq!(
                corrupt,
                CorruptFile {
                    file,
                    backup: Some(dir.path().join("project_budgets.json.corrupt")),
                }
            );
        }
    }

    mod project_tracking_layout {
        use super::*;
        use easy_harvest_core::state::project_tracking_layout::CardKey::{
            Harvest as H, Manual as M,
        };

        #[test]
        fn save_load_roundtrip() {
            let dir = tempfile::tempdir().unwrap();
            let layout = ProjectTrackingLayout {
                order: vec![M(2), H(1)],
                hidden: vec![H(1)],
            };
            Tracked::from(layout.clone()).save(dir.path()).unwrap();
            assert_eq!(
                *Tracked::<ProjectTrackingLayout>::load(dir.path()).0,
                layout
            );
        }

        #[test]
        fn corrupt_file_loads_default_with_backup_and_report() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(ProjectTrackingLayout::FILE_NAME);
            std::fs::write(&path, "{not json").unwrap();
            let (layout, report) = Tracked::<ProjectTrackingLayout>::load(dir.path());
            assert_eq!(*layout, ProjectTrackingLayout::default());
            let backup = path.with_extension("json.corrupt");
            assert_eq!(std::fs::read_to_string(&backup).unwrap(), "{not json");
            let Some(LoadProblem::Corrupt(report)) = report else {
                panic!("expected a corrupt report");
            };
            assert_eq!(report.file, path);
            assert_eq!(report.backup, Some(backup));
        }

        #[test]
        fn missing_file_loads_default_without_report() {
            let dir = tempfile::tempdir().unwrap();
            let (layout, report) = Tracked::<ProjectTrackingLayout>::load(dir.path());
            assert_eq!(*layout, ProjectTrackingLayout::default());
            assert!(report.is_none());
        }
    }

    mod team {
        use std::collections::BTreeMap;

        use super::*;
        use easy_harvest_core::holidays::YearCarryover;
        use easy_harvest_core::state::team::TeamMember;

        #[test]
        fn save_load_roundtrip() {
            let dir = tempfile::tempdir().unwrap();
            let mut ts = TeamSettings::default();
            let mut carryover = BTreeMap::new();
            carryover.insert(
                2026,
                YearCarryover {
                    overtime_hours: 3.5,
                    ..Default::default()
                },
            );
            ts.members.push(TeamMember {
                harvest_user_id: 42,
                display_name: "Gian Luca's Report".into(),
                old_work_percentage: 1.0,
                old_vacation_days_per_year: 25,
                holiday_task_ids: vec![],
                old_first_work_day: None,
                old_carryover: carryover,
                overtime_adjustments: OvertimeAdjustmentStore::default(),
            });
            Tracked::from(ts).save(dir.path()).unwrap();

            let loaded = Tracked::<TeamSettings>::load(dir.path()).0;
            assert_eq!(loaded.members.len(), 1);
            assert_eq!(
                loaded.member(42).unwrap().display_name,
                "Gian Luca's Report"
            );
            assert_eq!(
                loaded.member(42).unwrap().old_carryover[&2026].overtime_hours,
                3.5
            );
        }

        #[test]
        fn load_missing_file_returns_default() {
            let dir = tempfile::tempdir().unwrap();
            let ts = Tracked::<TeamSettings>::load(dir.path()).0;
            assert!(ts.members.is_empty());
        }
    }
}
