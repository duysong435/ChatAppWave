//! One conversation: its messages and the composer.

mod actions;
pub(super) mod attachment;
mod compose;
mod packs;
mod panel;
mod picking;
mod poll;
mod round;
mod tray;
pub(super) mod words;

use std::{cmp::Reverse, collections::{BTreeMap, BTreeSet}, time::Duration};

use nsh_base::{button, theme};
use nsh_core::{
    element::{ElementRef, NavPage, Position},
    platform::Lifecycle,
    prelude::*,
};

pub(super) use panel::EMOJI;

use compose::{Composer, Editing, composer, stop_editing};
use tray::Tray;

use super::{clear, strangers};
use crate::{
    call,
    chat::{self, Album, Delivery, Message},
    chat_head, icons, labels,
    language,
    look::Look,
    nav::{self, Origin, Route},
    people::{self, Change},
    push, secret, session, stars,
    supabase::{
        db::{Kind, Relation},
        strangers::Request,
    },
    ui,
    wallpaper,
};

/// The reactions the server takes.
/// How far a message is dragged to be answered.
const ANSWER: f32 = 56.0;
pub(in crate::pages) const REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "😡"];

/// What the cells of a room share with its page.
#[derive(Clone, Copy)]
struct Shared {
    look: Memo<Look>,
    /// Whether something other than a plain color is behind the messages.
    papered: Memo<bool>,
    is_group: Memo<bool>,
    is_secret: Memo<bool>,
    error: Signal<Option<&'static str>>,
    /// The message the next one answers.
    reply: Signal<Option<String>>,
    draft: Signal<String>,
    /// The message being changed.
    editing: Signal<Option<Editing>>,
    /// What was done, for a moment.
    notice: Signal<Option<&'static str>>,
    menu: Signal<Option<actions::Menu>>,
    /// The message a search led to, for a moment.
    found: Signal<Option<String>>,
    /// The messages being chosen.
    picked: Signal<picking::Picked>,
}

pub(crate) fn room(conversation: String) -> NavPage {
    // Calls are the app's, which a bubble leads to instead.
    let floats = chat_head::here();
    // What a bubble is about has no page before it.
    let is_first = chat_head::of().as_ref() == Some(&conversation);
    let id: SharedString = conversation.into();
    let draft = signal(untracked(|| chat::draft(&id)));
    let editing = signal(None::<Editing>);
    let notice = signal(None::<&'static str>);
    let reply = signal(None::<String>);
    let menu = signal(None::<actions::Menu>);
    let found = signal(None::<String>);
    let picked = signal(None::<BTreeSet<String>>);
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
    {
        let id = id.clone();
        spawn(async move {
            if let Err(problem) = chat::refresh_scheduled(&id).await {
                log::warn!("the messages to be sent later are not known: {problem:?}");
            }
        });
    }

    let title = {
        let id = id.clone();
        move || chat::conversation(&id).map(|c| c.title).unwrap_or_default()
    };
    let is_group = {
        let id = id.clone();
        computed(move || chat::conversation(&id).is_some_and(|c| c.is_group))
    };
    let is_saved = {
        let id = id.clone();
        computed(move || chat::conversation(&id).is_some_and(|c| c.is_saved))
    };
    let is_secret = {
        let id = id.clone();
        computed(move || secret::is(&id))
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
        let unread = computed(move || {
            labels::unread(&unread) || chat::conversation(&unread).is_some_and(|c| c.unread > 0)
        });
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
    // What the user writes is kept, and the others are told that they do. A
    // message being changed is neither.
    {
        let id = id.clone();
        effect(move || {
            let text = draft.get();
            if editing.get_untracked().is_some() {
                return;
            }
            if !text.trim().is_empty() && text != untracked(|| chat::draft(&id)) {
                chat::write(&id);
            }
            chat::keep_draft(&id, &text);
        });
    }
    // Another page may have used it: a message for later.
    {
        let kept = {
            let id = id.clone();
            computed(move || chat::draft(&id).is_empty())
        };
        effect(move || {
            if kept.get() && editing.get_untracked().is_none() && !draft.get_untracked().trim().is_empty() {
                draft.set(String::new());
            }
        });
    }
    effect(move || {
        if notice.get().is_some() {
            spawn(async move {
                timer(Duration::from_secs(2)).await;
                notice.set(None);
            });
        }
    });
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
                    let _ = chat::load_pins(&id).await;
                });
            }
        });
    }
    let can_write = {
        let id = id.clone();
        computed(move || chat::conversation(&id).is_none_or(|c| c.can_write()))
    };
    let blocked = computed(move || {
        peer.with(|peer| peer.as_ref().is_some_and(|peer| people::relation(peer) == Some(Relation::Blocked)))
    });
    let shut = {
        let id = id.clone();
        computed(move || secret::is(&id) && !secret::opens(&id))
    };
    let was_cleared = {
        let id = id.clone();
        computed(move || chat::conversation(&id).is_some_and(|c| c.cleared_seq > 0))
    };
    let request = {
        let id = id.clone();
        computed(move || chat::conversation(&id).and_then(|c| c.request))
    };
    // A call going on is joined from its line instead.
    let can_call_group = {
        let id = id.clone();
        computed(move || {
            !floats
                && chat::conversation(&id).is_some_and(|c| c.is_group && c.member_count > 1 && c.can_write())
                && call::ongoing(&id).is_none()
        })
    };
    let look = {
        let id = id.clone();
        computed(move || chat::look(&id))
    };
    let paper = {
        let id = id.clone();
        computed(move || wallpaper::of(&id))
    };
    let papered = computed(move || paper.with(|paper| !paper.is_plain()));
    let tray = Tray::new();
    let (tray_in, round_in) = (id.clone(), id.clone());
    let state = Composer { look, draft, reply, error, editing, is_group, is_saved, is_secret, recording: signal(None), rounding: signal(false), tray };
    let shared = Shared { look, papered, is_group, is_secret, error, reply, draft, editing, notice, menu, found, picked };
    // Who it is with, and what they do now; a press tells more.
    let status = {
        let id = id.clone();
        computed(move || {
            let typing = typing.get();
            if !typing.is_empty() {
                return (typing, true);
            }
            let seen = seen.get();
            if !seen.is_empty() {
                let here = peer.with(|peer| peer.as_ref().is_some_and(|peer| people::is_online(peer)));
                return (seen, here);
            }
            if !chat::online() {
                return (tr!("Đang kết nối…").to_owned(), false);
            }
            let members = chat::conversation(&id).filter(|c| c.is_group).map(|c| c.member_count);
            (members.map(|count| tr!("{count} thành viên", count)).unwrap_or_default(), false)
        })
    };
    let heading = {
        let (id, title) = (id.clone(), title.clone());
        move || heading(id.clone(), title.clone(), status, look)
    };
    let details = {
        let id = id.clone();
        move || {
            let (id, call, group_call) = (id.to_string(), id.clone(), id.clone());
            view()
                .flex_row()
                .items_center()
                .child(floats.then(|| {
                    let id = id.clone();
                    ui::icon_button(icons::ARROW_SQUARE_OUT, tr!("Mở trong Wave"), move || {
                        dismiss_keyboard();
                        chat_head::open_app(&id);
                    })
                }))
                .child(when(move || !floats && peer.get().is_some() && !blocked.get() && !is_secret.get(), move || {
                    view()
                        .flex_row()
                        .gap_1()
                        .child(call_button(icons::PHONE, tr!("Gọi thoại"), look, call.clone(), false))
                        .child(call_button(icons::VIDEO_CAMERA, tr!("Gọi video"), look, call.clone(), true))
                }))
                .child(when(can_call_group, {
                    let call = group_call.clone();
                    move || {
                        view()
                            .flex_row()
                            .gap_1()
                            .child(call_button(icons::PHONE, tr!("Gọi thoại nhóm"), look, call.clone(), false))
                            .child(call_button(icons::VIDEO_CAMERA, tr!("Gọi video nhóm"), look, call.clone(), true))
                    }
                }))
                .child(ui::icon_button(icons::INFO, tr!("Chi tiết"), move || {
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
        .header_style_with(move |s| {
            s.bg(look.get().page()).text_color(theme().foreground).tint_color(look.get().strong())
        })
        .title(title)
        .header(ui::header_of(heading(), !is_first).bg(move || look.get().page()).child(details()))
        .header_title(heading())
        .header_right(details())
        .child(
            view()
                .flex_1()
                .bg(move || look.get().page())
                .pb_keyboard()
                .child(wallpaper::backdrop(paper, look, 1.0))
                .child(call_bar(id.clone()))
                .child(pinned_bar(id.clone()))
                .child(requests_bar(id.clone()))
                .child(clear::bar(id.clone()))
                .child(new_key_bar(id.clone()))
                .child(when(move || request.get() == Some(Request::Sent), || {
                    strip(view()).px_4().py(px(12.0)).child(ui::hint(
                        tr!("Hai bạn chưa kết bạn. Người này chỉ thấy tin của bạn trong mục Tin nhắn từ người lạ, cho tới khi họ trả lời."),
                    ))
                }))
                .child(when(
                    move || error.get().is_some(),
                    move || {
                        strip(view())
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .pl_4()
                            .pr_2()
                            .py(px(4.0))
                            // A long one takes a second line.
                            .child(view().flex_shrink(1.0).child(ui::error_line(error)))
                            .child(view().flex_shrink_0().child(ui::text_button(tr!("Thử lại"), load.clone())))
                    },
                ))
                .child(when(
                    move || is_empty() && error.get().is_none(),
                    move || {
                        view().items_center().p_6().child(note(move || {
                            match (loading.get(), is_saved.get()) {
                                (true, _) => tr!("Đang tải…"),
                                _ if was_cleared.get() => tr!("Không còn tin nhắn nào ở đây."),
                                (_, true) => tr!("Ghi chú, ảnh và file ở đây chỉ mình bạn thấy."),
                                _ if is_secret.get() => tr!("Tin ở đây được mã hóa. Chỉ hai bạn đọc được, máy chủ cũng không."),
                                _ => tr!("Hãy gửi lời chào đầu tiên 👋"),
                            }
                            .into()
                        }))
                    },
                ))
                .child(messages)
                .child(actions::actions(id.clone(), shared))
                .child(when(
                    move || notice.get().is_some(),
                    move || view().items_center().py_1().child(note(move || notice.get().unwrap_or_default().into())),
                ))
                .child(when(
                    move || editing.with(Option::is_some),
                    move || {
                        composer_bar(
                            ui::hint(tr!("Đang sửa tin nhắn")),
                            look,
                            move || stop_editing(draft, editing),
                        )
                    },
                ))
                .child(later_bar(id.clone(), is_saved))
                .child({
                    let id = id.clone();
                    when(move || reply.get().is_some(), move || reply_bar(id.clone(), reply, look))
                })
                .child({
                    let (asked, of) = (id.clone(), id.clone());
                    let writes = move || can_write.get() && !blocked.get() && !shut.get();
                    // Whatever takes the place of the message field closes it.
                    effect(move || {
                        let elsewhere = !writes()
                            || picked.with(Option::is_some)
                            || editing.with(Option::is_some)
                            || state.recording.with(Option::is_some);
                        if elsewhere && tray.open.get() {
                            tray.open.set(false);
                        }
                    });
                    let below = when(writes, move || composer(id.clone(), state)).otherwise(move || {
                        let asked = asked.clone();
                        view().pb_safe_area_plus(px(12.0)).child(
                            strip(view()).items_center().px_4().py(px(14.0)).child(dynamic(move || {
                                if blocked.get() {
                                    return blocked_bar(peer).into_element();
                                }
                                if shut.get() {
                                    return super::secret::shut_bar().into_element();
                                }
                                match request.get() {
                                    Some(Request::Received) => strangers::answer_bar(asked.clone()).into_element(),
                                    Some(_) => ui::hint(tr!("Người này không nhận tin nhắn từ người lạ. Kết bạn để nhắn tiếp."))
                                        .text_center()
                                        .into_element(),
                                    None => ui::hint(tr!("Chỉ trưởng nhóm và phó nhóm được nhắn tin.")).into_element(),
                                }
                            })),
                        )
                    });
                    // Hidden, not gone: what was being written stays.
                    view()
                        .child(view().style_when(move || picked.with(Option::is_some), |s| s.hidden()).child(below))
                        .child(when(move || picked.with(Option::is_some), move || picking::bar(of.clone(), shared)))
                })
                .child(when(move || tray.open.get(), move || tray::tray(tray_in.clone(), state)))
                .child(when(move || state.rounding.get(), move || round::recorder(round_in.clone(), state))),
        )
}

/// Whether there is a composer to write a reply in (tracked).
pub(super) fn can_write(conversation: &str) -> bool {
    chat::conversation(conversation).is_none_or(|c| {
        c.can_write()
            && c.peer_id.as_deref().and_then(people::relation) != Some(Relation::Blocked)
            && (!secret::is(conversation) || secret::opens(conversation))
    })
}

/// Over the messages: the other one of a secret chat has another key than before.
fn new_key_bar(conversation: SharedString) -> impl IntoElement {
    let asked = conversation.clone();
    when(
        move || secret::has_new_key(&asked),
        move || {
            let conversation = conversation.clone();
            strip(button())
                .px_4()
                .py(px(12.0))
                .active(|s| s.opacity(0.6))
                .on_press(move || nav::push(Route::SafetyCode(conversation.to_string())))
                .child(ui::icon_hint(|| icons::SHIELD_CHECK_FILL, || tr!("Khóa của người này đã đổi. Chạm để so mã an toàn.").to_owned()))
        },
    )
}

/// In place of the composer, while the user blocks who the chat is with.
fn blocked_bar(peer: Memo<Option<String>>) -> View {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    view()
        .items_center()
        .gap_2()
        .child(ui::hint(tr!("Bạn đã chặn người này. Hai bạn không nhắn tin hay gọi cho nhau được.")).text_center())
        .child(ui::error_line(error))
        .child(ui::pill_button(tr!("Bỏ chặn"), true, move || {
            if let Some(peer) = peer.get_untracked() {
                ui::attempt(busy, error, async move { people::change(&peer, Change::Unblock).await });
            }
        }))
}

/// A line over or under the messages, as a card on whatever is behind them.
pub(super) fn strip<E: Styled>(line: E) -> E {
    line.mx_3().mt_2().rounded(px(20.0)).overflow_hidden().bg(move || theme().card)
}

/// On top: who the conversation is with, and what they do now.
fn heading(
    conversation: SharedString,
    title: impl Fn() -> String + Clone + 'static,
    status: Memo<(String, bool)>,
    look: Memo<Look>,
) -> impl IntoElement {
    let (asked, opened, sealed) = (conversation.clone(), conversation.clone(), conversation);
    let of = computed(move || chat::conversation(&asked));
    let picture = computed(move || {
        of.with(|of| {
            let of = of.as_ref()?;
            match &of.peer_id {
                Some(peer) => people::picture(peer),
                None => of.avatar_path.clone(),
            }
        })
    });
    let saved = move || of.with(|of| of.as_ref().is_some_and(|of| of.is_saved));
    let group = move || of.with(|of| of.as_ref().is_some_and(|of| of.is_group));
    let (face, name) = (title.clone(), title);
    button()
        .flex_1()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .active(|s| s.opacity(0.6))
        .on_press(move || nav::push(Route::Details(opened.to_string())))
        .child(when(saved, || {
            ui::wave(view())
                .size(px(38.0))
                .rounded(px(14.0))
                .items_center()
                .justify_center()
                .child(ui::icon(icons::BOOKMARK_SIMPLE_FILL, 20.0).text_color(ui::on_wave))
        })
        .otherwise(move || ui::disc(face.clone(), picture, 38.0, group)))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(when(move || secret::is(&sealed), || super::secret::mark(15.0)))
                        .child(
                            text(name)
                                .number_of_lines(1)
                                .flex_shrink(1.0)
                                .text_size(px(17.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(when(
                    move || status.with(|(words, _)| !words.is_empty()),
                    move || {
                        text(move || status.get().0)
                            .number_of_lines(1)
                            .text_size(px(13.0))
                            .text_color(move || if status.get().1 { look.get().strong() } else { theme().muted_foreground })
                    },
                )),
        )
}

/// A few words between the messages: a day, or what was done to the group.
fn note(words: impl Fn() -> SharedString + 'static) -> impl IntoElement {
    view().max_w(percentage(0.86)).px_3().py(px(4.0)).rounded(px(13.0)).bg(move || theme().card.opacity(0.9)).child(
        text(words)
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_center()
            .text_color(move || theme().muted_foreground),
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
            strip(view())
                .flex_row()
                .items_center()
                .justify_between()
                .px_4()
                .bg(move || theme().accent)
                .child(ui::icon_hint(
                    move || if ongoing.get() == Some(true) { icons::VIDEO_CAMERA_FILL } else { icons::PHONE_FILL },
                    move || {
                        if ongoing.get() == Some(true) { tr!("Đang có cuộc gọi video nhóm") } else { tr!("Đang có cuộc gọi nhóm") }
                    },
                ))
                .child(ui::text_button(tr!("Tham gia"), move || {
                    if let Some(with) = untracked(|| chat::conversation(&conversation)) {
                        dismiss_keyboard();
                        call::start_group(&conversation, &with.title, false);
                    }
                }))
        },
    )
}

/// On top: a pinned message, which a press leads to; the next press leads to
/// the one pinned before it.
fn pinned_bar(conversation: SharedString) -> impl IntoElement {
    let asked = conversation.clone();
    let pins = computed(move || {
        let mut pins = chat::pins(&asked);
        pins.retain(|id| chat::quote(&asked, id).is_some());
        pins
    });
    let turn = signal(0_usize);
    let shown = computed(move || pins.with(|pins| pins.get(turn.get() % pins.len().max(1)).cloned()));
    let several = computed(move || pins.with(|pins| pins.len() > 1));
    when(
        move || shown.with(Option::is_some),
        move || {
            let (line, target, all) = (conversation.clone(), conversation.clone(), conversation.clone());
            let bar = button()
                .flex_1()
                .px_4()
                .py(px(12.0))
                .active(|s| s.opacity(0.6))
                .on_press(move || {
                    let Some(id) = shown.get_untracked() else {
                        return;
                    };
                    if let Some(seq) = untracked(|| chat::quote(&target, &id)).and_then(|quote| quote.seq) {
                        chat::show(Some(chat::Jump { conversation: target.to_string(), id, seq }));
                        turn.update(|turn| *turn += 1);
                    }
                })
                .child(ui::icon_hint(
                    || icons::PUSH_PIN_FILL,
                    move || quoted(&line, &shown.get().unwrap_or_default()),
                ));
            strip(view()).flex_row().items_center().child(bar).child(when(several, move || {
                let all = all.clone();
                ui::text_button(
                    move || SharedString::from(tr!("Xem {0} tin", pins.with(Vec::len))),
                    move || nav::push(Route::Pins(all.to_string())),
                )
            }))
        },
    )
}

/// Over the messages: people who wait for the user to let them in.
fn requests_bar(conversation: SharedString) -> impl IntoElement {
    let asked = conversation.clone();
    let waiting = computed(move || chat::conversation(&asked).map_or(0, |c| c.join_requests));
    when(
        move || waiting.get() > 0,
        move || {
            let conversation = conversation.clone();
            strip(button())
                .px_4()
                .py(px(12.0))
                .active(|s| s.opacity(0.6))
                .on_press(move || nav::push(Route::Invite(conversation.to_string())))
                .child(ui::icon_hint(
                    || icons::USERS_FILL,
                    move || tr!("{0} người xin vào nhóm", waiting.get()),
                ))
        },
    )
}

fn call_button(
    icon: &'static str,
    label: &'static str,
    look: Memo<Look>,
    conversation: SharedString,
    video: bool,
) -> impl IntoElement {
    ui::tonal_button(icon, label, move || look.get().soft(), move || look.get().strong(), move || {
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
                error.set(Some(tr!("Không tìm thấy tin nhắn này nữa.")));
                return;
            };
            rows.scroll_to_index(at, percentage(0.4), px(0.0), false);
            found.set(Some(jump.id));
            timer(Duration::from_secs(2)).await;
            found.set(None);
        });
    });
}

/// Over the composer: how many messages wait to be sent.
fn later_bar(conversation: SharedString, is_saved: Memo<bool>) -> impl IntoElement {
    let asked = conversation.clone();
    let waiting = computed(move || chat::scheduled(&asked).len());
    when(
        move || waiting.get() > 0,
        move || {
            let conversation = conversation.clone();
            strip(button())
                .px_4()
                .py(px(10.0))
                .active(|s| s.opacity(0.6))
                .on_press(move || {
                    dismiss_keyboard();
                    nav::push(Route::Schedule(conversation.to_string(), None));
                })
                .child(ui::icon_hint(
                    move || if is_saved.get() { icons::ALARM } else { icons::CLOCK_COUNTDOWN },
                    move || format!("{} {}", waiting.get(), if is_saved.get() { tr!("nhắc hẹn") } else { tr!("tin hẹn giờ") }),
                ))
        },
    )
}

/// Over the composer: what the next message answers.
fn reply_bar(
    conversation: SharedString,
    reply: Signal<Option<String>>,
    look: Memo<Look>,
) -> impl IntoElement {
    let label = ui::hint(move || tr!("Trả lời {0}", quoted(&conversation, &reply.get().unwrap_or_default())));
    composer_bar(label, look, move || reply.set(None))
}

fn composer_bar(label: Text, look: Memo<Look>, on_cancel: impl Fn() + 'static) -> impl IntoElement {
    strip(view())
        .flex_row()
        .items_center()
        .gap_3()
        .pl_4()
        .pr_2()
        .py_1()
        .child(view().w(px(3.0)).h(px(30.0)).rounded(px(1.5)).bg(move || look.get().strong()))
        .child(label.number_of_lines(1).flex_1())
        .child(
            button()
                .on_press(on_cancel)
                .accessibility_label(tr!("Bỏ"))
                .p(px(10.0))
                .active(|s| s.opacity(0.6))
                .child(ui::icon(icons::X, 20.0).text_color(move || theme().muted_foreground)),
        )
}

/// An answered message in one line.
fn quoted(conversation: &str, id: &str) -> String {
    match chat::quote(conversation, id) {
        Some(quote) => {
            let body = if quote.recalled { tr!("Tin nhắn đã thu hồi") } else { &quote.body };
            format!("{}: {body}", chat::who(conversation, &quote.sender_id)).replace('\n', " ")
        }
        None => tr!("Tin nhắn không còn hiển thị").to_owned(),
    }
}

/// "👍 2  😂": each reaction, with how many gave it if several did; the most
/// given first.
fn counted(reactions: &BTreeMap<String, String>) -> String {
    let mut counts = BTreeMap::<&str, usize>::new();
    for given in reactions.values() {
        *counts.entry(given).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    // Then in the order they are chosen from.
    let place = |emoji: &str| REACTIONS.iter().position(|known| *known == emoji).unwrap_or(REACTIONS.len());
    counts.sort_by_key(|&(emoji, count)| (Reverse(count), place(emoji)));
    let shown = counts.into_iter().map(|(emoji, count)| if count > 1 { format!("{emoji} {count}") } else { emoji.to_owned() });
    shown.collect::<Vec<_>>().join("  ")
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
    let file = computed(move || message.with(|m| m.as_ref().filter(|m| !m.once).and_then(|m| m.attachment.clone())));
    let once = computed(move || message.with(|m| m.as_ref().is_some_and(|m| m.once && !m.recalled)));
    // A file without words is not under an empty line.
    let wordy = move || {
        message.with(|m| m.as_ref().is_none_or(|m| m.recalled || (!m.body.is_empty() && m.poll.is_none())))
    };
    let forwarded = move || message.with(|m| m.as_ref().is_some_and(|m| m.forwarded && !m.recalled));
    let poll_in = conversation.clone();
    let read = computed(move || chat::read_by_peer(&read_in, at.index()));
    // Pictures sent together show at the last of them; the others are empty.
    let album_in = conversation.clone();
    let album = computed(move || chat::album_at(&album_in, at.index()));
    let within = move || album.with(|album| *album == Album::Within);
    let pictures = computed(move || {
        album.with(|album| if let Album::Whole(pictures) = album { pictures.clone() } else { Vec::new() })
    });
    let is_album = move || pictures.with(|pictures| !pictures.is_empty());
    let first = move || at.index().saturating_sub(pictures.with(Vec::len).saturating_sub(1));
    let day = computed(move || if within() { None } else { chat::starts_day(&day_in, first()) });
    // Messages of one person in a row stand together: only the first says who
    // it is, only the last has their picture and the corner that points there.
    let (run_in, last_in) = (conversation.clone(), conversation.clone());
    let run = computed(move || {
        let same = |other: Option<Message>| {
            other.is_some_and(|other| {
                !other.is_event && message.with(|m| m.as_ref().is_some_and(|m| m.sender_id == other.sender_id))
            })
        };
        let index = at.index();
        let follows = day.with(Option::is_none)
            && first().checked_sub(1).is_some_and(|before| same(chat::message_at(&run_in, before)));
        let goes_on = chat::starts_day(&run_in, index + 1).is_none() && same(chat::message_at(&run_in, index + 1));
        (follows, goes_on)
    });
    let others = computed(move || is_group.get() && !mine.get() && !event.get());
    let author = computed(move || {
        message.with(|m| m.as_ref().filter(|_| others.get()).map(|m| (m.sender_id.clone(), chat::name_of(&m.sender_id))))
    });
    let author_name = move || author.with(|author| author.as_ref().map(|(_, name)| name.clone()).unwrap_or_default());
    let quote = computed(move || {
        // Of an album, the first one answers.
        let answered = match pictures.with(|pictures| pictures.first().cloned()) {
            Some(first) => chat::message(&quote_in, &first).and_then(|m| m.reply_to),
            None => message.with(|m| m.as_ref().filter(|m| !m.recalled).and_then(|m| m.reply_to.clone())),
        };
        answered.map(|id| quoted(&quote_in, &id))
    });
    let large = computed(move || message.with(|m| m.as_ref().is_some_and(words::is_large)));
    // A picture alone fills its bubble.
    let framed = move || {
        file.with(|f| f.as_ref().is_some_and(|f| f.kind == Kind::Image || f.is_video())) && !wordy()
            && !forwarded()
            && quote.with(Option::is_none)
            && !large.get()
    };
    let reactions = computed(move || {
        // In an album they are on the pictures.
        if is_album() {
            return String::new();
        }
        message.with(|m| m.as_ref().map(|m| counted(&m.reactions)).unwrap_or_default())
    });
    let found = computed(move || {
        let found = shared.found.get();
        found.is_some_and(|found| {
            message.with(|m| m.as_ref().is_some_and(|m| m.id == found))
                || pictures.with(|pictures| pictures.contains(&found))
        })
    });
    let frame = element_ref();
    let failed = move || message.with(|m| m.as_ref().is_some_and(|m| m.delivery == Delivery::Failed));
    let too_large = move || {
        message.with(|m| {
            m.as_ref().is_some_and(|m| m.copy_of.is_none() && m.attachment.as_ref().is_some_and(crate::media::is_too_large))
        })
    };
    let shrinking = computed(move || message.with(|m| m.as_ref().is_some_and(|m| crate::media::shrinking(&m.id))));
    let hold = move || {
        if let Some(message) = message.get_untracked().filter(|m| !m.recalled && !m.is_event) {
            open_menu(message, frame, shared.menu);
        }
    };
    let grid_in = conversation.clone();
    // What a tap on the cell chooses.
    let ids = computed(move || {
        let album = pictures.get();
        if album.is_empty() {
            message.with(|m| m.as_ref().filter(|m| picking::fits(m)).map(|m| m.id.clone()).into_iter().collect())
        } else {
            album
        }
    });
    let picking = computed(move || shared.picked.with(Option::is_some) && !within() && ids.with(|ids| !ids.is_empty()));
    let is_picked = computed(move || {
        shared.picked.with(|picked| picked.as_ref().is_some_and(|picked| ids.with(|ids| ids.iter().all(|id| picked.contains(id)))))
    });
    // Dragged to the right, a message is answered.
    let drag = animated_value(0.0);
    let can_answer = {
        let conversation = conversation.clone();
        computed(move || {
            shared.picked.with(Option::is_none)
                && ids.with(|ids| !ids.is_empty())
                && can_write(&conversation)
        })
    };
    let answer = move |pan: &PanEvent| {
        if !pan.cancelled && pan.translation.x.0 >= ANSWER {
            haptic(Haptic::Impact(HapticImpact::Light));
            stop_editing(shared.draft, shared.editing);
            shared.reply.set(ids.with_untracked(|ids| ids.first().cloned()));
        }
        drop(drag.spring(0.0, ui::springy()));
    };
    view()
        .px_2()
        .pt(move || if within() { px(0.0) } else if run.get().0 { px(2.0) } else { px(8.0) })
        .pb(move || if at.index() + 1 == chat::message_count(&last_in) { px(6.0) } else { px(0.0) })
        .bg(move || if found.get() || (picking.get() && is_picked.get()) { shared.look.get().strong().opacity(0.18) } else { AdaptiveColor::TRANSPARENT })
        .style_with(move |s| match (event.get(), mine.get()) {
            (true, _) => s.items_center(),
            (_, true) => s.items_end(),
            _ => s.items_start(),
        })
        .on_press(move || {
            match message.get_untracked() {
                Some(Message { id, delivery: Delivery::Failed, .. }) => chat::retry(&conversation, &id),
                Some(Message { id, once: true, opened, recalled, seq, sender_id, .. }) => {
                    if !opened && !recalled && seq.is_some() && sender_id != session::user_id() {
                        nav::push(Route::Once(conversation.to_string(), id));
                    }
                }
                Some(Message { attachment: Some(file), .. }) if file.is_round() => attachment::play_round(&file),
                Some(Message { attachment: Some(file), sender_id, created_at, .. }) => {
                    let from = Origin::message(&conversation, &sender_id, &created_at);
                    attachment::press(&file, &from, shared.error);
                }
                _ => {}
            }
        })
        .on_long_press(hold)
        .child(when(
            move || day.with(Option::is_some),
            move || {
                view()
                    .w_full()
                    .items_center()
                    .py_2()
                    .child(note(move || day.get().unwrap_or_default().into()))
            },
        ))
        .child(when(event, move || {
            let conversation = event_in.clone();
            note(move || {
                message.with(|m| {
                    m.as_ref()
                        .map(|m| format!("{} {}", chat::who(&conversation, &m.sender_id), language::event(&m.body)))
                        .unwrap_or_default()
                        .into()
                })
            })
        }))
        .child(when(move || !event.get() && !within(), move || {
            let grid_in = grid_in.clone();
            let poll_in = poll_in.clone();
            let tagged_in = poll_in.clone();
            // The corner on the writer's side.
            let corner = move |theirs: bool, joined: bool| {
                move || {
                    let near = if theirs { !mine.get() } else { mine.get() };
                    if near && joined_there(run.get(), joined) { px(6.0) } else { px(24.0) }
                }
            };
            view()
                .w_full()
                .pan_activation(PanActivation::default().direction(PanDirection::Right))
                .pan_enabled(can_answer)
                .pan_values(Some(&drag), None)
                .on_pan_end(answer)
                // On Android a view that is dragged keeps every touch from those
                // around it. One that is also held passes the taps on.
                .on_long_press(hold)
                .bind_translate_x(&drag.interpolate(&[0.0, ANSWER, 4.0 * ANSWER], &[0.0, ANSWER, 1.4 * ANSWER]))
                .flex_row()
                .items_end()
                .gap_2()
                .style_with(move |s| if mine.get() { s.justify_end() } else { s.justify_start() })
                .child(when(others, move || {
                    view().size(px(FACE)).flex_shrink_0().child(when(move || !run.get().1, move || {
                        ui::small_avatar(
                            author_name,
                            move || author.with(|author| author.as_ref().map(|(user, _)| user.clone())),
                            FACE,
                        )
                    }))
                }))
                .child(
                    view()
                        .max_w(percentage(0.8))
                        .flex_shrink(1.0)
                        .style_with(move |s| if mine.get() { s.items_end() } else { s.items_start() })
                        .child(
                            view()
                                .element_ref(&frame)
                                .max_w_full()
                                .px(move || if framed() { px(3.0) } else { px(14.0) })
                                .py(move || if framed() { px(3.0) } else { px(9.0) })
                                .rounded_tl(corner(true, true))
                                .rounded_bl(corner(true, false))
                                .rounded_tr(corner(false, true))
                                .rounded_br(corner(false, false))
                                .bg_linear_to_br()
                                .gradient_from(move || match (large.get(), mine.get() && !recalled()) {
                                    (true, _) => AdaptiveColor::TRANSPARENT,
                                    (_, true) => shared.look.get().from(),
                                    _ => theme().card,
                                })
                                .gradient_to(move || match (large.get(), mine.get() && !recalled()) {
                                    (true, _) => AdaptiveColor::TRANSPARENT,
                                    (_, true) => shared.look.get().to(),
                                    _ => theme().card,
                                })
                                .child(when(
                                    move || {
                                        !run.get().0 && !large.get() && !framed()
                                            && author.with(|author| author.as_ref().is_some_and(|(_, name)| !name.is_empty()))
                                    },
                                    move || {
                                        let tagged_in = tagged_in.clone();
                                        let tag = move || {
                                            let user = author.with(|a| a.as_ref().map(|(user, _)| user.clone()));
                                            user.and_then(|user| chat::tag_of(&tagged_in, &user))
                                        };
                                        text(move || match tag() {
                                            Some(tag) => format!("{} · {tag}", author_name()),
                                            None => author_name(),
                                        })
                                            .number_of_lines(1)
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .pb(px(2.0))
                                            .text_color(move || ui::name_color(&author_name()))
                                    },
                                ))
                                .child(when(forwarded, move || {
                                    text(tr!("Đã chuyển tiếp")).text_sm().italic().opacity(0.8).pb_1().text_color(ui::ink(mine))
                                }))
                                .child(when(
                                    move || quote.with(Option::is_some),
                                    move || {
                                        view()
                                            .mb_1()
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(14.0))
                                            .bg(move || {
                                                if mine.get() { ui::on_wave().opacity(0.18) } else { shared.look.get().soft() }
                                            })
                                            .child(
                                                text(move || quote.get().unwrap_or_default())
                                                    .text_sm()
                                                    .number_of_lines(2)
                                                    .text_color(ui::ink(mine)),
                                            )
                                    },
                                ))
                                .child(
                                    when(is_album, move || {
                                        attachment::album(grid_in.clone(), pictures, shared.menu, shared.error)
                                    })
                                    .otherwise(move || attachment::content(file, mine, shared.look)),
                                )
                                .child(when(once, move || attachment::once(message, mine, shared.look)))
                                .child(poll::content(poll_in, message, mine, hold, shared.error))
                                .child(
                                    view()
                                        .flex_row()
                                        .flex_wrap()
                                        .max_w_full()
                                        .items_end()
                                        .gap_x_2()
                                        .style_when(move || large.get() && mine.get(), |s| s.justify_end())
                                        .child(when(wordy, move || words::content(message, mine, large, hold, shared.error, shared.is_secret)))
                                        .child(foot(message, mine, read, move || {
                                            if framed() { Over::Picture }
                                            else if large.get() && shared.papered.get() { Over::Paper }
                                            else if large.get() || recalled() || !mine.get() { Over::Page }
                                            else { Over::Wave }
                                        })),
                                ),
                        )
                        .child(when(
                            move || reactions.with(|reactions| !reactions.is_empty()),
                            move || {
                                view()
                                    .mt(px(-6.0))
                                    .mx_2()
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded(px(13.0))
                                    .border_2()
                                    .border_color(move || shared.look.get().page())
                                    .bg(move || theme().card)
                                    .child(ui::hint(move || reactions.get()))
                            },
                        ))
                        .child(when(
                            move || shrinking.get() || message.with(|m| {
                                m.as_ref().is_some_and(|m| matches!(m.delivery, Delivery::Waiting | Delivery::Failed))
                            }),
                            move || {
                                text(move || {
                                    if shrinking.get() {
                                        tr!("Đang nén video…")
                                    } else if !failed() {
                                        tr!("Chờ kết nối, sẽ tự gửi lại.")
                                    } else if too_large() {
                                        tr!("Video dài quá, nén rồi vẫn hơn 25 MB.")
                                    } else {
                                        tr!("Chưa gửi được. Chạm để gửi lại.")
                                    }
                                })
                                .text_xs()
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(10.0))
                                .overflow_hidden()
                                .bg(move || {
                                    if shared.papered.get() { theme().card.opacity(0.9) } else { AdaptiveColor::TRANSPARENT }
                                })
                                .text_color(move || if failed() { theme().destructive } else { theme().muted_foreground })
                            },
                        )),
                )
        }))
        // Over all of it: a tap chooses the message, whatever is in it.
        .child(when(picking, move || {
            view()
                .absolute()
                .inset_0()
                .role(AccessibilityRole::Button)
                .label(move || {
                    let says = message.with(|m| m.as_ref().map(chat::summary).unwrap_or_default());
                    SharedString::from(format!("{}: {says}", if is_picked.get() { tr!("Đã chọn") } else { tr!("Chọn") }))
                })
                .on_press(move || picking::toggle(shared.picked, &ids.get_untracked(), shared.notice))
                .justify_center()
                .px_3()
                .style_with(move |s| if mine.get() { s.items_start() } else { s.items_end() })
                .child(
                    ui::changing_icon(move || if is_picked.get() { icons::CHECK_CIRCLE_FILL } else { icons::CIRCLE }, 26.0)
                        .text_color(move || shared.look.get().strong()),
                )
        }))
}

/// What can be done with a message, over the page, beside where it is shown.
fn open_menu(message: Message, shown: ElementRef, menu: Signal<Option<actions::Menu>>) {
    haptic(Haptic::Impact(HapticImpact::Medium));
    spawn(async move {
        let Some(at) = shown.measure().await else {
            return;
        };
        let bubble = Bounds { origin: at.page, size: at.frame.size };
        let _ = menu.try_set(Some(actions::Menu { message, bubble }));
    });
}

/// The size of the picture beside what somebody wrote in a group.
const FACE: f32 = 32.0;

/// Whether a bubble joins the one before (`up`) or after it. The last one of a
/// run has a small corner too: it points at who wrote it.
fn joined_there((follows, _): (bool, bool), up: bool) -> bool {
    if up { follows } else { true }
}

/// What a bubble's time is written on.
#[derive(Clone, Copy, PartialEq)]
enum Over {
    Picture,
    Wave,
    Page,
    /// The wallpaper, on which only a background of its own can be read.
    Paper,
}

/// In the bubble's corner: when it was sent, and whether it was seen.
fn foot(
    message: Memo<Option<Message>>,
    mine: Memo<bool>,
    read: Memo<bool>,
    over: impl Fn() -> Over + Copy + 'static,
) -> impl IntoElement {
    let ink = move || match over() {
        Over::Picture | Over::Wave => ui::on_wave(),
        Over::Page | Over::Paper => theme().muted_foreground,
    };
    let words = move || {
        message.with(|m| {
            let Some(m) = m else {
                return String::new();
            };
            if m.delivery == Delivery::Sending {
                return tr!("Đang gửi…").to_owned();
            }
            let mut line = ui::hour(&m.created_at);
            let notes = [(m.edited && !m.recalled, tr!(" · Đã sửa")), (m.expires_at.is_some(), tr!(" · Tự xóa"))];
            line.extend(notes.iter().filter(|(shows, _)| *shows).map(|(_, note)| *note));
            line
        })
    };
    let starred = move || message.with(|m| m.as_ref().is_some_and(|m| !m.recalled && stars::on(&m.id)));
    let sent = move || mine.get() && message.with(|m| m.as_ref().is_some_and(|m| m.delivery == Delivery::Sent && !m.recalled));
    view()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .ml(Length::Auto)
        .style_with(move |s| match over() {
            Over::Picture => s
                .absolute()
                .right(px(6.0))
                .bottom(px(6.0))
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(10.0))
                .bg(rgba(0x0000_0080)),
            Over::Paper => s.px(px(7.0)).py(px(2.0)).rounded(px(10.0)).bg(theme().card.opacity(0.9)),
            _ => s,
        })
        .child(when(starred, move || {
            view().label(tr!("Đánh dấu sao")).child(ui::icon(icons::STAR_FILL, 12.0).text_color(ink))
        }))
        .child(text(words).text_size(px(11.0)).text_color(ink))
        .child(when(sent, move || {
            view().label(move || SharedString::from(if read.get() { tr!("Đã xem") } else { tr!("Đã gửi") })).child(
                ui::changing_icon(move || if read.get() { icons::CHECKS } else { icons::CHECK }, 14.0).text_color(ink),
            )
        }))
}
