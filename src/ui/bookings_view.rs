//! The Bookings page: what is booked on the chosen projects, by day.

use easy_harvest_core::show::h_mm;
use iced::widget::text::{Text, Wrapping};
use iced::widget::{Space, button, column, container, pick_list, row, text};
use iced::{Alignment, Border, Element, Length, Padding};

use super::day_view::running_dot;
use super::kit::{
    self, CONTROL_LINE, Ground, amount, body, caption, error_line, input, low_row, muted, name,
    outline_btn, refresh_btn, toggle, toggle_active_style, toggle_inactive_style,
};
use super::project_picker;
use super::search_field::search_field;
use super::theme::{BODY, SMALL};
use super::{
    ACCENT, BACKGROUND, FONT_MEDIUM, FONT_REGULAR, ITEM_GAP, LINE_GAP, LIST_ROW_SPACING,
    SECTION_GAP, SMALL_GAP, SUCCESS, SURFACE_HOVER, SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY,
    WARNING, with_alpha,
};
use crate::app::{
    AccountRequest, AssignmentsLoad, BookingsMsg, BookingsPageState, EasyHarvest, Load, Message,
    Page, Period, PersonChoice, Whose, project_name,
};
use easy_harvest_core::bookings::{Booking, Day};

/// Left and right of a row; the headings and the sums keep the same distance, so that all hours
/// are below each other.
const ROW_PADDING: f32 = 12.0;

const COLUMN_GAP: f32 = 10.0;

/// Long names take a second line.
const PERSON_WIDTH: f32 = 104.0;

/// Wide enough for the "100:00" of one booking; the sums need more and have the space.
const HOURS_WIDTH: f32 = 44.0;

/// For the arrow of the rows that open a day; free in the others.
const ARROW_WIDTH: f32 = 8.0;

fn message(msg: BookingsMsg) -> Message {
    Message::Bookings(msg)
}

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let page = &state.bookings;
    let chips = project_picker::chips(&page.projects, |id| {
        message(BookingsMsg::ProjectRemoved(id))
    });
    // One part: the list of projects comes and goes, and the fields below keep their places.
    let chosen =
        column![offered_projects(state), chips, period_choice(page.period)].spacing(SECTION_GAP);
    let mut content = column![project_field(state), chosen];
    if page.period == Period::FromTo {
        content = content.push(date_fields(page));
    }
    content = if page.projects.is_empty() {
        content.push(caption("Choose one or more projects."))
    } else if let Err(problem) = page.days(state.now.date()) {
        content.push(error_line(problem))
    } else {
        found(state, content.push(filters(page)))
    };
    kit::page(content)
}

/// The search for a project to add, and "Refresh".
fn project_field(state: &EasyHarvest) -> Element<'_, Message> {
    let page = &state.bookings;
    let field = search_field("Search project or client…", &page.project_query, |text| {
        message(BookingsMsg::ProjectQueryChanged(text))
    });
    let can_refresh = !page.projects.is_empty() && page.load() != Load::Loading;
    row![
        field,
        refresh_btn("↻  Refresh")
            // As high as the field.
            .padding([8, 10])
            .on_press_maybe(can_refresh.then_some(message(BookingsMsg::Refresh))),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center)
    .into()
}

/// The projects that match the typed text, or why there is none.
fn offered_projects(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let page = &state.bookings;
    let query = page.project_query.trim();
    let offered = state.offered_projects(query, &page.projects);
    project_picker::suggestions(&offered, |id| message(BookingsMsg::ProjectChosen(id))).or_else(
        || {
            let is_waiting = state.assignments_load == AssignmentsLoad::Waiting
                || state.is_running(AccountRequest::Budgets);
            let reason = if is_waiting {
                "Loading…".to_owned()
            } else if page.projects.is_empty() {
                format!("No project matches \"{query}\".")
            } else {
                format!("No other project matches \"{query}\".")
            };
            (!query.is_empty()).then(|| caption(reason).into())
        },
    )
}

fn period_choice<'a>(chosen: Period) -> Element<'a, Message> {
    let periods = [
        ("This month", Period::ThisMonth),
        ("Last month", Period::LastMonth),
        ("This year", Period::ThisYear),
        ("From – to", Period::FromTo),
    ];
    let buttons = periods.map(|(label, period)| {
        let label = text(label).font(FONT_MEDIUM).size(SMALL);
        button(container(label).center_x(Length::Fill))
            .style(move |_, _| {
                if period == chosen {
                    toggle_active_style(6.0)
                } else {
                    toggle_inactive_style(6.0)
                }
            })
            .padding([6, 4])
            .width(Length::Fill)
            .on_press(message(BookingsMsg::PeriodChosen(period)))
            .into()
    });
    row(buttons).spacing(SMALL_GAP).into()
}

fn date_fields(page: &BookingsPageState) -> Element<'_, Message> {
    let field = |value: &str, on_input: fn(String) -> BookingsMsg| {
        input("DD.MM.YYYY", value).on_input(move |text| message(on_input(text)))
    };
    row![
        caption("From"),
        field(&page.from_input, BookingsMsg::FromChanged),
        caption("to"),
        field(&page.to_input, BookingsMsg::ToChanged),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center)
    .into()
}

/// The text and the person. A name can be long, so it has its own line.
fn filters(page: &BookingsPageState) -> Element<'_, Message> {
    let field = search_field("Search notes and tasks…", &page.search, |text| {
        message(BookingsMsg::SearchChanged(text))
    });
    column![field, person_choice(page)].spacing(ITEM_GAP).into()
}

fn person_choice(page: &BookingsPageState) -> Element<'_, Message> {
    let chosen = page.people.iter().find(|p| p.whose == page.whose);
    pick_list(&*page.people, chosen, |choice: PersonChoice| {
        message(BookingsMsg::PersonChosen(choice.whose))
    })
    .font(FONT_REGULAR)
    .text_size(BODY)
    .text_line_height(CONTROL_LINE)
    .padding([8, 10])
    .width(Length::Fill)
    .style(|theme: &iced::Theme, status| pick_list::Style {
        text_color: TEXT_PRIMARY,
        placeholder_color: TEXT_MUTED,
        handle_color: TEXT_MUTED,
        background: BACKGROUND.into(),
        border: Border {
            color: match status {
                pick_list::Status::Opened { .. } => ACCENT,
                _ => theme.extended_palette().background.strong.color,
            },
            width: 1.5,
            radius: 8.0.into(),
        },
    })
    .menu_style(|theme| iced::overlay::menu::Style {
        background: SURFACE_RAISED.into(),
        border: Border {
            color: with_alpha(TEXT_MUTED, 0.5),
            width: 1.0,
            radius: 6.0.into(),
        },
        text_color: TEXT_PRIMARY,
        selected_text_color: TEXT_PRIMARY,
        selected_background: SURFACE_HOVER.into(),
        ..iced::overlay::menu::default(theme)
    })
    .into()
}

/// Adds what the load found to `content`: the sums, what is missing, and the list.
fn found<'a>(
    state: &'a EasyHarvest,
    mut content: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let page = &state.bookings;
    let load = page.load();
    if load == Load::NotLoaded {
        return content.push(if state.is_loading(&Page::Bookings) {
            caption("Loading…").into()
        } else {
            // Without it nothing says which bookings are the user's own.
            let missing = caption("Your Harvest profile could not be loaded.");
            try_again([missing.into()])
        });
    }
    if !page.bookings.is_empty() {
        content = content.push(sums(page));
    }
    if load == Load::Loading {
        content = content.push(caption(if page.has_any_loaded() {
            format!("Loading {}…", page.loading_names().join(", "))
        } else {
            "Loading…".to_owned()
        }));
    }
    let failed = page.failed();
    if !failed.is_empty() {
        let reasons = failed.iter().map(|failed| {
            error_line(format!("{}: {}", failed.projects.join(", "), failed.reason)).into()
        });
        content = content.push(try_again(reasons));
    }
    content = content.extend(state.access_notes().into_iter().map(|n| caption(n).into()));
    if !page.listing.days.is_empty() {
        content = content.push(days(state));
    } else if load == Load::Loaded && page.has_any_loaded() {
        content = content.push(nothing_listed(state));
    }
    if page.listing.bookings > page.shown {
        let more = outline_btn("Show more", Ground::Card).on_press(message(BookingsMsg::ShowMore));
        content = content.push(container(more).center_x(Length::Fill));
    }
    content
}

/// Why the list is empty.
fn nothing_listed(state: &EasyHarvest) -> Element<'_, Message> {
    if let Some(hidden) = state.hidden_text() {
        let everyone = message(BookingsMsg::PersonChosen(Whose::Everyone));
        with_button([caption(hidden).into()], "Show everyone", everyone)
    } else if state.bookings.bookings.is_empty() {
        caption(state.bookings.nothing_text()).into()
    } else {
        caption("No booking matches the filters.").into()
    }
}

/// `count` with the word for it.
fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The switch on the left; on the right the sums of all that is listed, shown or not.
fn sums(page: &BookingsPageState) -> Element<'_, Message> {
    let listing = &page.listing;
    let is_on = page.only_without_note;
    let count = format!(
        "{} · {}",
        counted(listing.bookings, "booking", "bookings"),
        counted(listing.people, "person", "people"),
    );
    row![
        toggle(
            "Only without a note",
            is_on,
            Ground::Page,
            message(BookingsMsg::OnlyWithoutNote(!is_on))
        ),
        container(caption(count)).align_right(Length::Fill),
        amount(h_mm(listing.hours), TEXT_PRIMARY),
        Space::new().width(ARROW_WIDTH),
    ]
    .spacing(COLUMN_GAP)
    .align_y(Alignment::Center)
    .padding(Padding::ZERO.right(ROW_PADDING))
    .into()
}

/// What went wrong, and the button to load again.
fn try_again<'a>(problems: impl IntoIterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    with_button(problems, "Try again", message(BookingsMsg::Refresh))
}

/// Some lines with a button on their right.
fn with_button<'a>(
    lines: impl IntoIterator<Item = Element<'a, Message>>,
    label: &'a str,
    pressed: Message,
) -> Element<'a, Message> {
    row![
        column(lines).spacing(SMALL_GAP).width(Length::Fill),
        outline_btn(label, Ground::Card).on_press(pressed),
    ]
    .spacing(COLUMN_GAP)
    .align_y(Alignment::Center)
    .into()
}

/// The first bookings of the listing by day, as many as are shown.
fn days(state: &EasyHarvest) -> Element<'_, Message> {
    let page = &state.bookings;
    let mut left = page.shown;
    let mut days = column![].spacing(SECTION_GAP);
    for day in &page.listing.days {
        if left == 0 {
            break;
        }
        let bookings = day.places.iter().take(left);
        left = left.saturating_sub(day.places.len());
        let rows = bookings
            .filter_map(|&place| page.bookings.get(place))
            .map(|booking| booking_row(state, booking));
        days = days.push(
            column![day_heading(day)]
                .extend(rows)
                .spacing(LIST_ROW_SPACING),
        );
    }
    days.into()
}

/// The date and the hours of the whole day.
fn day_heading<'a>(day: &Day) -> Element<'a, Message> {
    let date = format!("{}, {}", day.date.weekday().name(), day.date.swiss());
    row![
        amount(date, TEXT_PRIMARY).width(Length::Fill),
        amount(h_mm(day.hours), TEXT_PRIMARY),
        Space::new().width(ARROW_WIDTH),
    ]
    .spacing(COLUMN_GAP)
    .padding([0.0, ROW_PADDING])
    .into()
}

/// Person, what was done, and the hours. The user's own booking opens its day.
fn booking_row<'a>(state: &'a EasyHarvest, booking: &'a Booking) -> Element<'a, Message> {
    let page = &state.bookings;
    let is_own = state.harvest_user_id == Some(booking.user_id);
    let person = muted(if is_own {
        "You"
    } else {
        page.name_of(booking.user_id)
    })
    .wrapping(Wrapping::WordOrGlyph)
    .width(PERSON_WIDTH);
    let arrow = name(if is_own { "›" } else { "" })
        .color(TEXT_MUTED)
        .width(ARROW_WIDTH);
    let content = row![
        person,
        what(booking, page.projects.len() > 1),
        container(name(h_mm(booking.hours))).align_right(HOURS_WIDTH),
        arrow,
    ]
    .spacing(COLUMN_GAP);
    if !is_own {
        return low_row(content).into();
    }
    button(content)
        .style(|_, status| {
            let is_hovered = matches!(status, button::Status::Hovered);
            let background = if is_hovered {
                SURFACE_HOVER
            } else {
                SURFACE_RAISED
            };
            button::Style {
                background: Some(background.into()),
                border: Border::default().rounded(8),
                ..button::Style::default()
            }
        })
        .padding([ITEM_GAP, ROW_PADDING])
        .on_press(message(BookingsMsg::DayOpened(booking.date)))
        .into()
}

/// The task, the project when there are several, a running timer, and the whole note.
fn what(booking: &Booking, has_many_projects: bool) -> Element<'_, Message> {
    let in_card = |line: Text<'static>| line.wrapping(Wrapping::WordOrGlyph);
    let task = if booking.task.trim().is_empty() {
        "Unnamed task"
    } else {
        &booking.task
    };
    let mut lines = column![in_card(name(task.to_owned()))];
    if has_many_projects {
        lines = lines.push(in_card(caption(project_name(&booking.project))));
    }
    if booking.is_running {
        let mark = row![running_dot(), caption("Timer is running").color(SUCCESS)];
        lines = lines.push(mark.spacing(ITEM_GAP).align_y(Alignment::Center));
    }
    lines = lines.push(match &booking.note {
        Some(note) => in_card(body(note.trim().to_owned())),
        None => caption("No note").color(WARNING),
    });
    lines.spacing(LINE_GAP).width(Length::Fill).into()
}
