use std::sync::mpsc::{RecvTimeoutError, TryRecvError};

use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedReceiver;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

use easy_harvest_core::state::work_day::WorkPhase;

// Pre-computed RGBA8 pixel data committed to assets/.
// 64×64 source — tray-icon treats the buffer as @1x logical pixels, so on a
// 2× Retina display this renders as a crisp 32pt icon without upscaling.
const TRAY_32: &[u8] = include_bytes!("../../../assets/tray_32.rgba8");

#[derive(Debug, Clone, PartialEq, Eq)]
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

/// Commands sent from the app to the OS tray thread.
enum TrayCommand {
    UpdatePhase(Option<WorkPhase>),
}

/// What the menu offers for the work day in `phase`; nothing while there is none, because the app
/// is not set up yet.
const fn day_actions(phase: Option<WorkPhase>) -> &'static [TrayAction] {
    match phase {
        Some(WorkPhase::Working) => &[TrayAction::StartBreak, TrayAction::EndDay],
        Some(WorkPhase::OnBreak) => &[TrayAction::EndBreak],
        Some(WorkPhase::Ended) => &[TrayAction::ResumeDay],
        Some(WorkPhase::NotStarted) => &[TrayAction::StartDay],
        None => &[],
    }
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

/// Build a context menu with the [`day_actions`] of `phase`.  Returns the `Menu` and the
/// set of `MenuIds` that the event handler needs to decode clicks.
fn build_menu(phase: Option<WorkPhase>) -> (Menu, MenuIds) {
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
    append_item(&menu, &toggle);
    append_item(&menu, &PredefinedMenuItem::separator());

    let actions = day_actions(phase);
    for action in actions {
        append_item(
            &menu,
            match action {
                TrayAction::ToggleWindow => &toggle,
                TrayAction::StartDay => &start_day,
                TrayAction::StartBreak => &start_break,
                TrayAction::EndBreak => &end_break,
                TrayAction::EndDay => &end_day,
                TrayAction::ResumeDay => &resume_day,
                TrayAction::Quit => &quit,
            },
        );
    }

    if !actions.is_empty() {
        append_item(&menu, &PredefinedMenuItem::separator());
    }
    append_item(&menu, &quit);

    (menu, ids)
}

/// Appends `item` to `menu`; a failed append is not reported (see the `expect`).
fn append_item(menu: &Menu, item: &dyn tray_icon::menu::IsMenuItem) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the menu has no channel to report a failed item, and a missing item is visible to the user"
    )]
    let _ = menu.append(item);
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

/// How long `Tray::start` waits for the tray thread to report that the icon
/// is up.  GTK or Win32 start in well under a second; past 5 s something hangs
/// and the app runs without a tray rather than waiting on it.
const TRAY_INIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Wakes the tray thread out of its blocking wait on the platform event
/// source.  Built on the tray thread, which knows its event source, and handed
/// to the app with the ready signal.
type Wake = Box<dyn Fn() + Send + Sync>;

/// The app's end of the command channel to the tray thread.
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
    use gtk::gio;
    use gtk::prelude::ObjectExt;
    use tokio::sync::mpsc::{UnboundedSender, WeakUnboundedSender};

    use super::TrayEvent;

    /// A wake that makes the GTK main context return from its blocking
    /// iteration, or skip blocking in the next one if it is not waiting yet.
    pub(super) fn waker() -> super::Wake {
        let context = gtk::glib::MainContext::default();
        Box::new(move || context.wakeup())
    }

    /// The name the program that shows the tray icons of a Wayland desktop has on the session bus.
    /// The indicator library looks for the same name.
    const TRAY_HOST: &str = "org.kde.StatusNotifierWatcher";

    /// Reports whether the desktop shows tray icons, now and at each change: GNOME does only with
    /// an extension, which can come and go. On X11 nothing is reported, because the indicator
    /// library has an older kind of icon there for a desktop without such a program. Call on the
    /// tray thread; the reports come while it dispatches events.
    pub(super) fn watch_host(events: &UnboundedSender<TrayEvent>) {
        let wayland = gtk::gdk::Display::default()
            .is_some_and(|display| display.type_().name() == "GdkWaylandDisplay");
        if wayland {
            watch_name(
                gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE),
                events,
            );
        }
    }

    /// Reports [`TrayEvent::HostFound`] or [`TrayEvent::HostGone`] for the owner of [`TRAY_HOST`]
    /// on the session bus `bus`.
    pub(super) fn watch_name(
        bus: Result<gio::DBusConnection, gtk::glib::Error>,
        events: &UnboundedSender<TrayEvent>,
    ) {
        // Weak: the watch must not keep the channel open after the tray thread has ended.
        let report = |events: &WeakUnboundedSender<TrayEvent>, event| {
            if let Some(events) = events.upgrade()
                && events.send(event).is_err()
            {
                tracing::debug!("a tray host report came after the tray was dropped");
            }
        };
        let (found, gone) = (events.downgrade(), events.downgrade());
        match bus {
            Ok(bus) => {
                gio::bus_watch_name_on_connection(
                    &bus,
                    TRAY_HOST,
                    gio::BusNameWatcherFlags::NONE,
                    move |_, _, _| report(&found, TrayEvent::HostFound),
                    move |_, _| report(&gone, TrayEvent::HostGone),
                );
            }
            Err(e) => {
                tracing::warn!(error = %e, "no session bus, so no tray icon is shown");
                report(&gone, TrayEvent::HostGone);
            }
        }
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

/// Run the tray thread's event loop until the `Tray` is dropped or the platform
/// event source quits (`platform::wait_for_event` returns `false`: message loop or GTK quit).
fn run_event_loop(
    tray_icon: &TrayIcon,
    mut ids: MenuIds,
    event_tx: &tokio::sync::mpsc::UnboundedSender<TrayEvent>,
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
                && event_tx.send(TrayEvent::Action(action)).is_err()
            {
                return; // handle dropped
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
            ) && event_tx
                .send(TrayEvent::Action(TrayAction::ToggleWindow))
                .is_err()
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
                Err(TryRecvError::Disconnected) => return, // handle dropped
            }
        }

        if !platform::wait_for_event() {
            return;
        }
    }
}

/// The handle to the OS tray: the events that come from it, and the
/// commands that go to it.
///
/// Dropping it ends the tray thread.
pub struct Tray {
    event_rx: UnboundedReceiver<TrayEvent>,
    cmds: TrayCommands,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray").finish_non_exhaustive()
    }
}

/// What [`Tray::next_event`] wakes up for while the tray runs.
#[derive(Debug)]
pub enum TrayEvent {
    /// The user picked a tray menu item or clicked the icon.
    Action(TrayAction),
    /// The desktop shows tray icons now.
    HostFound,
    /// The desktop shows no tray icons. It can start to at any time.
    HostGone,
    /// The app signalled a work-phase change; the caller sets the new phase.
    PhaseChanged,
    /// The tray thread has ended and the icon with it: no other event comes any more.
    Ended,
}

impl Tray {
    /// Spawn the OS thread that owns the `TrayIcon`.
    ///
    /// # Errors
    ///
    /// - [`TrayError::GtkInit`] if (Linux) GTK cannot be initialised.
    /// - [`TrayError::Icon`] if the embedded icon pixels are rejected.
    /// - [`TrayError::Build`] if the platform refuses to create the tray icon.
    /// - [`TrayError::ThreadSpawn`] if the tray thread cannot be spawned.
    /// - [`TrayError::InitTimedOut`] if the thread does not report back within `TRAY_INIT_TIMEOUT` (5 seconds), or ends before it does.
    pub async fn start(initial_phase: Option<WorkPhase>) -> Result<Self, TrayError> {
        let (event_tx, event_rx) = tokio::sync::mpsc::unbounded_channel::<TrayEvent>();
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

                #[cfg(target_os = "linux")]
                platform::watch_host(&event_tx);

                run_event_loop(&tray_icon, ids, &event_tx, &cmd_rx);
            })
            .map_err(TrayError::ThreadSpawn)?;

        // Wait for the tray to initialise, without blocking a runtime thread.
        match tokio::time::timeout(TRAY_INIT_TIMEOUT, ready_rx).await {
            Ok(Ok(Ok(wake))) => Ok(Self {
                event_rx,
                cmds: TrayCommands {
                    tx: Some(cmd_tx),
                    wake,
                },
            }),
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(_thread_ended)) => Err(TrayError::InitTimedOut(RecvTimeoutError::Disconnected)),
            Err(_elapsed) => Err(TrayError::InitTimedOut(RecvTimeoutError::Timeout)),
        }
    }

    /// Wait for the next tray action or phase change, without a timed wake-up.
    ///
    /// A pending tray event comes before a pending phase change.  Once the tray
    /// thread has ended and its events are taken, only [`TrayEvent::Ended`]
    /// comes.  Cancel-safe: `recv` loses no message when dropped, and a
    /// `notify_one` with no waiter stays stored for the next `notified`.
    pub async fn next_event(&mut self, phase_changed: &Notify) -> TrayEvent {
        tokio::select! {
            biased;
            // The tray thread holds the other end as long as it runs.
            event = self.event_rx.recv() => event.unwrap_or(TrayEvent::Ended),
            () = phase_changed.notified() => TrayEvent::PhaseChanged,
        }
    }

    /// Rebuild the tray menu for `phase`, `None` while the app is not set up.  A tray thread
    /// that has ended takes no commands; the phase is dropped.
    pub fn set_phase(&self, phase: Option<WorkPhase>) {
        self.cmds.send(TrayCommand::UpdatePhase(phase));
    }
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod host_tests;

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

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

    #[test]
    fn the_menu_has_no_work_day_before_the_app_is_set_up() {
        use TrayAction::{EndBreak, EndDay, ResumeDay, StartBreak, StartDay};
        assert_eq!(day_actions(None), []);
        for (phase, actions) in [
            (WorkPhase::NotStarted, &[StartDay][..]),
            (WorkPhase::Working, &[StartBreak, EndDay]),
            (WorkPhase::OnBreak, &[EndBreak]),
            (WorkPhase::Ended, &[ResumeDay]),
        ] {
            assert_eq!(day_actions(Some(phase)), actions, "{phase:?}");
        }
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
        cmds.send(TrayCommand::UpdatePhase(Some(WorkPhase::Working)));
        assert_eq!(*seen.lock().unwrap(), [Seen::Command]);
        drop(cmds);
        assert_eq!(*seen.lock().unwrap(), [Seen::Command, Seen::Closed]);
    }

    #[tokio::test]
    async fn a_pending_action_comes_before_a_pending_phase_change() {
        // `select!` picks a random branch first unless biased; 64 rounds make
        // an unbiased pick fail this test all but certainly.
        for _ in 0..64 {
            let (tx, event_rx) = tokio::sync::mpsc::unbounded_channel();
            let (cmds, _seen) = recording_commands();
            let mut tray = Tray { event_rx, cmds };
            let notify = Notify::new();
            tx.send(TrayEvent::Action(TrayAction::Quit)).unwrap();
            notify.notify_one();
            assert!(matches!(
                tray.next_event(&notify).await,
                TrayEvent::Action(TrayAction::Quit)
            ));
            assert!(matches!(
                tray.next_event(&notify).await,
                TrayEvent::PhaseChanged
            ));
        }
    }

    /// Also when the phase changed at the same moment: nobody can take the new menu.
    #[tokio::test]
    async fn the_end_of_the_tray_thread_is_told() {
        let (tx, event_rx) = tokio::sync::mpsc::unbounded_channel::<TrayEvent>();
        tx.send(TrayEvent::Action(TrayAction::ToggleWindow))
            .unwrap();
        drop(tx);
        let (cmds, _seen) = recording_commands();
        let mut tray = Tray { event_rx, cmds };
        let notify = Notify::new();
        notify.notify_one();
        let mut events = Vec::new();
        for _ in 0..2 {
            let next = tray.next_event(&notify);
            let limit = std::time::Duration::from_secs(5);
            events.push(tokio::time::timeout(limit, next).await.unwrap());
        }
        assert!(
            matches!(
                events[..],
                [
                    TrayEvent::Action(TrayAction::ToggleWindow),
                    TrayEvent::Ended
                ]
            ),
            "{events:?}"
        );
    }

    #[test]
    fn set_phase_queues_the_command_and_wakes_the_thread() {
        let (_tx, event_rx) = tokio::sync::mpsc::unbounded_channel::<TrayEvent>();
        let (cmds, seen) = recording_commands();
        let tray = Tray { event_rx, cmds };
        tray.set_phase(Some(WorkPhase::Working));
        assert_eq!(*seen.lock().unwrap(), [Seen::Command]);
    }
}
