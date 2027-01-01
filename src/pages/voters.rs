//! Who chose what in a poll, and who gave a message which reaction.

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
    ui::titled_page(tr!("Ai đã chọn")).child(ui::scroll_body(view().child(dynamic(move || match of.get() {
        Some(message) if message.poll.is_some_and(|poll| !poll.hidden) => told(&conversation, &message).into_element(),
        _ => ui::hint(tr!("Bình chọn này không còn.")).into_element(),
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
            .map(|(id, _)| person(chat::who(conversation, id), id.clone(), None).into_element())
            .collect();
        view()
            .gap_2()
            .child(ui::section(format!("{option} ({})", who.len())))
            .children(who)
            .into_element()
    });
    view().gap_3().child(ui::hint(question)).children(options.collect::<Vec<_>>())
}

pub(crate) fn reacted(conversation: String, message: String) -> NavPage {
    let given = {
        let conversation = conversation.clone();
        computed(move || chat::message(&conversation, &message).map(|m| m.reactions).unwrap_or_default())
    };
    ui::titled_page(tr!("Cảm xúc")).child(ui::scroll_body(view().child(dynamic(move || {
        let given = given.get();
        if given.is_empty() {
            return ui::hint(tr!("Chưa ai bày tỏ cảm xúc.")).into_element();
        }
        let mut people: Vec<_> = given.into_iter().collect();
        people.sort_by(|(_, one), (_, other)| one.cmp(other));
        let people = people
            .into_iter()
            .map(|(id, emoji)| person(chat::who(&conversation, &id), id, Some(emoji)).into_element());
        view().children(people.collect::<Vec<_>>()).into_element()
    }))))
}

fn person(name: String, id: String, gave: Option<String>) -> impl IntoElement {
    // Somebody whose account is gone has none.
    let shown = if name.is_empty() { tr!("Người dùng Wave").to_owned() } else { name };
    let face = shown.clone();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .py_1()
        .child(ui::small_avatar(move || face.clone(), move || Some(id.clone()), 36.0))
        .child(text(shown).flex_1().text_size(px(16.0)).text_color(move || nsh_base::theme().foreground))
        .child(gave.map(|emoji| text(emoji).text_size(px(22.0))))
}
