//! Choosing projects in a form: the list below the search field, and the chosen ones as chips.

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element, Length};

use super::{
    FONT_REGULAR, TEXT_MUTED, TEXT_PRIMARY, caption, delete_chip_btn, dropdown_container_style,
    raised_container_style, suggestion_btn_style, with_alpha,
};
use crate::app::{Message, Offered, project_label};

/// The widest name of a chip: with its cross it fits into a card in the smallest window.
const CHIP_TEXT_WIDTH: f32 = 340.0;

/// The `offered` projects as a list to press, and whether there are more; `None` without any.
pub(super) fn suggestions<'a>(
    offered: &Offered<'_>,
    choose: fn(i64) -> Message,
) -> Option<Element<'a, Message>> {
    let items = offered.projects.iter().map(|&(id, project, client)| {
        let label = text(project_label(project, client));
        button(label.font(FONT_REGULAR).size(13).color(TEXT_PRIMARY))
            .style(suggestion_btn_style)
            .padding([8, 12])
            .width(Length::Fill)
            .on_press(choose(id))
            .into()
    });
    let more = offered.has_more.then(|| {
        let more = caption("More projects match. Type more of the name.");
        container(more).padding([8, 12]).into()
    });
    (!offered.projects.is_empty()).then(|| {
        container(column(items.chain(more)).spacing(1))
            .style(dropdown_container_style)
            .width(Length::Fill)
            .into()
    })
}

/// The `chosen` projects, each with a cross that removes it; `None` without any.
pub(super) fn chips<'a>(
    chosen: &[(i64, String, String)],
    remove: fn(i64) -> Message,
) -> Option<Element<'a, Message>> {
    let chips = chosen.iter().map(|(id, project, client)| {
        let label = text(project_label(project, client));
        let label = label.font(FONT_REGULAR).size(12).color(TEXT_PRIMARY);
        let chip = row![
            container(label).max_width(CHIP_TEXT_WIDTH),
            delete_chip_btn(remove(*id)),
        ];
        container(chip.spacing(2).align_y(Alignment::Center))
            // On a card only the border shows where it ends.
            .style(|_| {
                let style = raised_container_style(6.0);
                let border = style.border.color(with_alpha(TEXT_MUTED, 0.5)).width(1.0);
                container::Style { border, ..style }
            })
            .padding(iced::Padding::from([3, 3]).left(8))
            .into()
    });
    (!chosen.is_empty()).then(|| row(chips).spacing(6).wrap().vertical_spacing(6).into())
}
