//! Messages from people who are not friends: their own page, the way to it from
//! the chats, what stands in place of the composer, and what the user allows.

use nsh_base::alert_dialog;
use nsh_core::{element::NavPage, prelude::*};

use super::chats::row;
use crate::{
    chat, icons,
    nav::{self, Route},
    people::{self, Change},
    report, session,
    supabase::{
        ApiError,
        db::{Conversation, Relation},
        strangers::{self, Allowed, Request},
    },
    ui,
};

/// The chats that strangers began and the user has not answered, but for those
/// of blocked people (tracked where it is read).
fn waiting() -> Vec<Conversation> {
    let blocked = |of: &Conversation| {
        of.peer_id.as_ref().is_some_and(|peer| people::relation(peer) == Some(Relation::Blocked))
    };
    (0..chat::conversation_count())
        .filter_map(chat::conversation_at)
        .filter(|of| of.request == Some(Request::Received) && !blocked(of))
        .collect()
}

/// Over the chats, while a stranger waits: the way to their messages.
pub(super) fn entry(shown: impl Fn() -> bool + 'static) -> impl IntoElement {
    let waiting = computed(|| {
        let waiting = waiting();
        (waiting.len(), waiting.iter().map(|of| of.unread).sum::<i64>())
    });
    when(
        move || waiting.get().0 > 0 && shown(),
        move || {
            view().px_3().pt_1().pb_1().child(ui::card().child(ui::setting(
                icons::CHAT_CIRCLE_DOTS_FILL,
                ui::tile::TEAL,
                tr!("Tin nhắn từ người lạ"),
                move || match waiting.get() {
                    (people, 0) => tr!("{people} người chưa kết bạn", people),
                    (people, unread) => tr!("{people} người chưa kết bạn · {unread} tin chưa đọc", people, unread),
                },
                || nav::push(Route::Strangers),
            )))
        },
    )
}

pub(crate) fn strangers() -> NavPage {
    let error = signal(None::<&'static str>);
    let ids = computed(|| waiting().into_iter().map(|of| of.id).collect::<Vec<_>>());
    ui::titled_page(tr!("Tin nhắn từ người lạ")).child(ui::scroll_body(
        view()
            .child(ui::hint(
                tr!("Người chưa kết bạn nhắn cho bạn thì tin nằm ở đây, không có thông báo. Họ không biết bạn đã xem cho tới khi bạn chấp nhận hoặc trả lời."),
            ))
            .child(ui::error_line(error))
            .child(when(move || ids.with(Vec::is_empty), || ui::hint(tr!("Không có tin nhắn nào đang chờ."))))
            // The rows have the margins of the page themselves.
            .child(view().mx(px(-16.0)).child(each(
                move || ids.get(),
                String::clone,
                move |id: ReadSignal<String>, at| {
                    let ends = move || (at.get() == 0, at.get() + 1 == ids.with(Vec::len));
                    row(computed(move || chat::conversation(&id.get())), ends, error)
                },
            )))
            .child(ui::text_button(tr!("Chọn ai được nhắn tin, gọi cho bạn"), || nav::push(Route::Blocked))),
    ))
}

async fn accept(conversation: &str) -> Result<(), ApiError> {
    strangers::accept(&session::token().await?, conversation).await?;
    chat::refresh_conversations().await
}

/// Asks first; the chat closes when it is done.
async fn block(of: &Conversation) -> Result<(), ApiError> {
    let Some(peer) = &of.peer_id else {
        return Ok(());
    };
    if ui::confirm(tr!("Chặn người này? Hai bạn sẽ không nhắn tin được."), tr!("Chặn")).await {
        people::change(peer, Change::Block).await?;
        nav::close(&Route::Room(of.id.clone()));
    }
    Ok(())
}

/// What can be done with a stranger's chat, after a long press in the list.
pub(super) async fn answer(of: Conversation) -> Result<(), ApiError> {
    let sheet = alert_dialog()
        .title(of.title.clone())
        .action_sheet()
        .action("accept", tr!("Chấp nhận"))
        .action("report", tr!("Báo cáo"))
        .destructive("block", tr!("Chặn"))
        .cancel("cancel", tr!("Hủy"));
    match sheet.show().await.ok().and_then(|answer| answer.action).as_deref() {
        Some("accept") => accept(&of.id).await,
        Some("report") => match &of.peer_id {
            Some(peer) => report::ask(peer, None).await,
            None => Ok(()),
        },
        Some("block") => block(&of).await,
        _ => Ok(()),
    }
}

/// In place of the composer, until the user accepts.
pub(super) fn answer_bar(conversation: SharedString) -> View {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let (asked, accepted, blocked) = (conversation.clone(), conversation.clone(), conversation);
    let name = move || chat::conversation(&asked).map(|of| of.title).unwrap_or_default();
    view()
        .gap_2()
        .child(
            ui::hint(move || tr!("{0} chưa kết bạn với bạn. Chấp nhận để trả lời.", name())).text_center(),
        )
        .child(ui::error_line(error))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap_2()
                .child(ui::pill_button(tr!("Chặn"), false, move || {
                    if let Some(of) = untracked(|| chat::conversation(&blocked)) {
                        ui::attempt(busy, error, async move { block(&of).await });
                    }
                }))
                .child(ui::pill_button(tr!("Chấp nhận"), true, move || {
                    let conversation = accepted.clone();
                    ui::attempt(busy, error, async move { accept(&conversation).await });
                })),
        )
}

/// What strangers may do, on the page of the user's privacy.
pub(super) fn switches() -> impl IntoElement {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    // `None` until known: a switch would claim something.
    let now = signal(None::<Allowed>);
    ui::attempt(busy, error, async move {
        let _ = now.try_set(Some(strangers::allowed(&session::token().await?).await?));
        Ok(())
    });
    let allow = move |change: fn(&mut Allowed, bool), on: bool| {
        let Some(mut next) = now.get_untracked() else {
            return;
        };
        change(&mut next, on);
        ui::attempt(busy, error, async move {
            strangers::allow(&session::token().await?, next).await?;
            let _ = now.try_set(Some(next));
            Ok(())
        });
    };
    view().gap_3().child(ui::error_line(error)).child(when(
        move || now.get().is_some(),
        move || {
            ui::card()
                .px_4()
                .pt_1()
                .pb_4()
                .child(ui::switch_row(
                    tr!("Người lạ nhắn tin cho bạn"),
                    move || now.get().is_some_and(|now| now.messages),
                    move |on| allow(|allowed, on| allowed.messages = on, on),
                ))
                .child(ui::switch_row(
                    tr!("Người lạ gọi cho bạn"),
                    move || now.get().is_some_and(|now| now.calls),
                    move |on| allow(|allowed, on| allowed.calls = on, on),
                ))
                .child(ui::hint(
                    tr!("Người lạ là người chưa kết bạn. Tin của họ nằm ở mục riêng, không có thông báo. Ai bạn đã trả lời hoặc chấp nhận thì vẫn nhắn và gọi được; muốn dừng thì chặn."),
                ))
        },
    ))
}
