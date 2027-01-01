//! Choosing the colors of a conversation, with bubbles to see them on.

use nsh_base::{SliderValue, button, radio, radio_group, slider, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, icons,
    look::{LOOKS, Look},
    nav::{self, Route},
    ui,
    wallpaper::{self, Blur, Paper},
};

pub(crate) fn look(conversation: String) -> NavPage {
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let kept = {
        let id = conversation.clone();
        computed(move || wallpaper::of(&id))
    };
    let blur = signal(None::<Blur>);
    let paper = computed(move || {
        let kept = kept.get();
        Paper::new(kept.of, blur.get().unwrap_or(kept.blur))
    });
    let behind = conversation.clone();
    let known = {
        let id = conversation.clone();
        computed(move || chat::look(&id))
    };
    // What was pressed: only shown here until the user confirms it.
    let pressed = signal(None::<Look>);
    let shown = computed(move || pressed.get().unwrap_or_else(|| known.get()));
    let apply = move || {
        let (id, look, paper) = (conversation.clone(), shown.get_untracked(), paper.get_untracked());
        let (new_look, new_paper) = (look != known.get_untracked(), paper != kept.get_untracked());
        ui::attempt(busy, error, async move {
            if new_look {
                chat::set_look(&id, look).await?;
            }
            if new_paper {
                wallpaper::choose(&id, &paper);
            }
            // The user may have left the page by now.
            if pressed.try_set(None) {
                nav::pop();
            }
            Ok(())
        });
    };
    let choices = LOOKS.map(|look| {
        radio()
            .checked(move || shown.get() == look)
            .accessibility_label(SharedString::from(tr!(look.label)))
            .on_change(move |_: &bool| {
                if !busy.get_untracked() {
                    pressed.set(Some(look));
                }
            })
            .w(percentage(0.25))
            .items_center()
            .gap(px(6.0))
            .py(px(10.0))
            .active(|s| s.opacity(0.6))
            .child(
                view()
                    .p(px(3.0))
                    .rounded(px(32.0))
                    .border_2()
                    .border_color(move || if shown.get() == look { look.strong() } else { AdaptiveColor::TRANSPARENT })
                    .child(
                        view()
                            .size(px(52.0))
                            .rounded(px(26.0))
                            .items_center()
                            .justify_center()
                            .bg_linear_to_br()
                            .gradient_from(move || look.from())
                            .gradient_to(move || look.to())
                            .child(when(
                                move || shown.get() == look,
                                || ui::icon(icons::CHECK, 24.0).text_color(ui::on_wave),
                            )),
                    ),
            )
            .child(text(tr!(look.label)).text_size(px(13.0)).number_of_lines(1).text_color(move || {
                if shown.get() == look { theme().card_foreground } else { theme().muted_foreground }
            }))
    });
    ui::titled_page(tr!("Chủ đề")).child(
        view()
            .flex_1()
            .child(ui::grouped_body(
                view()
                    .child(preview(shown, paper))
                    .child(ui::error_line(error))
                    .child(
                        ui::card().px_2().py_2().child(
                            radio_group().accessibility_label(tr!("Chủ đề")).flex_row().flex_wrap().children(choices),
                        ),
                    )
                    .child(ui::hint(tr!("Mọi người trong cuộc trò chuyện đều thấy chủ đề này.")))
                    .child(
                        when(
                            move || paper.with(|paper| !paper.is_plain()),
                            move || blur_card(paper, move |chosen| blur.set(Some(chosen))),
                        )
                        .otherwise(move || no_wallpaper(behind.clone())),
                    )
                    .child(ui::hint(tr!("Độ mờ chỉ bạn thấy, trên máy này."))),
            ))
            .child(confirm_bar().child(ui::primary_button(
                tr!("Áp dụng"),
                move || !busy.get() && (shown.get() != known.get() || paper.get() != kept.get()),
                apply,
            ))),
    )
}

/// How much the wallpaper is out of focus.
pub(super) fn blur_card(shown: Memo<Paper>, choose: impl Fn(Blur) + Copy + 'static) -> impl IntoElement {
    let percent = move || shown.with(|shown| shown.blur.percent());
    ui::card()
        .px_4()
        .pt(px(14.0))
        .pb(px(6.0))
        .gap_1()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(text(tr!("Độ mờ hình nền")).text_size(px(16.0)).text_color(move || theme().card_foreground))
                .child(
                    text(move || format!("{}%", percent()))
                        .text_size(px(16.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            slider()
                .accessibility_label(tr!("Độ mờ hình nền"))
                .value(move || Some(SliderValue::Single(percent())))
                .on_change(move |value: &SliderValue| choose(Blur::new(value.end())))
                // As tall as a finger needs, and the thumb stays inside.
                .track_style(|s| s.h(px(44.0)).px(px(12.0)).justify_center())
                .indicator_style(move |s| s.h(px(4.0)).rounded(px(2.0)).bg(theme().muted_foreground.opacity(0.3)))
                .range_style(move |s| s.rounded(px(2.0)).bg(theme().primary))
                .thumb_style(move |s| s.size(px(24.0)).rounded(px(12.0)).bg(theme().primary)),
        )
}

/// In place of [`blur_card`]: a plain color has nothing to blur.
fn no_wallpaper(conversation: String) -> impl IntoElement {
    ui::card().child(
        button()
            .on_press(move || nav::push(Route::Wallpaper(conversation.clone())))
            .flex_row()
            .items_center()
            .gap_3()
            .px_4()
            .py(px(14.0))
            .active(|s| s.bg(move || theme().muted))
            .child(ui::icon(icons::IMAGE_SQUARE, 22.0).text_color(move || theme().muted_foreground))
            .child(
                text(tr!("Chọn hình nền để làm mờ"))
                    .flex_1()
                    .text_size(px(16.0))
                    .text_color(move || theme().card_foreground),
            )
            .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground)),
    )
}

/// At the bottom of a page, always in view: what makes a choice count.
pub(super) fn confirm_bar() -> View {
    view()
        .px_4()
        .pt_3()
        .pb_safe_area_plus(px(12.0))
        .gap_1()
        .border_t_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
}

/// A few bubbles as they will look.
pub(super) fn preview(shown: Memo<Look>, paper: Memo<Paper>) -> impl IntoElement {
    let theirs = |words: &'static str| {
        view().flex_row().child(
            view()
                .px(px(14.0))
                .py(px(9.0))
                .rounded(px(24.0))
                .bg(move || theme().card)
                .child(text(words).text_size(px(16.0)).text_color(move || theme().card_foreground)),
        )
    };
    let own = |words: &'static str| {
        view().flex_row().justify_end().child(
            view()
                .px(px(14.0))
                .py(px(9.0))
                .rounded(px(24.0))
                .bg_linear_to_br()
                .gradient_from(move || shown.get().from())
                .gradient_to(move || shown.get().to())
                .child(text(words).text_size(px(16.0)).text_color(ui::on_wave)),
        )
    };
    view()
        .gap(px(6.0))
        .p_4()
        .rounded(px(16.0))
        .border_1()
        .border_color(move || theme().border)
        .overflow_hidden()
        .child(wallpaper::backdrop(paper, shown, 1.0))
        .child(theirs(tr!("Trông thế này đẹp không?")))
        .child(own(tr!("Đẹp đó!")))
        .child(own(tr!("Dùng luôn nhé 😍")))
}
