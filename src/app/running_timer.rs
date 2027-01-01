//! A Harvest timer left running since an earlier day: lookup and state.

use super::account::{AccountRequest, Wait};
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
    pub(super) fn load_running_entry_task(&mut self) -> Task<Message> {
        let today = self.now.date();
        self.for_user(
            AccountRequest::RunningTimer,
            Wait::Quiet,
            move |client, user_id| async move {
                client
                    .running_entry(user_id)
                    .await
                    .map(|entry| entry.and_then(|e| running_since(&e, today)))
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Entry(Box::new(EntryMsg::RunningLoaded(result))),
        )
    }

    /// Takes over what a current lookup found. After a failed one the notice stays as it was, with no
    /// banner: nobody knows then whether the timer has ended.
    pub(super) fn on_running_loaded(
        &mut self,
        result: Result<Option<RunningSince>, String>,
    ) -> Task<Message> {
        if let Ok(found) = result {
            self.running_since = found;
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::TeamMsg;
    use crate::app::harvest_stub::{NOBODY, answer_to, connected};
    use crate::app::tests::team_member;
    use easy_harvest_core::models::{ClientRef, ProjectRef, TaskRef, UserRef};

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    fn running(spent_date: &str) -> TimeEntry {
        TimeEntry {
            id: 7,
            spent_date: spent_date.into(),
            hours: 3.0,
            notes: None,
            is_locked: false,
            is_running: true,
            is_billed: false,
            approval_status: None,
            billable: true,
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
        let loaded = || Message::Entry(Box::new(EntryMsg::Loaded(Ok(Vec::new()))));

        let task = app.update(loaded());
        assert!(task.units() > 0, "today's entries look up the timer");
        assert_eq!(
            app.running_since,
            Some(since),
            "kept until the lookup answers"
        );

        app.current_date = app.now.date().add_days(-1).unwrap();
        drop(app.update(loaded()));
        assert_eq!(app.running_since, None, "another date shows no notice");
    }

    /// The day of the other person may not load at all, and then nobody asks for their timer.
    #[test]
    fn the_timer_of_one_person_is_not_shown_on_the_day_of_another() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.team_settings.members = vec![team_member(9, "Wheatley")];
        for other in [TeamMsg::ImpersonationStart(9), TeamMsg::ImpersonationExit] {
            app.running_since = running_since(&running("2026-12-16"), d(2026, 12, 17));
            assert!(app.running_since.is_some());
            drop(app.update(Message::Team(other)));
            assert_eq!(app.running_since, None, "{:?}", app.impersonating);
        }
    }

    #[test]
    fn only_a_current_answer_of_harvest_changes_the_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        let since = RunningSince {
            date: d(2025, 1, 14),
            project: "P".into(),
            task: "T".into(),
        };
        let entry = |msg| Message::Entry(Box::new(msg));
        let found = |app: &EasyHarvest, result| {
            let answer = entry(EntryMsg::RunningLoaded(result));
            answer_to(app, AccountRequest::RunningTimer, answer)
        };
        drop(app.update(entry(EntryMsg::Loaded(Ok(Vec::new())))));
        let late = found(&app, Ok(Some(since.clone())));
        drop(app.reload_day());
        drop(app.update(late));
        assert_eq!(app.running_since, None, "the day is asked for again");

        drop(app.update(entry(EntryMsg::Loaded(Ok(Vec::new())))));
        let own = found(&app, Ok(Some(since.clone())));
        drop(app.update(own));
        assert_eq!(app.running_since.as_ref(), Some(&since));

        drop(app.update(entry(EntryMsg::Loaded(Ok(Vec::new())))));
        let failed = found(&app, Err("x".into()));
        drop(app.update(failed));
        assert_eq!(app.running_since, Some(since), "it may still run");
        assert_eq!(app.notices.text(), None, "a failed lookup shows no banner");

        drop(app.update(entry(EntryMsg::Loaded(Ok(Vec::new())))));
        let none = found(&app, Ok(None));
        drop(app.update(none));
        assert_eq!(app.running_since, None, "Harvest knows of none");
    }
}
