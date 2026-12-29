//! Over the message field: people to name, and emoji to send large.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::{
    chat::{
        self,
        words::{self, EVERYONE},
    },
    pages::chats::plain,
    ui,
};

const EMOJI: [&str; 48] = [
    "😀", "😂", "🤣", "😊", "😍", "🥰", "😘", "😎", "🤩", "🥳", "😇", "🤔", "🙄", "😴", "😋", "😜", "😢", "😭", "😤",
    "😡", "😱", "🥶", "🤒", "🤗", "👍", "👎", "👏", "🙏", "💪", "👌", "✌️", "🤝", "❤️", "💔", "🔥", "🎉", "🎂", "🌹",
    "⭐", "💯", "✅", "❌", "☕", "🍻", "🍜", "⚽", "🚗", "🏖️",
];

/// The people whose name begins as the user writes after an "@".
pub(super) fn people(conversation: SharedString, draft: Signal<String>) -> impl IntoElement {
    let fitting = computed(move || {
        let Some(begun) = draft.with(|draft| words::naming(draft).map(plain)) else {
            return Vec::new();
        };
        let people = chat::nameable(&conversation);
        // Everybody is more than one.
        let everyone = (people.len() > 1).then(|| (String::new(), EVERYONE.to_owned()));
        let fits = |name: &str| {
            let name = plain(name);
            name.starts_with(&begun) || name.contains(&format!(" {begun}"))
        };
        people.into_iter().chain(everyone).filter(|(_, name)| fits(name)).collect::<Vec<_>>()
    });
    when(
        move || fitting.with(|fitting| !fitting.is_empty()),
        move || {
            scroll()
                .max_h(px(220.0))
                .keyboard_taps(KeyboardTaps::Handled)
                .border_t_1()
                .border_color(move || theme().border)
                .child(each(
                    move || fitting.get(),
                    |(user, _): &(String, String)| user.clone(),
                    move |person, _| {
                        let (user, name) = person.get_untracked();
                        let (shown, chosen) = (name.clone(), name.clone());
                        button()
                            .accessibility_label(format!("Nhắc {name}"))
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_2()
                            .active(|s| s.bg(move || theme().muted))
                            .on_press(move || {
                                let written = words::complete(&draft.get_untracked(), &chosen);
                                draft.set(written);
                            })
                            .child(ui::avatar(
                                move || shown.clone(),
                                move || Some(user.clone()).filter(|user| !user.is_empty()),
                            ))
                            .child(text(name).text_size(px(16.0)).text_color(move || theme().foreground))
                    },
                ))
        },
    )
}

/// Emoji, each of which is a message.
pub(super) fn emoji(send: impl Fn(&'static str) + Clone + 'static) -> impl IntoElement {
    let faces = EMOJI.map(|emoji| {
        let send = send.clone();
        button()
            .on_press(move || send(emoji))
            .size(px(56.0))
            .items_center()
            .justify_center()
            .active(|s| s.opacity(0.5))
            .child(text(emoji).text_size(px(36.0)))
    });
    scroll()
        .h(px(230.0))
        .keyboard_taps(KeyboardTaps::Handled)
        .border_t_1()
        .border_color(move || theme().border)
        .child(view().flex_row().flex_wrap().justify_center().py_2().children(faces))
}
