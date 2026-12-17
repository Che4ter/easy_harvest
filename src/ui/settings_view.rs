use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::Date;
use iced::widget::{Row, Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

use super::update_channel_view;
use super::{
    ACCENT, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING, PAGE_PADDING_END,
    SECTION_GAP, SUCCESS, SURFACE, TEXT_MUTED, TEXT_PRIMARY, caption, card_style,
    card_style_bordered, delete_chip_btn, dropdown_container_style, field_label, input_style,
    month_abbr, nav_arrow_btn, outline_btn, outline_btn_sm, outline_btn_style, primary_btn,
    section_heading, suggestion_btn_style, toggle_active_style, toggle_inactive_style,
};
use crate::app::{EasyHarvest, EntryMsg, Message, OvertimeAdjustmentForm, SettingsMsg, TeamMsg};

pub fn view(state: &EasyHarvest) -> Element<'_, Message> {
    if state.client.is_none() || state.wizard_step == 2 {
        return match state.wizard_step {
            0 => wizard_data_folder(state),
            2 => wizard_profile(state),
            _ => wizard_credentials(state),
        };
    }

    let mut sections = column![].spacing(SECTION_GAP);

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
            carryover_section(state),
            holidays_section(state),
            holiday_tasks_section(state),
            templates_section(state),
        ]
        .spacing(SECTION_GAP),
    );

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

    sections = sections.push(data_dir_section(state));
    if !address_missing {
        sections = sections.push(unsubmitted_section(state));
    }
    sections = sections.extend([startup_section(state), connection_section(state)]);
    let version_footer: Element<'_, Message> = container(caption(concat!(
        "Easy Harvest v",
        env!("CARGO_PKG_VERSION")
    )))
    .width(Length::Fill)
    .center_x(Length::Fill)
    .into();
    sections = sections.extend([update_channel_view::section(state), version_footer]);

    scrollable(sections.padding(PAGE_PADDING_END))
        .height(Length::Fill)
        .into()
}

// ── Wizard: step 0 — data folder ─────────────────────────────────────────────

fn wizard_data_folder(state: &EasyHarvest) -> Element<'_, Message> {
    let use_default_btn =
        outline_btn("Use Default").on_press(Message::Settings(SettingsMsg::WizardUseDefault));

    let continue_btn =
        primary_btn("Continue  →").on_press(Message::Settings(SettingsMsg::WizardNext));

    let card = container(
        column![
            text("Welcome to Easy Harvest")
                .font(FONT_SEMIBOLD)
                .size(20)
                .color(TEXT_PRIMARY),
            text(
                "Choose where to store your settings and time-tracking data. \
                 Pointing to a OneDrive or Dropbox folder lets you sync \
                 across all your devices.",
            )
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED),
            field_label("Data Folder"),
            row![
                text_input("Path…", &state.settings_form.data_dir_input)
                    .on_input(|v| Message::Settings(SettingsMsg::DataDirChanged(v)))
                    .size(13)
                    .padding([8, 10])
                    .style(input_style),
                Space::new().width(8).height(8),
                outline_btn_sm("Browse…").on_press(Message::Settings(SettingsMsg::PickDataDir)),
            ]
            .align_y(Alignment::Center),
            row![
                use_default_btn,
                Space::new().width(Length::Fill),
                continue_btn,
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(18)
    .max_width(420);

    container(card).center(Length::Fill).into()
}

// ── Wizard: step 1 — Harvest credentials ─────────────────────────────────────

fn wizard_credentials(state: &EasyHarvest) -> Element<'_, Message> {
    let back_btn = outline_btn("←  Back").on_press(Message::Settings(SettingsMsg::WizardBack));

    let card = container(
        column![
            text("Connect to Harvest")
                .font(FONT_SEMIBOLD)
                .size(20)
                .color(TEXT_PRIMARY),
            text(
                "Get your Personal Access Token and Account ID from \
                 harvestapp.com → Settings → Developers.",
            )
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED),
            field_label("Personal Access Token"),
            token_input(state),
            field_label("Account ID"),
            account_input(state),
            row![
                back_btn,
                Space::new().width(Length::Fill),
                connect_btn(state),
            ]
            .align_y(Alignment::Center),
            connection_error(state),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(18)
    .max_width(420);

    container(card).center(Length::Fill).into()
}

// ── Wizard: step 2 — work profile ────────────────────────────────────────────

fn wizard_profile(state: &EasyHarvest) -> Element<'_, Message> {
    let error_el: Element<Message> = if let Some(err) = &state.settings_form.profile_error {
        text(err.as_str())
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else {
        Space::new().into()
    };

    let card = container(
        column![
            text("Set up your work profile")
                .font(FONT_SEMIBOLD)
                .size(20)
                .color(TEXT_PRIMARY),
            text("You can adjust these any time in Settings.")
                .font(FONT_REGULAR)
                .size(12)
                .color(TEXT_MUTED),
            wizard_pensum_row(state),
            wizard_weekly_hours_row(state),
            wizard_vacation_row(state),
            wizard_first_work_day_row(state),
            wizard_web_address_field(state),
            error_el,
            row![
                outline_btn("Skip for now").on_press(Message::Settings(SettingsMsg::WizardBack)),
                Space::new().width(Length::Fill),
                primary_btn("Get started  →")
                    .on_press(Message::Settings(SettingsMsg::WizardProfileContinue)),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(18)
    .max_width(420);

    container(card).center(Length::Fill).into()
}

/// Wizard step 2: the Pensum percentage input row.
fn wizard_pensum_row(state: &EasyHarvest) -> Element<'_, Message> {
    row![
        text("Pensum")
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .width(Length::Fill),
        text_input("100", &state.settings_form.percentage_input)
            .on_input(|v| Message::Settings(SettingsMsg::WizardPensumChanged(v)))
            .size(13)
            .padding([7, 8])
            .align_x(iced::alignment::Horizontal::Right)
            .style(input_style)
            .width(72),
        Space::new().width(8).height(8),
        text("%")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(84),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Wizard step 2: the weekly-hours input row, with the derived full-time label.
fn wizard_weekly_hours_row(state: &EasyHarvest) -> Element<'_, Message> {
    row![
        text("Weekly hours")
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .width(Length::Fill),
        text_input("41", &state.settings_form.weekly_hours_input)
            .on_input(|v| Message::Settings(SettingsMsg::WizardWeeklyHoursChanged(v)))
            .size(13)
            .padding([7, 8])
            .align_x(iced::alignment::Horizontal::Right)
            .style(input_style)
            .width(72),
        Space::new().width(8).height(8),
        text(full_time_label(state))
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(Length::Fill),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Wizard step 2: the vacation-days-per-year input row.
fn wizard_vacation_row(state: &EasyHarvest) -> Element<'_, Message> {
    row![
        text("Vacation days / year")
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .width(Length::Fill),
        text_input("25", &state.settings_form.holidays_input)
            .on_input(|v| Message::Settings(SettingsMsg::HolidaysChanged(v)))
            .size(13)
            .padding([7, 8])
            .align_x(iced::alignment::Horizontal::Right)
            .style(input_style)
            .width(72),
        Space::new().width(92),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Wizard step 2: the first-work-day input row.
fn wizard_first_work_day_row(state: &EasyHarvest) -> Element<'_, Message> {
    row![
        column![
            text("First work day")
                .font(FONT_REGULAR)
                .size(13)
                .color(TEXT_MUTED),
            text("DD.MM.YYYY — leave blank if the date doesn't matter.")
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
        Space::new().width(92),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Wizard step 2: the optional Harvest web address field.
fn wizard_web_address_field(state: &EasyHarvest) -> Element<'_, Message> {
    column![
        text("Harvest web address")
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED),
        text("Optional — lets the unsubmitted-weeks banner open your timesheet.")
            .font(FONT_REGULAR)
            .size(11)
            .color(TEXT_MUTED),
        text_input(
            "yourcompany.harvestapp.com",
            &state.settings_form.web_address_input
        )
        .on_input(|v| Message::Settings(SettingsMsg::WebAddressChanged(v)))
        .size(13)
        .padding([7, 8])
        .style(input_style),
    ]
    .spacing(3)
    .into()
}

/// Label showing the derived full-time hours next to the weekly-hours input.
fn full_time_label(state: &EasyHarvest) -> String {
    let pct: f64 = state
        .settings_form
        .percentage_input
        .replace(',', ".")
        .parse()
        .unwrap_or(100.0);
    let hrs: f64 = state
        .settings_form
        .weekly_hours_input
        .replace(',', ".")
        .parse()
        .unwrap_or(state.settings.total_weekly_hours);
    let full_time = if pct > 0.0 {
        hrs / pct * 100.0
    } else {
        state.settings.total_weekly_hours
    };
    format!("h/week  ({full_time:.1}h full-time)")
}

// ── Work Profile section ──────────────────────────────────────────────────────

fn profile_section(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.now.date().year();
    let hpd = state.settings.expected_hours_per_day();
    let hpw = state.settings.expected_hours_per_week();
    let eff_hols = state.settings.effective_holiday_days_for(year);

    let summary = caption(format!(
        "{}/day · {}/week · {:.1} holiday days",
        super::format_hhmm(hpd),
        super::format_hhmm(hpw),
        eff_hols,
    ));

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
                "Full-time weekly hours",
                &state.settings_form.weekly_hours_input,
                "41",
                |v| Message::Settings(SettingsMsg::WeeklyHoursChanged(v)),
                "h (100%)",
            ),
            numeric_row(
                "Work percentage",
                &state.settings_form.percentage_input,
                "100",
                |v| Message::Settings(SettingsMsg::PercentageChanged(v)),
                "%",
            ),
            numeric_row(
                "Vacation days / year",
                &state.settings_form.holidays_input,
                "25",
                |v| Message::Settings(SettingsMsg::HolidaysChanged(v)),
                "days (100%)",
            ),
            first_work_day_row(state),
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

// ── Carryover section ─────────────────────────────────────────────────────────

fn carryover_section(state: &EasyHarvest) -> Element<'_, Message> {
    // Collect existing entries sorted by year descending
    let mut entries: Vec<(i32, &YearCarryover)> = state
        .settings
        .carryover
        .iter()
        .map(|(y, c)| (*y, c))
        .collect();
    entries.sort_by_key(|b| std::cmp::Reverse(b.0));

    let rows: Vec<Element<Message>> = entries
        .iter()
        .map(|(year, c)| {
            let year = *year;

            let del_btn =
                super::delete_chip_btn(Message::Settings(SettingsMsg::CarryoverDelete(year)));

            // Year chip — shows "PREV → YEAR" to clarify this is unused balance
            // from the prior year carried into `year`.
            let year_chip = container(
                text(format!("{} → {}", year - 1, year))
                    .font(FONT_SEMIBOLD)
                    .size(13)
                    .color(ACCENT),
            )
            .style(|_| super::accent_chip_style(0.12, 0.30))
            .padding([4, 10]);

            let ot_color = if c.overtime_hours >= 0.0 {
                SUCCESS
            } else {
                DANGER
            };

            let values = row![
                caption("Vacation"),
                Space::new().width(4).height(4),
                text(format!("{:.1}h", c.holiday_hours))
                    .font(FONT_SEMIBOLD)
                    .size(12)
                    .color(TEXT_PRIMARY),
                Space::new().width(16).height(16),
                container(Space::new().width(1).height(1))
                    .style(|_| container::Style {
                        background: Some(iced::Background::Color(TEXT_MUTED)),
                        ..Default::default()
                    })
                    .width(1)
                    .height(12),
                Space::new().width(16).height(16),
                caption("Overtime"),
                Space::new().width(4).height(4),
                text(format!("{:+.1}h", c.overtime_hours))
                    .font(FONT_SEMIBOLD)
                    .size(12)
                    .color(ot_color),
            ]
            .align_y(Alignment::Center);

            container(
                row![
                    year_chip,
                    Space::new().width(12).height(12),
                    values,
                    Space::new().width(Length::Fill),
                    del_btn
                ]
                .align_y(Alignment::Center),
            )
            .style(|_| container::Style {
                background: Some(iced::Background::Color(SURFACE)),
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .padding([8, 10])
            .width(Length::Fill)
            .into()
        })
        .collect();

    let list: Element<Message> = if rows.is_empty() {
        text("No carryover entries yet.")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else {
        column(rows).spacing(LIST_ROW_SPACING).into()
    };

    // Add form — three labeled fields + button
    container(
        column![
            section_heading("Carryover"),
            caption("Unused vacation days and overtime from the end of each year are carried into the next year. Computed automatically — delete an entry to force recalculation."),
            list,
            row![
                Space::new().width(Length::Fill),
                outline_btn_sm("↺ Recalculate All")
                    .on_press(Message::Settings(SettingsMsg::CarryoverReset)),
            ],
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

// ── Public Holidays section (read-only) ──────────────────────────────────────

fn holidays_section(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.settings_form.holiday_view_year;
    let holidays = &state.settings_form.cached_holidays;
    let epd = state.settings.expected_hours_per_day();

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
            let credit = h.credit_hours(epd);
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

// ── Holiday Tasks section ─────────────────────────────────────────────────────

// ── Sync assignments ──────────────────────────────────────────────────────────

fn sync_section(state: &EasyHarvest) -> Element<'_, Message> {
    let count_label = if state.assignments.is_empty() {
        text("Not loaded yet.")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
    } else {
        let active = state.assignments.iter().filter(|a| a.is_active).count();
        text(format!("{active} active projects loaded."))
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
    };

    let sync_btn = primary_btn("↻  Sync Assignments")
        .on_press(Message::Entry(Box::new(EntryMsg::SyncAssignments)));

    container(
        row![
            column![section_heading("Project Assignments"), count_label,]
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

fn holiday_tasks_section(state: &EasyHarvest) -> Element<'_, Message> {
    if state.assignments.is_empty() {
        return container(
            column![
                section_heading("Holiday Tasks"),
                text("No assignments loaded — use Sync Assignments above, or open the Day view first.")
                    .font(FONT_REGULAR)
                    .size(12)
                    .color(TEXT_MUTED),
            ]
            .spacing(SECTION_GAP),
        )
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into();
    }

    let search_input = text_input(
        "Search tasks to add…",
        &state.settings_form.holiday_task_query,
    )
    .on_input(|v| Message::Settings(SettingsMsg::HolidayTaskQueryChanged(v)))
    .size(13)
    .padding([8, 10])
    .style(input_style);

    container(
        column![
            section_heading("Holiday Tasks"),
            caption("Tasks that count as vacation time in the Vacation tab and overtime balance."),
            holiday_task_chips(state),
            search_input,
            holiday_task_suggestions(state),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

/// Holiday Tasks card: the selected tasks as removable chips, or a hint when none are selected.
fn holiday_task_chips(state: &EasyHarvest) -> Element<'_, Message> {
    // Use cached deduped task list
    let tasks = &state.settings_form.cached_task_list;

    let chips: Vec<Element<Message>> = state
        .settings
        .holiday_task_ids
        .iter()
        .map(|&id| {
            let name = tasks
                .iter()
                .find(|(tid, ..)| *tid == id)
                .map_or_else(|| format!("#{id}"), |(_, n, _)| n.clone());
            container(
                row![
                    text(name)
                        .font(FONT_MEDIUM)
                        .size(12)
                        .color(TEXT_PRIMARY)
                        .width(Length::Fill),
                    delete_chip_btn(Message::Settings(SettingsMsg::HolidayTaskToggle(id))),
                ]
                .align_y(Alignment::Center),
            )
            .style(|_| super::accent_chip_style(0.10, 0.40))
            .padding([5, 8])
            .width(Length::Fill)
            .into()
        })
        .collect();

    if chips.is_empty() {
        text("No tasks selected — search below to add one.")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else {
        column(chips).spacing(3).into()
    }
}

/// Holiday Tasks card: the dropdown of tasks matching the search query, empty while the query is.
fn holiday_task_suggestions(state: &EasyHarvest) -> Element<'_, Message> {
    let tasks = &state.settings_form.cached_task_list;
    let query = state.settings_form.holiday_task_query.to_lowercase();
    if query.is_empty() {
        Space::new().into()
    } else {
        let items: Vec<Element<Message>> = tasks
            .iter()
            .filter(|(id, name, _)| {
                !state.settings.holiday_task_ids.contains(id)
                    && name.to_lowercase().contains(&query)
            })
            .map(|(id, name, ctx)| {
                let task_id = *id;
                button(
                    column![
                        text(name.clone())
                            .font(FONT_MEDIUM)
                            .size(13)
                            .color(TEXT_PRIMARY),
                        caption(ctx.clone()),
                    ]
                    .spacing(1),
                )
                .style(suggestion_btn_style)
                .padding([8, 12])
                .width(Length::Fill)
                .on_press(Message::Settings(SettingsMsg::HolidayTaskToggle(task_id)))
                .into()
            })
            .collect();

        if items.is_empty() {
            text("No matching tasks.")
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

// ── Data directory section ────────────────────────────────────────────────────

fn data_dir_section(state: &EasyHarvest) -> Element<'_, Message> {
    let browse_btn =
        outline_btn_sm("Browse…").on_press(Message::Settings(SettingsMsg::PickDataDir));

    let save_row: Element<Message> = {
        let btn = primary_btn("Apply").on_press(Message::Settings(SettingsMsg::SaveDataDir));

        let feedback: Element<Message> = if state.settings_form.saved.data_dir {
            text("Applied! Please restart the app for the change to take effect.")
                .font(FONT_MEDIUM)
                .size(12)
                .color(SUCCESS)
                .into()
        } else {
            Space::new().into()
        };

        row![btn, Space::new().width(10).height(10), feedback]
            .align_y(Alignment::Center)
            .into()
    };

    container(
        column![
            section_heading("Data Folder"),
            caption("Your settings and local work-day records are stored here. Point this to a OneDrive or cloud folder to sync across devices."),
            row![
                text_input("Path…", &state.settings_form.data_dir_input)
                    .on_input(|v| Message::Settings(SettingsMsg::DataDirChanged(v)))
                    .size(13)
                    .padding([8, 10])
                    .style(input_style),
                Space::new().width(8).height(8),
                browse_btn,
            ]
            .align_y(Alignment::Center),
            save_row,
        ]
        .spacing(SECTION_GAP),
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
        outline_btn_sm("Dismiss").on_press(Message::Settings(SettingsMsg::DismissAdminHint));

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
    let toggle = button(text(btn_label).font(FONT_MEDIUM).size(12))
        .style(move |_, _: button::Status| {
            if enabled {
                toggle_active_style(6.0)
            } else {
                toggle_inactive_style(6.0)
            }
        })
        .padding([5, 14])
        .on_press(Message::Settings(SettingsMsg::TeamLeadModeToggle));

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
            outline_btn_sm("+ Add").on_press(Message::Team(TeamMsg::AddMember)),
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
        .map(|m| team_member_settings_card(state, m))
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
    let refresh_btn = outline_btn_sm(if state.team.directory_loading {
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
    } else if state.team.directory_loading && state.team.directory.is_empty() {
        text("Loading company directory…")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else if state.team.directory.is_empty() {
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
            .filter(|u| u.is_active && !existing_ids.contains(&u.id))
            .filter(|u| {
                if let Ok(id) = query.parse::<i64>() {
                    return u.id == id;
                }
                let full_name = format!("{} {}", u.first_name, u.last_name).to_lowercase();
                full_name.contains(&query) || u.email.to_lowercase().contains(&query)
            })
            .take(8)
            .map(|u| {
                let user_id = u.id;
                button(
                    column![
                        text(format!("{} {}", u.first_name, u.last_name))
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

fn team_member_settings_card<'a>(
    state: &'a EasyHarvest,
    member: &'a TeamMember,
) -> Element<'a, Message> {
    let id = member.harvest_user_id;
    let year = state.now.date().year();

    let recalc_btn =
        outline_btn_sm("↺ Recalculate All").on_press(Message::Team(TeamMsg::CarryoverReset(id)));

    let adj_toggle = if state.team.adjustment_forms.contains_key(&id) {
        outline_btn_sm("Cancel").on_press(Message::Team(TeamMsg::AdjHideForm(id)))
    } else {
        outline_btn_sm("+ Add Adjustment").on_press(Message::Team(TeamMsg::AdjShowForm(id)))
    };

    let mut body = column![
        member_header(member, id),
        member_work_percentage_row(state, member, id),
        member_first_work_day_row(state, member, id),
        caption("Carryover"),
        member_carryover_list(member, id),
        row![Space::new().width(Length::Fill), recalc_btn],
        caption(format!("Manual overtime adjustments ({year})")),
        member_adjustment_list(member, year, id),
        row![Space::new().width(Length::Fill), adj_toggle],
    ]
    .spacing(8);

    if let Some(form) = state.team.adjustment_forms.get(&id) {
        body = body.push(member_adjustment_form(form, id));
    }

    container(body)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(SURFACE)),
            border: iced::Border {
                radius: 8.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .padding(10)
        .width(Length::Fill)
        .into()
}

/// Team member card: the name row with the remove button.
fn member_header(member: &TeamMember, id: i64) -> Row<'_, Message> {
    row![
        text(format!("{}  ·  #{id}", member.display_name))
            .font(FONT_SEMIBOLD)
            .size(14)
            .color(TEXT_PRIMARY),
        Space::new().width(Length::Fill),
        delete_chip_btn(Message::Team(TeamMsg::RemoveMember(id))),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
}

/// Team member card: the first-work-day input row.
fn member_first_work_day_row<'a>(
    state: &'a EasyHarvest,
    member: &'a TeamMember,
    id: i64,
) -> Row<'a, Message> {
    let fwd_display = state
        .team
        .first_work_day_inputs
        .get(&id)
        .cloned()
        .unwrap_or_else(|| member.first_work_day.map_or_default(Date::swiss));
    row![
        field_label("First work day"),
        text_input("DD.MM.YYYY", &fwd_display)
            .on_input(move |v| Message::Team(TeamMsg::FirstWorkDayInputChanged(id, v)))
            .size(13)
            .padding([6, 10])
            .style(input_style)
            .width(Length::Fixed(120.0)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
}

/// Team member card: the work-percentage input row with its save button.
fn member_work_percentage_row<'a>(
    state: &'a EasyHarvest,
    member: &'a TeamMember,
    id: i64,
) -> Row<'a, Message> {
    let wp_display = state
        .team
        .work_percentage_inputs
        .get(&id)
        .cloned()
        .unwrap_or_else(|| format!("{:.0}", member.work_percentage * 100.0));
    row![
        field_label("Work %"),
        text_input("100", &wp_display)
            .on_input(move |v| Message::Team(TeamMsg::WorkPercentageInputChanged(id, v)))
            .size(13)
            .padding([6, 10])
            .style(input_style)
            .width(Length::Fixed(80.0)),
        Space::new().width(Length::Fill),
        outline_btn_sm("Save").on_press(Message::Team(TeamMsg::MemberSave(id))),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
}

/// Team member card: the carryover rows, or a hint when there are none.
fn member_carryover_list(member: &TeamMember, id: i64) -> Element<'_, Message> {
    let carryover_rows: Vec<Element<Message>> = {
        let mut entries: Vec<(i32, &YearCarryover)> =
            member.carryover.iter().map(|(y, c)| (*y, c)).collect();
        entries.sort_by_key(|b| std::cmp::Reverse(b.0));
        entries
            .iter()
            .map(|(y, c)| {
                let year = *y;
                row![
                    caption(format!("{} → {}", year - 1, year)),
                    text(format!("{:.1}h vac", c.holiday_hours))
                        .font(FONT_MEDIUM)
                        .size(12)
                        .color(TEXT_PRIMARY),
                    text(format!("{:+.1}h OT", c.overtime_hours))
                        .font(FONT_MEDIUM)
                        .size(12)
                        .color(if c.overtime_hours >= 0.0 {
                            SUCCESS
                        } else {
                            DANGER
                        }),
                    Space::new().width(Length::Fill),
                    delete_chip_btn(Message::Team(TeamMsg::CarryoverDelete(id, year))),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            })
            .collect()
    };

    if carryover_rows.is_empty() {
        text("No carryover entries yet.")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else {
        column(carryover_rows).spacing(LIST_ROW_SPACING).into()
    }
}

/// Team member card: the manual overtime adjustments of the year, or a hint when there are none.
fn member_adjustment_list(member: &TeamMember, year: i32, id: i64) -> Element<'_, Message> {
    let adjustments = member.overtime_adjustments.adjustments_for(year);
    let adj_rows: Vec<Element<Message>> = adjustments
        .iter()
        .map(|a| {
            row![
                caption(a.date.clone()),
                text(format!("{:+.1}h", a.hours))
                    .font(FONT_MEDIUM)
                    .size(12)
                    .color(if a.hours >= 0.0 { SUCCESS } else { DANGER }),
                text(a.reason.clone())
                    .font(FONT_REGULAR)
                    .size(12)
                    .color(TEXT_MUTED)
                    .width(Length::Fill),
                delete_chip_btn(Message::Team(TeamMsg::AdjDelete(id, a.id))),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        })
        .collect();

    if adj_rows.is_empty() {
        text("No manual adjustments.")
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .into()
    } else {
        column(adj_rows).spacing(LIST_ROW_SPACING).into()
    }
}

/// Team member card: the inline add-adjustment form with its error line.
fn member_adjustment_form(form: &OvertimeAdjustmentForm, id: i64) -> Element<'_, Message> {
    let err: Element<Message> = if let Some(e) = &form.error {
        text(e.clone())
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else {
        Space::new().into()
    };
    column![
        row![
            text_input("DD.MM.YYYY", &form.date_input)
                .on_input(move |v| Message::Team(TeamMsg::AdjDateChanged(id, v)))
                .size(13)
                .padding([6, 10])
                .style(input_style)
                .width(Length::FillPortion(1)),
            text_input("Hours (+/-)", &form.hours_input)
                .on_input(move |v| Message::Team(TeamMsg::AdjHoursChanged(id, v)))
                .size(13)
                .padding([6, 10])
                .style(input_style)
                .width(Length::FillPortion(1)),
            text_input("Reason", &form.reason_input)
                .on_input(move |v| Message::Team(TeamMsg::AdjReasonChanged(id, v)))
                .size(13)
                .padding([6, 10])
                .style(input_style)
                .width(Length::FillPortion(2)),
            outline_btn_sm("Save").on_press(Message::Team(TeamMsg::AdjSubmit(id))),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        err,
    ]
    .spacing(4)
    .into()
}

// ── Autostart section ─────────────────────────────────────────────────────────

fn unsubmitted_section(state: &EasyHarvest) -> Element<'_, Message> {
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

    let toggle = button(text(btn_label).font(FONT_MEDIUM).size(12))
        .style(move |_, _: button::Status| {
            if enabled {
                toggle_active_style(6.0)
            } else {
                toggle_inactive_style(6.0)
            }
        })
        .padding([5, 14])
        .on_press(Message::Settings(SettingsMsg::AutostartToggle));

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

// ── Connection section ────────────────────────────────────────────────────────

fn connection_section(state: &EasyHarvest) -> Element<'_, Message> {
    let connected = !state.settings.account_id.is_empty();

    let status_row: Element<Message> = if connected {
        let status_text = match state.harvest_user_id {
            Some(user_id) => format!(
                "Connected · Account {} · User {}",
                state.settings.account_id, user_id
            ),
            None => format!("Connected · Account {}", state.settings.account_id),
        };

        row![
            text(status_text).font(FONT_REGULAR).size(12).color(SUCCESS),
            Space::new().width(Length::Fill),
            button(text("Log out").font(FONT_MEDIUM).size(12).color(DANGER),)
                .style(outline_btn_style)
                .padding([5, 12])
                .on_press(Message::Settings(SettingsMsg::Disconnect)),
        ]
        .align_y(Alignment::Center)
        .into()
    } else {
        Space::new().into()
    };

    container(
        column![
            section_heading("Connection"),
            status_row,
            field_label("Personal Access Token"),
            token_input(state),
            field_label("Account ID"),
            account_input(state),
            connect_btn(state),
            connection_error(state),
        ]
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}

// ── Shared field widgets ──────────────────────────────────────────────────────

fn token_input(state: &EasyHarvest) -> Element<'_, Message> {
    text_input(
        "Paste your token here…",
        state.settings_form.token_input.expose(),
    )
    .on_input(|v| Message::Settings(SettingsMsg::TokenChanged(ApiToken::new(v))))
    .secure(true)
    .size(13)
    .padding([8, 10])
    .style(input_style)
    .into()
}

fn account_input(state: &EasyHarvest) -> Element<'_, Message> {
    text_input("e.g. 123456", &state.settings_form.account_input)
        .on_input(|v| Message::Settings(SettingsMsg::AccountIdChanged(v)))
        .size(13)
        .padding([8, 10])
        .style(input_style)
        .into()
}

fn connect_btn(state: &EasyHarvest) -> Element<'_, Message> {
    let label = if state.settings_form.connecting {
        "Connecting…"
    } else {
        "Connect"
    };
    let b = primary_btn(label).width(Length::Fill);

    if state.settings_form.connecting {
        b.into()
    } else {
        b.on_press(Message::Settings(SettingsMsg::Save)).into()
    }
}

fn connection_error(state: &EasyHarvest) -> Element<'_, Message> {
    if let Some(err) = &state.settings_form.error {
        text(err).font(FONT_REGULAR).size(12).color(DANGER).into()
    } else {
        Space::new().into()
    }
}

// ── Layout helpers ────────────────────────────────────────────────────────────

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
            text("First work day")
                .font(FONT_REGULAR)
                .size(13)
                .color(TEXT_MUTED),
            text("Optional — adjusts your vacation days for your first year if you did not start on January 1st.")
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
            state.template_form.project_idx.is_none()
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
        outline_btn_sm("Cancel")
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
