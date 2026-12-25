//! Connecting to Harvest: the way to the token and its field, for the setup and the settings.

use easy_harvest_core::secret::ApiToken;
use iced::widget::{button, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::setup_view::main_button;
use super::{
    DANGER, FONT_MEDIUM, SECTION_GAP, SUCCESS, caption, card_btn_sm, card_style, field_label,
    input_style, outline_btn_style, section_heading, with_alpha,
};
use crate::app::{ConnectMsg, EasyHarvest, Message, SettingsMsg, TOKEN_INPUT_ID};

/// The steps to the token and its field, and below it what is asked or wrong. The button that
/// connects is [`connect_button`]: the setup has another one beside it. `note` stands above the
/// steps, in one part with them so that the fields keep their places.
pub(super) fn form<'a>(
    state: &'a EasyHarvest,
    note: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let open =
        card_btn_sm("Open the Harvest page").on_press(Message::Connect(ConnectMsg::OpenHarvest));
    let first = column![
        caption("1. Open the Harvest page and log in."),
        caption("id.getharvest.com/developers"),
    ];
    let steps = column![
        row![first.spacing(2).width(Length::Fill), open]
            .spacing(8)
            .align_y(Alignment::Center),
        caption("2. Create a personal access token there."),
        caption("3. Copy it now. Harvest shows it only once."),
        caption("4. Paste it here."),
    ];
    let form = &state.connect;
    let token = text_input("Paste your token here…", form.token_input.expose())
        .on_input(|v| Message::Connect(ConnectMsg::TokenChanged(ApiToken::new(v))))
        .on_submit(Message::Connect(ConnectMsg::Submit))
        .id(iced::widget::Id::new(TOKEN_INPUT_ID))
        .secure(true)
        .size(13)
        .padding([8, 10])
        .style(input_style);
    let error = form.error.as_ref().map(|e| caption(e).color(DANGER));
    column![
        column![note, steps.spacing(8)].spacing(SECTION_GAP),
        column![token, error].spacing(SECTION_GAP),
        form.needs_account_id
            .then(|| account_id(&form.account_input)),
        choices(state),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// The field for the account ID, when the app could not find the account.
fn account_id(typed: &str) -> Element<'_, Message> {
    let input = text_input("e.g. 123456", typed)
        .on_input(|v| Message::Connect(ConnectMsg::AccountChanged(v)))
        .on_submit(Message::Connect(ConnectMsg::Submit))
        .size(13)
        .padding([8, 10])
        .style(input_style);
    column![field_label("Account ID"), input].spacing(6).into()
}

/// The question which account to use, when the token has several.
fn choices(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let form = &state.connect;
    let buttons = form.choices.iter().map(|account| {
        let choose = Message::Connect(ConnectMsg::Choose(account.id));
        card_btn_sm(form.choice_label(account))
            .on_press_maybe((!form.connecting).then_some(choose))
            .into()
    });
    (!form.choices.is_empty()).then(|| {
        column![
            field_label("Which account do you use for work?"),
            column(buttons).spacing(6),
        ]
        .spacing(6)
        .into()
    })
}

/// The button that connects. While the accounts are listed, their buttons do it.
pub(super) fn connect_button(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let form = &state.connect;
    let label = if form.connecting {
        "Connecting…"
    } else {
        "Connect"
    };
    let submit = Message::Connect(ConnectMsg::Submit);
    let button = main_button(label, (!form.connecting).then_some(submit));
    form.choices.is_empty().then(|| button.into())
}

/// Asks which account to use, for somebody who has chosen the wrong one.
fn other_account_button(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let form = &state.connect;
    let ask = Message::Connect(ConnectMsg::OtherAccount);
    let is_offered = state.client.is_some() && form.may_have_other_accounts();
    let button =
        card_btn_sm("Use another account").on_press_maybe((!form.connecting).then_some(ask));
    is_offered.then(|| button.into())
}

/// [`section`] at the top of the settings, while the banner sends people there.
pub(super) fn first_section(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    state.is_account_changed_elsewhere().then(|| section(state))
}

/// [`section`] in its usual place; empty while it is at the top.
pub(super) fn last_section(state: &EasyHarvest) -> Element<'_, Message> {
    let is_here = !state.is_account_changed_elsewhere();
    is_here.then(|| section(state)).into()
}

/// The section of the settings: who is connected, the log out, and the way to another token or
/// account.
fn section(state: &EasyHarvest) -> Element<'_, Message> {
    let account = state.account_id_in_use();
    let connected = !account.is_empty();

    let status_row = connected.then(|| {
        let status = match &state.connect.connected_as {
            Some(names) => format!("Connected as {names} · Account {account}"),
            None => format!("Connected · Account {account}"),
        };

        row![
            caption(status).color(SUCCESS).width(Length::Fill),
            button(text("Log out").font(FONT_MEDIUM).size(12).color(DANGER),)
                .style(|theme, status| {
                    let style = outline_btn_style(theme, status);
                    let border = style.border.color(with_alpha(DANGER, 0.5));
                    button::Style { border, ..style }
                })
                .padding([5, 12])
                .on_press(Message::Settings(SettingsMsg::Disconnect)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    });

    // The status and the button come and go: in one part with the heading, so that the fields
    // below keep their focus.
    let head = column![
        section_heading("Connection"),
        status_row,
        other_account_button(state),
    ]
    .spacing(SECTION_GAP);

    container(column![head, form(state, None), connect_button(state),].spacing(SECTION_GAP))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}
