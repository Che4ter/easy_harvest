//! What a booking does to the budgets: the preview in the entry form, and the figures after an own
//! change, without a load of everything.

use super::project_tracking::{EntriesKnown, ProjectTrackingPageState};
use super::{
    AccountRequest, EasyHarvest, Message, SplitState, Task, TimeEntry, managed_card_title,
};
use easy_harvest_core::budget_split::ManagedBudget;
use easy_harvest_core::time::Date;

#[cfg(test)]
mod tests;

/// What booking `delta` more hours on a project would do to its tightest
/// budget. Shown under the project picker of the entry form.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BudgetPreview {
    pub title: String,
    pub budget_hours: f64,
    pub used_hours: f64,
    /// Remaining after the booking; negative = over budget.
    pub remaining_after: f64,
}

/// The first day of the month of `date`.
fn month_of(date: Date) -> Option<Date> {
    Date::month_start(date.year(), date.month())
}

impl ProjectTrackingPageState {
    /// Whether the figures of `budget` count an entry on `date`: those of a monthly budget are of
    /// one month.
    fn counts(&self, budget: &ManagedBudget, date: Option<Date>) -> bool {
        !budget.is_monthly
            || date.is_some_and(|date| {
                self.managed_month
                    .is_some_and(|m| month_of(date) == Some(m))
            })
    }
}

/// The budget that counts an entry on `date` for `project_id` and has the least room left after
/// `delta` more hours. A budget whose hours are not known for that date is left out: a personal
/// one before the user's own hours have loaded, a monthly one of another month, and a manual one
/// while the Projects page has the entries of another year or none.
pub(crate) fn budget_preview(
    state: &ProjectTrackingPageState,
    project_id: i64,
    date: Date,
    delta: f64,
) -> Option<BudgetPreview> {
    let managed = state
        .managed
        .iter()
        .filter(|m| m.project_id == project_id && state.counts(m, Some(date)))
        .filter(|m| {
            !m.personal
                || matches!(
                    state.managed_splits.get(&m.project_id),
                    Some(SplitState::Ready(_))
                )
        })
        .map(|m| (managed_card_title(m), m.budget_hours, m.spent_hours));
    let manual = state
        .summaries
        .iter()
        .filter(|s| state.year == date.year() && s.budget.project_ids.contains(&project_id))
        .map(|s| (s.budget.name.clone(), s.budget.budget_hours, s.used_hours));
    managed
        .chain(manual)
        .map(|(title, budget_hours, used_hours)| BudgetPreview {
            title,
            budget_hours,
            used_hours,
            remaining_after: budget_hours - used_hours - delta,
        })
        .min_by(|a, b| a.remaining_after.total_cmp(&b.remaining_after))
}

impl EasyHarvest {
    /// An entry form opens: asks for the hours its preview needs and nobody has loaded yet.
    pub(super) fn load_budgets_for_form(&mut self) -> Task<Message> {
        let pt = &self.project_tracking;
        let year = self.current_date.year();
        let needs_entries = pt.year == year
            && pt.entries_known != EntriesKnown::Year(year)
            && !pt.budgets.budgets_for(year).is_empty()
            && !self.is_running(AccountRequest::Projects);
        let is_old_month = pt.managed_month != month_of(self.now.date());
        let needs_managed = is_old_month
            && pt.managed.iter().any(|m| m.is_monthly)
            && !self.is_running(AccountRequest::Budgets);
        let entries = if needs_entries {
            self.load_project_entries()
        } else {
            Task::none()
        };
        let managed = if needs_managed {
            self.start_managed_budgets_load()
        } else {
            Task::none()
        };
        Task::batch([entries, managed])
    }

    /// An own entry was created (`old` is `None`), changed or deleted (`new` is `None`): the
    /// budgets take over the difference without a load. Every own change of the day page comes
    /// here or, where the hours before it are not known, to [`Self::reload_budgets`].
    pub(super) fn apply_booking_to_budgets(
        &mut self,
        old: Option<&TimeEntry>,
        new: Option<&TimeEntry>,
    ) {
        let removed = old.map(|entry| (entry, -entry.hours));
        let added = new.map(|entry| (entry, entry.hours));
        for (entry, delta) in removed.into_iter().chain(added) {
            self.move_managed_hours(entry, delta);
        }
        let pt = &mut self.project_tracking;
        // Manual budgets: only meaningful once their entries were loaded.
        if pt.summaries.is_empty() {
            return;
        }
        if let Some(old) = old {
            pt.entries.retain(|e| e.id != old.id);
        }
        let budgets = pt.budgets.budgets_for(pt.year);
        let is_of_year = |entry: &TimeEntry| {
            Date::parse_iso(&entry.spent_date).is_some_and(|date| date.year() == pt.year)
        };
        let is_tracked = |entry: &TimeEntry| {
            let mut ids = budgets.iter().flat_map(|b| &b.project_ids);
            ids.any(|id| *id == entry.project.id)
        };
        if let Some(new) = new
            && is_of_year(new)
            && is_tracked(new)
        {
            pt.entries.push(new.clone());
        }
        self.recompute_project_tracking_summaries();
    }

    /// Adds `delta` hours on the project and date of `entry` to the budgets of Harvest.
    fn move_managed_hours(&mut self, entry: &TimeEntry, delta: f64) {
        let project_id = entry.project.id;
        let date = Date::parse_iso(&entry.spent_date);
        let pt = &mut self.project_tracking;
        let ready = matches!(
            pt.managed_splits.get(&project_id),
            Some(SplitState::Ready(_))
        );
        let mut managed = std::mem::take(&mut pt.managed);
        for m in managed.iter_mut().filter(|m| m.project_id == project_id) {
            // Task budgets only count some tasks; a personal card is only
            // meaningful once its own hours are known.
            if m.budget_by == "task" || (m.personal && !ready) || !pt.counts(m, date) {
                continue;
            }
            m.spent_hours += delta;
            m.remaining_hours -= delta;
        }
        pt.managed = managed;
    }

    /// After an own change of an entry whose hours before it nobody knows, because its day is not
    /// shown any more: loads the budgets that have figures again.
    pub(super) fn reload_budgets(&mut self) -> Task<Message> {
        let managed = if self.project_tracking.managed.is_empty() {
            Task::none()
        } else {
            self.start_managed_budgets_load()
        };
        let entries = if self.project_tracking.summaries.is_empty() {
            Task::none()
        } else {
            self.load_project_entries()
        };
        Task::batch([managed, entries])
    }

    /// `updated` takes the place of the entry in the list of the day, and its hours that of the
    /// earlier ones in the budgets.
    pub(super) fn take_over_entry(&mut self, updated: &TimeEntry) -> Task<Message> {
        let slot = self.entries.iter_mut().find(|e| e.id == updated.id);
        let Some(slot) = slot else {
            return self.reload_budgets();
        };
        let old = std::mem::replace(slot, updated.clone());
        self.apply_booking_to_budgets(Some(&old), Some(updated));
        Task::none()
    }
}
