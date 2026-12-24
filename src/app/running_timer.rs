//! A Harvest timer left running since an earlier day: lookup and state.

use super::{EasyHarvest, EntryMsg, Message, Task};
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::time::Date;

/// A Harvest timer that has been running since an earlier day.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RunningSince {
    pub date: Date,
    pub project: String,
    pub task: String,
}

/// The notice for `entry`, only when it was started before `today`.
pub(crate) fn running_since(entry: &TimeEntry, today: Date) -> Option<RunningSince> {
    let date = Date::parse_iso(&entry.spent_date).filter(|date| *date < today)?;
    Some(RunningSince {
        date,
        project: entry.project.name.clone(),
        task: entry.task.name.clone(),
    })
}

impl EasyHarvest {
    /// Looks up the user's running Harvest timer; a failed lookup is logged only.
    pub(super) fn load_running_entry_task(&self) -> Task<Message> {
        let (Some(client), Some(user_id)) = (self.client.clone(), self.effective_user_id()) else {
            return Task::none();
        };
        let today = self.now.date();
        let r#gen = self.entries_gen;
        Task::perform(
            async move {
                client
                    .running_entry(user_id)
                    .await
                    .map(|entry| entry.and_then(|e| running_since(&e, today)))
                    .map_err(|e| super::report(&e))
            },
            move |result| Message::Entry(Box::new(EntryMsg::RunningLoaded(r#gen, result))),
        )
    }

    /// Keeps the notice for a current lookup; a failed one clears it, with no banner.
    pub(super) fn on_running_loaded(
        &mut self,
        r#gen: u64,
        result: Result<Option<RunningSince>, String>,
    ) -> Task<Message> {
        if r#gen != self.entries_gen {
            return Task::none();
        }
        self.running_since = result.unwrap_or(None);
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::models::{ClientRef, ProjectRef, TaskRef, UserRef};

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    fn running(spent_date: &str) -> TimeEntry {
        TimeEntry {
            id: 7,
            spent_date: spent_date.into(),
            hours: 3.0,
            hours_without_timer: None,
            rounded_hours: None,
            notes: None,
            is_locked: false,
            is_running: true,
            is_billed: false,
            approval_status: None,
            billable: true,
            timer_started_at: None,
            project: ProjectRef {
                id: 1,
                name: "P".into(),
                code: None,
            },
            task: TaskRef {
                id: 1,
                name: "T".into(),
            },
            client: ClientRef {
                id: 1,
                name: "C".into(),
            },
            user: UserRef { id: 1, name: None },
            created_at: "x".into(),
            updated_at: "x".into(),
        }
    }

    #[test]
    fn a_timer_from_an_earlier_day_is_flagged() {
        assert_eq!(
            running_since(&running("2026-12-16"), d(2026, 12, 17)),
            Some(RunningSince {
                date: d(2026, 12, 16),
                project: "P".into(),
                task: "T".into(),
            })
        );
    }

    #[test]
    fn a_timer_from_today_is_not_flagged() {
        assert_eq!(running_since(&running("2026-12-17"), d(2026, 12, 17)), None);
    }

    #[test]
    fn loaded_entries_look_up_the_timer_on_today_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.client = Some(
            easy_harvest_harvest::client::HarvestClient::new(
                &easy_harvest_core::secret::ApiToken::new("t"),
                "1",
            )
            .unwrap(),
        );
        app.harvest_user_id = Some(1);
        app.current_date = app.now.date();
        let since = RunningSince {
            date: d(2025, 1, 14),
            project: "P".into(),
            task: "T".into(),
        };
        app.running_since = Some(since.clone());
        let loaded = |app: &EasyHarvest| {
            Message::Entry(Box::new(EntryMsg::Loaded(app.entries_gen, Ok(Vec::new()))))
        };

        let task = app.update(loaded(&app));
        assert!(task.units() > 0, "today's entries look up the timer");
        assert_eq!(
            app.running_since,
            Some(since),
            "kept until the lookup answers"
        );

        app.current_date = app.now.date().add_days(-1).unwrap();
        drop(app.update(loaded(&app)));
        assert_eq!(app.running_since, None, "another date shows no notice");
    }

    #[test]
    fn stale_or_failed_running_results_show_no_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.entries_gen = 3;
        let since = RunningSince {
            date: d(2025, 1, 14),
            project: "P".into(),
            task: "T".into(),
        };

        drop(app.on_running_loaded(2, Ok(Some(since.clone()))));
        assert_eq!(app.running_since, None, "a stale result is dropped");

        drop(app.on_running_loaded(3, Ok(Some(since.clone()))));
        assert_eq!(app.running_since, Some(since));

        drop(app.on_running_loaded(3, Err("x".into())));
        assert_eq!(app.running_since, None);
        assert_eq!(app.error_banner, None, "a failed lookup shows no banner");
    }
}
