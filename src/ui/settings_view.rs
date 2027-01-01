use easy_harvest_core::show::{h_mm, month_abbr};
use iced::widget::{Column, Space, column, container, row, scrollable};
use iced::{Alignment, Element, Length, Padding};

use super::amount::{days_in_words, days_with_hours};
use super::kit::{
    Ground, accent_card, amount, caption, card, dropdown, error_line, field_label, input, muted,
    name, nav_arrow_btn, outline_btn, primary_btn, section_heading, suggestion, toggle,
};
use super::theme::{
    DATE_FIELD_WIDTH, ITEM_GAP, LINE_GAP, LIST_ROW_SPACING, PAGE_PADDING_END, SECTION_GAP,
    SMALL_GAP, SUCCESS, TEXT_MUTED, TEXT_PRIMARY,
};
use super::{
    carryover_view, connect_view, data_folder_view, member_card_view, pensum_view, setup_view,
    templates_view, update_channel_view, vacation_tasks_view,
};
use crate::app::{
    AccountRequest, AssignmentsLoad, EasyHarvest, EntryMsg, Message, Person, SETTINGS_PAGE_ID,
    SettingsMsg, TeamMsg,
};

/// Of a field for a number.
const NUMBER_WIDTH: f32 = 72.0;
/// Fits "days (100%)", so that the fields are in one column.
const UNIT_WIDTH: f32 = 84.0;
/// Of the day in front of the name of a holiday.
const HOLIDAY_WIDTH: f32 = 88.0;
/// How many people a search in the directory shows; who types more letters finds the others. Not
/// measured.
const MAX_PEOPLE_SUGGESTED: usize = 8;

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    if let Some(step) = state.setup_step() {
        return setup_view::view(state, step);
    }

    // Parts that come, go or move are grouped so that the fields of the others keep their places
    // among their neighbours, and with them their focus.
    // The vacation page sends people here for it.
    let task_missing = state.settings.holiday_task_ids.is_empty();
    // The banner's "Open in Harvest" button sends people here when no address
    // is saved; keep the field in view instead of buried below the fold.
    let address_missing = state.settings.harvest_web_address.is_none();
    let top = column![
        slot(connect_view::first_section(state)),
        slot(task_missing.then(|| vacation_tasks_view::section(state))),
        slot(address_missing.then(|| unsubmitted_section(state))),
    ];

    let mut own = column![
        sync_section(state),
        profile_section(state),
        card(pensum_view::pensum_section(state, Person::Own)),
        carryover_view::carryover_section(state),
        holidays_section(state),
    ]
    .spacing(SECTION_GAP);
    if !task_missing {
        own = own.push(vacation_tasks_view::section(state));
    }

    let mut team = column![templates_view::templates_section(state)].spacing(SECTION_GAP);
    if state.harvest_user_is_admin
        && !state.settings.team_lead_mode
        && !state.settings.admin_hint_dismissed
    {
        team = team.push(admin_hint_section());
    }

    // Team Lead Mode is an admin feature: only offer the toggle to accounts
    // with Harvest Administrator access. Also show it to anyone who already
    // has it turned on (even if their admin status was revoked or hasn't been
    // re-resolved yet) so it's never a one-way switch they can't turn off.
    if state.harvest_user_is_admin || state.settings.team_lead_mode {
        team = team.push(team_lead_mode_section(state));
    }

    if state.settings.team_lead_mode {
        team = team.push(team_management_section(state));
    }

    let mut data = column![data_folder_view::section(state)].spacing(SECTION_GAP);
    if !address_missing {
        data = data.push(unsubmitted_section(state));
    }
    data = data.push(startup_section(state));
    let version_footer: Element<'_, Message> = container(caption(concat!(
        "Easy Harvest v",
        env!("CARGO_PKG_VERSION")
    )))
    .width(Length::Fill)
    .center_x(Length::Fill)
    .into();
    let rest = column![
        own,
        team,
        data,
        connect_view::last_section(state),
        update_channel_view::section(state),
        version_footer,
    ]
    .spacing(SECTION_GAP);

    scrollable(column![top, rest].padding(PAGE_PADDING_END))
        .id(iced::widget::Id::new(SETTINGS_PAGE_ID))
        .height(Length::Fill)
        .into()
}

// ── Work Profile section ──────────────────────────────────────────────────────

/// What its "Save" says, and Enter in its fields.
fn save_profile() -> Message {
    Message::Settings(SettingsMsg::SaveProfile)
}

fn profile_section(state: &EasyHarvest) -> Element<'_, Message> {
    let today = state.now.date();
    let vacation = state
        .vacation_entitlement(Person::Own, today.year())
        .map_or_default(|days| format!(" · {days:.2} vacation days"));

    let summary = state.work_hours(Person::Own).map(|hours| {
        let (daily, weekly) = (hours.daily_hours(today), hours.weekly_hours(today));
        let (daily, weekly) = (h_mm(daily), h_mm(weekly));
        caption(format!("{daily}/day · {weekly}/week{vacation}"))
    });

    let save_row: Element<Message> = {
        let btn = primary_btn("Save").on_press(save_profile());

        let feedback = if state.settings_form.saved.profile {
            Some(field_label("Saved!").color(SUCCESS))
        } else {
            let error = state.settings_form.profile_error.as_ref();
            error.map(error_line)
        };

        row![
            container(feedback)
                .width(Length::Fill)
                .align_x(Alignment::End),
            btn,
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center)
        .into()
    };

    card(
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
    .into()
}

// ── Public Holidays section (read-only) ──────────────────────────────────────

fn holidays_section(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.settings_form.holiday_view_year;
    let holidays = &state.settings_form.cached_holidays;
    let hours = state.work_hours(Person::Own);

    let year_nav = row![
        nav_arrow_btn("‹").on_press(Message::Settings(SettingsMsg::HolidayViewYearPrev)),
        amount(year.to_string(), TEXT_PRIMARY),
        nav_arrow_btn("›").on_press(Message::Settings(SettingsMsg::HolidayViewYearNext)),
    ]
    .align_y(Alignment::Center)
    .spacing(SMALL_GAP);

    let rows: Vec<Element<Message>> = holidays
        .iter()
        .map(|h| {
            let date_str = format!("{:2} {}", h.date.day(), month_abbr(h.date.month()));
            let days = if h.half_day { 0.5 } else { 1.0 };
            let credit_str = hours.as_ref().map_or_else(
                || days_in_words(days),
                |hours| days_with_hours(days, h.credit_hours(hours.daily_hours(h.date))),
            );
            row![
                caption(date_str).width(HOLIDAY_WIDTH),
                field_label(&h.name).color(TEXT_PRIMARY).width(Length::Fill),
                caption(credit_str),
            ]
            .align_y(Alignment::Center)
            .into()
        })
        .collect();

    card(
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

    card(
        row![
            column![section_heading("Project Assignments"), count]
                .spacing(SMALL_GAP)
                .width(Length::Fill),
            sync_btn,
        ]
        .align_y(Alignment::Center),
    )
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
    let dismiss_btn = outline_btn("Dismiss", Ground::Card)
        .on_press(Message::Settings(SettingsMsg::DismissAdminHint));

    accent_card(
        column![
            field_label("You have Harvest Administrator access"),
            caption(
                "That usually means you lead a team. Team Lead Mode adds a \
                 roster you can track overtime and vacation for, and lets \
                 you pick teammates from your company's Harvest directory \
                 instead of typing their user ID by hand.",
            ),
            row![enable_btn, dismiss_btn].spacing(ITEM_GAP),
        ]
        .spacing(ITEM_GAP),
    )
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
    let status = field_label(status_label).color(status_color);

    let btn_label = if enabled { "Turn off" } else { "Turn on" };
    let switch = toggle(
        btn_label,
        enabled,
        Ground::Card,
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
    );

    card(
        row![
            column![
                row![field_label("Team Lead Mode"), status]
                    .spacing(ITEM_GAP)
                    .align_y(Alignment::Center),
                caption(
                    "Track your team's overtime and vacation, and add \
                     teammates below. Turn this on if you manage other \
                     people's time in Harvest.",
                ),
            ]
            .spacing(LINE_GAP)
            .width(Length::Fill),
            switch,
        ]
        .align_y(Alignment::Center),
    )
    .into()
}

// ── Team management ──────────────────────────────────────────────────────

fn team_management_section(state: &EasyHarvest) -> Element<'_, Message> {
    let add_form = &state.team.add_form;
    let add = || Message::Team(TeamMsg::AddMember);

    let add_row = column![
        row![
            input("Name", &add_form.name_input)
                .on_input(|v| Message::Team(TeamMsg::NameChanged(v)))
                .on_submit(add())
                .width(Length::FillPortion(2)),
            input("Harvest user ID", &add_form.id_input)
                .on_input(|v| Message::Team(TeamMsg::HarvestIdChanged(v)))
                .on_submit(add())
                .width(Length::FillPortion(1)),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center),
        row![
            field_label("Pensum"),
            input("100", &add_form.percentage_input)
                .on_input(|v| Message::Team(TeamMsg::PercentageChanged(v)))
                .on_submit(add())
                .align_x(iced::alignment::Horizontal::Right)
                .width(NUMBER_WIDTH),
            caption("%"),
            Space::new().width(Length::Fill),
            outline_btn("+ Add", Ground::Card).on_press(add()),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center),
        add_form.error.as_ref().map(error_line),
    ]
    .spacing(SMALL_GAP);

    let members_list: Element<Message> = if state.team_settings.members.is_empty() {
        caption("No team members yet.").into()
    } else {
        let mut gap = 0.0;
        let cards = state.placed_members().map(|member| {
            // An empty place has no gap either.
            let card = member.map(|member| {
                let above = std::mem::replace(&mut gap, SECTION_GAP);
                let card = member_card_view::member_card(state, member);
                container(card).padding(Padding::ZERO.top(above))
            });
            column![card].into()
        });
        Column::with_children(cards).into()
    };

    let caption_text = if state.harvest_user_is_admin {
        "Search your company's Harvest directory below, or add teammates \
         manually by name and their numeric Harvest user ID (found in \
         their profile URL in Harvest's web UI)."
    } else {
        "Add teammates by name and their numeric Harvest user ID \
         (found in their profile URL in Harvest's web UI)."
    };

    // The picker comes with the answer about the admin: in one part with the text above, so that
    // the fields below keep their places.
    let mut intro = column![caption(caption_text)].spacing(SECTION_GAP);
    if state.harvest_user_is_admin {
        intro = intro.push(roster_picker_el(state));
    }
    let content = column![section_heading("Team"), intro, add_row, members_list];

    card(content.spacing(SECTION_GAP)).into()
}

/// Type-to-filter picker over the company Harvest directory
/// (`state.team.directory`), used to fill the add-member name/ID fields
/// without looking up a numeric Harvest user ID by hand. Admin-only —
/// callers must gate rendering on `state.harvest_user_is_admin`.
fn roster_picker_el(state: &EasyHarvest) -> Element<'_, Message> {
    let is_loading = state.is_running(AccountRequest::Directory);
    let refresh_btn = outline_btn(
        if is_loading {
            "Loading…"
        } else {
            "↺ Refresh directory"
        },
        Ground::Card,
    )
    .on_press_maybe((!is_loading).then_some(Message::Team(TeamMsg::DirectoryRefresh)));

    let search_row = row![
        input(
            "Search team directory (name, email, or user ID)…",
            &state.team.directory_query
        )
        .on_input(|v| Message::Team(TeamMsg::DirectoryQueryChanged(v)))
        .width(Length::Fill),
        refresh_btn,
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center);

    column![search_row, roster_status(state), roster_suggestions(state)]
        .spacing(SMALL_GAP)
        .into()
}

/// Roster picker: the status line for a failed, loading or empty team directory.
fn roster_status(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let status = if let Some(err) = &state.team.directory_error {
        error_line(format!("Could not load directory: {err}"))
    } else if state.is_running(AccountRequest::Directory) && state.team.directory.is_none() {
        caption("Loading company directory…")
    } else if state.team.directory.is_none() {
        caption("Directory not loaded yet — press \"Refresh directory\".")
    } else {
        return None;
    };
    Some(status.into())
}

/// Roster picker: the dropdown of active directory users matching the query who are not on the team yet.
fn roster_suggestions(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let is_empty = state.team.directory_query.trim().is_empty();
    (!is_empty).then(|| {
        let existing_ids: std::collections::HashSet<i64> = state
            .team_settings
            .members
            .iter()
            .map(|m| m.harvest_user_id)
            .collect();
        let items: Vec<Element<Message>> = state
            .team
            .found_in_directory()
            .filter(|u| !existing_ids.contains(&u.id))
            .take(MAX_PEOPLE_SUGGESTED)
            .map(|u| {
                let user_id = u.id;
                suggestion(
                    column![name(&u.name), caption(format!("{}  ·  #{}", u.email, u.id)),]
                        .spacing(LINE_GAP),
                )
                .on_press(Message::Team(TeamMsg::DirectoryPick(user_id)))
                .into()
            })
            .collect();

        if items.is_empty() {
            caption("No matching, not-yet-added active users.").into()
        } else {
            dropdown(column(items).spacing(LINE_GAP)).padding(4).into()
        }
    })
}

// ── Harvest web address ──────────────────────────────────────────────────────

fn unsubmitted_section(state: &EasyHarvest) -> Element<'_, Message> {
    let error = state.settings_form.web_address_error.as_ref();
    card(
        column![
            section_heading("Harvest Web Address"),
            row![
                input(
                    "yourcompany.harvestapp.com",
                    &state.settings_form.web_address_input
                )
                .on_input(|v| Message::Settings(SettingsMsg::WebAddressChanged(v)))
                .on_submit(Message::Settings(SettingsMsg::SaveWebAddress))
                .id(iced::widget::Id::new(crate::app::WEB_ADDRESS_INPUT_ID)),
                primary_btn("Save").on_press(Message::Settings(SettingsMsg::SaveWebAddress)),
            ]
            .spacing(ITEM_GAP)
            .align_y(Alignment::Center),
            error.map(error_line),
            caption(
                "Used by the unsubmitted-weeks banner\u{2019}s \u{201c}Open in Harvest\u{201d} \
                 button. Filled in automatically for Harvest administrators.",
            ),
        ]
        .spacing(SECTION_GAP),
    )
    .into()
}

// ── Autostart section ─────────────────────────────────────────────────────────

fn startup_section(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    if !cfg!(any(target_os = "linux", target_os = "windows")) {
        return None;
    }

    let enabled = state.settings.autostart;
    let btn_label = if enabled { "Enabled" } else { "Disabled" };

    let switch = toggle(
        btn_label,
        enabled,
        Ground::Card,
        Message::Settings(SettingsMsg::AutostartToggle),
    );

    let row_content = row![
        column![
            field_label("Launch at startup"),
            caption("Start Easy Harvest automatically when you log in."),
        ]
        .spacing(LINE_GAP)
        .width(Length::Fill),
        switch,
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

    let section = card(col);
    Some(section.into())
}

// ── Layout helpers ────────────────────────────────────────────────────────────

/// The place of a part above everything else: empty without it, else the part with its gap.
fn slot(part: Option<Element<'_, Message>>) -> Column<'_, Message> {
    let gap = Padding::ZERO.bottom(SECTION_GAP);
    column![part.map(|part| container(part).padding(gap))]
}

/// A label-fill | input(width=72) | unit row of the work profile.
fn numeric_row<'a>(
    label: &'a str,
    value: &'a str,
    placeholder: &'a str,
    msg: impl Fn(String) -> Message + 'a,
    unit: &'a str,
) -> Element<'a, Message> {
    row![
        muted(label).width(Length::Fill),
        input(placeholder, value)
            .on_input(msg)
            .on_submit(save_profile())
            .padding([7, 8])
            .align_x(iced::alignment::Horizontal::Right)
            .width(NUMBER_WIDTH),
        caption(unit).width(UNIT_WIDTH),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center)
    .into()
}

fn first_work_day_row(state: &EasyHarvest) -> Element<'_, Message> {
    row![
        column![
            muted("Counts from"),
            // With the size of a caption it has a line more.
            caption(state.start_day_text()).size(11),
        ]
        .spacing(LINE_GAP)
        .width(Length::Fill),
        input("DD.MM.YYYY", &state.settings_form.first_work_day_input)
            .on_input(|v| Message::Settings(SettingsMsg::FirstWorkDayChanged(v)))
            .on_submit(save_profile())
            .padding([7, 8])
            .width(DATE_FIELD_WIDTH),
        // The field ends where those of `numeric_row` do.
        Space::new().width(ITEM_GAP + UNIT_WIDTH),
    ]
    .align_y(Alignment::Center)
    .into()
}
