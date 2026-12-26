//! Quitting while a change of several requests is under way in Harvest: the app stays until the
//! answer is there, so that no vacation is booked in part without anybody being told.

use super::{
    EasyHarvest, Message, Page, Person, Task, Topic, UpdateState, window, window_settings,
};
use std::time::Duration;
use tokio::sync::watch;

#[cfg(test)]
pub(super) mod tests;

/// How long quitting waits; a dead network must not keep the app open.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// Without a step. A request ends after 30 seconds without an answer, so this is one that
    /// fails and the one after it.
    without_step: Duration,
    /// In all, however the change goes on.
    in_all: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            without_step: Duration::from_secs(60),
            in_all: Duration::from_mins(5),
        }
    }
}

impl Limits {
    /// Ends when a wish to quit has waited long enough for the change that takes `steps`.
    async fn wait(self, mut steps: watch::Receiver<u64>) {
        let without_step = async {
            while let Ok(Ok(())) = tokio::time::timeout(self.without_step, steps.changed()).await {}
        };
        tokio::select! {
            () = without_step => {}
            () = tokio::time::sleep(self.in_all) => {}
        }
    }
}

/// Counts what a change of several requests has done: each day booked or taken back, each answer
/// to a correction. Quitting waits longer after each.
#[derive(Debug, Clone, Default)]
pub(super) struct Steps(watch::Sender<u64>);

impl Steps {
    pub(super) fn step(&self) {
        self.0.send_modify(|count| *count = count.wrapping_add(1));
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> u64 {
        *self.0.borrow()
    }
}

/// What a form says while the new version is put in place; the app restarts right after.
pub(super) const UPDATE_RUNS: &str =
    "The app is being updated. Try again when it has started again.";

/// Said to somebody who wanted to quit without having seen that something has failed.
const QUIT_AGAIN: &str = "Quit again to close the app.";

/// A change in Harvest that takes more than one request, or that a form waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// A vacation: one entry per day, all or none.
    Vacation,
    /// An entry from the form, with the start of its timer.
    Entry,
    /// New hours for the listed bookings after a change of the pensum.
    Correction,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum LeavingMsg {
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
    /// Only the user installs it now: the restart would take away what the banner says has failed
    /// since the download was started.
    pub(super) is_update_left_to_user: bool,
    /// A failure that the banner has told while the window was closed.
    unseen: Option<Topic>,
    /// What to tell about a change that has failed since the last message.
    failure: Option<(Topic, String)>,
    pub(super) steps: Steps,
    limits: Limits,
}

impl Leaving {
    /// A change has failed: the user has to see it, so the app stays open. The banner says `text`
    /// about `topic` then, because the page that shows the error may not be the open one.
    pub(super) fn note_failure(&mut self, topic: Topic, text: String) {
        self.failure = Some((topic, text));
    }

    /// Keeps a downloaded version until the changes are through, no form is open and the setup is
    /// finished.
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
        first.or_else(|| self.is_correcting_bookings().then_some(Change::Correction))
    }

    /// Whether a downloaded version has to wait: for a change under way, for a form or the first
    /// setup, because the restart takes away what is typed there, or for the user after a failure.
    pub(super) fn must_update_wait(&self) -> bool {
        let is_typed = self.page_with_form().is_some() || self.has_unsaved_field();
        let is_held = self.is_setup_open() || self.leaving.is_update_left_to_user;
        let is_busy = self.change_under_way().is_some() || self.off_thread.is_busy();
        is_busy || is_held || is_typed
    }

    /// The page on which a form is open that can be closed. The forms of members are on the
    /// settings page, in team lead mode only.
    pub(super) fn page_with_form(&self) -> Option<Page> {
        let is_lead = self.settings.team_lead_mode;
        let mut adjusted = self.adjustment_forms.keys();
        let has_adjustment = is_lead && adjusted.any(|who| *who != Person::Own);
        let forms = [
            (
                self.entry_form.is_some() || self.work_day_edit.edit_mode,
                Page::Day,
            ),
            (self.vacation.form.is_some(), Page::Vacation),
            (self.project_tracking.form.is_some(), Page::ProjectTracking),
            (
                self.adjustment_forms.contains_key(&Person::Own),
                Page::Stats,
            ),
            (self.template_form.open || has_adjustment, Page::Settings),
            (self.is_question_open(), Page::Settings),
        ];
        let open = forms.into_iter().find(|(is_open, _)| *is_open);
        open.map(|(_, page)| page)
            .or_else(|| self.page_with_pensum_edit())
    }

    /// Whether a field that is always there in the settings holds what is not saved. The first
    /// setup shows some of them on its own pages.
    pub(super) fn has_unsaved_field(&self) -> bool {
        // These are filled again when the page is opened, so elsewhere nothing of them is left.
        let is_on_page = self.page == Page::Settings;
        let of_page = is_on_page && (self.is_profile_typed() || self.is_data_dir_typed());
        let of_team = self.settings.team_lead_mode
            && (self.team.add_form.is_typed() || self.is_member_start_day_typed());
        let of_app = self.is_carryover_typed() || self.is_web_address_typed();
        !self.is_setup_open() && (of_page || of_app || of_team || self.is_connect_typed())
    }

    /// Whether the downloaded version can be installed but waits, for a form or for the user.
    pub(super) fn is_update_ready(&self) -> bool {
        let is_ready = matches!(self.update_state, UpdateState::Downloading { .. })
            && self.leaving.update.is_some();
        is_ready && self.change_under_way().is_none()
    }

    /// The button in the banner of the update: starts the download, or installs the version that
    /// waits, also with an open form.
    pub(super) fn on_update_pressed(&mut self) -> Task<Message> {
        let is_ready = self.is_update_ready();
        match self.leaving.update.take_if(|_| is_ready) {
            Some(bytes) => self.install_update(bytes),
            None => self.on_start_update(),
        }
    }

    /// Whether the new version is being put in place: the app is about to end, so nothing may
    /// start that it would cut off.
    pub(super) fn is_installing(&self) -> bool {
        matches!(self.update_state, UpdateState::Installing { .. })
    }

    /// Ends the app, now or after the change under way, unless a change was refused or has failed
    /// unseen. The window comes to the front to say so.
    pub(super) fn quit(&mut self) -> Task<Message> {
        // Without its line somebody has closed it, or the change was made again.
        let unseen = self.leaving.unseen.take();
        let is_unseen = unseen.is_some_and(|topic| self.notices.topics().contains(&topic));
        if is_unseen {
            self.notices.tell(Topic::QuitHeld, QUIT_AGAIN);
        }
        if self.holds_quit_to_tell() || is_unseen {
            return self.show_window();
        }
        if self.change_under_way().is_none() {
            return iced::exit();
        }
        if self.leaving.wish.is_some() {
            return self.show_window();
        }
        self.leaving.last_wish += 1;
        let number = self.leaving.last_wish;
        self.leaving.wish = Some(number);
        let steps = self.leaving.steps.0.subscribe();
        let limit = Task::perform(self.leaving.limits.wait(steps), move |()| {
            Message::Leaving(LeavingMsg::TookTooLong(number))
        });
        Task::batch([self.show_window(), limit])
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

    /// After every message: quits or installs when nothing is in the way any more. A
    /// change that failed ends the waiting, because its error would close with the window.
    pub(super) fn leave_when_done(&mut self) -> Task<Message> {
        if let Some((topic, failure)) = self.leaving.failure.take() {
            return self.stay_open(topic, &failure);
        }
        if self.change_under_way().is_some() || self.off_thread.is_busy() {
            return Task::none();
        }
        if self.leaving.wish.is_some() {
            return iced::exit();
        }
        if self.must_update_wait() {
            return Task::none();
        }
        match self.leaving.update.take() {
            Some(bytes) => self.on_update_downloaded(Ok(bytes)),
            None => Task::none(),
        }
    }

    /// Takes back the wish to quit; returns whether there was one.
    pub(super) fn give_up_leaving(&mut self) -> bool {
        self.leaving.wish.take().is_some()
    }

    /// Closes the window but keeps the process alive: the tray icon stays.
    pub(super) fn close_window(&mut self, id: window::Id) -> Task<Message> {
        self.window_id = None;
        self.window.visible = false;
        window::close(id)
    }

    /// Gives up quitting; who wanted to is told the `failure`. A downloaded version stays ready:
    /// it waits for the form that shows the failure. When the banner shows it, it waits for the user,
    /// also if another form is open or shows a later failure: a restart takes the banner away.
    ///
    /// The page about the folder takes the place of every form, so it always gets the line.
    fn stay_open(&mut self, topic: Topic, failure: &str) -> Task<Message> {
        if self.setup.schema.problem().is_some() {
            self.notices.add(topic, failure);
        }
        let is_in_banner = self.notices.is_told(topic, failure);
        self.leaving.is_update_left_to_user |= is_in_banner || self.page_with_form().is_none();
        if self.give_up_leaving() {
            self.notices.add(topic, failure);
            self.show_window()
        } else {
            let was_open = self.window.visible;
            let is_day = matches!(topic, Topic::WorkDaySave(..) | Topic::WorkDayChanged(_));
            let window = if is_day {
                self.show_window()
            } else {
                Task::none()
            };
            if !was_open && (is_day || self.setup.schema.problem().is_some()) {
                self.leaving.unseen = Some(topic);
            }
            window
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

    /// Brings the window to the front, also when it is minimised, or opens it. On Wayland an open
    /// window stays where it is, covered or not.
    pub(super) fn show_window(&mut self) -> Task<Message> {
        match self.window_id {
            Some(id) if self.window.can_come_to_front => {
                Task::batch([window::minimize(id, false), window::gain_focus(id)])
            }
            Some(_) => Task::none(),
            None => self.open_window_if_closed(),
        }
    }

    /// Opens the window if only the tray icon is left.
    pub(super) fn open_window_if_closed(&mut self) -> Task<Message> {
        if self.window_id.is_some() {
            return Task::none();
        }
        let (id, open) = window::open(window_settings());
        self.window_id = Some(id);
        self.window.visible = true;
        self.leaving.unseen = None;
        open.discard()
    }
}
