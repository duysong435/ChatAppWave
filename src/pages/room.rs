//! One conversation: its messages and the composer.

mod actions;
pub(super) mod attachment;
mod compose;

use std::{collections::BTreeMap, time::Duration};

use nsh_base::{button, theme};
use nsh_core::{
    element::{ElementRef, NavPage, Position},
    platform::Lifecycle,
    prelude::*,
};

use compose::{Composer, composer};

use crate::{
    call,
    chat::{self, Delivery, Message},
    icons,
    nav::{self, Route},
    people, push, session,
    supabase::db::Kind,
    ui,
};

/// The reactions the server takes.
const REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "😡"];

/// What the cells of a room share with its page.
#[derive(Clone, Copy)]
struct Shared {
    is_group: Memo<bool>,
    error: Signal<Option<&'static str>>,
    /// The message the next one answers.
    reply: Signal<Option<String>>,
    menu: Signal<Option<actions::Menu>>,
    /// The message a search led to, for a moment.
    found: Signal<Option<String>>,
}

pub(crate) fn room(conversation: String) -> NavPage {
    let id: SharedString = conversation.into();
    let draft = signal(String::new());
    let reply = signal(None::<String>);
    let menu = signal(None::<actions::Menu>);
    let found = signal(None::<String>);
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
    // The others are told while the user writes.
    {
        let id = id.clone();
        effect(move || {
            if draft.with(|draft| !draft.trim().is_empty()) {
                chat::write(&id);
            }
        });
    }
    let rows = element_ref();
    follow_jumps(id.clone(), rows, found, error);
    // What the user sends shows, wherever they were reading.
    {
        let id = id.clone();
        let sending = computed(move || chat::sending(&id));
        effect(move || {
            if sending.with(Option::is_some) {
                spawn(async move {
                    timer(Duration::from_millis(50)).await;
                    rows.scroll_to_end(true);
                });
            }
        });
    }
    let peer = {
        let id = id.clone();
        computed(move || chat::conversation(&id).and_then(|c| c.peer_id))
    };
    let seen = computed(move || peer.get().map(|peer| people::last_seen(&peer)).unwrap_or_default());
    let typing = {
        let id = id.clone();
        computed(move || chat::typing(&id))
    };
    // The pinned message shows once it is loaded; one that is gone does not.
    let pinned = {
        let id = id.clone();
        computed(move || chat::conversation(&id).and_then(|c| c.pinned_id))
    };
    {
        let id = id.clone();
        effect(move || {
            if pinned.with(Option::is_some) {
                let id = id.clone();
                spawn(async move {
                    let _ = chat::load_quotes(&id).await;
                });
            }
        });
    }
    let can_write = {
        let id = id.clone();
        computed(move || chat::conversation(&id).is_none_or(|c| c.can_write()))
    };
    // A call going on is joined from its line instead.
    let can_call_group = {
        let id = id.clone();
        computed(move || {
            chat::conversation(&id).is_some_and(|c| c.is_group && c.member_count > 1 && c.can_write())
                && call::ongoing(&id).is_none()
        })
    };
    let shared = Shared { is_group, error, reply, menu, found };
    let details = {
        let id = id.clone();
        move || {
            let (id, call, group_call) = (id.to_string(), id.clone(), id.clone());
            view()
                .flex_row()
                .items_center()
                .child(when(move || peer.get().is_some(), move || {
                    view()
                        .flex_row()
                        .child(call_button(icons::PHONE, "Gọi thoại", call.clone(), false))
                        .child(call_button(icons::VIDEO_CAMERA, "Gọi video", call.clone(), true))
                }))
                .child(when(can_call_group, {
                    let call = group_call.clone();
                    move || {
                        view()
                            .flex_row()
                            .child(call_button(icons::PHONE, "Gọi thoại nhóm", call.clone(), false))
                            .child(call_button(icons::VIDEO_CAMERA, "Gọi video nhóm", call.clone(), true))
                    }
                }))
                .child(ui::icon_button(icons::INFO, "Chi tiết", move || {
                    nav::push(Route::Details(id.clone()));
                }))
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

    let messages = {
        let (count, keys, row) = (id.clone(), id.clone(), id.clone());
        list(move || chat::message_count(&count), move |at| bubble(row.clone(), shared, at))
            .element_ref(&rows)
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
                    move || seen.with(|seen| !seen.is_empty()),
                    move || view().items_center().py_1().child(ui::hint(move || seen.get())),
                ))
                .child(call_bar(id.clone()))
                .child(pinned_bar(id.clone(), pinned))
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
                .child(actions::actions(id.clone(), shared))
                .child(when(
                    move || typing.with(|typing| !typing.is_empty()),
                    move || view().px_4().py_1().child(ui::hint(move || typing.get()).number_of_lines(1)),
                ))
                .child({
                    let id = id.clone();
                    when(move || reply.get().is_some(), move || reply_bar(id.clone(), reply))
                })
                .child({
                    let state = Composer { draft, reply, error, recording: signal(None) };
                    when(can_write, move || composer(id.clone(), state)).otherwise(|| {
                        view()
                            .items_center()
                            .px_4()
                            .pt_3()
                            .pb_safe_area_plus(px(12.0))
                            .border_t_1()
                            .border_color(move || theme().border)
                            .child(ui::hint("Chỉ trưởng nhóm và phó nhóm được nhắn tin."))
                    })
                }),
        )
}

/// On top: the call going on in the group, which a press joins.
fn call_bar(conversation: SharedString) -> impl IntoElement {
    let asked = conversation.clone();
    let ongoing = computed(move || call::ongoing(&asked).map(|call| call.video));
    when(
        move || ongoing.with(Option::is_some),
        move || {
            let conversation = conversation.clone();
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px_4()
                .border_b_1()
                .border_color(move || theme().border)
                .child(ui::icon_hint(
                    move || if ongoing.get() == Some(true) { icons::VIDEO_CAMERA_FILL } else { icons::PHONE_FILL },
                    move || {
                        if ongoing.get() == Some(true) { "Đang có cuộc gọi video nhóm" } else { "Đang có cuộc gọi nhóm" }
                    },
                ))
                .child(ui::text_button("Tham gia", move || {
                    if let Some(with) = untracked(|| chat::conversation(&conversation)) {
                        dismiss_keyboard();
                        call::start_group(&conversation, &with.title, false);
                    }
                }))
        },
    )
}

/// On top: the pinned message, which a press leads to.
fn pinned_bar(conversation: SharedString, pinned: Memo<Option<String>>) -> impl IntoElement {
    let asked = conversation.clone();
    let shown = computed(move || pinned.get().filter(|id| chat::quote(&asked, id).is_some()));
    when(
        move || shown.with(Option::is_some),
        move || {
            let (line, target) = (conversation.clone(), conversation.clone());
            button()
                .px_4()
                .py_2()
                .border_b_1()
                .border_color(move || theme().border)
                .active(|s| s.opacity(0.6))
                .on_press(move || {
                    let Some(id) = shown.get_untracked() else {
                        return;
                    };
                    if let Some(seq) = untracked(|| chat::quote(&target, &id)).and_then(|quote| quote.seq) {
                        chat::show(Some(chat::Jump { conversation: target.to_string(), id, seq }));
                    }
                })
                .child(ui::icon_hint(
                    || icons::PUSH_PIN_FILL,
                    move || quoted(&line, &shown.get().unwrap_or_default()),
                ))
        },
    )
}

fn call_button(
    icon: &'static str,
    label: &'static str,
    conversation: SharedString,
    video: bool,
) -> impl IntoElement {
    ui::icon_button(icon, label, move || {
        if let Some(with) = untracked(|| chat::conversation(&conversation)) {
            dismiss_keyboard();
            if with.is_group {
                call::start_group(&conversation, &with.title, video);
            } else {
                call::start(&conversation, &with.title, with.peer_id, video);
            }
        }
    })
}

/// Shows the messages a search leads to: loads back to them, scrolls there
/// and marks them for a moment.
fn follow_jumps(
    id: SharedString,
    rows: ElementRef,
    found: Signal<Option<String>>,
    error: Signal<Option<&'static str>>,
) {
    let target = signal(None::<chat::Jump>);
    let asked = id.clone();
    effect(move || {
        if let Some(jump) = chat::jump(&asked) {
            target.set(Some(jump));
            chat::show(None);
        }
    });
    effect(move || {
        let Some(jump) = target.get() else {
            return;
        };
        let id = id.clone();
        spawn(async move {
            let loaded = async {
                chat::sync_thread(&id).await?;
                chat::load_back_to(&id, jump.seq).await
            };
            if let Err(problem) = loaded.await {
                error.set(Some(problem.message()));
                return;
            }
            // The list takes up its new rows first.
            timer(Duration::from_millis(100)).await;
            let at = untracked(|| chat::message_ids(&id)).iter().position(|m| *m == jump.id);
            let Some(at) = at.and_then(|at| u32::try_from(at).ok()) else {
                error.set(Some("Không tìm thấy tin nhắn này nữa."));
                return;
            };
            rows.scroll_to_index(at, percentage(0.4), px(0.0), false);
            found.set(Some(jump.id));
            timer(Duration::from_secs(2)).await;
            found.set(None);
        });
    });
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

/// "👍 2  😂": each reaction, with how many gave it if several did.
fn counted(reactions: &BTreeMap<String, String>) -> String {
    let counts = REACTIONS.iter().filter_map(|emoji| {
        match reactions.values().filter(|given| given == emoji).count() {
            0 => None,
            1 => Some((*emoji).to_owned()),
            count => Some(format!("{emoji} {count}")),
        }
    });
    counts.collect::<Vec<_>>().join("  ")
}

/// A recycled cell: everything it shows is bound to the row it is at.
fn bubble(
    conversation: SharedString,
    shared: Shared,
    at: Position,
) -> impl IntoElement {
    let is_group = shared.is_group;
    let (of, read_in) = (conversation.clone(), conversation.clone());
    let (day_in, quote_in) = (conversation.clone(), conversation.clone());
    let message = computed(move || chat::message_at(&of, at.index()));
    let mine = computed(move || message.with(|m| m.as_ref().is_some_and(|m| m.sender_id == session::user_id())));
    let event = computed(move || message.with(|m| m.as_ref().is_some_and(|m| m.is_event)));
    let event_in = conversation.clone();
    let recalled = move || message.with(|m| m.as_ref().is_some_and(|m| m.recalled));
    let file = computed(move || message.with(|m| m.as_ref().and_then(|m| m.attachment.clone())));
    // A file without words is not under an empty line.
    let wordy = move || message.with(|m| m.as_ref().is_none_or(|m| m.recalled || !m.body.is_empty()));
    let read = computed(move || chat::read_by_peer(&read_in, at.index()));
    let sender = computed(move || {
        let other = is_group.get() && !mine.get() && !event.get();
        message.with(|m| m.as_ref().filter(|_| other).map(|m| chat::name_of(&m.sender_id)))
    });
    let day = computed(move || chat::starts_day(&day_in, at.index()));
    let quote = computed(move || {
        let answered = message.with(|m| m.as_ref().filter(|m| !m.recalled).and_then(|m| m.reply_to.clone()));
        answered.map(|id| quoted(&quote_in, &id))
    });
    // A picture alone fills its bubble.
    let framed = move || {
        file.with(|f| f.as_ref().is_some_and(|f| f.kind == Kind::Image)) && !wordy() && quote.with(Option::is_none)
    };
    let reactions = computed(move || {
        message.with(|m| m.as_ref().map(|m| counted(&m.reactions)).unwrap_or_default())
    });
    let found = computed(move || {
        let found = shared.found.get();
        found.is_some() && message.with(|m| m.as_ref().map(|m| &m.id) == found.as_ref())
    });
    let frame = element_ref();
    let failed = move || message.with(|m| m.as_ref().is_some_and(|m| m.delivery == Delivery::Failed));
    view()
        .px_3()
        .py_1()
        .bg(move || if found.get() { theme().accent } else { theme().background })
        .style_with(move |s| match (event.get(), mine.get()) {
            (true, _) => s.items_center(),
            (_, true) => s.items_end(),
            _ => s.items_start(),
        })
        .on_press(move || {
            match message.get_untracked() {
                Some(Message { id, delivery: Delivery::Failed, .. }) => chat::retry(&conversation, &id),
                Some(Message { attachment: Some(file), .. }) => attachment::press(&file, shared.error),
                _ => {}
            }
        })
        .on_long_press(move || {
            if let Some(message) = message.get_untracked().filter(|m| !m.recalled && !m.is_event) {
                spawn(async move {
                    let Some(at) = frame.measure().await else {
                        return;
                    };
                    let bubble = Bounds { origin: at.page, size: at.frame.size };
                    let _ = shared.menu.try_set(Some(actions::Menu { message, bubble }));
                });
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
        .child(when(event, move || {
            let conversation = event_in.clone();
            ui::hint(move || {
                message.with(|m| {
                    m.as_ref()
                        .map(|m| format!("{} {}", chat::who(&conversation, &m.sender_id), m.body))
                        .unwrap_or_default()
                })
            })
            .text_center()
            .px_4()
        }))
        .child(when(move || !event.get(), move || {
            view()
                .element_ref(&frame)
                .max_w(percentage(0.8))
                .px(move || if framed() { px(4.0) } else { px(16.0) })
                .py(move || if framed() { px(4.0) } else { px(8.0) })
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
                .child(attachment::content(file, mine))
                .child(when(wordy, move || {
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
                        })
                }))
        }))
        .child(when(
            move || reactions.with(|reactions| !reactions.is_empty()),
            move || {
                view()
                    .px_2()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().background)
                    .child(ui::hint(move || reactions.get()))
            },
        ))
        .child(
            text(move || {
                message.with(|m| match m {
                    Some(m) if m.is_event => String::new(),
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
