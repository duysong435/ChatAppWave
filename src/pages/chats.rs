//! The conversations, latest first.

use nsh_base::{button, theme};
use nsh_core::{element::Position, prelude::*};

use crate::{
    chat,
    nav::{self, Route},
    session,
    supabase::db::Conversation,
    ui,
};

pub(crate) fn chats() -> impl IntoElement {
    let error = signal(None::<&'static str>);
    let load = move || {
        error.set(None);
        spawn(async move {
            if let Err(problem) = chat::refresh_conversations().await {
                error.set(Some(problem.message()));
            }
        });
    };
    load();
    list(chat::conversation_count, row)
        .keys(chat::conversation_ids)
        .estimated_item_size(px(74.0))
        .empty(empty(error, load))
        .flex_1()
}

fn empty(error: Signal<Option<&'static str>>, load: impl Fn() + Copy + 'static) -> impl IntoElement {
    view()
        .p_8()
        .gap_2()
        .items_center()
        .child(ui::hint(move || match (chat::loaded(), error.get()) {
            (true, _) => "Chưa có cuộc trò chuyện nào. Vào tab Bạn bè để tìm người quen.",
            (false, Some(problem)) => problem,
            (false, None) => "Đang tải…",
        }))
        .child(when(
            move || !chat::loaded() && error.get().is_some(),
            move || ui::text_button("Thử lại", load),
        ))
}

fn row(at: Position) -> impl IntoElement {
    let conversation = computed(move || chat::conversation_at(at.index()));
    let unread = move || conversation.with(|c| c.as_ref().map_or(0, |c| c.unread));
    let name = move || {
        conversation.with(|c| c.as_ref().map(|c| c.title.clone()).unwrap_or_default())
    };
    let muted = move || conversation.with(|c| c.as_ref().is_some_and(|c| c.muted));
    let typing = computed(move || {
        conversation.with(|c| c.as_ref().map(|c| chat::typing(&c.id)).unwrap_or_default())
    });
    button()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py_3()
        .active(|s| s.bg(move || theme().muted))
        .on_press(move || {
            if let Some(conversation) = conversation.get_untracked() {
                nav::push(Route::Room(conversation.id));
            }
        })
        .child(ui::conversation_avatar(name, conversation))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap_1()
                .child(
                    text(name)
                        .number_of_lines(1)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    ui::hint(move || match typing.get() {
                        typing if !typing.is_empty() => typing,
                        _ => conversation.with(|c| c.as_ref().map(preview).unwrap_or_default()),
                    })
                    .number_of_lines(1),
                ),
        )
        .child(
            view()
                .flex_shrink_0()
                .items_end()
                .gap_1()
                .child(
                    view()
                        .flex_row()
                        .gap_1()
                        .child(when(muted, || ui::hint("🔕")))
                        .child(ui::hint(move || {
                            conversation
                                .with(|c| c.as_ref().map(|c| ui::short_time(&c.last_at)).unwrap_or_default())
                        })),
                )
                .child(when(move || unread() > 0, move || unread_badge(unread, muted))),
        )
}

fn unread_badge(
    unread: impl Fn() -> i64 + 'static,
    muted: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let color = move || if muted() { theme().muted_foreground } else { theme().primary };
    view().px_2().rounded(px(10.0)).bg(color).child(
        text(move || match unread() {
            count @ ..100 => count.to_string(),
            _ => "99+".to_owned(),
        })
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().primary_foreground),
    )
}

/// The last message in one line, with who sent it where that is not clear.
fn preview(conversation: &Conversation) -> String {
    let Some(body) = &conversation.last_body else {
        return "Chưa có tin nhắn".to_owned();
    };
    let body = if conversation.last_deleted { "Tin nhắn đã thu hồi" } else { body };
    let mine = conversation.last_sender_id == Some(session::user_id());
    match &conversation.last_sender_name {
        _ if conversation.last_event && mine => format!("Bạn {body}"),
        Some(name) if conversation.last_event => format!("{name} {body}"),
        _ if mine => format!("Bạn: {body}"),
        Some(name) if conversation.is_group => format!("{name}: {body}"),
        _ => body.to_owned(),
    }
}
