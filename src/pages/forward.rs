//! Choosing where a message is sent on to, or what another app shared.

use std::collections::BTreeSet;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::chats::{listed, plain};
use crate::{chat, icons, nav::{self, Route}, secret, share, ui};

pub(crate) fn forward(from: &str, ids: &[String]) -> NavPage {
    let messages: Vec<_> = ids.iter().filter_map(|id| untracked(|| chat::message(from, id))).collect();
    let says = match messages.as_slice() {
        [] => return ui::titled_page(tr!("Chuyển tiếp")),
        [message] => chat::summary(message).replace('\n', " "),
        several => tr!("{0} tin nhắn", several.len()),
    };
    choose(tr!("Chuyển tiếp"), ui::hint(says).number_of_lines(2), move |to| {
        for message in &messages {
            chat::forward(message, &to);
        }
        nav::pop();
    })
}

/// Who gets what another app shared.
pub(crate) fn shared() -> NavPage {
    // Not sent: nothing of it stays.
    cleanup(share::forget);
    let words = view()
        .child(ui::hint(share::says).number_of_lines(3))
        .child(when(
            || share::unfit() > 0,
            || text(|| tr!("{0} file không gửi được: rỗng, hoặc lớn hơn 25 MB.", share::unfit()))
                .text_sm()
                .text_color(move || theme().destructive),
        ));
    choose(tr!("Gửi đến"), words, |to| {
        let (text, files) = share::take();
        chat::send_shared(&to, &text, &files);
        match to.as_slice() {
            [one] => nav::replace_all(Route::Room(one.clone())),
            _ => nav::pop(),
        }
    })
}

/// A page to choose conversations on, under `what` they get.
fn choose(title: &'static str, what: impl IntoElement, send: impl Fn(Vec<String>) + 'static) -> NavPage {
    let page = ui::titled_page(title);
    let query = signal(String::new());
    let picked = signal(BTreeSet::<String>::new());
    let shown = computed(move || {
        let wanted = query.with(|query| plain(query.trim()));
        listed()
            // What is sent there is sealed here, not passed on by the server.
            .filter(|of| of.can_write() && !secret::is(&of.id) && plain(&of.title).contains(&wanted))
            .map(|of| of.id)
            .collect::<Vec<_>>()
    });
    let submit = move || {
        dismiss_keyboard();
        send(picked.get_untracked().into_iter().collect());
    };
    page.child(ui::scroll_body(
        view()
            .child(what)
            .child(ui::search_field(tr!("Tìm người hoặc nhóm"), query))
            .child(ui::primary_button(
                move || match picked.with(BTreeSet::len) {
                    0 => tr!("Chọn nơi gửi đến").to_owned(),
                    count => tr!("Gửi đến {count} nơi", count),
                },
                move || picked.with(|picked| !picked.is_empty()),
                submit,
            ))
            .child(each(move || shown.get(), String::clone, move |id, _| row(id.get_untracked(), picked))),
    ))
}

/// A conversation to choose or not.
pub(super) fn row(id: String, picked: Signal<BTreeSet<String>>) -> impl IntoElement {
    let (asked, of) = (id.clone(), id.clone());
    let conversation = computed(move || chat::conversation(&asked));
    let chosen = computed(move || picked.with(|picked| picked.contains(&of)));
    let name = move || conversation.with(|c| c.as_ref().map(|c| c.title.clone()).unwrap_or_default());
    button()
        .accessibility_label(move || {
            Some(SharedString::from(if chosen.get() { tr!("{0}, đã chọn", name()) } else { name() }))
        })
        .flex_row()
        .items_center()
        .gap_3()
        .py_2()
        .active(|s| s.opacity(0.6))
        .on_press(move || {
            picked.update(|picked| {
                if !picked.remove(&id) {
                    picked.insert(id.clone());
                }
            });
        })
        .child(ui::conversation_avatar(name, conversation, || theme().background))
        .child(
            text(name)
                .flex_1()
                .number_of_lines(1)
                .text_size(px(16.0))
                .text_color(move || theme().foreground),
        )
        .child(
            ui::changing_icon(move || if chosen.get() { icons::CHECK_CIRCLE_FILL } else { icons::CIRCLE }, 24.0)
                .text_color(move || if chosen.get() { theme().primary } else { theme().muted_foreground }),
        )
}
