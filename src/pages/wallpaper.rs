//! Choosing what is behind the messages of a conversation.

use nsh_base::{button, radio, radio_group, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::look::{blur_card, confirm_bar, preview};
use crate::{
    chat, icons,
    look::Look,
    nav,
    ui,
    wallpaper::{self, Blur, PATTERNS, Paper, Wallpaper},
};

pub(crate) fn wallpaper(conversation: String) -> NavPage {
    let error = signal(None::<&'static str>);
    let id = SharedString::from(conversation);
    let look = {
        let id = id.clone();
        computed(move || chat::look(&id))
    };
    let known = {
        let id = id.clone();
        computed(move || wallpaper::of(&id))
    };
    // What was chosen: only shown here until the user confirms it.
    let pressed = signal(None::<Wallpaper>);
    let blur = signal(None::<Blur>);
    let shown = computed(move || {
        let known = known.get();
        Paper::new(pressed.get().unwrap_or(known.of), blur.get().unwrap_or(known.blur))
    });
    // Pictures that were tried and not taken.
    cleanup(wallpaper::trim);
    let pick = move || {
        error.set(None);
        spawn(async move {
            match wallpaper::pick().await {
                Ok(Some(picture)) => {
                    let _ = pressed.try_set(Some(picture));
                }
                Ok(None) => {}
                Err(problem) => {
                    let _ = error.try_set(Some(problem));
                }
            }
        });
    };
    let choices = std::iter::once(None).chain(PATTERNS.iter().map(Some)).map(|pattern| {
        let of = pattern.map_or(Wallpaper::Plain, Wallpaper::Pattern);
        choice(of.clone(), shown, look, move || {
            error.set(None);
            pressed.set(Some(of.clone()));
        })
    });
    let asked = id.clone();
    let changed = move || shown.with(|shown| known.with(|known| shown != known));
    let for_all = computed(move || wallpaper::is_for_all(&asked));
    let apply = move |everywhere: bool| {
        let chosen = shown.get_untracked();
        if everywhere {
            wallpaper::use_for_all(&chosen);
        } else {
            wallpaper::choose(&id, &chosen);
        }
        nav::pop();
    };
    ui::page().title("Hình nền").header(ui::header("Hình nền", true)).child(view().flex_1().child(ui::grouped_body(
        view()
            .child(preview(look, shown))
            .child(ui::error_line(error))
            .child(
                ui::card().child(
                    button()
                        .on_press(pick)
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py(px(14.0))
                        .active(|s| s.bg(move || theme().muted))
                        .child(ui::icon(icons::IMAGE, 22.0).text_color(move || theme().primary))
                        .child(
                            text("Chọn ảnh từ máy")
                                .flex_1()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().primary),
                        )
                        .child(when(
                            move || shown.with(|shown| matches!(shown.of, Wallpaper::Picture(_))),
                            || {
                                view()
                                    .label("Đang chọn")
                                    .child(ui::icon(icons::CHECK, 22.0).text_color(move || theme().primary))
                            },
                        )),
                ),
            )
            .child(
                ui::card().px_2().py_2().child(
                    radio_group()
                        .accessibility_label("Hình nền")
                        .flex_row()
                        .flex_wrap()
                        .children(choices.collect::<Vec<_>>()),
                ),
            )
            .child(when(
                move || shown.with(|shown| !shown.is_plain()),
                move || blur_card(shown, move |chosen| blur.set(Some(chosen))),
            ))
            .child(ui::hint("Chỉ bạn thấy hình nền này, trên máy này. Đăng xuất sẽ xóa nó.")),
    )).child({
        let one = apply.clone();
        confirm_bar().child(ui::primary_button("Áp dụng", changed, move || one(false))).child(when(
            move || changed() || !for_all.get(),
            move || {
                let all = apply.clone();
                view()
                    .items_center()
                    .child(ui::text_button("Áp dụng cho mọi cuộc trò chuyện", move || all(true)))
            },
        ))
    }))
}

fn choice(
    of: Wallpaper,
    shown: Memo<Paper>,
    look: Memo<Look>,
    choose: impl Fn() + 'static,
) -> impl IntoElement {
    let label = of.label();
    let mine = of.clone();
    let chosen = computed(move || shown.with(|shown| shown.of == mine));
    // In focus, whatever the blur: small, they could not be told apart.
    let paper = computed(move || Paper::new(of.clone(), Blur::NONE));
    radio()
        .checked(move || chosen.get())
        .accessibility_label(SharedString::from(label))
        .on_change(move |_: &bool| choose())
        .w(percentage(0.25))
        .items_center()
        .gap(px(6.0))
        .py(px(8.0))
        .active(|s| s.opacity(0.6))
        .child(
            view()
                .p(px(2.0))
                .rounded(px(14.0))
                .border_2()
                .border_color(move || if chosen.get() { theme().primary } else { AdaptiveColor::TRANSPARENT })
                .child(
                    view()
                        .w(px(64.0))
                        .h(px(92.0))
                        .rounded(px(10.0))
                        .overflow_hidden()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(move || theme().border)
                        .child(wallpaper::backdrop(paper, look, 0.35))
                        .child(when(
                            move || chosen.get(),
                            || {
                                view()
                                    .size(px(28.0))
                                    .rounded(px(14.0))
                                    .items_center()
                                    .justify_center()
                                    .bg(move || theme().primary)
                                    .child(ui::icon(icons::CHECK, 18.0).text_color(move || theme().primary_foreground))
                            },
                        )),
                ),
        )
        .child(text(label).text_size(px(13.0)).number_of_lines(1).text_color(move || {
            if chosen.get() { theme().card_foreground } else { theme().muted_foreground }
        }))
}
