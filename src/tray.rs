use std::sync::{Arc, Mutex};

use iced::Subscription;
use iced::advanced::subscription::{self, EventStream};
use tokio::sync::Notify;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};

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
    InitTimedOut(#[source] std::sync::mpsc::RecvTimeoutError),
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

/// How long the tray thread sleeps after each poll of its channels and the
/// platform event queue.  Bounds command/menu latency while keeping the thread
/// idle between polls.
#[cfg(any(target_os = "linux", target_os = "windows"))]
const TRAY_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
const TRAY_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// Pump the platform event loop so the tray icon can process menu clicks and
/// tray notification messages.  Never blocks.
fn pump_platform_events() {
    // Drain only what is pending: a blocking `main_iteration_do(true)` would
    // stall the tray-command polling until the next GTK event arrives.
    #[cfg(target_os = "linux")]
    while gtk::events_pending() {
        gtk::main_iteration_do(false);
    }
    #[cfg(target_os = "windows")]
    #[expect(
        unsafe_code,
        reason = "Win32 message pump for the tray icon; windows-sys has no safe API"
    )]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
        };
        // Drain all pending messages so the hidden window can process
        // WM_COMMAND (menu clicks) and tray notification messages.
        // SAFETY: MSG is a plain C struct; all-zero bytes are a valid value.
        let mut msg = unsafe { std::mem::zeroed::<MSG>() };
        // SAFETY: `msg` is a valid, writable MSG; a null HWND asks for any
        // message of this thread.
        while unsafe { PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            // SAFETY: `msg` was filled by the PeekMessageW call above.
            unsafe { TranslateMessage(&raw const msg) };
            // SAFETY: `msg` was filled by the PeekMessageW call above.
            unsafe { DispatchMessageW(&raw const msg) };
        }
    }
}

/// One tick of the tray thread's pacing: pump pending platform events, then
/// wait before the next poll.
fn pump_and_wait(pump: impl FnOnce()) {
    pump();
    std::thread::sleep(TRAY_POLL_INTERVAL);
}

/// Spawn the OS thread that owns the `TrayIcon`.
///
/// Returns a channel to receive tray actions from the menu, and a channel to
/// send phase-update commands to the tray thread.
///
/// # Errors
///
/// - [`TrayError::GtkInit`] if (Linux) GTK cannot be initialised.
/// - [`TrayError::Icon`] if the embedded icon pixels are rejected.
/// - [`TrayError::Build`] if the platform refuses to create the tray icon.
/// - [`TrayError::ThreadSpawn`] if the tray thread cannot be spawned.
/// - [`TrayError::InitTimedOut`] if the thread does not report back within 5 seconds, or ends before it does.
fn spawn_tray_thread(
    initial_phase: WorkPhase,
) -> Result<
    (
        std::sync::mpsc::Receiver<TrayAction>,
        std::sync::mpsc::Sender<TrayCommand>,
    ),
    TrayError,
> {
    let (action_tx, action_rx) = std::sync::mpsc::channel::<TrayAction>();
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<TrayCommand>();

    // One-shot channel so the spawned thread can report success or failure.
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), TrayError>>();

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

            let (menu, mut ids) = build_menu(initial_phase);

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
            let _ = ready_tx.send(Ok(()));

            // Event loop: poll menu events, icon clicks, and incoming commands.
            let menu_rx = MenuEvent::receiver();
            let icon_rx = TrayIconEvent::receiver();
            loop {
                // Check for menu clicks (non-blocking).
                while let Ok(event) = menu_rx.try_recv() {
                    if let Some(action) = map_menu_event(&event.id, &ids)
                        && action_tx.send(action).is_err()
                    {
                        return; // subscription dropped
                    }
                }

                // Check for tray icon clicks — left-click toggles the window.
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

                // Check for phase-update commands (non-blocking).
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        TrayCommand::UpdatePhase(phase) => {
                            let (new_menu, new_ids) = build_menu(phase);
                            tray_icon.set_menu(Some(Box::new(new_menu)));
                            ids = new_ids;
                        }
                    }
                }

                pump_and_wait(pump_platform_events);
            }
        })
        .map_err(TrayError::ThreadSpawn)?;

    // Wait for the tray to initialise (with a timeout).
    match ready_rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(Ok(())) => Ok((action_rx, cmd_tx)),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(TrayError::InitTimedOut(e)),
    }
}

enum TrayState {
    Bootstrap(Arc<Mutex<WorkPhase>>, Arc<Notify>),
    Active {
        action_rx: std::sync::mpsc::Receiver<TrayAction>,
        cmd_tx: std::sync::mpsc::Sender<TrayCommand>,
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
                        match spawn_tray_thread(initial_phase) {
                            Ok((action_rx, cmd_tx)) => Some((
                                Message::TrayReady,
                                TrayState::Active {
                                    action_rx,
                                    cmd_tx,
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
                        action_rx,
                        cmd_tx,
                        notify,
                        phase,
                    } => {
                        // Use tokio::select! to wait for either a menu action
                        // or a notify signal to update the phase.
                        loop {
                            // First, drain any pending actions.
                            if let Ok(action) = action_rx.try_recv() {
                                let msg = match action {
                                    TrayAction::ToggleWindow => Message::TrayToggle,
                                    TrayAction::StartDay => {
                                        Message::WorkDay(crate::app::WorkDayMsg::Start)
                                    }
                                    TrayAction::StartBreak => {
                                        Message::WorkDay(crate::app::WorkDayMsg::StartBreak)
                                    }
                                    TrayAction::EndBreak => {
                                        Message::WorkDay(crate::app::WorkDayMsg::EndBreak)
                                    }
                                    TrayAction::EndDay => {
                                        Message::WorkDay(crate::app::WorkDayMsg::End)
                                    }
                                    TrayAction::ResumeDay => {
                                        Message::WorkDay(crate::app::WorkDayMsg::Resume)
                                    }
                                    TrayAction::Quit => Message::QuitApp,
                                };
                                return Some((
                                    msg,
                                    TrayState::Active {
                                        action_rx,
                                        cmd_tx,
                                        notify,
                                        phase,
                                    },
                                ));
                            }

                            // Wait for either a notify signal or a short timeout
                            // to check the action channel again.
                            tokio::select! {
                                () = notify.notified() => {
                                    let new_phase = phase.lock().map_or_default(|p| *p);
                                    #[expect(
                                        clippy::let_underscore_must_use,
                                        reason = "the tray thread has ended when the receiver is gone"
                                    )]
                                    let _ = cmd_tx.send(TrayCommand::UpdatePhase(new_phase));
                                    return Some((
                                        Message::TrayMenuRefreshed,
                                        TrayState::Active { action_rx, cmd_tx, notify, phase },
                                    ));
                                }
                                () = tokio::time::sleep(std::time::Duration::from_millis(100)) => {
                                    // Loop back to check action_rx again.
                                }
                            }
                        }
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
            TrayError::InitTimedOut(std::sync::mpsc::RecvTimeoutError::Timeout).to_string(),
            "Tray init timed out"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn tray_error_gtk_init_display() {
        assert_eq!(TrayError::GtkInit.to_string(), "GTK init failed");
    }

    #[test]
    fn tray_tick_waits_after_pumping_instead_of_spinning() {
        // The tray thread runs `pump_and_wait` in an endless loop; without a
        // wait it busy-loops at 100 % of a core.
        const TICKS: u32 = 10;
        assert!(TRAY_POLL_INTERVAL >= std::time::Duration::from_millis(5));
        let mut pumps = 0;
        let start = std::time::Instant::now();
        for _ in 0..TICKS {
            pump_and_wait(|| pumps += 1);
        }
        let elapsed = start.elapsed();
        assert_eq!(pumps, TICKS);
        assert!(
            elapsed >= TRAY_POLL_INTERVAL * TICKS,
            "{TICKS} ticks took {elapsed:?}, expected at least {:?}",
            TRAY_POLL_INTERVAL * TICKS
        );
    }
}
