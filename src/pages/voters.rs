//! Who chose what in a poll.

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat::{self, Message},
    ui,
};

pub(crate) fn voters(conversation: String, message: String) -> NavPage {
    let of = {
        let conversation = conversation.clone();
        computed(move || chat::message(&conversation, &message))
    };
    ui::titled_page("Ai đã chọn").child(ui::scroll_body(view().child(dynamic(move || match of.get() {
        Some(message) if message.poll.is_some_and(|poll| !poll.hidden) => told(&conversation, &message).into_element(),
        _ => ui::hint("Bình chọn này không còn.").into_element(),
    }))))
}

fn told(conversation: &str, message: &Message) -> impl IntoElement {
    let mut lines = message.body.lines();
    let question = lines.next().unwrap_or_default().to_owned();
    let options = lines.enumerate().map(|(at, option)| {
        let who: Vec<_> = message
            .votes
            .iter()
            .filter(|(_, chosen)| chosen.contains(&at))
            .map(|(id, _)| person(chat::who(conversation, id), id.clone()).into_element())
            .collect();
        view()
            .gap_2()
            .child(ui::section(format!("{option} ({})", who.len())))
            .children(who)
            .into_element()
    });
    view().gap_3().child(ui::hint(question)).children(options.collect::<Vec<_>>())
}

fn person(name: String, id: String) -> impl IntoElement {
    // Somebody whose account is gone has none.
    let shown = if name.is_empty() { "Người dùng Wave".to_owned() } else { name };
    let face = shown.clone();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .py_1()
        .child(ui::small_avatar(move || face.clone(), move || Some(id.clone()), 36.0))
        .child(text(shown).flex_1().text_size(px(16.0)).text_color(move || nsh_base::theme().foreground))
}
