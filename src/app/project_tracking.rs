use super::budget_form::BudgetForm;
use super::stores::save_store;
use super::{EasyHarvest, ListEntry, Message, Page, Person, ProjectAssignment, Task, TimeEntry};
use crate::app::Topic;
use std::collections::HashMap;
use std::path::Path;

use super::managed_budgets::ManagedLoad;
use easy_harvest_core::budget_split::{ManagedBudget, PersonSplit};
use easy_harvest_core::models::ProjectBudgetReport;
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget, ProjectBudgetStore};
use easy_harvest_core::state::project_tracking_layout::{CardKey, ProjectTrackingLayout};
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::{StoreError, Tracked};

// ── Page state ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) struct BudgetSummary {
    pub budget: ProjectBudget,
    pub used_hours: f64,
    pub remaining_hours: f64,
    pub pct_used: f64,
    pub split: PersonSplit,
}

/// Per-person split of a managed budget card, loaded separately from totals. A card without one
/// waits for it.
#[derive(Debug, Clone)]
pub(crate) enum SplitState {
    Ready(PersonSplit),
    /// Why it could not be loaded.
    Failed(String),
}

/// An in-progress card drag.
///
/// `from` is the dragged card (a key, so cards loading mid-drag can't shift
/// it); `over` is the insertion slot in the visible ordered card list
/// (0..=len), `None` while outside the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DragState {
    pub from: CardKey,
    pub over: Option<usize>,
}

/// What `entries` of the Projects page stand for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum EntriesKnown {
    /// Harvest has not given any.
    #[default]
    Nothing,
    /// Harvest has given those of this year: without one of them, nothing was booked in it.
    Year(i32),
    /// The team changed, so they were dropped, and nobody has asked for the new ones yet.
    OldTeam,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ProjectTrackingPageState {
    pub budgets: Tracked<ProjectBudgetStore>,
    pub year: i32,
    pub entries: Vec<TimeEntry>,
    pub(super) entries_known: EntriesKnown,
    /// Why the entries could not be loaded.
    pub entries_failed: Option<String>,
    pub summaries: Vec<BudgetSummary>,
    pub form: Option<BudgetForm>,
    /// Harvest hour budgets of projects the user manages (year-independent).
    pub managed: Vec<ManagedBudget>,
    pub managed_splits: HashMap<i64, SplitState>,
    /// What came of the last load of `managed`, which may be of a load before.
    pub managed_load: ManagedLoad,
    pub layout: Tracked<ProjectTrackingLayout>,
    pub show_hidden: bool,
    /// What the search field holds; kept while the app runs, never saved.
    pub search: String,
    pub drag: Option<DragState>,
    /// Something was booked since the entries and budgets were loaded.
    pub stale: bool,
}

impl ProjectTrackingPageState {
    /// The second value holds what was wrong with the budgets and layout files.
    pub(crate) fn new(data_dir: &Path, year: i32) -> (Self, Vec<LoadProblem>) {
        let (budgets, backup) = Tracked::<ProjectBudgetStore>::load(data_dir);
        let (layout, layout_backup) = Tracked::<ProjectTrackingLayout>::load(data_dir);
        let state = Self {
            budgets,
            year,
            layout,
            ..Default::default()
        };
        (state, backup.into_iter().chain(layout_backup).collect())
    }
}

/// Title of a managed card: `"{project} · {client}"`.
pub(crate) fn managed_card_title(m: &ManagedBudget) -> String {
    format!("{} · {}", m.project_name, m.client_name)
}

/// Card keys of the Projects page in display order (visible and hidden):
/// managed projects plus manual budgets of the selected year. Unordered cards
/// are sorted by their title.
fn ordered_cards(state: &ProjectTrackingPageState) -> Vec<CardKey> {
    let present: Vec<(CardKey, String)> = state
        .managed
        .iter()
        .map(|m| (CardKey::Harvest(m.project_id), managed_card_title(m)))
        .chain(
            state
                .budgets
                .budgets_for(state.year)
                .iter()
                .map(|b| (CardKey::Manual(b.id), b.name.clone())),
        )
        .collect();
    state.layout.ordered(&present)
}

/// Card keys of the Projects page in display order, split into visible and
/// hidden.
pub(crate) fn visible_and_hidden_cards(
    state: &ProjectTrackingPageState,
) -> (Vec<CardKey>, Vec<CardKey>) {
    ordered_cards(state)
        .into_iter()
        .partition(|k| !state.layout.is_hidden(*k))
}

/// Maps a move of visible card `from` to visible insertion slot `to`
/// (`0..=visible.len()`) onto `(from, to)` indices of `full`, the visible and
/// hidden cards in display order. Slot `visible.len()` maps to right after
/// the last visible card, so hidden cards keep their relative positions.
pub(crate) fn full_list_move(
    full: &[CardKey],
    visible: &[CardKey],
    from: usize,
    to: usize,
) -> Option<(usize, usize)> {
    let position = |key: &CardKey| full.iter().position(|k| k == key);
    let full_from = position(visible.get(from)?)?;
    let full_to = if to == visible.len() {
        position(visible.last()?)? + 1
    } else {
        position(visible.get(to)?)?
    };
    Some((full_from, full_to))
}

// ── Messages ────────────────────────────────────────────────────────────────

/// Raw inputs for managed budgets: the user's project assignments and the
/// project budget report.
pub(crate) type ManagedData = (Vec<ProjectAssignment>, Vec<ProjectBudgetReport>);

#[derive(Debug, Clone)]
pub(crate) enum ProjectTrackingMsg {
    Refresh,
    YearPrev,
    YearNext,
    EntriesLoaded(Result<Vec<TimeEntry>, String>),
    /// `Ok(None)`: the user may not read budget reports (HTTP 403).
    ManagedLoaded(Result<Option<ManagedData>, String>),
    SplitLoaded(i64, Result<PersonSplit, String>),
    HideCard(CardKey),
    UnhideCard(CardKey),
    ToggleShowHidden,
    SearchChanged(String),
    /// Drag of this card started (handle pressed).
    DragStart(CardKey),
    /// Cursor entered insertion slot (0..=visible len) during a drag.
    DragOver(usize),
    /// Cursor left the card list during a drag.
    DragLeave,
    /// Mouse released: move the card to the current slot, if any.
    DragDrop,
    DragCancel,
    ShowForm,
    HideForm,
    EditBudget(u64),
    DeleteBudget(u64),
    // Form field messages
    NameChanged(String),
    BudgetHoursChanged(String),
    ProjectQueryChanged(String),
    ProjectSelected(i64),
    ProjectRemoved(i64),
    ScopeChanged(BudgetScope),
    FormSubmit,
}

// ── Update ──────────────────────────────────────────────────────────────────

impl EasyHarvest {
    pub(super) fn update_project_tracking(&mut self, msg: ProjectTrackingMsg) -> Task<Message> {
        match msg {
            ProjectTrackingMsg::YearPrev => self.step_projects_year(-1),

            ProjectTrackingMsg::YearNext => self.step_projects_year(1),

            ProjectTrackingMsg::Refresh => self.on_project_tracking_refresh(),

            ProjectTrackingMsg::EntriesLoaded(result) => {
                self.on_project_tracking_entries_loaded(result)
            }

            ProjectTrackingMsg::ManagedLoaded(result) => {
                self.on_project_tracking_managed_loaded(result)
            }

            ProjectTrackingMsg::SplitLoaded(project_id, result) => {
                self.on_project_tracking_split_loaded(project_id, result)
            }

            ProjectTrackingMsg::HideCard(key) => {
                self.set_card_hidden(key, true);
                Task::none()
            }

            ProjectTrackingMsg::UnhideCard(key) => {
                self.set_card_hidden(key, false);
                Task::none()
            }

            ProjectTrackingMsg::ToggleShowHidden => {
                self.project_tracking.show_hidden = !self.project_tracking.show_hidden;
                Task::none()
            }

            ProjectTrackingMsg::SearchChanged(text) => {
                self.on_project_search_changed(text);
                Task::none()
            }

            ProjectTrackingMsg::DragStart(from) => {
                self.on_project_tracking_drag_start(from);
                Task::none()
            }

            ProjectTrackingMsg::DragOver(slot) => self.on_project_tracking_drag_over(slot),

            ProjectTrackingMsg::DragLeave => self.on_project_tracking_drag_leave(),

            ProjectTrackingMsg::DragDrop => self.on_project_tracking_drag_drop(),

            ProjectTrackingMsg::DragCancel => {
                self.project_tracking.drag = None;
                Task::none()
            }

            ProjectTrackingMsg::ShowForm => {
                self.project_tracking.form = Some(BudgetForm::default());
                Task::none()
            }

            ProjectTrackingMsg::HideForm => {
                self.project_tracking.form = None;
                Task::none()
            }

            ProjectTrackingMsg::EditBudget(id) => self.on_project_tracking_edit_budget(id),

            ProjectTrackingMsg::DeleteBudget(id) => self.on_project_tracking_delete_budget(id),

            ProjectTrackingMsg::NameChanged(v) => self.on_project_tracking_name_changed(v),

            ProjectTrackingMsg::BudgetHoursChanged(v) => {
                self.on_project_tracking_budget_hours_changed(v)
            }

            ProjectTrackingMsg::ProjectQueryChanged(v) => {
                self.on_project_tracking_project_query_changed(v)
            }

            ProjectTrackingMsg::ProjectSelected(id) => {
                self.on_project_tracking_project_selected(id)
            }

            ProjectTrackingMsg::ProjectRemoved(pid) => {
                self.on_project_tracking_project_removed(pid)
            }

            ProjectTrackingMsg::ScopeChanged(scope) => {
                self.on_project_tracking_scope_changed(scope)
            }

            ProjectTrackingMsg::FormSubmit => self.on_project_tracking_form_submit(),
        }
    }

    /// Shows the budgets of `year`, with no entry of the year before. The caller loads its entries.
    pub(super) fn show_projects_year(&mut self, year: i32) {
        self.project_tracking.year = year;
        self.invalidate_project_tracking_entries();
        self.project_tracking.form = None;
        self.recompute_project_tracking_summaries();
    }

    /// The team is another one now (team lead mode, member list): the entries, also those on their
    /// way, are of the old one.
    pub(super) fn drop_entries_of_old_team(&mut self) {
        self.invalidate_project_tracking_entries();
        self.project_tracking.entries_known = EntriesKnown::OldTeam;
    }

    /// The open page asks again after a change of the team, which any message can find: another
    /// computer may have removed a member. Called after every message; a closed page asks when it
    /// opens.
    pub(super) fn follow_changed_team(&mut self) -> Task<Message> {
        let is_old = self.project_tracking.entries_known == EntriesKnown::OldTeam;
        if is_old && self.page == Page::ProjectTracking {
            self.load_project_entries()
        } else {
            Task::none()
        }
    }

    /// Moves the page by `years` and loads the entries of that year.
    fn step_projects_year(&mut self, years: i32) -> Task<Message> {
        self.show_projects_year(self.project_tracking.year + years);
        self.load_project_entries()
    }

    /// Clears the cached entries and reloads both the personal and the managed budgets.
    fn on_project_tracking_refresh(&mut self) -> Task<Message> {
        self.invalidate_project_tracking_entries();
        let manual = self.load_project_entries();
        Task::batch([manual, self.start_managed_budgets_load()])
    }

    fn on_project_tracking_entries_loaded(
        &mut self,
        result: Result<Vec<TimeEntry>, String>,
    ) -> Task<Message> {
        self.note_outcome(
            Topic::BudgetHours,
            "Could not load the hours of your manual budgets",
            &result,
        );
        match result {
            Ok(entries) => {
                self.project_tracking.entries = entries;
                self.project_tracking.entries_known =
                    EntriesKnown::Year(self.project_tracking.year);
                self.project_tracking.entries_failed = None;
                self.recompute_project_tracking_summaries();
            }
            Err(e) => {
                self.project_tracking.stale = true;
                self.project_tracking.entries_failed = Some(e);
            }
        }
        Task::none()
    }

    /// Stores a budget's person split; for a personal budget it also derives spent and remaining hours.
    fn on_project_tracking_split_loaded(
        &mut self,
        project_id: i64,
        result: Result<PersonSplit, String>,
    ) -> Task<Message> {
        // Personal budgets get spent/remaining from the user's own hours.
        if let (Ok(split), Some(m)) = (
            &result,
            self.project_tracking
                .managed
                .iter_mut()
                .find(|m| m.project_id == project_id && m.personal),
        ) {
            m.spent_hours = split.segments.iter().fold(0.0, |sum, s| sum + s.hours);
            m.remaining_hours = m.budget_hours - m.spent_hours;
        }
        let state = match result {
            Ok(split) => SplitState::Ready(split),
            Err(e) => SplitState::Failed(e),
        };
        self.project_tracking
            .managed_splits
            .insert(project_id, state);
        Task::none()
    }

    /// With something in the search field not all cards are there, so none can be moved.
    fn on_project_tracking_drag_start(&mut self, from: CardKey) {
        if self.project_tracking.search.is_empty() {
            self.project_tracking.drag = Some(DragState { from, over: None });
        }
    }

    fn on_project_tracking_drag_over(&mut self, slot: usize) -> Task<Message> {
        if let Some(drag) = &mut self.project_tracking.drag {
            drag.over = Some(slot);
        }
        Task::none()
    }

    fn on_project_tracking_drag_leave(&mut self) -> Task<Message> {
        if let Some(drag) = &mut self.project_tracking.drag {
            drag.over = None;
        }
        Task::none()
    }

    /// Moves the dragged card to the drop slot; a drop outside the list cancels.
    fn on_project_tracking_drag_drop(&mut self) -> Task<Message> {
        // Released outside the list (`over == None`) acts as a cancel.
        if let Some(DragState {
            from,
            over: Some(to),
        }) = self.project_tracking.drag.take()
        {
            self.move_visible_card(from, to);
        }
        Task::none()
    }

    /// Opens the budget form prefilled from the stored budget.
    fn on_project_tracking_edit_budget(&mut self, id: u64) -> Task<Message> {
        let year = self.project_tracking.year;
        if let Some(budget) = self
            .project_tracking
            .budgets
            .budgets_for(year)
            .iter()
            .find(|b| b.id == id)
        {
            let selected_projects = self.budget_form_projects(&budget.project_ids);
            self.project_tracking.form = Some(BudgetForm {
                name_input: budget.name.clone(),
                budget_hours_input: format!("{}", budget.budget_hours),
                project_query: String::new(),
                selected_projects,
                editing_id: Some(id),
                scope: budget.scope,
                error: None,
            });
        }
        Task::none()
    }

    /// Deletes the budget and saves the budgets file, restoring it if the save fails.
    fn on_project_tracking_delete_budget(&mut self, id: u64) -> Task<Message> {
        let year = self.project_tracking.year;
        let previous = self.project_tracking.budgets.clone();
        self.project_tracking
            .budgets
            .budgets_for_mut(year)
            .retain(|b| b.id != id);
        let saved = self.save_budgets();
        self.note_outcome(Topic::Budgets, "Failed to save budgets", &saved);
        self.close_delete_question(Person::Own, ListEntry::Budget(id));
        if saved.is_err() {
            // Roll back so displayed data matches disk.
            self.project_tracking.budgets = previous;
            return Task::none();
        }
        self.recompute_project_tracking_summaries();
        Task::none()
    }

    fn on_project_tracking_name_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.project_tracking.form {
            f.name_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_project_tracking_budget_hours_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.project_tracking.form {
            f.budget_hours_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_project_tracking_project_query_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.project_tracking.form {
            f.project_query = v;
        }
        Task::none()
    }

    fn on_project_tracking_project_selected(&mut self, id: i64) -> Task<Message> {
        if let Some(mut form) = self.project_tracking.form.take() {
            form.selected_projects = self.with_project(form.selected_projects, id);
            form.project_query.clear();
            form.error = None;
            self.project_tracking.form = Some(form);
        }
        Task::none()
    }

    fn on_project_tracking_project_removed(&mut self, pid: i64) -> Task<Message> {
        if let Some(f) = &mut self.project_tracking.form {
            f.selected_projects.retain(|(id, _, _)| *id != pid);
        }
        Task::none()
    }

    fn on_project_tracking_scope_changed(&mut self, scope: BudgetScope) -> Task<Message> {
        if let Some(f) = &mut self.project_tracking.form {
            f.scope = scope;
        }
        Task::none()
    }

    /// Validates the form and saves the budget, keeping the form open if the save fails, then reloads the entries.
    fn on_project_tracking_form_submit(&mut self) -> Task<Message> {
        let Some(form) = &self.project_tracking.form else {
            return Task::none();
        };

        let validated = match form.validate() {
            Ok(v) => v,
            Err(e) => {
                if let Some(f) = &mut self.project_tracking.form {
                    f.error = Some(e.to_string());
                }
                return Task::none();
            }
        };

        let year = self.project_tracking.year;
        let previous = self.project_tracking.budgets.clone();

        if let Some(id) = validated.editing_id {
            if let Some(budget) = self
                .project_tracking
                .budgets
                .budgets_for_mut(year)
                .iter_mut()
                .find(|b| b.id == id)
            {
                budget.name = validated.name;
                budget.budget_hours = validated.budget_hours;
                budget.project_ids = validated.project_ids;
                budget.scope = validated.scope;
            }
        } else {
            let id = self.project_tracking.budgets.next_id;
            self.project_tracking.budgets.next_id += 1;
            self.project_tracking
                .budgets
                .budgets_for_mut(year)
                .push(ProjectBudget {
                    id,
                    name: validated.name,
                    budget_hours: validated.budget_hours,
                    project_ids: validated.project_ids,
                    task_ids: Vec::new(),
                    scope: validated.scope,
                });
        }

        let saved = self.save_budgets();
        self.note_outcome(Topic::Budgets, "Failed to save budgets", &saved);
        if saved.is_err() {
            // Roll back in-memory change and keep the form open so the user can retry.
            self.project_tracking.budgets = previous;
            return Task::none();
        }

        self.project_tracking.form = None;

        if self.client.is_none() {
            self.recompute_project_tracking_summaries();
        }
        self.load_project_entries()
    }
}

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

/// Budgets covering `project_id`: managed/personal cards (personal
/// only once their own hours have loaded) and manual budgets of the page's
/// year. Returns the one with the least room left after adding `delta` hours.
pub(crate) fn budget_preview(
    state: &ProjectTrackingPageState,
    project_id: i64,
    delta: f64,
) -> Option<BudgetPreview> {
    let managed = state
        .managed
        .iter()
        .filter(|m| m.project_id == project_id)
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
        .filter(|s| s.budget.project_ids.contains(&project_id))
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
    /// Keeps Projects numbers current after a booking without a reload:
    /// managed/personal totals move by `delta`, and the entry is merged into
    /// the manual-budget entries (then summaries recompute). `old` is the
    /// entry as it was before an update/delete, `new` the entry afterwards.
    pub(super) fn apply_booking_to_budgets(
        &mut self,
        old: Option<&TimeEntry>,
        new: Option<&TimeEntry>,
    ) {
        let mut deltas: Vec<(i64, f64)> = Vec::new();
        if let Some(o) = old {
            deltas.push((o.project.id, -o.hours));
        }
        if let Some(n) = new {
            deltas.push((n.project.id, n.hours));
        }
        let pt = &mut self.project_tracking;
        for (pid, delta) in deltas {
            let ready = matches!(pt.managed_splits.get(&pid), Some(SplitState::Ready(_)));
            for m in pt.managed.iter_mut().filter(|m| m.project_id == pid) {
                // Task budgets only count some tasks; a personal card is only
                // meaningful once its own hours are known.
                if m.budget_by == "task" || (m.personal && !ready) {
                    continue;
                }
                m.spent_hours += delta;
                m.remaining_hours -= delta;
            }
        }
        // Manual budgets: only meaningful once their entries were loaded.
        if pt.summaries.is_empty() {
            return;
        }
        let year = pt.year.to_string();
        let tracked: std::collections::HashSet<i64> = pt
            .budgets
            .budgets_for(pt.year)
            .iter()
            .flat_map(|b| b.project_ids.iter().copied())
            .collect();
        if let Some(o) = old {
            pt.entries.retain(|e| e.id != o.id);
        }
        if let Some(n) = new
            && n.spent_date.starts_with(&year)
            && tracked.contains(&n.project.id)
        {
            pt.entries.push(n.clone());
        }
        self.recompute_project_tracking_summaries();
    }

    fn save_budgets(&mut self) -> Result<(), StoreError> {
        save_store(
            &mut self.project_tracking.budgets,
            &self.settings.data_dir,
            &mut self.notices,
        )
    }

    /// Drops layout keys of cards that no longer exist: managed projects plus
    /// manual budgets of every year (so other years keep their order/hidden).
    pub(super) fn prune_project_tracking_layout(&mut self) {
        let pt = &mut self.project_tracking;
        let present: Vec<CardKey> = pt
            .managed
            .iter()
            .map(|m| CardKey::Harvest(m.project_id))
            .chain(
                pt.budgets
                    .years
                    .values()
                    .flatten()
                    .map(|b| CardKey::Manual(b.id)),
            )
            .collect();
        pt.layout.prune(&present);
    }

    /// Moves card `key` to visible insertion slot `to` and saves the layout.
    /// Hidden cards keep their relative positions. Does nothing when the card
    /// is no longer visible (e.g. its data reloaded mid-drag).
    fn move_visible_card(&mut self, key: CardKey, to: usize) {
        let full = ordered_cards(&self.project_tracking);
        let visible: Vec<CardKey> = full
            .iter()
            .copied()
            .filter(|k| !self.project_tracking.layout.is_hidden(*k))
            .collect();
        let Some(from) = visible.iter().position(|k| *k == key) else {
            return;
        };
        let Some((full_from, full_to)) = full_list_move(&full, &visible, from, to) else {
            return;
        };
        if full_to == full_from || full_to == full_from + 1 {
            return; // Dropped in place: nothing to save.
        }
        self.update_layout(|layout| layout.move_card(&full, full_from, full_to));
    }

    fn set_card_hidden(&mut self, key: CardKey, hidden: bool) {
        self.update_layout(|layout| layout.set_hidden(key, hidden));
    }

    /// Applies `change` to the layout and saves it. A failed save restores
    /// the previous layout so the display matches disk, and raises the banner.
    fn update_layout(&mut self, change: impl FnOnce(&mut ProjectTrackingLayout)) {
        let previous = self.project_tracking.layout.clone();
        change(&mut self.project_tracking.layout);
        let saved = save_store(
            &mut self.project_tracking.layout,
            &self.settings.data_dir,
            &mut self.notices,
        );
        self.note_outcome(
            Topic::ProjectLayout,
            "Failed to save project layout",
            &saved,
        );
        if saved.is_err() {
            self.project_tracking.layout = previous;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn managed(project_id: i64, project_name: &str) -> ManagedBudget {
        ManagedBudget {
            project_id,
            project_name: project_name.to_string(),
            client_name: "Client".to_string(),
            budget_hours: 100.0,
            spent_hours: 10.0,
            remaining_hours: 90.0,
            is_monthly: false,
            budget_by: "project".to_string(),
            personal: false,
        }
    }

    fn manual(id: u64, name: &str) -> ProjectBudget {
        ProjectBudget {
            id,
            name: name.to_string(),
            budget_hours: 50.0,
            project_ids: vec![1],
            task_ids: Vec::new(),
            scope: BudgetScope::Me,
        }
    }

    fn state() -> ProjectTrackingPageState {
        let mut s = ProjectTrackingPageState {
            year: 2026,
            ..Default::default()
        };
        s.managed = vec![managed(10, "Zeta"), managed(11, "Alpha")];
        s.budgets.budgets_for_mut(2026).push(manual(1, "Middle"));
        s
    }

    #[test]
    fn cards_sorted_by_title_without_stored_order() {
        let (visible, hidden) = visible_and_hidden_cards(&state());
        assert_eq!(
            visible,
            vec![
                CardKey::Harvest(11),
                CardKey::Manual(1),
                CardKey::Harvest(10)
            ]
        );
        assert!(hidden.is_empty());
    }

    #[test]
    fn cards_follow_stored_order_and_hidden_are_split_out() {
        let mut s = state();
        s.layout.order = vec![CardKey::Harvest(10), CardKey::Manual(1)];
        s.layout.set_hidden(CardKey::Manual(1), true);
        let (visible, hidden) = visible_and_hidden_cards(&s);
        assert_eq!(visible, vec![CardKey::Harvest(10), CardKey::Harvest(11)]);
        assert_eq!(hidden, vec![CardKey::Manual(1)]);
    }

    #[test]
    fn manual_budgets_of_other_years_are_excluded() {
        let mut s = state();
        s.budgets.budgets_for_mut(2025).push(manual(2, "Old"));
        s.layout.set_hidden(CardKey::Manual(2), true);
        let (visible, hidden) = visible_and_hidden_cards(&s);
        assert!(!visible.contains(&CardKey::Manual(2)));
        assert!(hidden.is_empty());
    }
}
