use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

use super::{
    ACCENT, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING, PAGE_PADDING_END,
    SECTION_GAP, SUCCESS, SURFACE, TEXT_MUTED, TEXT_PRIMARY, caption, card_btn_sm, card_style,
    card_style_bordered, dropdown_container_style, field_label, input_style, month_abbr,
    nav_arrow_btn, primary_btn, section_heading, suggestion_btn_style, toggle_active_style,
    toggle_inactive_style, with_alpha,
};
use super::{
    carryover_view, connect_view, data_folder_view, member_card_view, pensum_view, setup_view,
    update_channel_view, vacation_tasks_view,
};
use crate::app::{
    AssignmentsLoad, EasyHarvest, EntryMsg, Message, Person, SETTINGS_PAGE_ID, SettingsMsg, TeamMsg,
};

pub fn view(state: &EasyHarvest) -> Element<'_, Message> {
    if let Some(step) = state.setup_step() {
        return setup_view::view(state, step);
    }

    let mut sections = column![connect_view::first_section(state)].spacing(SECTION_GAP);

    // The vacation page sends people here for it.
    let task_missing = state.settings.holiday_task_ids.is_empty();
    if task_missing {
        sections = sections.push(vacation_tasks_view::section(state));
    }

    // The banner's "Open in Harvest" button sends people here when no address
    // is saved; keep the field in view instead of buried below the fold.
    let address_missing = state.settings.harvest_web_address.is_none();
    if address_missing {
        sections = sections.push(unsubmitted_section(state));
    }

    sections = sections.push(
        column![
            sync_section(state),
            profile_section(state),
            card(pensum_view::pensum_section(state, Person::Own)),
            carryover_view::carryover_section(state),
            holidays_section(state),
        ]
        .spacing(SECTION_GAP),
    );
    if !task_missing {
        sections = sections.push(vacation_tasks_view::section(state));
    }
    sections = sections.push(templates_section(state));

    if state.harvest_user_is_admin
        && !state.settings.team_lead_mode
        && !state.settings.admin_hint_dismissed
    {
        sections = sections.push(admin_hint_section());
    }

    // Team Lead Mode is an admin feature: only offer the toggle to accounts
    // with Harvest Administrator access. Also show it to anyone who already
    // has it turned on (even if their admin status was revoked or hasn't been
    // re-resolved yet) so it's never a one-way switch they can't turn off.
    if state.harvest_user_is_admin || state.settings.team_lead_mode {
        sections = sections.push(team_lead_mode_section(state));
    }

    if state.settings.team_lead_mode {
        sections = sections.push(team_management_section(state));
    }

    sections = sections.push(data_folder_view::section(state));
    if !address_missing {
        sections = sections.push(unsubmitted_section(state));
    }
    sections = sections.extend([startup_section(state), connect_view::last_section(state)]);
    let version_footer: Element<'_, Message> = container(caption(concat!(
        "Easy Harvest v",
        env!("CARGO_PKG_VERSION")
    )))
    .width(Length::Fill)
    .center_x(Length::Fill)
    .into();
    sections = sections.extend([update_channel_view::section(state), version_footer]);

    scrollable(sections.padding(PAGE_PADDING_END))
        .id(iced::widget::Id::new(SETTINGS_PAGE_ID))
        .height(Length::Fill)
        .into()
}

// ── Work Profile section ──────────────────────────────────────────────────────

fn profile_section(state: &EasyHarvest) -> Element<'_, Message> {
    let today = state.now.date();
    let hours = state.work_hours(Person::Own);
    let daily = super::format_hhmm(hours.daily_hours(today));
    let weekly = super::format_hhmm(hours.weekly_hours(today));
    let vacation = state
        .vacation_entitlement(Person::Own, today.year())
        .map_or_default(|days| format!(" · {days:.1} vacation days"));

    let summary = caption(format!("{daily}/day · {weekly}/week{vacation}"));

    let save_row: Element<Message> = {
        let btn = primary_btn("Save").on_press(Message::Settings(SettingsMsg::SaveProfile));

        let feedback: Element<Message> = if state.settings_form.saved.profile {
            text("Saved!")
                .font(FONT_MEDIUM)
                .size(12)
                .color(SUCCESS)
                .into()
        } else if let Some(err) = &state.settings_form.profile_error {
            text(err.as_str())
                .font(FONT_REGULAR)
                .size(12)
                .color(DANGER)
                .into()
        } else {
            Space::new().into()
        };

        row![
            Space::new().width(Length::Fill),
            btn,
            Space::new().width(10).height(10),
            feedback
        ]
        .align_y(Alignment::Center)
        .into()
    };

    container(
        column![
            section_heading("Work Profile"),
            numeric_row(
                "Full-time hours a week",
                &state.settings_form.weekly_hours_input,
                "41",
                |v| Message::Settings(SettingsMsg::WeeklyHoursChanged(v)),
                "h (100%)",
            ),
            numeric_row(
                "Vacation days / year",
                &state.settings_form.holidays_input,
                "25",
                |v| Message::Settings(SettingsMsg::HolidaysChanged(v)),
                "days (100%)",
            ),
            first_work_day_row(state),
            caption(
                "Changing the weekly hours changes all past days too. Another number of \
                 vacation days counts from this year on; Recalculate All applies it to past years.",
            ),
            summary,
            save_row,
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

/// A darker surface on a card.
pub(super) fn surface_style() -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE)),
        border: iced::Border {
            radius: 8.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

// ── Public Holidays section (read-only) ──────────────────────────────────────

fn holidays_section(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.settings_form.holiday_view_year;
    let holidays = &state.settings_form.cached_holidays;
    let hours = state.work_hours(Person::Own);

    let year_nav = row![
        nav_arrow_btn("‹").on_press(Message::Settings(SettingsMsg::HolidayViewYearPrev)),
        text(year.to_string())
            .font(FONT_SEMIBOLD)
            .size(13)
            .color(TEXT_PRIMARY),
        nav_arrow_btn("›").on_press(Message::Settings(SettingsMsg::HolidayViewYearNext)),
    ]
    .align_y(Alignment::Center)
    .spacing(4);

    let rows: Vec<Element<Message>> = holidays
        .iter()
        .map(|h| {
            let date_str = format!("{:2} {}", h.date.day(), month_abbr(h.date.month()));
            let credit = h.credit_hours(hours.daily_hours(h.date));
            let credit_str = if h.half_day {
                format!("½ day  ({credit:.1}h)")
            } else {
                format!("1 day  ({credit:.1}h)")
            };
            row![
                text(date_str)
                    .font(FONT_REGULAR)
                    .size(12)
                    .color(TEXT_MUTED)
                    .width(88),
                text(h.name.clone())
                    .font(FONT_MEDIUM)
                    .size(12)
                    .color(TEXT_PRIMARY)
                    .width(Length::Fill),
                caption(credit_str),
            ]
            .align_y(Alignment::Center)
            .into()
        })
        .collect();

    container(
        column![
            row![
                section_heading("Public Holidays"),
                Space::new().width(Length::Fill),
                year_nav,
            ]
            .align_y(Alignment::Center),
            caption("Swiss public holidays — used for working day calculations. Read-only."),
            column(rows).spacing(LIST_ROW_SPACING),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

// ── Sync assignments ──────────────────────────────────────────────────────────

fn sync_section(state: &EasyHarvest) -> Element<'_, Message> {
    let is_known =
        state.assignments_load == AssignmentsLoad::Loaded || !state.assignments.is_empty();
    let count = if is_known {
        let active = state.assignments.iter().filter(|a| a.is_active).count();
        Some(caption(format!("{active} active projects loaded.")).into())
    } else {
        vacation_tasks_view::missing_tasks(state)
    };

    let sync_btn = primary_btn("↻  Sync Assignments")
        .on_press(Message::Entry(Box::new(EntryMsg::SyncAssignments)));

    container(
        row![
            column![section_heading("Project Assignments"), count]
                .spacing(4)
                .width(Length::Fill),
            sync_btn,
        ]
        .align_y(Alignment::Center),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

// ── Team Lead Mode toggle ──────────────────────────────────────────────────

/// One-time hint shown when the connected account has Harvest Administrator
/// access but Team Lead Mode is off — suggests turning it on. Dismissible;
/// the dismissal is remembered (`Settings.admin_hint_dismissed`) so it never
/// re-prompts. Only rendered when the caller has already checked
/// `harvest_user_is_admin && !team_lead_mode && !admin_hint_dismissed`.
fn admin_hint_section() -> Element<'static, Message> {
    let enable_btn = primary_btn("Enable Team Lead Mode")
        .on_press(Message::Settings(SettingsMsg::TeamLeadModeToggle));
    let dismiss_btn =
        card_btn_sm("Dismiss").on_press(Message::Settings(SettingsMsg::DismissAdminHint));

    container(
        column![
            field_label("You have Harvest Administrator access"),
            caption(
                "That usually means you lead a team. Team Lead Mode adds a \
                 roster you can track overtime and vacation for, and lets \
                 you pick teammates from your company's Harvest directory \
                 instead of typing their user ID by hand.",
            ),
            row![enable_btn, dismiss_btn].spacing(8),
        ]
        .spacing(8),
    )
    .style(|_| card_style_bordered(ACCENT))
    .padding(12)
    .width(Length::Fill)
    .into()
}

fn team_lead_mode_section(state: &EasyHarvest) -> Element<'_, Message> {
    let enabled = state.settings.team_lead_mode;

    // Status is shown as its own dot+label so it reads clearly at a glance,
    // separate from the button, whose label is the action it performs
    // ("Turn on"/"Turn off") rather than an ambiguous state word.
    let status_color = if enabled { SUCCESS } else { TEXT_MUTED };
    let status_label = if enabled {
        "● Enabled"
    } else {
        "○ Disabled"
    };
    let status = text(status_label)
        .font(FONT_MEDIUM)
        .size(12)
        .color(status_color);

    let btn_label = if enabled { "Turn off" } else { "Turn on" };
    let toggle = card_switch(
        btn_label,
        enabled,
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
    );

    container(
        row![
            column![
                row![field_label("Team Lead Mode"), status]
                    .spacing(8)
                    .align_y(Alignment::Center),
                caption(
                    "Track your team's overtime and vacation, and add \
                     teammates below. Turn this on if you manage other \
                     people's time in Harvest.",
                ),
            ]
            .spacing(3)
            .width(Length::Fill),
            toggle,
        ]
        .align_y(Alignment::Center),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

// ── Team management ──────────────────────────────────────────────────────

fn team_management_section(state: &EasyHarvest) -> Element<'_, Message> {
    let add_form = &state.team.add_form;

    let error_el: Element<Message> = if let Some(err) = &add_form.error {
        text(err.clone())
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else {
        Space::new().into()
    };

    let add_row = column![
        row![
            text_input("Name", &add_form.name_input)
                .on_input(|v| Message::Team(TeamMsg::NameChanged(v)))
                .size(13)
                .padding([8, 10])
                .style(input_style)
                .width(Length::FillPortion(2)),
            text_input("Harvest user ID", &add_form.id_input)
                .on_input(|v| Message::Team(TeamMsg::HarvestIdChanged(v)))
                .size(13)
                .padding([8, 10])
                .style(input_style)
                .width(Length::FillPortion(1)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            field_label("Pensum"),
            text_input("100", &add_form.percentage_input)
                .on_input(|v| Message::Team(TeamMsg::PercentageChanged(v)))
                .size(13)
                .padding([8, 10])
                .align_x(iced::alignment::Horizontal::Right)
                .style(input_style)
                .width(72),
            caption("%"),
            Space::new().width(Length::Fill),
            card_btn_sm("+ Add").on_press(Message::Team(TeamMsg::AddMember)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        error_el,
    ]
    .spacing(4);

    let member_cards: Vec<Element<Message>> = state
        .team_settings
        .members
        .iter()
        .map(|m| member_card_view::member_card(state, m))
        .collect();

    let members_list: Element<Message> = if member_cards.is_empty() {
        text("No team members yet.")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else {
        column(member_cards).spacing(SECTION_GAP).into()
    };

    let caption_text = if state.harvest_user_is_admin {
        "Search your company's Harvest directory below, or add teammates \
         manually by name and their numeric Harvest user ID (found in \
         their profile URL in Harvest's web UI)."
    } else {
        "Add teammates by name and their numeric Harvest user ID \
         (found in their profile URL in Harvest's web UI)."
    };

    let mut content = column![section_heading("Team"), caption(caption_text),];

    if state.harvest_user_is_admin {
        content = content.push(roster_picker_el(state));
    }

    content = content.push(add_row);
    content = content.push(members_list);

    container(content.spacing(SECTION_GAP))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}

/// Type-to-filter picker over the company Harvest directory
/// (`state.team.directory`), used to fill the add-member name/ID fields
/// without looking up a numeric Harvest user ID by hand. Admin-only —
/// callers must gate rendering on `state.harvest_user_is_admin`.
fn roster_picker_el(state: &EasyHarvest) -> Element<'_, Message> {
    let refresh_btn = card_btn_sm(if state.team.directory_loading {
        "Loading…"
    } else {
        "↺ Refresh directory"
    })
    .on_press_maybe(
        (!state.team.directory_loading).then_some(Message::Team(TeamMsg::DirectoryRefresh)),
    );

    let search_row = row![
        text_input(
            "Search team directory (name, email, or user ID)…",
            &state.team.directory_query
        )
        .on_input(|v| Message::Team(TeamMsg::DirectoryQueryChanged(v)))
        .size(13)
        .padding([8, 10])
        .style(input_style)
        .width(Length::Fill),
        refresh_btn,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    column![search_row, roster_status(state), roster_suggestions(state)]
        .spacing(4)
        .into()
}

/// Roster picker: the status line for a failed, loading or empty team directory.
fn roster_status(state: &EasyHarvest) -> Element<'_, Message> {
    if let Some(err) = &state.team.directory_error {
        text(format!("Could not load directory: {err}"))
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else if state.team.directory_loading && state.team.directory.is_none() {
        text("Loading company directory…")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else if state.team.directory.is_none() {
        text("Directory not loaded yet — press \"Refresh directory\".")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else {
        Space::new().into()
    }
}

/// Roster picker: the dropdown of active directory users matching the query who are not on the team yet.
fn roster_suggestions(state: &EasyHarvest) -> Element<'_, Message> {
    let query = state.team.directory_query.trim().to_lowercase();
    if query.is_empty() {
        Space::new().into()
    } else {
        let existing_ids: std::collections::HashSet<i64> = state
            .team_settings
            .members
            .iter()
            .map(|m| m.harvest_user_id)
            .collect();
        let items: Vec<Element<Message>> = state
            .team
            .directory
            .iter()
            .flatten()
            .filter(|u| !existing_ids.contains(&u.id))
            .filter(|u| {
                if let Ok(id) = query.parse::<i64>() {
                    return u.id == id;
                }
                u.name.to_lowercase().contains(&query) || u.email.to_lowercase().contains(&query)
            })
            .take(8)
            .map(|u| {
                let user_id = u.id;
                button(
                    column![
                        text(u.name.clone())
                            .font(FONT_MEDIUM)
                            .size(13)
                            .color(TEXT_PRIMARY),
                        caption(format!("{}  ·  #{}", u.email, u.id)),
                    ]
                    .spacing(1),
                )
                .style(suggestion_btn_style)
                .padding([8, 12])
                .width(Length::Fill)
                .on_press(Message::Team(TeamMsg::DirectoryPick(user_id)))
                .into()
            })
            .collect();

        if items.is_empty() {
            text("No matching, not-yet-added active users.")
                .font(FONT_REGULAR)
                .size(12)
                .color(TEXT_MUTED)
                .into()
        } else {
            container(column(items).spacing(1))
                .style(dropdown_container_style)
                .padding(4)
                .width(Length::Fill)
                .into()
        }
    }
}

// ── Autostart section ─────────────────────────────────────────────────────────

fn unsubmitted_section(state: &EasyHarvest) -> Element<'_, Message> {
    let error = state.settings_form.web_address_error.as_ref();
    container(
        column![
            section_heading("Harvest Web Address"),
            row![
                text_input(
                    "yourcompany.harvestapp.com",
                    &state.settings_form.web_address_input
                )
                .on_input(|v| Message::Settings(SettingsMsg::WebAddressChanged(v)))
                .on_submit(Message::Settings(SettingsMsg::SaveWebAddress))
                .id(iced::widget::Id::new(crate::app::WEB_ADDRESS_INPUT_ID))
                .size(13)
                .padding([8, 10])
                .style(input_style),
                Space::new().width(8).height(8),
                primary_btn("Save").on_press(Message::Settings(SettingsMsg::SaveWebAddress)),
            ]
            .align_y(Alignment::Center),
            error.map(|e| caption(e).color(DANGER)),
            caption(
                "Used by the unsubmitted-weeks banner\u{2019}s \u{201c}Open in Harvest\u{201d} \
                 button. Filled in automatically for Harvest administrators.",
            ),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

fn startup_section(state: &EasyHarvest) -> Element<'_, Message> {
    if !cfg!(any(target_os = "linux", target_os = "windows")) {
        return Space::new().into();
    }

    let enabled = state.settings.autostart;
    let btn_label = if enabled { "Enabled" } else { "Disabled" };

    let toggle = card_switch(
        btn_label,
        enabled,
        Message::Settings(SettingsMsg::AutostartToggle),
    );

    let row_content = row![
        column![
            field_label("Launch at startup"),
            caption("Start Easy Harvest automatically when you log in."),
        ]
        .spacing(3)
        .width(Length::Fill),
        toggle,
    ]
    .align_y(Alignment::Center);

    let mut col = column![row_content].spacing(SECTION_GAP);

    if cfg!(target_os = "windows") {
        col = col.push(caption(
            "Tip: If the tray icon is hidden behind the overflow arrow, \
                 right-click the taskbar \u{2192} Taskbar settings \u{2192} \
                 \u{201c}Select which icons appear on the taskbar\u{201d} \
                 and enable Easy Harvest.",
        ));
    }

    container(col)
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}

// ── Layout helpers ────────────────────────────────────────────────────────────

/// A section of its own on the page.
fn card(content: Element<'_, Message>) -> Element<'_, Message> {
    container(content)
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}

/// A button on a card that shows whether something is on.
pub(super) fn card_switch(label: &str, is_on: bool, press: Message) -> Element<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(12))
        .style(move |_, _| {
            if is_on {
                return toggle_active_style(6.0);
            }
            let style = toggle_inactive_style(6.0);
            let border = style.border.color(with_alpha(TEXT_MUTED, 0.5)).width(1.0);
            button::Style { border, ..style }
        })
        .padding([5, 14])
        .on_press(press)
        .into()
}

/// A label-fill | input(width=72) | unit row with consistent alignment.
fn numeric_row<'a>(
    label: &'a str,
    value: &'a str,
    placeholder: &'a str,
    msg: impl Fn(String) -> Message + 'a,
    unit: &'a str,
) -> Element<'a, Message> {
    row![
        text(label)
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .width(Length::Fill),
        text_input(placeholder, value)
            .on_input(msg)
            .size(13)
            .padding([7, 8])
            .align_x(iced::alignment::Horizontal::Right)
            .style(input_style)
            .width(72),
        Space::new().width(8).height(8),
        text(unit)
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(84),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn first_work_day_row(state: &EasyHarvest) -> Element<'_, Message> {
    row![
        column![
            text("Counts from")
                .font(FONT_REGULAR)
                .size(13)
                .color(TEXT_MUTED),
            text("The day you started, or 1 January of the year from which the app shall count.")
                .font(FONT_REGULAR)
                .size(11)
                .color(TEXT_MUTED),
        ]
        .spacing(1)
        .width(Length::Fill),
        text_input("DD.MM.YYYY", &state.settings_form.first_work_day_input)
            .on_input(|v| Message::Settings(SettingsMsg::FirstWorkDayChanged(v)))
            .size(13)
            .padding([7, 8])
            .style(input_style)
            .width(100),
        Space::new().width(92), // aligns with the unit label in numeric_row (8px gap + 84px unit)
    ]
    .align_y(Alignment::Center)
    .into()
}

fn template_add_form(state: &EasyHarvest) -> Element<'_, Message> {
    use easy_harvest_core::state::favorites::ProjectOption;

    let opts = &state.cached_project_options;
    let query = state.template_form.project_query.to_lowercase();
    let suggestions: Vec<(usize, &ProjectOption)> = opts
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            state.template_form.project.is_none()
                && o.matches_query(&query)
                && !state.template_form.project_query.is_empty()
        })
        .take(6)
        .collect();

    let project_suggestions: Element<Message> = if suggestions.is_empty() {
        Space::new().into()
    } else {
        let items: Vec<Element<Message>> = suggestions
            .iter()
            .map(|(idx, opt)| {
                let idx = *idx;
                button(
                    text(opt.search_text.clone())
                        .font(FONT_REGULAR)
                        .size(13)
                        .color(TEXT_PRIMARY),
                )
                .style(super::suggestion_btn_style)
                .padding([8, 12])
                .width(Length::Fill)
                .on_press(Message::Settings(SettingsMsg::TemplateAddProjectSelected(
                    idx,
                )))
                .into()
            })
            .collect();

        container(column(items).spacing(1))
            .style(dropdown_container_style)
            .width(Length::Fill)
            .into()
    };

    let error: Element<Message> = if let Some(err) = &state.template_form.error {
        text(err.as_str())
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else {
        Space::new().into()
    };

    let save_btn =
        primary_btn("Save Template").on_press(Message::Settings(SettingsMsg::TemplateAddSave));

    column![
        field_label("Name"),
        text_input("e.g. Travel Luzern-Olten", &state.template_form.label)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddLabelChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        field_label("Project & Task"),
        text_input("Search…", &state.template_form.project_query)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddProjectQueryChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        project_suggestions,
        field_label("Default hours (optional)"),
        text_input("e.g. 1:30", &state.template_form.hours)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddHoursChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        field_label("Notes (optional)"),
        text_input("Pre-filled notes…", &state.template_form.notes)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddNotesChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        error,
        save_btn,
    ]
    .spacing(8)
    .into()
}

/// ↑ / ↓ button for reordering templates; `None` renders it disabled.
fn template_move_btn(label: &str, msg: Option<SettingsMsg>) -> Element<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(13))
        .style(|_, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered => super::with_alpha(ACCENT, 0.1),
                _ => iced::Color::TRANSPARENT,
            })),
            text_color: match status {
                button::Status::Hovered => ACCENT,
                button::Status::Disabled => super::with_alpha(TEXT_MUTED, 0.35),
                _ => TEXT_MUTED,
            },
            border: iced::Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .padding([2, 7])
        .on_press_maybe(msg.map(Message::Settings))
        .into()
}

// ── Entry templates section ───────────────────────────────────────────────────

fn templates_section(state: &EasyHarvest) -> Element<'_, Message> {
    let header_btn: Element<Message> = if state.template_form.open {
        card_btn_sm("Cancel")
            .on_press(Message::Settings(SettingsMsg::TemplateAddCancel))
            .into()
    } else {
        primary_btn("+ Add")
            .on_press(Message::Settings(SettingsMsg::TemplateAddOpen))
            .into()
    };

    let heading_row = row![
        section_heading("Entry Templates"),
        Space::new().width(Length::Fill),
        header_btn,
    ]
    .align_y(Alignment::Center);

    // ── Existing templates ────────────────────────────────────────────────────

    let template_rows: Vec<Element<Message>> = state
        .templates
        .entries
        .iter()
        .enumerate()
        .map(|(idx, tpl)| {
            let hours_label: Element<Message> = if tpl.hours.is_empty() {
                Space::new().into()
            } else {
                caption(format!("{}h", tpl.hours)).into()
            };

            let notes_label: Element<Message> = if tpl.notes.is_empty() {
                Space::new().into()
            } else {
                caption(&tpl.notes).into()
            };

            // Look up project/task names for display
            let opts = &state.cached_project_options;
            let task_label: Element<Message> = if let Some(opt) = opts
                .iter()
                .find(|o| o.project_id == tpl.project_id && o.task_id == tpl.task_id)
            {
                caption(format!("{} › {}", opt.project_name, opt.task_name)).into()
            } else {
                Space::new().into()
            };

            let del_btn =
                super::delete_chip_btn(Message::Settings(SettingsMsg::TemplateDelete(idx)));
            let last = state.templates.entries.len() - 1;
            let up_btn = template_move_btn(
                "\u{2191}",
                (idx > 0).then_some(SettingsMsg::TemplateMoveUp(idx)),
            );
            let down_btn = template_move_btn(
                "\u{2193}",
                (idx < last).then_some(SettingsMsg::TemplateMoveDown(idx)),
            );

            row![
                column![
                    text(&tpl.label)
                        .font(FONT_MEDIUM)
                        .size(13)
                        .color(TEXT_PRIMARY),
                    task_label,
                    row![hours_label, notes_label].spacing(8),
                ]
                .spacing(2)
                .width(Length::Fill),
                up_btn,
                down_btn,
                del_btn,
            ]
            .spacing(2)
            .align_y(Alignment::Center)
            .into()
        })
        .collect();

    let empty_hint: Element<Message> =
        if state.templates.entries.is_empty() && !state.template_form.open {
            text("No templates yet. Add one to quickly fill the entry form.")
                .font(FONT_REGULAR)
                .size(12)
                .color(TEXT_MUTED)
                .into()
        } else {
            Space::new().into()
        };

    // ── Add form ──────────────────────────────────────────────────────────────

    let add_form: Element<Message> = if state.template_form.open {
        template_add_form(state)
    } else {
        Space::new().into()
    };

    let template_list: Element<Message> = if template_rows.is_empty() {
        Space::new().into()
    } else {
        column(template_rows).spacing(LIST_ROW_SPACING).into()
    };

    container(column![heading_row, empty_hint, template_list, add_form].spacing(SECTION_GAP))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}

// end of settings_view
