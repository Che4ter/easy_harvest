//! Loading the hour budgets of the projects the user manages or has a share of.

use super::project_tracking::ManagedData;
use super::{AccountRequest, EasyHarvest, Message, SplitState, Task};
use crate::app::Topic;
use easy_harvest_core::budget_split::{managed_hour_budgets, personal_hour_budgets};
use easy_harvest_core::time::Date;

/// What came of asking Harvest for the budgets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum ManagedLoad {
    /// Nothing was asked for, or the answer is still to come.
    #[default]
    NotLoaded,
    /// The budgets are those of the last answer.
    Loaded,
    /// They could not be loaded, for this reason.
    Failed(String),
}

impl EasyHarvest {
    /// Starts loading the managed budgets when a client is configured, or asks who the user is
    /// first. Manual budgets are irrelevant to this load.
    pub(super) fn start_managed_budgets_load(&mut self) -> Task<Message> {
        // The splits belong to the budgets of the load before.
        let is_split = |kind| matches!(kind, AccountRequest::Split(_));
        self.account_requests.reads.stop_where(is_split);
        self.project_tracking.managed_load = ManagedLoad::NotLoaded;
        self.load_managed_budgets()
    }

    /// Builds the managed and personal hour budgets and starts loading each one's person split.
    pub(super) fn on_project_tracking_managed_loaded(
        &mut self,
        result: Result<Option<ManagedData>, String>,
    ) -> Task<Message> {
        self.note_outcome(
            Topic::ManagedBudgets,
            "Could not load the budgets of your projects",
            &result,
        );
        self.project_tracking.managed_load = match &result {
            Ok(_) => ManagedLoad::Loaded,
            Err(e) => ManagedLoad::Failed(e.clone()),
        };
        match result {
            Ok(Some((assignments, reports))) => {
                let mut managed = managed_hour_budgets(&assignments, &reports);
                let managed_ids: Vec<i64> = managed.iter().map(|m| m.project_id).collect();
                managed.extend(personal_hour_budgets(&assignments, &managed_ids));
                self.project_tracking.managed_splits.clear();
                self.project_tracking.managed = managed;
                let today = self.now.date();
                self.project_tracking.managed_month =
                    Date::month_start(today.year(), today.month());
                let follow = self.prune_project_tracking_layout();
                Task::batch([follow, self.load_managed_splits()])
            }
            Ok(None) => {
                self.project_tracking.managed.clear();
                self.project_tracking.managed_splits.clear();
                Task::none()
            }
            Err(e) => {
                // The splits of the load before were given up for this one.
                for budget in &self.project_tracking.managed {
                    let split = self
                        .project_tracking
                        .managed_splits
                        .entry(budget.project_id);
                    split.or_insert_with(|| SplitState::Failed(e.clone()));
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
