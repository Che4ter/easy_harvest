//! Saving the entry form: the create and update requests, and what their results do. A request
//! whose outcome is unknown is told apart from a refused one, so nobody books twice unaware.

use super::account::Wait;
use super::entries::entry_hours;
use super::{
    Change, CreateTimeEntry, EasyHarvest, EntryMsg, Message, Task, TimeEntry, UpdateTimeEntry,
};
use crate::app::Topic;
use crate::app::pensum::Changer;
use easy_harvest_core::time::Date;
use easy_harvest_harvest::client::{HarvestClient, HarvestError};

#[cfg(test)]
mod tests;

/// Which request a result belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SaveRequest {
    /// The number in [`EntryForm::request`](super::EntryForm::request) of the form that sent it.
    pub number: u64,
    /// The date the entry was booked on.
    pub date: Date,
}

/// A created entry. Its timer may still have failed to start.
#[derive(Debug, Clone)]
pub(crate) struct CreatedEntry {
    pub entry: TimeEntry,
    pub timer_error: Option<SaveError>,
}

/// Why a change in Harvest failed, as text for the user.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SaveError {
    /// Nothing was changed.
    #[error("{0}")]
    Refused(String),
    /// No usable answer: it may have been changed.
    #[error("{0}")]
    Unconfirmed(String),
}

impl From<HarvestError> for SaveError {
    fn from(e: HarvestError) -> Self {
        let text = super::report(&e);
        if e.outcome_unknown() {
            Self::Unconfirmed(text)
        } else {
            Self::Refused(text)
        }
    }
}

/// Whether a request creates an entry or changes one: a repeated change is harmless, a repeated
/// create books twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveKind {
    Create,
    Update,
}

/// The text shown in the form that sent the request.
fn form_text(kind: SaveKind, error: &SaveError) -> String {
    match (kind, error) {
        (_, SaveError::Refused(text)) => text.clone(),
        (SaveKind::Create, SaveError::Unconfirmed(text)) => format!(
            "Harvest did not confirm this entry, so it may already be saved. Check the entries below before you add it again. ({text})"
        ),
        (SaveKind::Update, SaveError::Unconfirmed(text)) => format!(
            "Harvest did not confirm the change, so it may already be saved. You can save it again. ({text})"
        ),
    }
}

/// The banner text once that form is gone.
fn banner_text(date: Date, error: &SaveError) -> String {
    let date = date.swiss();
    match error {
        SaveError::Refused(text) => format!("The entry of {date} was not saved: {text}"),
        SaveError::Unconfirmed(text) => format!(
            "Harvest did not confirm the entry of {date}, so it may already be saved. Check that day before you book it again. ({text})"
        ),
    }
}

/// The banner text about the timer of an entry that was saved.
fn timer_text(error: &SaveError) -> String {
    match error {
        SaveError::Refused(text) => {
            format!("The entry was saved, but its timer did not start: {text}")
        }
        SaveError::Unconfirmed(text) => {
            format!("The entry was saved, but its timer may not be running. ({text})")
        }
    }
}

/// A change to an entry that no form waits for: the banner tells how it failed.
#[derive(Debug, Clone, Copy)]
pub(super) enum QuickChange {
    Deletion,
    TimerStart,
    TimerStop,
}

impl QuickChange {
    /// The banner text after `error`, which does not deny a change Harvest can have made.
    pub(super) fn failed(self, error: &SaveError) -> String {
        let (denied, open) = match self {
            Self::Deletion => (
                "A booking was not deleted",
                "a booking was deleted, so it may be gone",
            ),
            Self::TimerStart => (
                "The timer was not started",
                "the timer started, so it may be running",
            ),
            Self::TimerStop => (
                "The timer was not stopped",
                "the timer stopped, so it may have stopped",
            ),
        };
        // One line of the banner, whatever the cause holds.
        let cause = error.to_string().lines().collect::<Vec<_>>().join(" ");
        match error {
            SaveError::Refused(_) => format!("{denied}: {cause}"),
            SaveError::Unconfirmed(_) => {
                format!("Harvest did not confirm that {open}. ({cause})")
            }
        }
    }
}

/// What went wrong by `answer`, for when the entry form can no longer show it; `None` for an answer
/// without an error.
pub(super) fn failed_entry(answer: &EntryMsg) -> Option<String> {
    match answer {
        EntryMsg::Created(request, Err(e)) | EntryMsg::Updated(request, Err(e)) => {
            Some(banner_text(request.date, e))
        }
        EntryMsg::Created(_, Ok(created)) => created.timer_error.as_ref().map(timer_text),
        EntryMsg::Deleted(_, Err(e)) => Some(QuickChange::Deletion.failed(e)),
        EntryMsg::TimerStarted(_, Err(e)) => Some(QuickChange::TimerStart.failed(e)),
        EntryMsg::TimerStopped(_, Err(e)) => Some(QuickChange::TimerStop.failed(e)),
        _ => None,
    }
}

async fn create_entry(
    client: HarvestClient,
    create: CreateTimeEntry,
    start_timer: bool,
) -> Result<CreatedEntry, SaveError> {
    let entry = client.create_time_entry(&create).await?;
    // Typed hours: Harvest only starts a timer on a blank entry, so
    // continue from the typed time like its web timesheet does.
    if !start_timer || entry.is_running {
        return Ok(CreatedEntry {
            entry,
            timer_error: None,
        });
    }
    Ok(match client.restart_timer(entry.id).await {
        Ok(entry) => CreatedEntry {
            entry,
            timer_error: None,
        },
        Err(e) => CreatedEntry {
            entry,
            timer_error: Some(e.into()),
        },
    })
}

impl EasyHarvest {
    /// Adds the created entry to the day's list, unless the user left that date, and to the
    /// budget bookings, then closes the form that sent it. A timer that did not start is named
    /// in the banner.
    pub(super) fn on_created(
        &mut self,
        request: SaveRequest,
        result: Result<CreatedEntry, SaveError>,
    ) -> Task<Message> {
        let CreatedEntry { entry, timer_error } = match result {
            Ok(created) => created,
            Err(e) => return self.on_save_failed(SaveKind::Create, request, &e),
        };
        self.mark_booked_pages_stale();
        self.follow_own_booking(request.date);
        // A create submitted as the lead can still be in flight when
        // impersonation starts; without this guard the response would
        // push the lead's own entry into the member's displayed list.
        let mut stopped = Task::none();
        if self.impersonating.is_none() {
            self.apply_booking_to_budgets(None, Some(&entry));
            // Harvest stops any other timer when a new one starts.
            if entry.is_running {
                stopped = self.stop_other_timers();
            }
            // The user may have moved to another day while the request was in flight, or back to
            // this one, which then already lists the entry.
            if entry.spent_date == self.current_date.iso() {
                match self.entries.iter_mut().find(|e| e.id == entry.id) {
                    Some(slot) => *slot = entry,
                    None => self.entries.push(entry),
                }
            }
        }
        let own_form = self.close_form_of(request);
        let Some(error) = timer_error else {
            return stopped;
        };
        let text = timer_text(&error);
        let topic = Topic::EntryTimer(request.number);
        self.notices.add(topic, text.clone());
        self.leaving.note_failure(topic, text);
        if own_form && matches!(error, SaveError::Unconfirmed(_)) {
            return Task::batch([stopped, self.reload_day()]);
        }
        stopped
    }

    /// Replaces the entry in the day's list and updates the budget bookings, then closes the
    /// form that sent it.
    pub(super) fn on_updated(
        &mut self,
        request: SaveRequest,
        result: Result<TimeEntry, SaveError>,
    ) -> Task<Message> {
        let updated = match result {
            Ok(updated) => updated,
            Err(e) => return self.on_save_failed(SaveKind::Update, request, &e),
        };
        self.mark_booked_pages_stale();
        let budgets = if self.impersonating.is_none() {
            if updated.is_running {
                self.booking.hours_read_at = self.now_stamp;
            }
            self.take_over_entry(&updated)
        } else {
            Task::none()
        };
        self.close_form_of(request);
        self.follow_own_booking(request.date);
        budgets
    }

    /// Unlocks the form that sent the request and shows the error in it, or in the banner when
    /// that form is gone. After an unknown outcome the form's day is reloaded.
    fn on_save_failed(
        &mut self,
        kind: SaveKind,
        request: SaveRequest,
        error: &SaveError,
    ) -> Task<Message> {
        let text = banner_text(request.date, error);
        let topic = Topic::EntrySave(request.number);
        self.leaving.note_failure(topic, text.clone());
        let unconfirmed = matches!(error, SaveError::Unconfirmed(_));
        if unconfirmed {
            self.mark_booked_pages_stale();
            self.follow_own_booking(request.date);
        }
        let Some(form) = self
            .entry_form
            .as_mut()
            .filter(|f| f.request == request.number)
        else {
            self.notices.add(topic, text);
            return Task::none();
        };
        form.submitting = false;
        form.error = Some(form_text(kind, error));
        form.check_day = unconfirmed && kind == SaveKind::Create;
        if unconfirmed {
            self.reload_day()
        } else {
            Task::none()
        }
    }

    /// Closes the form if it sent `request`; any other form stays open. Returns whether it did.
    fn close_form_of(&mut self, request: SaveRequest) -> bool {
        self.entry_form
            .take_if(|f| f.request == request.number)
            .is_some()
    }

    /// Asks Harvest for the shown day again; the list stays until the answer arrives.
    pub(super) fn reload_day(&mut self) -> Task<Message> {
        self.say_closed_lines_again();
        self.load_day(Wait::Quiet)
    }

    /// The (`project_id`, `task_id`) chosen in the form.
    fn chosen_project(&self) -> Option<(i64, i64)> {
        let form = self.entry_form.as_ref()?;
        // Its entry may be on a task that nobody can choose any more.
        if form.keeps_project() {
            return form.selected_project_key;
        }
        let options = &self.cached_project_options;
        // prefer the stable (project_id, task_id) key — it survives
        // an assignments refresh that would invalidate the stored index.
        let chosen = match form.selected_project_key {
            Some((project_id, task_id)) => options
                .iter()
                .find(|o| o.project_id == project_id && o.task_id == task_id),
            None => form
                .selected_project_idx
                .and_then(|idx| options.get(idx))
                .or_else(|| {
                    let query = form.project_query.to_lowercase();
                    options
                        .iter()
                        .find(|o| o.search_text.to_lowercase() == query)
                }),
        };
        chosen.map(|option| (option.project_id, option.task_id))
    }

    fn reject_form(&mut self, text: &str) -> Task<Message> {
        if let Some(form) = &mut self.entry_form {
            form.error = Some(text.to_owned());
        }
        Task::none()
    }

    /// Create or update the entry in the form. With `start_timer` the new
    /// entry is created without hours, so Harvest starts its timer.
    pub(super) fn submit_entry(&mut self, start_timer: bool) -> Task<Message> {
        let Some(form) = &self.entry_form else {
            return Task::none();
        };
        // The view disables the buttons while a request is in flight; this
        // also covers Enter in the notes field.
        if form.submitting {
            return Task::none();
        }
        if start_timer && !self.can_start_timer() {
            return self.reject_form("A timer can only be started today");
        }
        // Unchanged hours stay out of the update: the entry's timer may have moved on, and the
        // shown minutes are coarser than Harvest's hours.
        let hours = if form.hours_unchanged() {
            None
        } else {
            match entry_hours(&form.hours_input, start_timer) {
                Ok(hours) => hours,
                Err(text) => return self.reject_form(text),
            }
        };
        let notes = form.notes_input.trim().to_string();
        let editing_id = form.editing_id;
        let moves_project = !form.keeps_project();
        let Some((project_id, task_id)) = self.chosen_project() else {
            return self.reject_form("Select a project and task");
        };
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        if self.is_installing() {
            return self.reject_form(super::leaving::UPDATE_RUNS);
        }

        self.booking.last_request += 1;
        let request = SaveRequest {
            number: self.booking.last_request,
            date: self.current_date,
        };
        // mark the form as submitting before the async call so the
        // view can disable the submit button and prevent double-submit.
        if let Some(f) = &mut self.entry_form {
            // Who wanted to quit was told in the banner that the last try has failed.
            self.notices.remove(Topic::EntrySave(f.request));
            f.submitting = true;
            f.request = request.number;
            f.error = None;
            f.check_day = false;
        }

        let line = (Topic::Favorites, "Failed to save favorites");
        self.change_store(
            Changer::App,
            |app| &mut app.favorites,
            line,
            |favorites| {
                favorites.record_use(project_id, task_id);
            },
        );
        self.recompute_project_options();

        let answer = if let Some(edit_id) = editing_id {
            let update = UpdateTimeEntry {
                project_id: moves_project.then_some(project_id),
                task_id: moves_project.then_some(task_id),
                spent_date: Some(request.date.iso()),
                hours,
                // An empty text clears the note; a missing field would keep it.
                notes: Some(notes),
            };
            self.answer_for_account(Task::perform(
                async move { Ok(client.update_time_entry(edit_id, &update).await?) },
                move |result| Message::Entry(Box::new(EntryMsg::Updated(request, result))),
            ))
        } else {
            let create = CreateTimeEntry {
                project_id,
                task_id,
                spent_date: request.date.iso(),
                hours,
                notes: (!notes.is_empty()).then_some(notes),
            };
            self.answer_for_account(Task::perform(
                create_entry(client, create, start_timer),
                move |result| Message::Entry(Box::new(EntryMsg::Created(request, result))),
            ))
        };
        self.before_leaving(Change::Entry, answer)
    }
}
