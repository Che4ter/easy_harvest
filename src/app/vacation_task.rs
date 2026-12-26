//! The tasks that count as vacation: the list to choose from, the search in it and the choice.

use super::late_booking::SharedSetting;
use super::{EasyHarvest, Message, NavMsg, Page, Task};
use easy_harvest_core::search::{Search, SearchText};

#[cfg(test)]
mod tests;

/// The scrolled part of the settings page.
pub(crate) const SETTINGS_PAGE_ID: &str = "settings_page";

/// The search field of the vacation task in the settings.
pub(crate) const VACATION_TASK_SEARCH_ID: &str = "vacation_task_search";

impl EasyHarvest {
    pub(super) fn recompute_task_list(&mut self) {
        let mut tasks: Vec<(i64, String, String)> = Vec::new();
        for pa in self.assignments.iter().filter(|p| p.is_active) {
            for ta in pa.task_assignments.iter().filter(|t| t.is_active) {
                tasks.push((
                    ta.task.id,
                    ta.task.name.clone(),
                    format!("{} — {}", pa.client.name, pa.project.name),
                ));
            }
        }
        tasks.sort_by(|a, b| a.1.cmp(&b.1));
        self.settings_form.cached_task_list = tasks;
    }

    /// Opens the settings at the top, with the cursor in the field `field`. The page comes first:
    /// a field can only be found on the page that is shown.
    pub(super) fn open_settings_at(&mut self, field: &'static str) -> Task<Message> {
        use iced::widget::operation::{AbsoluteOffset, focus, scroll_to};
        let opened = self.update(Message::Nav(NavMsg::PageChanged(Page::Settings)));
        let top = AbsoluteOffset { x: 0.0, y: 0.0 };
        Task::batch([scroll_to(SETTINGS_PAGE_ID, top).chain(focus(field)), opened])
    }

    /// The tasks that match the search `query` with their name, project and customer; all when it is
    /// empty. Each task comes once, with the first of its projects that fits.
    pub(crate) fn vacation_task_matches(&self, query: &str) -> Vec<&(i64, String, String)> {
        let search = Search::new(query);
        let is_wanted = |name: &str, project: &str| {
            search.is_empty() || search.matches(&SearchText::new([name, project]))
        };
        let mut seen = std::collections::HashSet::new();
        let tasks = self.settings_form.cached_task_list.iter();
        tasks
            .filter(|(id, name, project)| is_wanted(name, project) && seen.insert(*id))
            .collect()
    }

    pub(super) fn on_settings_holiday_task_query_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.holiday_task_query = v;
        Task::none()
    }

    /// Adds or removes the vacation task and saves the settings.
    pub(super) fn on_settings_holiday_task_toggle(&mut self, task_id: i64) -> Task<Message> {
        let is_new = !self.settings.holiday_task_ids.contains(&task_id);
        let is_saved = self.change_settings_or_warn(|settings| {
            if is_new {
                settings.holiday_task_ids.push(task_id);
            } else {
                settings.holiday_task_ids.retain(|&id| id != task_id);
            }
        });
        if !is_saved {
            return Task::none();
        }
        if is_new {
            self.settings_form.holiday_task_query.clear();
        }
        self.note_shared_not_counted(SharedSetting::VacationTasks);
        Task::none()
    }
}
