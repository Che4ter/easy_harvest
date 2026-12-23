use super::{
    Color, ConnectMsg, EasyHarvest, Element, Message, NavMsg, Page, SetupMsg, TeamMsg,
    UnsubmittedMsg, UpdateState, billable_view, bookings_view, button, container, day_view,
    project_tracking_view, row, settings_view, stats_view, team_view, text, vacation_view, window,
    without_full_stop,
};
// Re-import `column` explicitly to avoid ambiguity with `std::column!` macro.
use crate::ui::{
    ACCENT, BACKGROUND, DANGER, FONT_MEDIUM, FONT_REGULAR, SURFACE, SURFACE_RAISED, TEXT_MUTED,
    WARNING,
};
use easy_harvest_core::unsubmitted::harvest_site;
use iced::widget::column;

#[cfg(test)]
mod tests;

/// The zone is read again with every message, so this goes as soon as the system has one.
const UNKNOWN_ZONE_NOTICE: &str = "The time zone of this computer is not known, so the app counts in UTC. Work times can be wrong by hours. Set the time zone in the system settings.";

// ── View ──────────────────────────────────────────────────────────────────────

impl EasyHarvest {
    pub(crate) fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let content: Element<Message> = match &self.page {
            Page::Settings => settings_view::view(self),
            Page::Day => day_view::view(self),
            Page::Stats => stats_view::view(self),
            Page::Vacation => vacation_view::view(self),
            Page::Billable => billable_view::view(self),
            Page::ProjectTracking => project_tracking_view::view(self),
            Page::Bookings => bookings_view::view(self),
            Page::Team => team_view::view(self),
        };

        let nav = nav_bar(
            &self.page,
            self.settings.team_lead_mode,
            self.impersonating.is_some(),
        );

        // There are no other pages before the setup is finished.
        let is_setup = self.is_setup_open();
        let nav = (!is_setup).then_some(nav);
        let mut col = column![nav].spacing(0).height(iced::Length::Fill);

        if let Some(id) = self.impersonating {
            let name = self
                .team_settings
                .member(id)
                .map_or_else(|| "member".to_string(), |m| m.display_name.clone());
            col = col.push(impersonation_banner(&name));
        }

        if let Some(notice) = &self.token_notice {
            col = col.push(error_banner(notice.as_str()));
        }

        if let Some(notice) = &self.old_token_notice {
            col = col.push(action_banner(
                notice.clone(),
                WARNING,
                vec![banner_btn("×", Message::OldTokenNoticeClosed)],
            ));
        }

        if !is_setup && self.is_account_changed_elsewhere() {
            col = col.push(account_changed_banner());
        }

        if self.asks_for_start() {
            col = col.push(start_day_banner());
        }

        if let Some(notice) = self.leaving_notice() {
            col = col.push(action_banner(notice, ACCENT, Vec::new()));
        }

        if self.zone.is_unknown() {
            col = col.push(action_banner(
                UNKNOWN_ZONE_NOTICE.to_owned(),
                WARNING,
                Vec::new(),
            ));
        }

        if let Some(err) = self.banner_text() {
            col = col.push(error_banner(err));
        }

        if self.show_unsubmitted_banner() {
            col = col.push(unsubmitted_banner(self));
        }

        let update = if self.is_update_waiting_for_form() {
            Some(update_strip(
                UPDATE_WAITS.into(),
                Some(("Restart now", true)),
            ))
        } else {
            update_banner(&self.update_state)
        };
        if let Some(banner) = update {
            col = col.push(banner);
        }

        col = col.push(content);

        container(col)
            .style(|_| container::Style {
                background: Some(iced::Background::Color(BACKGROUND)),
                ..Default::default()
            })
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .into()
    }
}

// ── Nav bar ───────────────────────────────────────────────────────────────────

/// Style of a nav-bar button: accent when active, dimmed when disabled.
fn nav_button_style(active: bool, disabled: bool) -> button::Style {
    if disabled {
        button::Style {
            background: Some(iced::Background::Color(SURFACE_RAISED)),
            text_color: Color {
                a: 0.35,
                ..TEXT_MUTED
            },
            border: iced::Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    } else if active {
        button::Style {
            background: Some(iced::Background::Color(ACCENT)),
            text_color: Color::WHITE,
            border: iced::Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    } else {
        button::Style {
            background: Some(iced::Background::Color(SURFACE_RAISED)),
            text_color: TEXT_MUTED,
            border: iced::Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

/// Narrow enough for all eight buttons on one line in a new window.
const NAV_BUTTON_PADDING: [u16; 2] = [6, 6];

const NAV_SPACING: f32 = 3.0;

/// The buttons of a line when the pages take two.
const NAV_COLUMNS: usize = 4;

/// The width all buttons need on one line, with "Team" and without.
const NAV_LINE_WITH_TEAM: f32 = 495.0;
const NAV_LINE: f32 = 444.0;

/// The pages, and the settings on the right: on one line where they fit, else in two lines of
/// equal buttons.
fn nav_bar(current: &Page, team_lead_mode: bool, impersonating: bool) -> Element<'static, Message> {
    let current = current.clone();
    let bar = iced::widget::responsive(move |space| {
        // The second value: only for the user's own data.
        let mut pages = vec![
            ("Day", Page::Day, false),
            ("Vacation", Page::Vacation, false),
            ("Overtime", Page::Stats, false),
            ("Billable", Page::Billable, true),
            ("Projects", Page::ProjectTracking, true),
            ("Bookings", Page::Bookings, true),
        ];
        if team_lead_mode {
            pages.push(("Team", Page::Team, false));
        }
        let button_of = |(label, page, is_own_only): (&'static str, Page, bool),
                         width: iced::Length| {
            let disabled = is_own_only && impersonating;
            let style = nav_button_style(page == current, disabled);
            let label = text(label).font(FONT_MEDIUM).size(13);
            button(container(label).center_x(width))
                .style(move |_, _| style)
                .padding(NAV_BUTTON_PADDING)
                .width(width)
                .on_press_maybe((!disabled).then_some(Message::Nav(NavMsg::PageChanged(page))))
        };
        let settings = ("Settings", Page::Settings, false);
        let needed = if team_lead_mode {
            NAV_LINE_WITH_TEAM
        } else {
            NAV_LINE
        };
        if space.width >= needed {
            let pages = pages
                .into_iter()
                .map(|page| button_of(page, iced::Length::Shrink).into());
            return row![
                row(pages).spacing(NAV_SPACING).width(iced::Length::Fill),
                button_of(settings, iced::Length::Shrink),
            ]
            .spacing(NAV_SPACING)
            .into();
        }
        let second = pages.split_off(NAV_COLUMNS);
        let free = NAV_COLUMNS - 1 - second.len();
        let cell = |page| button_of(page, iced::Length::Fill).into();
        let second = row(second.into_iter().map(cell))
            .extend((0..free).map(|_| iced::widget::Space::new().width(iced::Length::Fill).into()))
            .push(button_of(settings, iced::Length::Fill));
        column![
            row(pages.into_iter().map(cell)).spacing(NAV_SPACING),
            second.spacing(NAV_SPACING),
        ]
        .spacing(NAV_SPACING)
        .into()
    });

    container(bar.height(iced::Length::Shrink))
        .style(|_| container::Style {
            background: Some(iced::Background::Color(SURFACE)),
            ..Default::default()
        })
        .padding([10, 12])
        .width(iced::Length::Fill)
        .into()
}

/// Full-width coloured bar: message on the left, buttons on the right.
fn action_banner(
    message: String,
    background: Color,
    actions: Vec<Element<'_, Message>>,
) -> Element<'_, Message> {
    let mut content = row![
        text(message)
            .font(FONT_REGULAR)
            .size(13)
            .color(Color::WHITE)
            .width(iced::Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    for action in actions {
        content = content.push(action);
    }
    container(content)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(background)),
            ..Default::default()
        })
        .padding([8, 16])
        .width(iced::Length::Fill)
        .into()
}

/// Translucent-dark button used inside coloured banners.
fn banner_btn(label: &str, msg: Message) -> Element<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(13).color(Color::WHITE))
        .style(|_, _| button::Style {
            background: Some(iced::Background::Color(Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.20,
            })),
            text_color: Color::WHITE,
            border: iced::Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .padding([4, 10])
        .on_press(msg)
        .into()
}

fn impersonation_banner(name: &str) -> Element<'static, Message> {
    action_banner(
        format!("Viewing {name} — read-only"),
        ACCENT,
        vec![banner_btn(
            "Exit",
            Message::Team(TeamMsg::ImpersonationExit),
        )],
    )
}

fn account_changed_banner() -> Element<'static, Message> {
    action_banner(
        "The Harvest account was changed on another computer. Connect here too.".to_owned(),
        WARNING,
        vec![banner_btn(
            "Open settings",
            Message::Connect(ConnectMsg::OpenSettings),
        )],
    )
}

fn start_day_banner() -> Element<'static, Message> {
    action_banner(
        "Easy Harvest does not know from when to count. Without that nothing is carried into a new year."
            .to_owned(),
        WARNING,
        vec![
            banner_btn("Answer", Message::Setup(SetupMsg::AnswerStart)),
            banner_btn("×", Message::Setup(SetupMsg::CloseStartQuestion)),
        ],
    )
}

fn unsubmitted_banner(state: &EasyHarvest) -> Element<'_, Message> {
    let today = state.now.date();
    let mut actions = Vec::new();
    let address = state.settings.harvest_web_address.as_deref();
    let label = if address.and_then(harvest_site).is_some() {
        "Open in Harvest"
    } else {
        "Set Harvest address"
    };
    actions.push(banner_btn(
        label,
        Message::Unsubmitted(UnsubmittedMsg::OpenInHarvest),
    ));
    actions.push(banner_btn(
        "×",
        Message::Unsubmitted(UnsubmittedMsg::Dismiss),
    ));
    action_banner(
        easy_harvest_core::unsubmitted::banner_text(&state.unsubmitted_weeks, today),
        WARNING,
        actions,
    )
}

fn error_banner<'a>(msg: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    container(text(msg).font(FONT_REGULAR).size(13).color(Color::WHITE))
        .style(|_| container::Style {
            background: Some(iced::Background::Color(DANGER)),
            ..Default::default()
        })
        .padding([8, 16])
        .width(iced::Length::Fill)
        .into()
}

/// What the banner says while a downloaded version waits for a form.
const UPDATE_WAITS: &str = "The update is ready. The app restarts when the open form is closed.";

/// What the update banner says; `None` without a banner.
fn update_text(state: &UpdateState) -> Option<String> {
    Some(match state {
        UpdateState::Idle | UpdateState::SwitchedOff => return None,
        UpdateState::Available { tag, .. } => format!("Update available: {tag}"),
        UpdateState::AvailableByHand { tag } => format!(
            "Version {} is available. This copy cannot update itself because its folder is write-protected. Ask your IT or install it by hand.",
            tag.trim_start_matches('v')
        ),
        UpdateState::Downloading { .. } => "Downloading update…".to_owned(),
        UpdateState::Installing { .. } => "Installing update…".to_owned(),
        UpdateState::Failed { reason, .. } => format!("Update failed: {reason}"),
        UpdateState::InstalledNeedsManualRestart(reason) => format!(
            "Update installed but couldn't restart automatically: {}. Please launch Easy Harvest manually.",
            without_full_stop(reason)
        ),
    })
}

/// The label of the button in the update banner, and whether it can be pressed.
const fn update_button(state: &UpdateState) -> Option<(&'static str, bool)> {
    match state {
        UpdateState::Available {
            assets: Some(_), ..
        }
        | UpdateState::Failed { .. } => Some(("Update now", true)),
        UpdateState::Downloading { .. } => Some(("Downloading…", false)),
        UpdateState::Installing { .. } => Some(("Installing…", false)),
        UpdateState::Idle
        | UpdateState::SwitchedOff
        | UpdateState::Available { assets: None, .. }
        | UpdateState::AvailableByHand { .. }
        | UpdateState::InstalledNeedsManualRestart(_) => None,
    }
}

fn update_banner(state: &UpdateState) -> Option<Element<'_, Message>> {
    Some(update_strip(update_text(state)?, update_button(state)))
}

/// The strip with `status_text`, the button of the update and the way to the release.
fn update_strip(
    status_text: String,
    button: Option<(&'static str, bool)>,
) -> Element<'static, Message> {
    let mut actions = row![].spacing(8).align_y(iced::Alignment::Center);
    if let Some((label, can_press)) = button {
        actions = actions.push(update_button_el(
            label,
            can_press.then_some(Message::StartUpdate),
        ));
    }
    actions = actions.push(banner_btn("View release →", Message::OpenReleases));

    container(
        row![
            text(status_text)
                .font(FONT_REGULAR)
                .size(13)
                .color(Color::WHITE)
                .width(iced::Length::Fill),
            actions,
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center),
    )
    .style(|_| container::Style {
        background: Some(iced::Background::Color(ACCENT)),
        ..Default::default()
    })
    .padding([6, 16])
    .width(iced::Length::Fill)
    .into()
}

fn update_button_el(label: &'static str, on_press: Option<Message>) -> Element<'static, Message> {
    let btn = button(text(label).font(FONT_MEDIUM).size(13).color(ACCENT))
        .style(|_, _| button::Style {
            background: Some(iced::Background::Color(Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.90,
            })),
            text_color: ACCENT,
            border: iced::Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .padding([4, 10]);
    match on_press {
        Some(msg) => btn.on_press(msg).into(),
        None => btn.into(),
    }
}
