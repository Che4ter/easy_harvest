//! Quitting while a change of several requests is under way in Harvest: the app stays until the
//! answer is there, so that no vacation is booked in part without anybody being told.

use super::{EasyHarvest, Message, Task, UpdateState, window, window_settings};
use std::time::Duration;

#[cfg(test)]
mod tests;

/// How long quitting waits. A request ends after 30 seconds without an answer, and the first
/// requests that take a booking back fit into the rest; a dead network must not keep the app open.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// What a form says while the new version is put in place; the app restarts right after.
pub(super) const UPDATE_RUNS: &str =
    "The app is being updated. Try again when it has started again.";

/// A change in Harvest that takes more than one request, or that a form waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// A vacation: one entry per day, all or none.
    Vacation,
    /// An entry from the form, with the start of its timer.
    Entry,
    /// New hours for the listed bookings after a change of the pensum.
    Correction,
}

#[derive(Debug, Clone, Copy)]
pub enum LeavingMsg {
    /// Harvest has answered the last request of the change.
    Finished(Change),
    /// The time of this wish to quit is over.
    TookTooLong(u64),
}

/// What waits for the changes under way.
#[derive(Debug, Default)]
pub(super) struct Leaving {
    /// Independent of the account: a booking goes on after a log out.
    running: Vec<Change>,
    /// The number of the wish to quit that waits.
    wish: Option<u64>,
    last_wish: u64,
    /// A downloaded version that is installed afterwards.
    update: Option<Vec<u8>>,
    /// A change has failed since the last message, and a page says so.
    has_failed: bool,
}

impl Leaving {
    /// A change has failed: the user has to see it, so the app stays open.
    pub(super) fn note_failure(&mut self) {
        self.has_failed = true;
    }

    /// Keeps a downloaded version until the changes are through.
    pub(super) fn keep_update(&mut self, bytes: Vec<u8>) {
        self.update = Some(bytes);
    }
}

impl EasyHarvest {
    /// `task`, which makes `change` in Harvest; the app does not quit before it has ended.
    pub(super) fn before_leaving(&mut self, change: Change, task: Task<Message>) -> Task<Message> {
        self.leaving.running.push(change);
        task.chain(Task::done(Message::Leaving(LeavingMsg::Finished(change))))
    }

    /// The change that is under way, if there is one.
    pub(super) fn change_under_way(&self) -> Option<Change> {
        let first = self.leaving.running.first().copied();
        first.or_else(|| self.is_correcting().then_some(Change::Correction))
    }

    /// Whether the new version is being put in place: the app is about to end, so nothing may
    /// start that it would cut off.
    pub(super) fn is_installing(&self) -> bool {
        matches!(self.update_state, UpdateState::Installing { .. })
    }

    /// Ends the app, now or after the change under way. The window opens to say so.
    pub(super) fn quit(&mut self) -> Task<Message> {
        if self.change_under_way().is_none() {
            return iced::exit();
        }
        if self.leaving.wish.is_some() {
            return self.open_window_if_closed();
        }
        self.leaving.last_wish += 1;
        let number = self.leaving.last_wish;
        self.leaving.wish = Some(number);
        let limit = Task::perform(tokio::time::sleep(LONGEST_WAIT), move |()| {
            Message::Leaving(LeavingMsg::TookTooLong(number))
        });
        Task::batch([self.open_window_if_closed(), limit])
    }

    pub(super) fn update_leaving(&mut self, msg: LeavingMsg) -> Task<Message> {
        match msg {
            LeavingMsg::Finished(change) => {
                let running = &mut self.leaving.running;
                if let Some(place) = running.iter().position(|&c| c == change) {
                    running.remove(place);
                }
                Task::none()
            }
            LeavingMsg::TookTooLong(number) if self.leaving.wish == Some(number) => {
                tracing::warn!(
                    change = ?self.change_under_way(),
                    "quit without the last answer of Harvest: the change may be there in part"
                );
                iced::exit()
            }
            LeavingMsg::TookTooLong(_) => Task::none(),
        }
    }

    /// After every message: quits or installs what was waiting for a change that is through now. A
    /// change that failed ends the waiting, because its error would close with the window.
    pub(super) fn leave_when_done(&mut self) -> Task<Message> {
        if std::mem::take(&mut self.leaving.has_failed) {
            return self.stay_open();
        }
        if self.change_under_way().is_some() {
            return Task::none();
        }
        if self.leaving.wish.is_some() {
            return iced::exit();
        }
        match self.leaving.update.take() {
            Some(bytes) => self.on_update_downloaded(Ok(bytes)),
            None => Task::none(),
        }
    }

    /// Gives up quitting and installing; the update is offered again.
    fn stay_open(&mut self) -> Task<Message> {
        if self.leaving.update.take().is_some()
            && let UpdateState::Downloading { tag, assets } = &self.update_state
        {
            self.update_state = UpdateState::Available {
                tag: tag.clone(),
                assets: Some(assets.clone()),
            };
        }
        if self.leaving.wish.take().is_some() {
            self.open_window_if_closed()
        } else {
            Task::none()
        }
    }

    /// What the window says while something waits for a change.
    pub(super) fn leaving_notice(&self) -> Option<String> {
        let change = match self.change_under_way()? {
            Change::Vacation => "Booking your vacation.",
            Change::Entry => "Saving your entry.",
            Change::Correction => "Correcting your bookings.",
        };
        let then = if self.leaving.wish.is_some() {
            "The app closes when it is done."
        } else if self.leaving.update.is_some() {
            "The update is installed when it is done."
        } else {
            return None;
        };
        Some(format!("{change} {then}"))
    }

    /// Opens the window if only the tray icon is left.
    pub(super) fn open_window_if_closed(&mut self) -> Task<Message> {
        if self.window_id.is_some() {
            return Task::none();
        }
        let (id, open) = window::open(window_settings());
        self.window_id = Some(id);
        self.window.visible = true;
        open.map(|id| Message::WindowIdReceived(Some(id)))
    }
}
