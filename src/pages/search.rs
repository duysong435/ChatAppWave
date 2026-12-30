//! Finding messages, in one conversation or all.

use std::time::Duration;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    chat::{self, Jump, cards::in_line},
    hidden, nav, people, session,
    supabase::db::{self, Hit},
    ui,
};

/// The page that searches one conversation.
pub(crate) fn search(conversation: String) -> NavPage {
    let query = signal(String::new());
    ui::titled_page("Tìm tin nhắn").child(ui::scroll_body(
        view()
            .child(ui::field("Nội dung tin nhắn", query).max_length(100_u32).auto_correct(false))
            .child(messages(query, Some(conversation))),
    ))
}

/// The messages that hold `query`, in one conversation or all.
pub(super) fn messages(query: Signal<String>, conversation: Option<String>) -> impl IntoElement {
    let found = signal(None::<Vec<Hit>>);
    let error = signal(None::<&'static str>);
    let everywhere = conversation.is_none();

    let wanted = computed(move || query.with(|q| q.trim().to_owned()));
    // A rerun cancels the search before it.
    effect(move || {
        let wanted = wanted.get();
        found.set(None);
        error.set(None);
        if wanted.chars().count() < 2 {
            return;
        }
        let conversation = conversation.clone();
        spawn(async move {
            timer(Duration::from_millis(300)).await;
            let result = async {
                db::search_messages(&session::token().await?, &wanted, conversation.as_deref()).await
            }
            .await;
            match result {
                Ok(hits) => found.set(Some(hits)),
                Err(problem) => error.set(Some(problem.message())),
            }
        });
    });

    view()
        .gap_3()
        .child(ui::error_line(error))
        .child(when(
            move || found.with(|f| f.as_ref().is_some_and(Vec::is_empty)),
            || ui::hint("Không tìm thấy tin nhắn nào."),
        ))
        .child(each(
            move || {
                let mut found = found.get().unwrap_or_default();
                // One in the chat itself is behind the PIN already.
                found.retain(|hit| !everywhere || !hidden::has(&hit.conversation_id));
                found
            },
            |hit: &Hit| hit.id.clone(),
            move |hit, _| result(hit.get_untracked(), everywhere),
        ))
}

pub(super) fn result(hit: Hit, everywhere: bool) -> impl IntoElement {
    let nickname = untracked(|| people::nickname(&hit.sender_id));
    let sender = if hit.sender_id == session::user_id() { "Bạn" } else { nickname.as_ref().unwrap_or(&hit.sender_name) };
    let place = everywhere
        .then(|| untracked(|| chat::conversation(&hit.conversation_id)))
        .flatten()
        .filter(|c| c.is_group || hit.sender_id == session::user_id())
        .map(|c| format!("{sender} · {}", c.title));
    let title = place.unwrap_or_else(|| sender.to_owned());
    let when = ui::short_time(&hit.created_at);
    let body = in_line(&hit.body).replace('\n', " ");
    let (name, id) = (nickname.clone().unwrap_or_else(|| hit.sender_name.clone()), hit.sender_id.clone());
    let jump = Jump { conversation: hit.conversation_id, id: hit.id, seq: hit.seq };
    button()
        .flex_row()
        .items_center()
        .gap_3()
        .py_1()
        .active(|s| s.opacity(0.6))
        .on_press(move || {
            dismiss_keyboard();
            chat::show(Some(jump.clone()));
            nav::open_room(&jump.conversation);
        })
        .child(ui::avatar(move || name.clone(), move || Some(id.clone())))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(3.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(title)
                                .flex_1()
                                .number_of_lines(1)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(ui::hint(when)),
                )
                .child(ui::hint(body).number_of_lines(2)),
        )
}
