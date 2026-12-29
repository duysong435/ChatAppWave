//! Choosing light or dark.

use nsh_base::{radio, radio_group, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{appearance, icons, ui};

pub(crate) fn theme_choice() -> NavPage {
    let choices = appearance::CHOICES.map(|(choice, _, label)| {
        radio()
            .checked(move || appearance::chosen() == choice)
            .accessibility_label(SharedString::from(label))
            .on_change(move |_: &bool| appearance::choose(choice))
            .flex_row()
            .items_center()
            .py_4()
            .child(text(label).flex_1().text_size(px(17.0)).text_color(move || theme().foreground))
            .child(when(
                move || appearance::chosen() == choice,
                || {
                    view().label("Đang chọn").child(ui::icon(icons::CHECK, 22.0).text_color(move || theme().primary))
                },
            ))
    });
    ui::page().title("Giao diện").header(ui::header("Giao diện", true)).child(ui::grouped_body(
        view().child(ui::card().px_4().py_1().child(radio_group().accessibility_label("Giao diện").children(choices))),
    ))
}
