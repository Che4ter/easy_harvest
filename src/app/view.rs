use super::banner::Notice;
use super::{
    ConnectMsg, EasyHarvest, Element, Message, NavMsg, Page, SetupMsg, TeamMsg, Topic,
    UnsubmittedMsg, UpdateState, window, without_full_stop,
};
use crate::ui::schema_view::UpdateOffer;
use crate::ui::theme::{
    ACCENT, BACKGROUND, DANGER, FONT_MEDIUM, FONT_REGULAR, ITEM_GAP, SUCCESS, SURFACE,
    SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY, WARNING,
};
use crate::ui::{
    billable_view, bookings_view, carryover_view, day_view, project_tracking_view, schema_view,
    settings_view, stats_view, team_view, update_channel_view, vacation_view,
};
use iced::widget::{button, center, container, row, scrollable, stack, text};
use iced::{Color, Theme};
// Re-import `column` explicitly to avoid ambiguity with `std::column!` macro.
use easy_harvest_core::unsubmitted::harvest_site;
use iced::widget::column;

#[cfg(test)]
mod tests;

/// The zone is read again with every message, so this goes as soon as the system has one.
const UNKNOWN_ZONE_NOTICE: &str = "The time zone of this computer is not known, so the app counts in UTC. Work times can be wrong by hours. Set the time zone in the system settings.";

// ── View ──────────────────────────────────────────────────────────────────────

pub(super) const DEFAULT_FONT: iced::Font = FONT_REGULAR;

pub(super) fn window_theme(_state: &EasyHarvest, _window: window::Id) -> Theme {
    app_theme()
}

pub(super) fn app_theme() -> Theme {
    Theme::custom(
        "EasyHarvest".to_string(),
        iced::theme::Palette {
            background: BACKGROUND,
            text: TEXT_PRIMARY,
            primary: ACCENT,
            success: SUCCESS,
            warning: ACCENT,
            danger: DANGER,
        },
    )
}

impl EasyHarvest {
    pub(crate) fn view(&self, _window: window::Id) -> Element<'_, Message> {
        if self.off_thread.is_starting() {
            return center(text("Starting\u{2026}")).into();
        }
        // While work runs the window takes no input: a click would be about what is shown now, but
        // be handled in what the work has changed, and a letter would get lost.
        let notice = self.off_thread.notice();
        let is_waiting = notice.is_some();
        let page = self.whole_page().map(move |message| {
            if is_waiting {
                Message::Ignored
            } else {
                message
            }
        });
        // Over the page, which must not move for the blink of an eye that most work takes.
        let notice = notice.map(|text| {
            container(action_banner(&text, ACCENT, Vec::new())).align_bottom(iced::Length::Fill)
        });
        stack![page, notice].into()
    }

    /// The page with the tabs and the banners, or the one that takes the place of all.
    fn whole_page(&self) -> Element<'_, Message> {
        if let Some(problem) = self.setup.schema.problem() {
            let leaving = self.leaving_notice();
            let leaving = leaving.map(|notice| action_banner(&notice, ACCENT, Vec::new()));
            let update = self.update_offer_on_schema_page();
            let failed = self.notices.text_where(Topic::is_change_in_harvest);
            let failed = failed.map(|text| action_banner(&text, DANGER, Vec::new()));
            let page = schema_view::view(&self.setup.schema, problem, update);
            return column![leaving, failed, page].into();
        }
        let content: Element<Message> = match &self.page {
            Page::Settings => settings_view::view(self),
            Page::Day => day_view::view(self),
            Page::Stats => self.stats_page(),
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
        // One part: a banner that comes or goes must not move the page, whose fields would lose
        // their focus.
        let mut above = column![nav];

        if let Some(id) = self.impersonating {
            let name = self
                .team_settings
                .member(id)
                .map_or_else(|| "member".to_string(), |m| m.display_name.clone());
            above = above.push(impersonation_banner(&name));
        }

        if let Some(notice) = &self.token_notice {
            above = above.push(action_banner(notice, DANGER, Vec::new()));
        }

        if let Some(notice) = &self.old_token_notice {
            above = above.push(action_banner(
                notice,
                WARNING,
                vec![banner_btn("×", Message::NoticeClosed(Notice::OldToken))],
            ));
        }

        if !is_setup && self.is_account_changed_elsewhere() {
            above = above.push(account_changed_banner());
        }

        if self.asks_for_start() {
            above = above.push(start_day_banner());
        }

        if let Some(notice) = self.leaving_notice() {
            above = above.push(action_banner(&notice, ACCENT, Vec::new()));
        }

        if self.zone.is_unknown() {
            above = above.push(action_banner(UNKNOWN_ZONE_NOTICE, WARNING, Vec::new()));
        }

        if let Some(err) = self.banner_text() {
            let close = banner_btn("×", Message::NoticeClosed(Notice::Errors));
            above = above.push(action_banner(&err, DANGER, vec![close]));
        }

        if self.show_unsubmitted_banner() {
            above = above.push(unsubmitted_banner(self));
        }

        let update = self.update_offer();
        if let Some(text) = update.text {
            above = above.push(update_strip(text, update.button));
        }

        let col = column![above, content].height(iced::Length::Fill);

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

impl EasyHarvest {
    /// What there is to say about a new version, and its button.
    fn update_offer(&self) -> UpdateOffer {
        if self.is_update_ready() {
            let text = if self.is_setup_open() {
                READY_AND_TYPED.to_owned()
            } else {
                ready_text(self.page_with_form().as_ref(), self.has_unsaved_field())
            };
            return UpdateOffer {
                text: Some(text),
                button: Some(("Restart now", true)),
            };
        }
        UpdateOffer {
            text: update_text(&self.update_state),
            button: update_button(&self.update_state),
        }
    }

    /// [`Self::update_offer`] on the page about the folder, from where nothing leads to an open form.
    fn update_offer_on_schema_page(&self) -> UpdateOffer {
        let mut update = self.update_offer();
        let is_typed = self.page_with_form().is_some() || self.has_unsaved_field();
        if matches!(self.update_state, UpdateState::SwitchedOff) {
            update.text = Some(update_channel_view::MANAGED.to_owned());
        } else if self.is_update_ready() && is_typed {
            update.text = Some(READY_AND_TYPED.to_owned());
        }
        update
    }

    fn stats_page(&self) -> Element<'_, Message> {
        let who = self.shown_person();
        let note = carryover_view::empty_years_note(self, who);
        let adjustments = self.adjustment_list(who, self.stats.year());
        stats_view::view(self.overtime(), note, adjustments)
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

/// How the button of `page` and every text about it call it.
const fn page_name(page: &Page) -> &'static str {
    match page {
        Page::Day => "Day",
        Page::Vacation => "Vacation",
        Page::Stats => "Overtime",
        Page::Billable => "Billable",
        Page::ProjectTracking => "Projects",
        Page::Bookings => "Bookings",
        Page::Team => "Team",
        Page::Settings => "Settings",
    }
}

/// The pages, and the settings on the right: on one line where they fit, else in two lines of
/// equal buttons.
fn nav_bar(current: &Page, team_lead_mode: bool, impersonating: bool) -> Element<'static, Message> {
    let current = current.clone();
    let bar = iced::widget::responsive(move |space| {
        // The second value: only for the user's own data.
        let mut pages = vec![
            (Page::Day, false),
            (Page::Vacation, false),
            (Page::Stats, false),
            (Page::Billable, true),
            (Page::ProjectTracking, true),
            (Page::Bookings, true),
        ];
        if team_lead_mode {
            pages.push((Page::Team, false));
        }
        let button_of = |(page, is_own_only): (Page, bool), width: iced::Length| {
            let disabled = is_own_only && impersonating;
            let style = nav_button_style(page == current, disabled);
            let label = text(page_name(&page)).font(FONT_MEDIUM).size(13);
            button(container(label).center_x(width))
                .style(move |_, _| style)
                .padding(NAV_BUTTON_PADDING)
                .width(width)
                .on_press_maybe((!disabled).then_some(Message::Nav(NavMsg::PageChanged(page))))
        };
        let settings = (Page::Settings, false);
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

/// About seven lines of text; more of them scroll, so that the page below stays in a small window.
const BANNER_LINES_HEIGHT: f32 = 150.0;

/// Full-width coloured bar: message on the left, buttons on the right. Each line of the message is
/// about something else, so there is a gap between them.
fn action_banner<'a>(
    message: &str,
    background: Color,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let lines = message.lines().map(|line| {
        let line = text(line.to_owned()).font(FONT_REGULAR).size(13);
        line.color(Color::WHITE).into()
    });
    let lines = column(lines).spacing(6).width(iced::Length::Fill);
    let lines = container(scrollable(lines).spacing(ITEM_GAP)).max_height(BANNER_LINES_HEIGHT);
    let mut content = row![lines].spacing(8).align_y(iced::Alignment::Center);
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
        &format!("Viewing {name} — read-only"),
        ACCENT,
        vec![banner_btn(
            "Exit",
            Message::Team(TeamMsg::ImpersonationExit),
        )],
    )
}

fn account_changed_banner() -> Element<'static, Message> {
    action_banner(
        "The Harvest account was changed on another computer. Connect here too.",
        WARNING,
        vec![banner_btn(
            "Open settings",
            Message::Connect(ConnectMsg::OpenSettings),
        )],
    )
}

fn start_day_banner() -> Element<'static, Message> {
    action_banner(
        "Easy Harvest does not know from when to count. Without that nothing is carried into a new year.",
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
        &easy_harvest_core::unsubmitted::banner_text(&state.unsubmitted_weeks, today),
        WARNING,
        actions,
    )
}

/// [`ready_text`] where nothing leads to what is typed.
const READY_AND_TYPED: &str =
    "The update is ready. If you restart now, what you have typed is lost.";

/// What the banner says while a downloaded version waits: for the form that is open on `form_on`,
/// for a typed field of the settings, or for the user.
fn ready_text(form_on: Option<&Page>, is_field_typed: bool) -> String {
    match form_on.map(page_name) {
        Some(page) => format!(
            "The update is ready. Close the form on {page}, or restart now and lose what is typed."
        ),
        None if is_field_typed => format!(
            "The update is ready. Save what is typed on {}, or restart now and lose it.",
            page_name(&Page::Settings)
        ),
        None => "The update is ready.".to_owned(),
    }
}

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
        UpdateState::InstalledNeedsManualRestart { reason, .. } => format!(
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
        | UpdateState::InstalledNeedsManualRestart { .. } => None,
    }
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
