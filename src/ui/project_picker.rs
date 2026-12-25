//! Choosing projects in a form: the list below the search field, and the chosen ones as chips.

use iced::widget::{column, container, row};
use iced::{Alignment, Element};

use super::kit::{
    Ground, body, caption, delete_chip_btn, dropdown, outline_color, raised_container_style,
    suggestion,
};
use super::theme::{ITEM_GAP, LINE_GAP, TEXT_PRIMARY};
use crate::app::{Message, Offered, project_label};

/// The widest name of a chip: with its cross it fits into a card in the smallest window.
const CHIP_TEXT_WIDTH: f32 = 340.0;

/// The `offered` projects as a list to press, and whether there are more; `None` without any.
pub(super) fn suggestions<'a>(
    offered: &Offered<'_>,
    choose: fn(i64) -> Message,
) -> Option<Element<'a, Message>> {
    let items = offered.projects.iter().map(|&(id, project, client)| {
        suggestion(body(project_label(project, client)))
            .on_press(choose(id))
            .into()
    });
    let more = offered.has_more.then(|| {
        let more = caption("More projects match. Type more of the name.");
        container(more).padding([8, 12]).into()
    });
    (!offered.projects.is_empty()).then(|| {
        let list = column(items.chain(more)).spacing(LINE_GAP);
        dropdown(list).into()
    })
}

/// The `chosen` projects, each with a cross that removes it; `None` without any.
pub(super) fn chips<'a>(
    chosen: &[(i64, String, String)],
    remove: fn(i64) -> Message,
) -> Option<Element<'a, Message>> {
    let chips = chosen.iter().map(|(id, project, client)| {
        let label = caption(project_label(project, client)).color(TEXT_PRIMARY);
        let chip = row![
            container(label).max_width(CHIP_TEXT_WIDTH),
            delete_chip_btn(remove(*id)),
        ];
        container(chip.spacing(LINE_GAP).align_y(Alignment::Center))
            // On a card only the border shows where it ends.
            .style(|_| {
                let style = raised_container_style(6.0);
                let border = style.border.color(outline_color(Ground::Card)).width(1.0);
                container::Style { border, ..style }
            })
            .padding(iced::Padding::from([3, 3]).left(8))
            .into()
    });
    (!chosen.is_empty()).then(|| {
        row(chips)
            .spacing(ITEM_GAP)
            .wrap()
            .vertical_spacing(ITEM_GAP)
            .into()
    })
}
