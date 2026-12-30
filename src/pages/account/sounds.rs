//! Choosing what messages and calls sound like.

use nsh_base::{radio, radio_group, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    icons,
    sounds::{self, Kind, Playing},
    ui,
};

pub(crate) fn sound_choice() -> NavPage {
    // Only the last one chosen plays, and none once the page is closed.
    let playing = signal(None::<(Kind, &'static str)>);
    let unheard = signal(false);
    effect(move || {
        if let Some((kind, name)) = playing.get() {
            spawn(async move {
                let sound = Playing::try_out(kind, name);
                unheard.set(!sound.heard);
                std::future::pending::<()>().await;
            });
        }
    });
    let group = move |kind: Kind, title: &'static str| {
        let choices = kind.choices().map(|(name, label)| {
            radio()
                .checked(move || sounds::chosen(kind) == name)
                .accessibility_label(SharedString::from(label))
                .on_change(move |_: &bool| {
                    sounds::choose(kind, name);
                    playing.set(Some((kind, name)));
                })
                .flex_row()
                .items_center()
                .py(px(14.0))
                .child(text(label).flex_1().text_size(px(17.0)).text_color(move || theme().foreground))
                .child(when(
                    move || sounds::chosen(kind) == name,
                    || {
                        view()
                            .label("Đang chọn")
                            .child(ui::icon(icons::CHECK, 22.0).text_color(move || theme().primary))
                    },
                ))
        });
        view()
            .gap_2()
            .child(ui::section(title))
            .child(ui::card().px_4().py_1().child(radio_group().accessibility_label(title).children(choices)))
    };
    ui::titled_page("Âm thanh").child(ui::grouped_body(
        view()
            .child(ui::hint("Chạm để chọn và nghe thử. Chỉ áp dụng cho máy này."))
            .child(when(unheard, || {
                ui::hint("Máy đang tắt tiếng nên không nghe thử được.").text_color(move || theme().destructive)
            }))
            .child(group(Kind::Messages, "Tin nhắn"))
            .child(group(Kind::Calls, "Cuộc gọi đến")),
    ))
}
