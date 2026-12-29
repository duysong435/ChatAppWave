//! The conversations, latest first, and a field that searches them.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::search;
use crate::{
    chat, icons,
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
    let query = signal(String::new());
    let searching = computed(move || query.with(|query| !query.trim().is_empty()));
    view()
        .flex_1()
        .child(view().px_4().pt_2().pb_2().child(ui::search_field("Tìm kiếm", query)))
        // Kept while results show, so the list stays where it was.
        .child(
            list(chat::conversation_count, |at| row(computed(move || chat::conversation_at(at.index()))))
                .keys(chat::conversation_ids)
                .estimated_item_size(px(74.0))
                .empty(empty(error, load))
                .flex_1()
                .style_when(move || searching.get(), |s| s.hidden()),
        )
        .child(when(searching, move || results(query)))
}

/// The conversations whose name holds `query`, then the messages that do.
fn results(query: Signal<String>) -> impl IntoElement {
    // Android's back button ends the search first.
    on_back_press(move || {
        let here = untracked(nav::routes).is_empty();
        if here {
            dismiss_keyboard();
            query.set(String::new());
        }
        here
    });
    let named = computed(move || {
        let wanted = query.with(|query| plain(query.trim()));
        (0..chat::conversation_count())
            .filter_map(chat::conversation_at)
            .filter(|conversation| plain(&conversation.title).contains(&wanted))
            .map(|conversation| conversation.id)
            .collect::<Vec<_>>()
    });
    ui::tab_body(
        view()
            .child(when(
                move || named.with(|named| !named.is_empty()),
                move || {
                    view().child(ui::section("Cuộc trò chuyện")).child(
                        // The rows have the margins of the page themselves.
                        view().mx(px(-16.0)).child(each(
                            move || named.get(),
                            String::clone,
                            |id: ReadSignal<String>, _| row(computed(move || chat::conversation(&id.get()))),
                        )),
                    )
                },
            ))
            .child(when(
                move || query.with(|query| query.trim().chars().count() > 1),
                || ui::section("Tin nhắn"),
            ))
            .child(search::messages(query, None)),
    )
}

/// In small letters and without marks, so that "da nang" finds "Đà Nẵng".
fn plain(text: &str) -> String {
    const LETTERS: [(char, &str); 7] = [
        ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
        ('d', "đ"),
        ('e', "èéẻẽẹêềếểễệ"),
        ('i', "ìíỉĩị"),
        ('o', "òóỏõọôồốổỗộơờớởỡợ"),
        ('u', "ùúủũụưừứửữự"),
        ('y', "ỳýỷỹỵ"),
    ];
    text.to_lowercase()
        .chars()
        // Marks that some keyboards write apart from their letter.
        .filter(|letter| !('\u{300}'..='\u{36f}').contains(letter))
        .map(|letter| {
            LETTERS.iter().find(|(_, marked)| marked.contains(letter)).map_or(letter, |(plain, _)| *plain)
        })
        .collect()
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

fn row(conversation: Memo<Option<Conversation>>) -> impl IntoElement {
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
                dismiss_keyboard();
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
                        .items_center()
                        .child(when(muted, || {
                            view().label("Đã tắt thông báo").child(
                                ui::icon(icons::BELL_SLASH, 15.0).text_color(move || theme().muted_foreground),
                            )
                        }))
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

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn names_are_found_without_marks() {
        assert_eq!(plain("Đà NẴNG Ưu Ỹ"), "da nang uu y");
        assert_eq!(plain("e\u{302}\u{301}m"), "em");
    }
}
