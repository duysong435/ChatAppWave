//! Choosing the colors of a conversation, with bubbles to see them on.

use nsh_base::{radio, radio_group, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, icons,
    look::{LOOKS, Look},
    nav,
    ui,
    wallpaper::{self, Wallpaper},
};

pub(crate) fn look(conversation: String) -> NavPage {
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let paper = {
        let id = conversation.clone();
        computed(move || wallpaper::of(&id))
    };
    let known = {
        let id = conversation.clone();
        computed(move || chat::look(&id))
    };
    // What was pressed: only shown here until the user confirms it.
    let pressed = signal(None::<Look>);
    let shown = computed(move || pressed.get().unwrap_or_else(|| known.get()));
    let apply = move || {
        let (id, look) = (conversation.clone(), shown.get_untracked());
        ui::attempt(busy, error, async move {
            chat::set_look(&id, look).await?;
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
            .accessibility_label(SharedString::from(look.label))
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
            .child(text(look.label).text_size(px(13.0)).number_of_lines(1).text_color(move || {
                if shown.get() == look { theme().card_foreground } else { theme().muted_foreground }
            }))
    });
    ui::page().title("Chủ đề").header(ui::header("Chủ đề", true)).child(
        view()
            .flex_1()
            .child(ui::grouped_body(
                view()
                    .child(preview(shown, paper))
                    .child(ui::error_line(error))
                    .child(
                        ui::card().px_2().py_2().child(
                            radio_group().accessibility_label("Chủ đề").flex_row().flex_wrap().children(choices),
                        ),
                    )
                    .child(ui::hint("Mọi người trong cuộc trò chuyện đều thấy chủ đề này.")),
            ))
            .child(confirm_bar().child(ui::primary_button(
                "Áp dụng",
                move || !busy.get() && shown.get() != known.get(),
                apply,
            ))),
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
pub(super) fn preview(shown: Memo<Look>, paper: Memo<Wallpaper>) -> impl IntoElement {
    let theirs = |words: &'static str| {
        view().flex_row().child(
            view()
                .px(px(12.0))
                .py(px(7.0))
                .rounded(px(18.0))
                .bg(move || theme().card)
                .child(text(words).text_size(px(16.0)).text_color(move || theme().card_foreground)),
        )
    };
    let own = |words: &'static str| {
        view().flex_row().justify_end().child(
            view()
                .px(px(12.0))
                .py(px(7.0))
                .rounded(px(18.0))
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
        .child(theirs("Trông thế này đẹp không?"))
        .child(own("Đẹp đó!"))
        .child(own("Dùng luôn nhé 😍"))
}
