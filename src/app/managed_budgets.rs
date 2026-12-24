//! Loading the hour budgets of the projects the user manages or has a share of.

use super::project_tracking::ManagedData;
use super::{EasyHarvest, Message, SplitState, Task};
use easy_harvest_core::budget_split::{managed_hour_budgets, personal_hour_budgets};

/// What came of asking Harvest for the budgets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum ManagedLoad {
    /// Nothing was asked for, or the user is not known yet.
    #[default]
    NotLoaded,
    Loading,
    /// The budgets are those of the last answer.
    Loaded,
    /// They could not be loaded, for this reason.
    Failed(String),
}

impl EasyHarvest {
    /// Bumps the managed generation and starts loading managed budgets when a
    /// client is configured, or asks who the user is first. Manual budgets are irrelevant to this load.
    pub(super) fn start_managed_budgets_load(&mut self) -> Task<Message> {
        // A personal budget counts the user's own hours only.
        if let Err(profile_first) = self.own_requests(self.harvest_user_id) {
            self.project_tracking.managed_load = ManagedLoad::NotLoaded;
            return profile_first;
        }
        self.managed_budgets_gen += 1;
        self.project_tracking.managed_load = ManagedLoad::Loading;
        self.load_managed_budgets_task()
    }

    /// Builds the managed and personal hour budgets and starts loading each one's person split.
    pub(super) fn on_project_tracking_managed_loaded(
        &mut self,
        r#gen: u64,
        result: Result<Option<ManagedData>, String>,
    ) -> Task<Message> {
        if r#gen != self.managed_budgets_gen {
            return Task::none();
        }
        self.note_outcome("Could not load the budgets of your projects", &result);
        self.project_tracking.managed_load = match &result {
            Ok(_) => ManagedLoad::Loaded,
            Err(e) => ManagedLoad::Failed(e.clone()),
        };
        match result {
            Ok(Some((assignments, reports))) => {
                let mut managed = managed_hour_budgets(&assignments, &reports);
                let managed_ids: Vec<i64> = managed.iter().map(|m| m.project_id).collect();
                managed.extend(personal_hour_budgets(&assignments, &managed_ids));
                self.project_tracking.managed_splits = managed
                    .iter()
                    .map(|m| (m.project_id, SplitState::Loading))
                    .collect();
                self.project_tracking.managed = managed;
                self.prune_project_tracking_layout();
                self.load_managed_splits_task()
            }
            Ok(None) => {
                self.project_tracking.managed.clear();
                self.project_tracking.managed_splits.clear();
                Task::none()
            }
            Err(e) => {
                // The splits of the load before were given up for this one.
                for split in self.project_tracking.managed_splits.values_mut() {
                    if matches!(split, SplitState::Loading) {
                        *split = SplitState::Failed(e.clone());
                    }
                }
                self.project_tracking.stale = true;
                Task::none()
            }
        }
    }

    /// Without the user nobody's hours can be asked for; the Projects page says why.
    pub(super) fn budgets_without_user(&mut self, reason: &str) {
        if self.harvest_user_id.is_none() {
            self.project_tracking.managed_load = ManagedLoad::Failed(reason.to_owned());
            self.project_tracking.entries_failed = Some(reason.to_owned());
        }
    }
}
