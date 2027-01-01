//! What the files of messages take on the device, and removing them.

use std::collections::HashMap;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat,
    language,
    media::kept::{self, Sort},
    ui,
};

const SORTS: [(Sort, &str); 3] =
    [(Sort::Pictures, "Ảnh"), (Sort::Clips, "Video và ghi âm"), (Sort::Others, "Tệp khác")];

pub(crate) fn kept() -> NavPage {
    let sizes = signal(None::<HashMap<Sort, u64>>);
    let look = move || {
        spawn(async move {
            let found = kept::sizes(chat::unsent_files()).await;
            let _ = sizes.try_set(Some(found));
        });
    };
    look();
    let of = move |sort| sizes.with(|sizes| sizes.as_ref().map(|sizes| sizes.get(&sort).copied().unwrap_or(0)));
    let total = move || match sizes.with(|sizes| sizes.as_ref().map(|sizes| sizes.values().sum::<u64>())) {
        Some(total) => shown(total),
        None => tr!("Đang tính…").to_owned(),
    };
    let remove = move |sort: Sort, name: &'static str| {
        spawn(async move {
            let title = tr!("Xóa {0} khỏi máy này? Mở lại tin nhắn thì app tải lại.", name.to_lowercase());
            if ui::confirm(&title, tr!("Xóa")).await {
                kept::remove(sort, chat::unsent_files()).await;
                look();
            }
        });
    };
    let rows = SORTS.map(|(sort, name)| {
        let name = if sort == Sort::Pictures { language::either(name, "Photos") } else { tr!(name) };
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .px_4()
            .min_h(px(60.0))
            .child(
                view()
                    .flex_1()
                    .child(text(name).text_size(px(16.0)).text_color(move || theme().card_foreground))
                    .child(ui::hint(move || of(sort).map(shown).unwrap_or_default())),
            )
            .child(when(
                move || of(sort).is_some_and(|bytes| bytes > 0),
                move || {
                    button()
                        .accessibility_label(Some(SharedString::from(tr!("Xóa {0}", name.to_lowercase()))))
                        .on_press(move || remove(sort, name))
                        .p_2()
                        .active(|s| s.opacity(0.6))
                        .child(text(tr!("Xóa")).text_size(px(16.0)).text_color(move || theme().destructive))
                },
            ))
    });
    let limit = signal(kept::limit());
    let limits = kept::LIMITS.map(|(at, label)| {
        ui::chip(label, move || limit.get() == at, move || {
            kept::set_limit(at);
            limit.set(at);
        })
    });
    ui::titled_page(tr!("Bộ nhớ")).child(ui::grouped_body(
        view()
            .child(
                view()
                    .items_center()
                    .py_4()
                    .child(
                        text(total)
                            .text_size(px(34.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(ui::hint(tr!("ảnh, video và tệp của tin nhắn trên máy này"))),
            )
            .child(ui::card().children(rows))
            .child(ui::section(tr!("Giữ tối đa")))
            .child(view().flex_row().flex_wrap().gap_2().children(limits))
            .child(ui::hint(
                tr!("Quá mức này, tệp cũ nhất bị xóa khỏi máy khi mở app. Tin nhắn vẫn còn, và tệp được tải lại khi bạn xem."),
            )),
    ))
}

#[allow(clippy::cast_precision_loss)]
fn shown(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1024.0 / 1024.0;
    match megabytes {
        _ if bytes == 0 => tr!("Trống").to_owned(),
        size if size < 0.1 => tr!("Dưới 0,1 MB").to_owned(),
        size if size < 1024.0 => format!("{size:.1} MB").replace('.', ","),
        size => format!("{:.1} GB", size / 1024.0).replace('.', ","),
    }
}
