use std::sync::{Arc, Mutex};

use tokio::sync::Notify;

use easy_harvest_core::state::work_day::WorkPhase;
use easy_harvest_platform::tray::{Tray, TrayAction, TrayError, TrayEvent};

use super::{
    EasyHarvest, Message, ProjectTrackingMsg, SetupMsg, Subscription, WorkDayMsg, keyboard, window,
};

/// What the app and the tray's subscription share.
#[derive(Debug, Clone, Default)]
pub(crate) struct TrayLink {
    phase: Arc<Mutex<Option<WorkPhase>>>,
    changed: Arc<Notify>,
}

impl TrayLink {
    /// Without a phase the tray menu has no work day.
    pub(super) fn show(&self, phase: Option<WorkPhase>) {
        if let Ok(mut lock) = self.phase.lock() {
            *lock = phase;
        }
        self.changed.notify_one();
    }

    pub(super) fn phase(&self) -> Option<WorkPhase> {
        self.phase.lock().map_or_default(|phase| *phase)
    }
}

// ── Subscription ──────────────────────────────────────────────────────────────

impl EasyHarvest {
    pub(crate) fn subscription(&self) -> Subscription<Message> {
        let tick = iced::time::every(tick_period(self.window.visible))
            .map(|_| Message::WorkDay(WorkDayMsg::Tick));

        let tab = keyboard::listen().filter_map(|event| match event {
            keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Tab),
                modifiers,
                ..
            } => Some(Message::TabPressed {
                shift: modifiers.shift(),
            }),
            _ => None,
        });

        // Moving the window between monitors with different DPI/scaling can
        // leave the render surface at a stale size (blurry, stretched UI).
        let rescaled = window::events().filter_map(|(id, event)| match event {
            window::Event::Rescaled(_) => Some(Message::WindowRescaled(id)),
            _ => None,
        });

        let drawn = self.first_window_drawn();

        // Card drag on the Projects page: release drops, Escape cancels.
        let drag = if self.project_tracking.drag.is_some() {
            iced::event::listen_with(drag_event)
        } else {
            Subscription::none()
        };

        // Without a field in focus: a field hands on its own.
        let enter = if self.is_next_on_enter() {
            keyboard::listen().filter_map(|event| next_on_enter(&event))
        } else {
            Subscription::none()
        };

        let with_tray = match &self.tray {
            Some(link) => Subscription::batch([
                window::close_requests().map(Message::WindowCloseRequested),
                iced::advanced::subscription::from_recipe(TrayRecipe(link.clone())),
            ]),
            None => Subscription::none(),
        };

        Subscription::batch([tick, tab, rescaled, drawn, drag, enter, with_tray])
    }
}

impl EasyHarvest {
    /// Says that a window was drawn, until [`Self::on_window_drawn`] knows it.
    pub(super) fn first_window_drawn(&self) -> Subscription<Message> {
        if self.update_schedule.is_window_awaited() {
            window::frames().map(|_| Message::WindowDrawn)
        } else {
            Subscription::none()
        }
    }
}

/// Enter is the orange button. A key that is held down counts once: it would press the buttons of
/// the pages after this one too.
fn next_on_enter(event: &keyboard::Event) -> Option<Message> {
    match event {
        keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter),
            repeat: false,
            ..
        } => Some(Message::Setup(SetupMsg::Next)),
        _ => None,
    }
}

/// How often the clock is read. While only the tray icon is left, once a minute is enough to
/// give its menu the new day soon after midnight or a wake-up.
pub(super) fn tick_period(visible: bool) -> std::time::Duration {
    std::time::Duration::from_secs(if visible { 30 } else { 60 })
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "signature fixed by iced::event::listen_with"
)]
fn drag_event(
    event: iced::Event,
    _status: iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    let msg = match event {
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            ProjectTrackingMsg::DragDrop
        }
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        }) => ProjectTrackingMsg::DragCancel,
        _ => return None,
    };
    Some(Message::ProjectTracking(msg))
}

/// The app message for a tray action.
pub(super) fn action_message(action: &TrayAction) -> Message {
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

/// The message for a finished tray start, and the tray when it runs.
fn start_outcome<T>(result: Result<T, TrayError>) -> (Message, Option<T>) {
    match result {
        Ok(tray) => (Message::TrayReady, Some(tray)),
        Err(e) => {
            tracing::warn!(error = %e, "tray spawn failed");
            (Message::TrayUnavailable, None)
        }
    }
}

/// The message for a tray event; a phase change runs `refresh` first.
fn event_message(event: TrayEvent, refresh: impl FnOnce()) -> Message {
    match event {
        TrayEvent::Action(action) => action_message(&action),
        TrayEvent::PhaseChanged => {
            refresh();
            Message::TrayMenuRefreshed
        }
        TrayEvent::HostFound => Message::TrayReady,
        TrayEvent::HostGone => Message::TrayHidden,
        TrayEvent::Ended => {
            tracing::warn!("the tray has ended");
            Message::TrayUnavailable
        }
    }
}

enum TrayState {
    Bootstrap(TrayLink),
    Active { tray: Tray, link: TrayLink },
    Failed,
}

struct TrayRecipe(TrayLink);

impl iced::advanced::subscription::Recipe for TrayRecipe {
    type Output = Message;

    fn hash(&self, state: &mut iced::advanced::subscription::Hasher) {
        use std::hash::Hash;
        "easy_harvest_tray".hash(state);
    }

    fn stream(
        self: Box<Self>,
        _input: iced::advanced::subscription::EventStream,
    ) -> iced::futures::stream::BoxStream<'static, Self::Output> {
        use iced::futures::stream;

        Box::pin(stream::unfold(
            TrayState::Bootstrap(self.0),
            |state| async move {
                match state {
                    TrayState::Bootstrap(link) => {
                        let (msg, tray) = start_outcome(Tray::start(link.phase()).await);
                        let next = match tray {
                            Some(tray) => TrayState::Active { tray, link },
                            None => TrayState::Failed,
                        };
                        Some((msg, next))
                    }
                    TrayState::Active { mut tray, link } => {
                        let event = tray.next_event(&link.changed).await;
                        // Dropping the tray ends the stream after the last message.
                        let ended = matches!(event, TrayEvent::Ended);
                        let msg = event_message(event, || tray.set_phase(link.phase()));
                        let next = if ended {
                            TrayState::Failed
                        } else {
                            TrayState::Active { tray, link }
                        };
                        Some((msg, next))
                    }
                    TrayState::Failed => None,
                }
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::hash::Hasher as _;

    use super::*;
    use iced::advanced::subscription::{Hasher, from_recipe, into_recipes};
    use keyboard::key::{Code, Named, Physical};

    #[test]
    fn tray_actions_map_to_their_app_messages() {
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

    #[test]
    fn a_started_tray_is_ready() {
        let (msg, tray) = start_outcome(Ok(7));
        assert!(matches!(msg, Message::TrayReady));
        assert_eq!(tray, Some(7));
    }

    #[test]
    fn a_failed_start_is_unavailable() {
        let failure = TrayError::ThreadSpawn(std::io::Error::other("no thread"));
        let (msg, tray) = start_outcome::<u8>(Err(failure));
        assert!(matches!(msg, Message::TrayUnavailable));
        assert_eq!(tray, None);
    }

    #[test]
    fn a_phase_change_refreshes_the_menu_once() {
        let mut refreshed = 0;
        let msg = event_message(TrayEvent::PhaseChanged, || refreshed += 1);
        assert!(matches!(msg, Message::TrayMenuRefreshed));
        assert_eq!(refreshed, 1);
    }

    #[test]
    fn an_action_maps_without_refreshing() {
        let mut refreshed = 0;
        let msg = event_message(TrayEvent::Action(TrayAction::Quit), || refreshed += 1);
        assert!(matches!(msg, Message::QuitApp));
        assert_eq!(refreshed, 0);
    }

    #[test]
    fn enter_counts_once_however_long_it_is_held() {
        let pressed = |key: Named, repeat| keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key),
            modified_key: keyboard::Key::Named(key),
            physical_key: Physical::Code(Code::Enter),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat,
        };
        let next = |event| matches!(next_on_enter(&event), Some(Message::Setup(SetupMsg::Next)));
        assert!(next(pressed(Named::Enter, false)));
        assert!(!next(pressed(Named::Enter, true)));
        assert!(!next(pressed(Named::Space, false)));
    }

    #[test]
    fn a_tray_that_nobody_can_see_is_told_to_the_app() {
        let told = |event| event_message(event, || panic!("no phase change"));
        assert!(matches!(told(TrayEvent::Ended), Message::TrayUnavailable));
        assert!(matches!(told(TrayEvent::HostGone), Message::TrayHidden));
        assert!(matches!(told(TrayEvent::HostFound), Message::TrayReady));
    }

    /// What the app listens to: the identity that iced gives each of its subscriptions.
    fn listens_to(subscription: Subscription<Message>) -> HashSet<u64> {
        into_recipes(subscription)
            .iter()
            .map(|recipe| {
                let mut hasher = Hasher::default();
                recipe.hash(&mut hasher);
                hasher.finish()
            })
            .collect()
    }

    #[test]
    fn a_system_without_a_tray_starts_none_and_hears_of_no_closed_window() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        let link = app.tray.clone().unwrap();
        let of_the_tray = listens_to(Subscription::batch([
            window::close_requests().map(Message::WindowCloseRequested),
            from_recipe(TrayRecipe(link)),
        ]));
        let with_tray = listens_to(app.subscription());
        assert_eq!(of_the_tray.len(), 2);
        assert!(of_the_tray.is_subset(&with_tray));

        app.tray = None;
        assert_eq!(listens_to(app.subscription()), &with_tray - &of_the_tray);
    }
}
