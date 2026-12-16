use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};

use iced::Subscription;
use iced::advanced::subscription::{self, EventStream};
use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedReceiver;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::state::work_day::WorkPhase;

// Pre-computed RGBA8 pixel data committed to assets/.
// 64×64 source — tray-icon treats the buffer as @1x logical pixels, so on a
// 2× Retina display this renders as a crisp 32pt icon without upscaling.
const TRAY_32: &[u8] = include_bytes!("../assets/tray_32.rgba8");

#[derive(Debug, Clone)]
pub enum TrayAction {
    ToggleWindow,
    StartDay,
    StartBreak,
    EndBreak,
    EndDay,
    ResumeDay,
    Quit,
}

/// Why the tray thread could not start.
///
/// Each variant's text is what is logged for a failed start.
#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    /// GTK, which the Linux tray needs, cannot be initialised.
    #[cfg(target_os = "linux")]
    #[error("GTK init failed")]
    GtkInit,
    /// The embedded tray icon pixels are rejected.
    #[error("Icon error: {0}")]
    Icon(#[source] tray_icon::BadIcon),
    /// The platform refuses to create the tray icon.
    #[error("TrayIcon build error: {0}")]
    Build(#[source] tray_icon::Error),
    /// The OS thread that owns the tray icon cannot be spawned.
    #[error("Thread spawn error: {0}")]
    ThreadSpawn(#[source] std::io::Error),
    /// The tray thread did not report back within 5 seconds, or ended first.
    #[error("Tray init timed out")]
    InitTimedOut(#[source] RecvTimeoutError),
}

/// Commands sent from the iced subscription to the OS tray thread.
enum TrayCommand {
    UpdatePhase(WorkPhase),
}

/// Identifiers for the menu items.  Each phase-dependent action gets an id so
/// we can match incoming `MenuEvent` back to the correct `TrayAction`.
struct MenuIds {
    toggle: tray_icon::menu::MenuId,
    start_day: tray_icon::menu::MenuId,
    start_break: tray_icon::menu::MenuId,
    end_break: tray_icon::menu::MenuId,
    end_day: tray_icon::menu::MenuId,
    resume_day: tray_icon::menu::MenuId,
    quit: tray_icon::menu::MenuId,
}

/// Build a context menu for the given work-phase.  Returns the `Menu` and the
/// set of `MenuIds` that the event handler needs to decode clicks.
fn build_menu(phase: WorkPhase) -> (Menu, MenuIds) {
    let toggle = MenuItem::new("Open Easy Harvest", true, None);
    let start_day = MenuItem::new("Start Day", true, None);
    let start_break = MenuItem::new("Start Break", true, None);
    let end_break = MenuItem::new("End Break", true, None);
    let end_day = MenuItem::new("End Day", true, None);
    let resume_day = MenuItem::new("Resume Day", true, None);
    let quit = MenuItem::new("Quit Easy Harvest", true, None);

    let ids = MenuIds {
        toggle: toggle.id().clone(),
        start_day: start_day.id().clone(),
        start_break: start_break.id().clone(),
        end_break: end_break.id().clone(),
        end_day: end_day.id().clone(),
        resume_day: resume_day.id().clone(),
        quit: quit.id().clone(),
    };

    let menu = Menu::new();
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
    )]
    let _ = menu.append(&toggle);
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
    )]
    let _ = menu.append(&PredefinedMenuItem::separator());

    match phase {
        WorkPhase::NotStarted => {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
            )]
            let _ = menu.append(&start_day);
        }
        WorkPhase::Working => {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
            )]
            let _ = menu.append(&start_break);
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
            )]
            let _ = menu.append(&end_day);
        }
        WorkPhase::OnBreak => {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
            )]
            let _ = menu.append(&end_break);
        }
        WorkPhase::Ended => {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
            )]
            let _ = menu.append(&resume_day);
        }
    }

    #[expect(
        clippy::let_underscore_must_use,
        reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
    )]
    let _ = menu.append(&PredefinedMenuItem::separator());
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
    )]
    let _ = menu.append(&quit);

    (menu, ids)
}

fn map_menu_event(id: &tray_icon::menu::MenuId, ids: &MenuIds) -> Option<TrayAction> {
    if id == &ids.toggle {
        Some(TrayAction::ToggleWindow)
    } else if id == &ids.start_day {
        Some(TrayAction::StartDay)
    } else if id == &ids.start_break {
        Some(TrayAction::StartBreak)
    } else if id == &ids.end_break {
        Some(TrayAction::EndBreak)
    } else if id == &ids.end_day {
        Some(TrayAction::EndDay)
    } else if id == &ids.resume_day {
        Some(TrayAction::ResumeDay)
    } else if id == &ids.quit {
        Some(TrayAction::Quit)
    } else {
        None
    }
}

/// How long the subscription waits for the tray thread to report that the icon
/// is up.  GTK or Win32 start in well under a second; past 5 s something hangs
/// and the app runs without a tray rather than waiting on it.
const TRAY_INIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Wakes the tray thread out of its blocking wait on the platform event
/// source.  Built on the tray thread, which knows its event source, and handed
/// to the subscription with the ready signal.
type Wake = Box<dyn Fn() + Send + Sync>;

/// The subscription's end of the command channel to the tray thread.
///
/// The tray thread sleeps in its platform event wait, not on the channel, so
/// every command is followed by a wake.  Dropping this closes the channel and
/// wakes the thread once more; the thread sees the closed channel and ends.
struct TrayCommands {
    tx: Option<std::sync::mpsc::Sender<TrayCommand>>,
    wake: Wake,
}

impl TrayCommands {
    /// Queue `cmd`, then wake the tray thread so it reads it now.  A tray
    /// thread that has ended takes no commands; the command is dropped.
    fn send(&self, cmd: TrayCommand) {
        if let Some(tx) = &self.tx
            && tx.send(cmd).is_ok()
        {
            (self.wake)();
        }
    }
}

impl Drop for TrayCommands {
    fn drop(&mut self) {
        // Close the channel before the wake, so the woken thread finds it closed.
        drop(self.tx.take());
        (self.wake)();
    }
}

/// The platform event source of the tray thread on Linux: the GTK main context.
#[cfg(target_os = "linux")]
mod platform {
    /// A wake that makes the GTK main context return from its blocking
    /// iteration, or skip blocking in the next one if it is not waiting yet.
    pub(super) fn waker() -> super::Wake {
        let context = gtk::glib::MainContext::default();
        Box::new(move || context.wakeup())
    }

    /// Block until GTK has dispatched one event (menu clicks arrive this way)
    /// or [`waker`]'s wake comes.  Returns `false` when no event can come
    /// any more; GTK never says so.
    pub(super) fn wait_for_event() -> bool {
        gtk::main_iteration_do(true);
        true
    }
}

/// The platform event source of the tray thread on Windows: the thread's
/// message queue, which the tray icon's hidden window reads from.
#[cfg(target_os = "windows")]
#[expect(
    unsafe_code,
    reason = "Win32 message loop and thread wake-up for the tray icon; windows-sys has no safe API"
)]
mod platform {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_NULL,
    };

    /// A wake that posts an empty message to the calling thread's queue.
    /// Call on the tray thread.
    pub(super) fn waker() -> super::Wake {
        // SAFETY: GetCurrentThreadId has no preconditions.
        let thread_id = unsafe { GetCurrentThreadId() };
        Box::new(move || {
            // SAFETY: plain values only. When the thread has ended the call
            // either fails (nothing is posted) or, if Windows has reused the
            // id for another thread of this process, posts a WM_NULL there.
            // WM_NULL is a no-op for every window procedure and message loop,
            // so a late wake to a reused id is harmless.
            unsafe { PostThreadMessageW(thread_id, WM_NULL, 0, 0) };
        })
    }

    /// Block until one message has arrived and been dispatched (menu clicks
    /// and tray notifications reach the hidden window this way).  Returns
    /// `false` on `WM_QUIT` or an error: no further message will come.
    pub(super) fn wait_for_event() -> bool {
        // SAFETY: MSG is a plain C struct; all-zero bytes are a valid value.
        let mut msg = unsafe { std::mem::zeroed::<MSG>() };
        // SAFETY: `msg` is a valid, writable MSG; a null HWND asks for any
        // message of this thread, thread messages included.
        let got = unsafe { GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) };
        if got <= 0 {
            return false;
        }
        // SAFETY: `msg` was filled by the GetMessageW call above.
        unsafe { TranslateMessage(&raw const msg) };
        // SAFETY: `msg` was filled by the GetMessageW call above.
        unsafe { DispatchMessageW(&raw const msg) };
        true
    }
}

/// Run the tray thread's event loop until the subscription is dropped or the platform
/// event source quits (`platform::wait_for_event` returns `false`: message loop or GTK quit).
fn run_event_loop(
    tray_icon: &TrayIcon,
    mut ids: MenuIds,
    action_tx: &tokio::sync::mpsc::UnboundedSender<TrayAction>,
    cmd_rx: &std::sync::mpsc::Receiver<TrayCommand>,
) {
    // Event loop: block on the platform event source, then handle what
    // the dispatched event produced.  Menu and icon events are sent
    // while this thread dispatches, so they are queued by the time
    // `wait_for_event` returns; commands come with a wake.
    let menu_rx = MenuEvent::receiver();
    let icon_rx = TrayIconEvent::receiver();
    loop {
        while let Ok(event) = menu_rx.try_recv() {
            if let Some(action) = map_menu_event(&event.id, &ids)
                && action_tx.send(action).is_err()
            {
                return; // subscription dropped
            }
        }

        // Left-click on the tray icon toggles the window.
        // Do NOT match DoubleClick: on Windows a double-click fires
        // both Click and DoubleClick, causing ToggleWindow twice
        // (open then immediately close).
        while let Ok(event) = icon_rx.try_recv() {
            if matches!(
                &event,
                TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    ..
                }
            ) && action_tx.send(TrayAction::ToggleWindow).is_err()
            {
                return;
            }
        }

        loop {
            match cmd_rx.try_recv() {
                Ok(TrayCommand::UpdatePhase(phase)) => {
                    let (new_menu, new_ids) = build_menu(phase);
                    tray_icon.set_menu(Some(Box::new(new_menu)));
                    ids = new_ids;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return, // subscription dropped
            }
        }

        if !platform::wait_for_event() {
            return;
        }
    }
}

/// Spawn the OS thread that owns the `TrayIcon`.
///
/// Returns a channel to receive tray actions from the menu, and the handle
/// that sends phase-update commands to the tray thread.
///
/// # Errors
///
/// - [`TrayError::GtkInit`] if (Linux) GTK cannot be initialised.
/// - [`TrayError::Icon`] if the embedded icon pixels are rejected.
/// - [`TrayError::Build`] if the platform refuses to create the tray icon.
/// - [`TrayError::ThreadSpawn`] if the tray thread cannot be spawned.
/// - [`TrayError::InitTimedOut`] if the thread does not report back within [`TRAY_INIT_TIMEOUT`], or ends before it does.
async fn spawn_tray_thread(
    initial_phase: WorkPhase,
) -> Result<(UnboundedReceiver<TrayAction>, TrayCommands), TrayError> {
    let (action_tx, action_rx) = tokio::sync::mpsc::unbounded_channel::<TrayAction>();
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<TrayCommand>();

    // One-shot channel so the spawned thread can report success or failure.
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<Result<Wake, TrayError>>();

    std::thread::Builder::new()
        .name("tray-icon".into())
        .spawn(move || {
            // On Linux, tray-icon uses libappindicator which requires GTK.
            // Initialize GTK on this thread so the tray can render.
            #[cfg(target_os = "linux")]
            if gtk::init().is_err() {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "the receiver may already be gone; the thread ends right after"
                )]
                let _ = ready_tx.send(Err(TrayError::GtkInit));
                return;
            }

            // Build initial menu and icon.
            let icon = match Icon::from_rgba(TRAY_32.to_vec(), 64, 64) {
                Ok(i) => i,
                Err(e) => {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "the receiver may already be gone; the thread ends right after"
                    )]
                    let _ = ready_tx.send(Err(TrayError::Icon(e)));
                    return;
                }
            };

            let (menu, ids) = build_menu(initial_phase);

            let tray_icon = match TrayIconBuilder::new()
                .with_tooltip("Easy Harvest")
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .build()
            {
                Ok(t) => t,
                Err(e) => {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "the receiver may already be gone; the thread ends right after"
                    )]
                    let _ = ready_tx.send(Err(TrayError::Build(e)));
                    return;
                }
            };

            #[expect(
                clippy::let_underscore_must_use,
                reason = "the receiver may already be gone; the thread ends right after"
            )]
            let _ = ready_tx.send(Ok(platform::waker()));

            run_event_loop(&tray_icon, ids, &action_tx, &cmd_rx);
        })
        .map_err(TrayError::ThreadSpawn)?;

    // Wait for the tray to initialise, without blocking a runtime thread.
    match tokio::time::timeout(TRAY_INIT_TIMEOUT, ready_rx).await {
        Ok(Ok(Ok(wake))) => Ok((
            action_rx,
            TrayCommands {
                tx: Some(cmd_tx),
                wake,
            },
        )),
        Ok(Ok(Err(e))) => Err(e),
        Ok(Err(_thread_ended)) => Err(TrayError::InitTimedOut(RecvTimeoutError::Disconnected)),
        Err(_elapsed) => Err(TrayError::InitTimedOut(RecvTimeoutError::Timeout)),
    }
}

/// What the subscription wakes up for while the tray runs.
#[derive(Debug)]
enum Wakeup {
    /// The user picked a tray menu item or clicked the icon.
    Action(TrayAction),
    /// The app changed the work phase; the tray menu is rebuilt.
    PhaseChanged,
}

/// Wait for the next tray action or phase change, without a timed wake-up.
///
/// A pending action comes before a pending phase change.  Once the tray
/// thread has ended (`action_rx` closed), only phase changes come.
async fn next_wakeup(action_rx: &mut UnboundedReceiver<TrayAction>, notify: &Notify) -> Wakeup {
    // Both futures are cancel-safe: `recv` loses no message when dropped, and
    // a `notify_one` with no waiter stays stored for the next `notified`.
    tokio::select! {
        biased;
        // A closed channel yields `None`, which disables this branch.
        Some(action) = action_rx.recv() => Wakeup::Action(action),
        () = notify.notified() => Wakeup::PhaseChanged,
    }
}

/// The app message for a tray action.
fn action_message(action: &TrayAction) -> crate::app::Message {
    use crate::app::{Message, WorkDayMsg};
    match action {
        TrayAction::ToggleWindow => Message::TrayToggle,
        TrayAction::StartDay => Message::WorkDay(WorkDayMsg::Start),
        TrayAction::StartBreak => Message::WorkDay(WorkDayMsg::StartBreak),
        TrayAction::EndBreak => Message::WorkDay(WorkDayMsg::EndBreak),
        TrayAction::EndDay => Message::WorkDay(WorkDayMsg::End),
        TrayAction::ResumeDay => Message::WorkDay(WorkDayMsg::Resume),
        TrayAction::Quit => Message::QuitApp,
    }
}

enum TrayState {
    Bootstrap(Arc<Mutex<WorkPhase>>, Arc<Notify>),
    Active {
        action_rx: UnboundedReceiver<TrayAction>,
        cmds: TrayCommands,
        notify: Arc<Notify>,
        phase: Arc<Mutex<WorkPhase>>,
    },
    Failed,
}

struct TrayRecipe {
    phase: Arc<Mutex<WorkPhase>>,
    update_notify: Arc<Notify>,
}

impl subscription::Recipe for TrayRecipe {
    type Output = crate::app::Message;

    fn hash(&self, state: &mut subscription::Hasher) {
        use std::hash::Hash;
        "easy_harvest_tray".hash(state);
    }

    fn stream(
        self: Box<Self>,
        _input: EventStream,
    ) -> iced::futures::stream::BoxStream<'static, Self::Output> {
        use crate::app::Message;
        use iced::futures::stream;

        Box::pin(stream::unfold(
            TrayState::Bootstrap(self.phase, self.update_notify),
            |state| async move {
                match state {
                    TrayState::Bootstrap(phase, notify) => {
                        let initial_phase = phase.lock().map_or_default(|p| *p);
                        match spawn_tray_thread(initial_phase).await {
                            Ok((action_rx, cmds)) => Some((
                                Message::TrayReady,
                                TrayState::Active {
                                    action_rx,
                                    cmds,
                                    notify,
                                    phase,
                                },
                            )),
                            Err(e) => {
                                tracing::warn!(error = %e, "tray spawn failed");
                                Some((Message::TrayUnavailable, TrayState::Failed))
                            }
                        }
                    }
                    TrayState::Active {
                        mut action_rx,
                        cmds,
                        notify,
                        phase,
                    } => {
                        let msg = match next_wakeup(&mut action_rx, &notify).await {
                            Wakeup::Action(action) => action_message(&action),
                            Wakeup::PhaseChanged => {
                                let new_phase = phase.lock().map_or_default(|p| *p);
                                cmds.send(TrayCommand::UpdatePhase(new_phase));
                                Message::TrayMenuRefreshed
                            }
                        };
                        Some((
                            msg,
                            TrayState::Active {
                                action_rx,
                                cmds,
                                notify,
                                phase,
                            },
                        ))
                    }
                    TrayState::Failed => None,
                }
            },
        ))
    }
}

pub fn tray_subscription(
    phase: Arc<Mutex<WorkPhase>>,
    update_notify: Arc<Notify>,
) -> Subscription<crate::app::Message> {
    iced::advanced::subscription::from_recipe(TrayRecipe {
        phase,
        update_notify,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_error_display_matches_the_old_strings() {
        let bad_icon = || tray_icon::BadIcon::ByteCountNotDivisibleBy4 { byte_count: 5 };
        assert_eq!(
            TrayError::Icon(bad_icon()).to_string(),
            format!("Icon error: {}", bad_icon())
        );
        assert_eq!(
            TrayError::ThreadSpawn(std::io::Error::other("no threads")).to_string(),
            "Thread spawn error: no threads"
        );
        assert_eq!(
            TrayError::InitTimedOut(RecvTimeoutError::Timeout).to_string(),
            "Tray init timed out"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn tray_error_gtk_init_display() {
        assert_eq!(TrayError::GtkInit.to_string(), "GTK init failed");
    }

    /// What a test wake saw in the command channel each time it ran.
    #[derive(Debug, PartialEq)]
    enum Seen {
        Command,
        Empty,
        Closed,
    }

    /// `TrayCommands` with a wake that records what the tray thread would
    /// find in the channel at that moment.
    fn recording_commands() -> (TrayCommands, Arc<Mutex<Vec<Seen>>>) {
        let (tx, rx) = std::sync::mpsc::channel::<TrayCommand>();
        let rx = Mutex::new(rx);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let wake: Wake = Box::new(move || {
            let observed = match rx.lock().unwrap().try_recv() {
                Ok(TrayCommand::UpdatePhase(_)) => Seen::Command,
                Err(TryRecvError::Empty) => Seen::Empty,
                Err(TryRecvError::Disconnected) => Seen::Closed,
            };
            log.lock().unwrap().push(observed);
        });
        (TrayCommands { tx: Some(tx), wake }, seen)
    }

    #[test]
    fn a_command_is_queued_before_the_tray_thread_is_woken() {
        let (cmds, seen) = recording_commands();
        cmds.send(TrayCommand::UpdatePhase(WorkPhase::Working));
        assert_eq!(*seen.lock().unwrap(), [Seen::Command]);
        drop(cmds);
        assert_eq!(*seen.lock().unwrap(), [Seen::Command, Seen::Closed]);
    }

    #[tokio::test]
    async fn a_pending_action_comes_before_a_pending_phase_change() {
        // `select!` picks a random branch first unless biased; 64 rounds make
        // an unbiased pick fail this test all but certainly.
        for _ in 0..64 {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let notify = Notify::new();
            tx.send(TrayAction::Quit).unwrap();
            notify.notify_one();
            assert!(matches!(
                next_wakeup(&mut rx, &notify).await,
                Wakeup::Action(TrayAction::Quit)
            ));
            assert!(matches!(
                next_wakeup(&mut rx, &notify).await,
                Wakeup::PhaseChanged
            ));
        }
    }

    #[tokio::test]
    async fn phase_changes_still_come_after_the_tray_thread_ended() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TrayAction>();
        drop(tx);
        let notify = Notify::new();
        notify.notify_one();
        let woke = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            next_wakeup(&mut rx, &notify),
        )
        .await
        .unwrap();
        assert!(matches!(woke, Wakeup::PhaseChanged));
    }

    #[test]
    fn tray_actions_map_to_their_app_messages() {
        use crate::app::{Message, WorkDayMsg};
        assert!(matches!(
            action_message(&TrayAction::ToggleWindow),
            Message::TrayToggle
        ));
        assert!(matches!(
            action_message(&TrayAction::StartDay),
            Message::WorkDay(WorkDayMsg::Start)
        ));
        assert!(matches!(
            action_message(&TrayAction::StartBreak),
            Message::WorkDay(WorkDayMsg::StartBreak)
        ));
        assert!(matches!(
            action_message(&TrayAction::EndBreak),
            Message::WorkDay(WorkDayMsg::EndBreak)
        ));
        assert!(matches!(
            action_message(&TrayAction::EndDay),
            Message::WorkDay(WorkDayMsg::End)
        ));
        assert!(matches!(
            action_message(&TrayAction::ResumeDay),
            Message::WorkDay(WorkDayMsg::Resume)
        ));
        assert!(matches!(
            action_message(&TrayAction::Quit),
            Message::QuitApp
        ));
    }
}
