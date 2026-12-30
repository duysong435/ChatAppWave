//! The store of stickers: every pack, and what is in one.

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    nav::{self, Route},
    stickers::{PACKS, Pack, pack, shelf},
    ui,
};

/// How many of a pack show in the list.
const SAMPLES: usize = 5;

pub(crate) fn sticker_store() -> NavPage {
    let packs = PACKS.iter().map(|pack| row(pack).into_element());
    ui::titled_page("Kho sticker").child(ui::grouped_body(
        view()
            .child(ui::hint("Thêm bộ nào thì bộ đó hiện trong bảng sticker khi nhắn tin."))
            .children(packs.collect::<Vec<_>>()),
    ))
}

fn row(pack: &'static Pack) -> impl IntoElement {
    let samples = pack.stickers.iter().take(SAMPLES).map(|sticker| image(sticker.picture).size(px(44.0)).into_element());
    ui::card().flex_row().items_center().gap_2().pr_4().child(
        button()
            .accessibility_label(format!("Bộ {}", pack.title))
            .on_press(move || nav::push(Route::StickerPack(pack.id)))
            .flex_1()
            .min_w(px(0.0))
            .gap_2()
            .pl_4()
            .py_3()
            .active(|s| s.opacity(0.6))
            .child(
                view()
                    .child(
                        text(pack.title)
                            .text_size(px(17.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(ui::hint(format!("{} sticker", pack.stickers.len()))),
            )
            .child(view().flex_row().gap_1().overflow_hidden().children(samples.collect::<Vec<_>>())),
    )
    .child(if is_first(pack) { ui::hint("Có sẵn").into_element() } else { toggle(pack).into_element() })
}

/// Everybody has it.
fn is_first(pack: &Pack) -> bool {
    pack.id == PACKS[0].id
}

fn toggle(pack: &'static Pack) -> impl IntoElement {
    let has = computed(|| shelf::has(pack.id));
    button()
        .accessibility_label(move || {
            Some(format!("{} bộ {}", if has.get() { "Bỏ" } else { "Thêm" }, pack.title).into())
        })
        .on_press(|| shelf::toggle(pack.id))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .min_w(px(72.0))
        .min_h(px(40.0))
        .px(px(14.0))
        .rounded(px(20.0))
        .bg(move || if has.get() { theme().muted } else { theme().primary })
        .active(|s| s.opacity(0.6))
        .child(text(move || if has.get() { "Bỏ" } else { "Thêm" }).text_sm().font_weight(FontWeight::SEMIBOLD).text_color(
            move || if has.get() { theme().foreground } else { theme().primary_foreground },
        ))
}

/// What is in a pack.
pub(crate) fn sticker_pack(id: &str) -> NavPage {
    let pack = pack(id).unwrap_or(&PACKS[0]);
    let pictures = pack.stickers.iter().map(|sticker| {
        view()
            .p(px(6.0))
            .label(format!("Sticker {}", sticker.emoji))
            .child(image(sticker.picture).size(px(72.0)))
            .into_element()
    });
    let has = computed(|| shelf::has(pack.id));
    ui::titled_page(pack.title).child(ui::grouped_body(
        view()
            .child(
                ui::card()
                    .flex_row()
                    .flex_wrap()
                    .justify_center()
                    .py_3()
                    .children(pictures.collect::<Vec<_>>()),
            )
            .child((!is_first(pack)).then(|| {
                when(
                    move || has.get(),
                    || ui::danger_button("Bỏ khỏi bảng sticker", || true, || shelf::toggle(pack.id)),
                )
                .otherwise(|| ui::primary_button("Thêm vào bảng sticker", || true, || shelf::toggle(pack.id)))
            })),
    ))
}
