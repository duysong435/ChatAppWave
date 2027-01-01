//! Choosing the language of the app.

use nsh_base::{radio, radio_group, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{icons, language, ui};

pub(crate) fn language_choice() -> NavPage {
    let choices = language::CHOICES.map(|(choice, _, label)| {
        let label = tr!(label);
        radio()
            .checked(move || language::chosen() == choice)
            .accessibility_label(SharedString::from(label))
            .on_change(move |_: &bool| language::choose(choice))
            .flex_row()
            .items_center()
            .py_4()
            .child(text(label).flex_1().text_size(px(17.0)).text_color(move || theme().foreground))
            .child(when(
                move || language::chosen() == choice,
                || {
                    view().label(tr!("Đang chọn")).child(ui::icon(icons::CHECK, 22.0).text_color(move || theme().primary))
                },
            ))
    });
    ui::titled_page(tr!("Ngôn ngữ")).child(ui::grouped_body(
        view()
            .gap_2()
            .child(ui::card().px_4().py_1().child(radio_group().accessibility_label(tr!("Ngôn ngữ")).children(choices)))
            .child(ui::hint(tr!("Chỉ đổi ngôn ngữ của Wave trên máy này. Tin nhắn vẫn như người gửi đã viết."))),
    ))
}
