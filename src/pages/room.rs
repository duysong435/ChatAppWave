//! One conversation: its messages and the composer.

use nsh_base::{alert_dialog, theme};
use nsh_core::{
    platform::Lifecycle,
    element::{NavPage, Position},
    prelude::*,
};

use crate::{
    chat::{self, Delivery, Message},
    nav::{self, Route},
    push, session, ui,
};

const MAX_LENGTH: u32 = 4000;

pub(crate) fn room(conversation: String) -> NavPage {
    let id: SharedString = conversation.into();
    let draft = signal(String::new());
    let reply = signal(None::<String>);
    let error = signal(None::<&'static str>);
    let loading = signal(false);
    let loading_older = signal(false);

    let load = {
        let id = id.clone();
        move || {
            if loading.get_untracked() {
                return;
            }
            loading.set(true);
            error.set(None);
            let id = id.clone();
            spawn(async move {
                let result = chat::sync_thread(&id).await;
                loading.set(false);
                error.set(result.err().map(|problem| problem.message()));
            });
        }
    };
    load();

    let title = {
        let id = id.clone();
        move || chat::conversation(&id).map(|c| c.title).unwrap_or_default()
    };
    let is_group = {
        let id = id.clone();
        computed(move || chat::conversation(&id).is_some_and(|c| c.is_group))
    };
    // Names for the bubbles, once it is known to be a group.
    {
        let id = id.clone();
        effect(move || {
            if is_group.get() {
                let id = id.clone();
                spawn(async move {
                    let _ = chat::refresh_members(&id).await;
                });
            }
        });
    }
    // Read is what shows while the app is in use, not what arrives in the
    // background.
    {
        let (newest, unread) = (id.clone(), id.clone());
        let newest = computed(move || chat::newest(&newest));
        let unread = computed(move || chat::conversation(&unread).is_some_and(|c| c.unread > 0));
        let id = id.clone();
        effect(move || {
            if let (Lifecycle::Active, true, Some(seq)) = (lifecycle(), unread.get(), newest.get()) {
                let id = id.clone();
                spawn(async move {
                    let _ = chat::mark_read(&id, seq).await;
                });
            }
        });
    }
    // Seen here, so not needed in the system's notifications.
    {
        let id = id.clone();
        effect(move || {
            if lifecycle() == Lifecycle::Active {
                push::dismiss(&id);
            }
        });
    }
    let details = {
        let id = id.clone();
        move || {
            let id = id.to_string();
            ui::text_button("Chi tiết", move || nav::push(Route::Details(id.clone())))
        }
    };

    let load_older = {
        let id = id.clone();
        move || {
            if loading_older.get_untracked() {
                return;
            }
            loading_older.set(true);
            let id = id.clone();
            spawn(async move {
                if let Err(problem) = chat::load_older(&id).await {
                    log::warn!("older messages: {problem:?}");
                }
                loading_older.set(false);
            });
        }
    };

    let submit = {
        let id = id.clone();
        move || {
            chat::send(&id, &draft.get_untracked(), reply.get_untracked());
            draft.set(String::new());
            reply.set(None);
        }
    };

    let messages = {
        let (count, keys, row) = (id.clone(), id.clone(), id.clone());
        list(move || chat::message_count(&count), move |at| bubble(row.clone(), is_group, error, reply, at))
            .keys(move || chat::message_ids(&keys))
            .alignment(ListAlignment::Bottom)
            .estimated_item_size(px(56.0))
            .on_load_more_at_start(load_older)
            // A tap reaches a failed message while the keyboard shows.
            .keyboard_taps(KeyboardTaps::Handled)
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .flex_1()
    };
    let is_empty = {
        let id = id.clone();
        move || chat::message_count(&id) == 0
    };

    ui::page()
        .title(title.clone())
        .header(ui::header(title, true).child(details()))
        .header_right(details())
        .child(
            view()
                .flex_1()
                .bg(move || theme().background)
                .pb_keyboard()
                .child(when(
                    move || !chat::online(),
                    || view().items_center().py_1().bg(move || theme().muted).child(ui::hint("Đang kết nối…")),
                ))
                .child(when(
                    move || error.get().is_some(),
                    move || {
                        view()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .child(ui::error_line(error))
                            .child(ui::text_button("Thử lại", load.clone()))
                    },
                ))
                .child(when(
                    move || is_empty() && error.get().is_none(),
                    move || {
                        view().items_center().p_6().child(ui::hint(move || {
                            if loading.get() { "Đang tải…" } else { "Hãy gửi lời chào đầu tiên." }
                        }))
                    },
                ))
                .child(messages)
                .child(when(
                    move || reply.get().is_some(),
                    move || reply_bar(id.clone(), reply),
                ))
                .child(composer(draft, submit)),
        )
}

/// Over the composer: what the next message answers.
fn reply_bar(conversation: SharedString, reply: Signal<Option<String>>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .pt_2()
        .border_t_1()
        .border_color(move || theme().border)
        .child(
            ui::hint(move || {
                format!("Trả lời {}", quoted(&conversation, &reply.get().unwrap_or_default()))
            })
            .number_of_lines(1)
            .flex_1(),
        )
        .child(ui::text_button("Bỏ", move || reply.set(None)))
}

/// An answered message in one line.
fn quoted(conversation: &str, id: &str) -> String {
    match chat::quote(conversation, id) {
        Some(quote) => {
            let body = if quote.recalled { "Tin nhắn đã thu hồi" } else { &quote.body };
            format!("{}: {body}", chat::who(conversation, &quote.sender_id)).replace('\n', " ")
        }
        None => "Tin nhắn không còn hiển thị".to_owned(),
    }
}

/// What can be done with a message, on a long press.
async fn actions(
    conversation: SharedString,
    message: Message,
    mine: bool,
    error: Signal<Option<&'static str>>,
    reply: Signal<Option<String>>,
) {
    let stored = message.seq.is_some();
    let mut menu = alert_dialog().title("Tin nhắn").action_sheet();
    if stored {
        menu = menu.action("reply", "Trả lời");
    }
    menu = menu.action("copy", "Sao chép");
    if message.delivery == Delivery::Failed {
        menu = menu.action("retry", "Gửi lại");
    }
    menu = match (stored, mine) {
        (true, true) => menu.destructive("recall", "Thu hồi"),
        (true, false) => menu,
        (false, _) => menu.destructive("discard", "Xóa tin chưa gửi"),
    };
    let Ok(answer) = menu.cancel("cancel", "Hủy").show().await else {
        return;
    };
    match answer.action.as_deref() {
        Some("reply") => {
            let _ = reply.try_set(Some(message.id));
        }
        Some("copy") => drop(set_clipboard_text(message.body.to_string())),
        Some("retry") => chat::retry(&conversation, &message.id),
        Some("discard") => chat::discard(&conversation, &message.id),
        Some("recall") => {
            if ui::confirm("Thu hồi tin nhắn này với mọi người?", "Thu hồi").await
                && let Err(problem) = chat::recall(&conversation, &message.id).await
            {
                let _ = error.try_set(Some(problem.message()));
            }
        }
        _ => {}
    }
}

fn composer(draft: Signal<String>, submit: impl Fn() + 'static) -> impl IntoElement {
    view()
        .flex_row()
        .items_end()
        .gap_2()
        .px_3()
        .pt_2()
        .pb_safe_area_plus(px(8.0))
        .border_t_1()
        .border_color(move || theme().border)
        .child(
            ui::field("Nhắn tin", draft)
                .multiline(true)
                .max_length(MAX_LENGTH)
                .max_h(px(132.0))
                .flex_1(),
        )
        .child(ui::primary_button(
            "Gửi",
            move || draft.with(|draft| !draft.trim().is_empty()),
            submit,
        ))
}

/// A recycled cell: everything it shows is bound to the row it is at.
fn bubble(
    conversation: SharedString,
    is_group: Memo<bool>,
    error: Signal<Option<&'static str>>,
    reply: Signal<Option<String>>,
    at: Position,
) -> impl IntoElement {
    let (of, read_in, menu_in) = (conversation.clone(), conversation.clone(), conversation.clone());
    let (day_in, quote_in) = (conversation.clone(), conversation.clone());
    let message = computed(move || chat::message_at(&of, at.index()));
    let mine = computed(move || message.with(|m| m.as_ref().is_some_and(|m| m.sender_id == session::user_id())));
    let recalled = move || message.with(|m| m.as_ref().is_some_and(|m| m.recalled));
    let read = computed(move || chat::read_by_peer(&read_in, at.index()));
    let sender = computed(move || {
        let other = is_group.get() && !mine.get();
        message.with(|m| m.as_ref().filter(|_| other).map(|m| chat::name_of(&m.sender_id)))
    });
    let day = computed(move || chat::starts_day(&day_in, at.index()));
    let quote = computed(move || {
        let answered = message.with(|m| m.as_ref().filter(|m| !m.recalled).and_then(|m| m.reply_to.clone()));
        answered.map(|id| quoted(&quote_in, &id))
    });
    let failed = move || message.with(|m| m.as_ref().is_some_and(|m| m.delivery == Delivery::Failed));
    view()
        .px_3()
        .py_1()
        .style_with(move |s| if mine.get() { s.items_end() } else { s.items_start() })
        .on_press(move || {
            if let Some(Message { id, delivery: Delivery::Failed, .. }) = message.get_untracked() {
                chat::retry(&conversation, &id);
            }
        })
        .on_long_press(move || {
            if let Some(message) = message.get_untracked().filter(|m| !m.recalled) {
                spawn(actions(menu_in.clone(), message, mine.get_untracked(), error, reply));
            }
        })
        .child(when(
            move || day.with(Option::is_some),
            move || {
                view()
                    .w_full()
                    .items_center()
                    .py_2()
                    .child(ui::hint(move || day.get().unwrap_or_default()))
            },
        ))
        .child(when(
            move || sender.with(|name| name.as_ref().is_some_and(|name| !name.is_empty())),
            move || ui::hint(move || sender.get().unwrap_or_default()).px_2(),
        ))
        .child(
            view()
                .max_w(percentage(0.8))
                .px_4()
                .py_2()
                .rounded(px(18.0))
                .bg(move || if mine.get() && !recalled() { theme().primary } else { theme().muted })
                .child(when(
                    move || quote.with(Option::is_some),
                    move || {
                        text(move || quote.get().unwrap_or_default())
                            .text_sm()
                            .number_of_lines(2)
                            .opacity(0.75)
                            .pb_1()
                            .text_color(move || {
                                if mine.get() { theme().primary_foreground } else { theme().foreground }
                            })
                    },
                ))
                .child(
                    text(move || {
                        if recalled() {
                            return "Tin nhắn đã thu hồi".into();
                        }
                        message.with(|m| m.as_ref().map(|m| m.body.clone()).unwrap_or_default())
                    })
                        .text_size(px(16.0))
                        .text_color(move || {
                            if recalled() {
                                theme().muted_foreground
                            } else if mine.get() {
                                theme().primary_foreground
                            } else {
                                theme().foreground
                            }
                        }),
                ),
        )
        .child(
            text(move || {
                message.with(|m| match m {
                    Some(m) => match m.delivery {
                        Delivery::Sending => "Đang gửi…".to_owned(),
                        Delivery::Waiting => "Chờ kết nối, sẽ tự gửi lại.".to_owned(),
                        Delivery::Failed => "Chưa gửi được. Chạm để gửi lại.".to_owned(),
                        Delivery::Sent if read.get() => format!("{} · Đã xem", ui::hour(&m.created_at)),
                        Delivery::Sent => ui::hour(&m.created_at),
                    },
                    None => String::new(),
                })
            })
            .text_xs()
            .px_2()
            .text_color(move || if failed() { theme().destructive } else { theme().muted_foreground }),
        )
}
