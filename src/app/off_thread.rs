//! Work that can block for long: the credential store of the system, which may ask the user for a
//! password, and the copy of the data folder. It runs off the thread of the window (RSUI-08). The
//! window takes no input meanwhile, and says what it waits for. Every other message, such as an answer
//! of Harvest or the tray menu, waits and is handled afterwards in its order, so nothing changes under
//! the work: no page saves into a folder that is being copied.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use easy_harvest_store::token::CredentialStore;

use tokio::sync::oneshot;

use super::{EasyHarvest, LeavingMsg, Message, SetupMsg, Task, Topic, WorkDayMsg};

#[cfg(test)]
mod tests;

/// What to do with the result of the work, which it holds.
trait Then: Send {
    fn go_on(self: Box<Self>, app: &mut EasyHarvest) -> Task<Message>;
}

impl<F: FnOnce(&mut EasyHarvest) -> Task<Message> + Send> Then for F {
    fn go_on(self: Box<Self>, app: &mut EasyHarvest) -> Task<Message> {
        self(app)
    }
}

type Run = Box<dyn FnOnce() -> Box<dyn Then> + Send>;

struct Work {
    kind: Kind,
    run: Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    CredentialStore,
    FolderCopy,
}

impl Kind {
    /// What the window says while it runs.
    const fn says(self) -> &'static str {
        match self {
            Self::CredentialStore => {
                "Waiting for the credential store of the system. It may ask for your password."
            }
            Self::FolderCopy => "Changing the data folder.",
        }
    }

    /// Whether the app may end in the middle of it. The credential store may never answer, and has
    /// the token or not. Half a copied folder would be taken for a whole one later.
    const fn can_be_cut_off(self) -> bool {
        matches!(self, Self::CredentialStore)
    }
}

/// The end of a piece of work.
#[derive(Clone)]
pub(crate) struct WorkDone(Arc<Mutex<Option<Box<dyn Then>>>>);

/// Leaves out what the work has found: it can be the token.
impl std::fmt::Debug for WorkDone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkDone").finish_non_exhaustive()
    }
}

impl WorkDone {
    fn new(then: Option<Box<dyn Then>>) -> Self {
        Self(Arc::new(Mutex::new(then)))
    }
}

/// What the app does beside the thread of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The first work of the app reads the token: until then it is not known what to show.
    Starting,
    Working(Kind),
    Idle,
}

/// The work that waits or runs, one piece at a time, and the messages that wait for it.
pub(crate) struct OffThread {
    /// Only such work uses it.
    pub(super) credentials: Arc<dyn CredentialStore>,
    waiting: VecDeque<Work>,
    phase: Phase,
    held: VecDeque<Message>,
    /// The tray icon has opened the window during the work; what follows an opened window waits.
    pub(super) has_opened_window: bool,
    /// Tests run the work at the end of `update`, unless they are about the time in between.
    #[cfg(test)]
    pub(super) is_real: bool,
}

impl OffThread {
    pub(super) fn new(credentials: Arc<dyn CredentialStore>) -> Self {
        Self {
            credentials,
            waiting: VecDeque::new(),
            phase: Phase::Idle,
            held: VecDeque::new(),
            has_opened_window: false,
            #[cfg(test)]
            is_real: false,
        }
    }

    /// The next piece of work reads what the app needs to show anything.
    pub(super) fn begin_start(&mut self) {
        self.phase = Phase::Starting;
    }

    pub(super) fn is_starting(&self) -> bool {
        self.phase == Phase::Starting
    }

    /// Whether work runs or waits for the end of this message.
    pub(super) fn is_busy(&self) -> bool {
        self.phase != Phase::Idle || !self.waiting.is_empty()
    }

    /// What the window says while work runs.
    pub(super) fn notice(&self) -> Option<String> {
        let Phase::Working(kind) = self.phase else {
            return None;
        };
        let then = match (self.holds_quit(), kind.can_be_cut_off()) {
            (false, _) => "",
            (true, false) => " The app closes when it is done.",
            (true, true) => " The app closes when it is done. Quit again to close it now.",
        };
        Some(format!("{}{then}", kind.says()))
    }

    fn holds_quit(&self) -> bool {
        let mut held = self.held.iter();
        held.any(|message| matches!(message, Message::QuitApp))
    }

    fn can_be_cut_off(&self) -> bool {
        matches!(self.phase, Phase::Working(kind) if kind.can_be_cut_off())
    }

    /// Keeps `message` for later. The clock goes on for as long as the question for the password is
    /// open, so only its first tick is kept. The keys of the window are input, which it does not take.
    fn hold(&mut self, message: Message) {
        let is_tick = |message: &Message| matches!(message, Message::WorkDay(WorkDayMsg::Tick));
        let is_key = matches!(
            message,
            Message::TabPressed { .. } | Message::Setup(SetupMsg::Next)
        );
        let is_told_already = is_tick(&message) && self.held.iter().any(is_tick);
        if !is_key && !is_told_already {
            self.held.push_back(message);
        }
    }
}

impl std::fmt::Debug for OffThread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OffThread")
            .field("waiting", &self.waiting.len())
            .field("phase", &self.phase)
            .field("held", &self.held.len())
            .finish_non_exhaustive()
    }
}

impl EasyHarvest {
    /// Runs `work` off the thread of the window once this message is handled, and then `then` with
    /// its result. Meanwhile the window says what it waits for.
    pub(super) fn off_thread<T: Send + 'static>(
        &mut self,
        kind: Kind,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) -> Task<Message> + Send + 'static,
    ) {
        let run: Run = Box::new(move || {
            let result = work();
            Box::new(move |app: &mut Self| then(app, result))
        });
        self.off_thread.waiting.push_back(Work { kind, run });
    }

    /// Handles `message`, or keeps it while work is on its way.
    pub(crate) fn update(&mut self, message: Message) -> Task<Message> {
        if matches!(message, Message::Ignored) {
            return Task::none();
        }
        if self.off_thread.phase != Phase::Idle && !matches!(message, Message::WorkDone(_)) {
            return self.wait_with(message);
        }
        let mut tasks = vec![self.update_now(message), self.start_work()];
        while self.off_thread.phase == Phase::Idle
            && let Some(held) = self.off_thread.held.pop_front()
        {
            tasks.push(self.update_now(held));
            tasks.push(self.start_work());
        }
        Task::batch(tasks)
    }

    /// What `message` does while work is on its way: it is kept, or it does not wait.
    fn wait_with(&mut self, message: Message) -> Task<Message> {
        match message {
            // Asked for with every frame until it is answered.
            Message::WindowDrawn => self.on_window_drawn(),
            // Nothing is under way in Harvest yet.
            Message::QuitApp | Message::WindowCloseRequested(_)
                if self.off_thread.is_starting() =>
            {
                iced::exit()
            }
            Message::QuitApp => self.quit_after_work(),
            // Without a tray icon the app ends with its window.
            Message::WindowCloseRequested(_) if !self.window.tray_available => {
                self.quit_after_work()
            }
            Message::WindowCloseRequested(id) => {
                let held = &mut self.off_thread.held;
                held.retain(|message| !matches!(message, Message::TrayToggle));
                self.off_thread.has_opened_window = false;
                self.close_window(id)
            }
            Message::TrayToggle => {
                self.off_thread.has_opened_window |= self.window_id.is_none();
                self.off_thread.hold(message);
                self.show_window()
            }
            // The change may have ended, but its answer is held.
            Message::Leaving(LeavingMsg::TookTooLong(_)) if self.off_thread.can_be_cut_off() => {
                self.dispatch(message)
            }
            message => {
                self.off_thread.hold(message);
                Task::none()
            }
        }
    }

    /// Quits when the work is done, and at once when the user asks again and the work can be cut
    /// off. With a change under way in Harvest its limit for quitting counts too.
    fn quit_after_work(&mut self) -> Task<Message> {
        if self.change_under_way().is_some() {
            return self.quit();
        }
        if !self.off_thread.holds_quit() {
            self.off_thread.held.push_back(Message::QuitApp);
        } else if self.off_thread.can_be_cut_off() {
            tracing::warn!("quit without the answer of the credential store");
            return iced::exit();
        }
        self.show_window()
    }

    /// Work has failed: who wanted to quit has to see it first.
    pub(super) fn tell_before_leaving(&mut self) -> Task<Message> {
        let held = &mut self.off_thread.held;
        let count = held.len();
        held.retain(|message| !matches!(message, Message::QuitApp));
        let is_held = self.off_thread.held.len() < count;
        if self.give_up_leaving() || is_held {
            self.show_window()
        } else {
            Task::none()
        }
    }

    /// Starts the next piece of work, if there is one.
    pub(super) fn start_work(&mut self) -> Task<Message> {
        #[cfg(test)]
        if !self.off_thread.is_real {
            let mut tasks = Vec::new();
            while let Some(work) = self.off_thread.waiting.pop_front() {
                let done = WorkDone::new(Some((work.run)()));
                tasks.push(self.update_now(Message::WorkDone(done)));
            }
            return Task::batch(tasks);
        }
        let Some(work) = self.off_thread.waiting.pop_front() else {
            return Task::none();
        };
        if self.off_thread.phase == Phase::Idle {
            self.off_thread.phase = Phase::Working(work.kind);
        }
        // Not on the blocking pool: the end of the app would wait for a store that never answers.
        let (done, result) = oneshot::channel();
        let thread = std::thread::Builder::new().name("off_thread".into());
        let run = move || {
            if done.send((work.run)()).is_err() {
                tracing::debug!("the app ended before the work off its thread");
            }
        };
        if let Err(e) = thread.spawn(run) {
            tracing::error!(error = %e, "no thread for the work");
        }
        // Without a thread, and when the work has crashed, `done` is gone.
        let done = Task::perform(result, |then| {
            let then = then.map_err(|e| tracing::error!(error = %e, "work off the thread failed"));
            Message::WorkDone(WorkDone::new(then.ok()))
        });
        Task::batch([done, self.use_held_limit()])
    }

    /// The limit for quitting that ran out during work that could not be cut off, now that the work
    /// can be: it comes only once.
    fn use_held_limit(&mut self) -> Task<Message> {
        if !self.off_thread.can_be_cut_off() {
            return Task::none();
        }
        let is_limit =
            |message: &Message| matches!(message, Message::Leaving(LeavingMsg::TookTooLong(_)));
        let held = std::mem::take(&mut self.off_thread.held);
        let (limits, held): (Vec<_>, _) = held.into_iter().partition(is_limit);
        self.off_thread.held = held.into();
        Task::batch(limits.into_iter().map(|limit| self.dispatch(limit)))
    }

    /// Goes on with what a piece of work has found.
    pub(super) fn finish_work(&mut self, done: &WorkDone) -> Task<Message> {
        let was_starting = self.off_thread.is_starting();
        self.off_thread.phase = Phase::Idle;
        let then = done.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(then) = then {
            let told = self.notices.times_told();
            let task = then.go_on(self);
            if self.notices.times_told() == told {
                return task;
            }
            return Task::batch([task, self.tell_before_leaving()]);
        }
        // The work has crashed, which is a fault of the app.
        if was_starting {
            return iced::exit();
        }
        self.connect.connecting = false;
        let text = "Something went wrong in the app, and what you did last may not be done.";
        self.notices.tell(Topic::Work, text);
        self.tell_before_leaving()
    }
}
