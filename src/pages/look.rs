//! Choosing the colors of a conversation, with bubbles to see them on.

use nsh_base::{radio, radio_group, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat, icons,
    look::{LOOKS, Look},
    ui,
};

pub(crate) fn look(conversation: String) -> NavPage {
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let known = {
        let id = conversation.clone();
        computed(move || chat::look(&id))
    };
    // What was pressed, until the server has it.
    let pressed = signal(None::<Look>);
    let shown = computed(move || pressed.get().unwrap_or_else(|| known.get()));
    let choose = move |look: Look| {
        if busy.get_untracked() || shown.get_untracked() == look {
            return;
        }
        let id = conversation.clone();
        pressed.set(Some(look));
        ui::attempt(busy, error, async move {
            let done = chat::set_look(&id, look).await;
            let _ = pressed.try_set(None);
            done
        });
    };
    let choices = LOOKS.map(|look| {
        let choose = choose.clone();
        radio()
            .checked(move || shown.get() == look)
            .accessibility_label(SharedString::from(look.label))
            .on_change(move |_: &bool| choose(look))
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
    ui::page().title("Chủ đề").header(ui::header("Chủ đề", true)).child(ui::grouped_body(
        view()
            .child(preview(shown))
            .child(ui::error_line(error))
            .child(
                ui::card().px_2().py_2().child(
                    radio_group().accessibility_label("Chủ đề").flex_row().flex_wrap().children(choices),
                ),
            )
            .child(ui::hint("Mọi người trong cuộc trò chuyện đều thấy chủ đề này.")),
    ))
}

fn preview(shown: Memo<Look>) -> impl IntoElement {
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
        .bg(move || shown.get().page())
        .child(theirs("Chủ đề này đẹp không?"))
        .child(own("Đẹp đó!"))
        .child(own("Dùng luôn nhé 😍"))
}
