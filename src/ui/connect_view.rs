//! Connecting to Harvest: the way to the token and its field, for the wizard and the settings.

use easy_harvest_core::secret::ApiToken;
use iced::widget::{column, row, text_input};
use iced::{Alignment, Element, Length};

use super::{DANGER, SECTION_GAP, caption, card_btn_sm, field_label, input_style, primary_btn};
use crate::app::{ConnectMsg, EasyHarvest, Message};

/// The steps to the token and its field, and below it what is asked or wrong. The button that
/// connects is [`connect_button`]: the wizard has another one beside it.
pub(super) fn form(state: &EasyHarvest) -> Element<'_, Message> {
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
        .secure(true)
        .size(13)
        .padding([8, 10])
        .style(input_style);
    column![
        steps.spacing(8),
        token,
        form.error.as_ref().map(|e| caption(e).color(DANGER)),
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
    let button = primary_btn(label).on_press_maybe((!form.connecting).then_some(submit));
    form.choices.is_empty().then(|| button.into())
}
