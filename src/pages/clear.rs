//! Deleting a chat of two: the question before it, and what one of the two asks
//! of the other, over the messages and in the details.

use nsh_base::alert_dialog;
use nsh_core::prelude::*;

use super::room::strip;
use crate::{
    chat,
    nav::{self, Route},
    people,
    supabase::{
        ApiError,
        clear::Ask,
        db::{Conversation, Relation},
    },
    ui,
};

pub(super) fn can_clear(of: &Conversation) -> bool {
    !of.is_group && !of.is_saved
}

/// Whether the other one can be asked for something (tracked where it is read).
fn can_ask(of: &Conversation) -> bool {
    of.request.is_none()
        && of.peer_id.as_ref().is_some_and(|peer| people::relation(peer) != Some(Relation::Blocked))
}

/// Asks for whom to delete the chat, and does it. Its pages close.
pub(super) async fn clear(of: Conversation) -> Result<(), ApiError> {
    let name = &of.title;
    let mut sheet = alert_dialog().title(tr!("Xóa cuộc trò chuyện với {name}?", name)).action_sheet();
    if !untracked(|| can_ask(&of)) {
        sheet = sheet.description(tr!("Tin nhắn chỉ mất ở phía bạn, người kia vẫn thấy."));
    } else if of.their_ask == Some(Ask::Erase) {
        sheet = sheet.description(tr!("{name} đang xin xóa ở cả hai phía. Bạn cũng chọn vậy thì tin nhắn mất hẳn, không lấy lại được.", name));
    } else {
        sheet = sheet.description(tr!("Xóa ở cả hai phía cần {name} đồng ý. Khi họ chưa đồng ý hoặc từ chối, tin nhắn chỉ mất ở phía bạn, và bạn nhờ họ khôi phục được. Họ đồng ý thì mất hẳn.", name));
    }
    sheet = sheet.destructive("mine", tr!("Chỉ xóa ở phía tôi"));
    if untracked(|| can_ask(&of)) {
        sheet = sheet.destructive("both", tr!("Xóa ở cả hai phía"));
    }
    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok().and_then(|answer| answer.action);
    let both = match answer.as_deref() {
        Some("mine") => false,
        Some("both") => true,
        _ => return Ok(()),
    };
    chat::clear(&of.id, both).await?;
    nav::close(&Route::Details(of.id.clone()));
    nav::close(&Route::Room(of.id));
    Ok(())
}

/// What the list says in place of the last message, if anything.
pub(super) fn preview(of: &Conversation) -> Option<&'static str> {
    match of.their_ask {
        Some(Ask::Erase) => Some(tr!("Xin xóa ở cả hai phía")),
        Some(Ask::Restore) => Some(tr!("Nhờ bạn khôi phục tin nhắn")),
        None => (of.cleared_seq > 0 && of.last_sender_id.is_none()).then_some(tr!("Tin nhắn đã xóa")),
    }
}

/// What the line over the messages is about.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// The other one asks.
    Asked(Ask),
    /// The user asked and waits.
    Waits(Ask),
    /// The user deleted everything here and can ask for it.
    Empty { declined: bool },
}

fn line(of: &Conversation) -> Option<Line> {
    if !can_ask(of) {
        return None;
    }
    match (of.their_ask, of.my_ask) {
        (Some(ask), _) => Some(Line::Asked(ask)),
        (_, Some(ask)) if !of.my_ask_declined => Some(Line::Waits(ask)),
        (_, mine) => (of.can_restore && of.last_sender_id.is_none())
            .then_some(Line::Empty { declined: mine == Some(Ask::Restore) }),
    }
}

/// Over the messages, while there is something to answer, to wait for or to ask.
pub(super) fn bar(conversation: SharedString) -> impl IntoElement {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let known = {
        let conversation = conversation.clone();
        computed(move || {
            chat::conversation(&conversation).and_then(|of| Some((line(&of)?, of.title)))
        })
    };
    when(
        move || known.with(Option::is_some),
        move || {
            let conversation = conversation.clone();
            strip(view()).px_4().py(px(12.0)).child(dynamic(move || {
                let Some((line, name)) = known.get() else {
                    return view().into_element();
                };
                let buttons = || view().flex_row().flex_wrap().justify_center().gap_2();
                let (words, buttons) = match line {
                    Line::Asked(ask) => {
                        let answer = |accept: bool| {
                            let conversation = conversation.clone();
                            move || {
                                let conversation = conversation.clone();
                                ui::attempt(busy, error, async move {
                                    let question = tr!("Xóa mọi tin nhắn giữa hai bạn ở cả hai phía? Không lấy lại được.");
                                    if accept && ask == Ask::Erase && !ui::confirm(question, tr!("Xóa hết")).await {
                                        return Ok(());
                                    }
                                    chat::answer_ask(&conversation, ask, accept).await
                                });
                            }
                        };
                        let words = match ask {
                            Ask::Erase => tr!("{name} muốn xóa toàn bộ tin nhắn ở cả hai phía.", name),
                            Ask::Restore => {
                                tr!("{name} đã xóa tin nhắn ở phía họ và nhờ bạn khôi phục.", name)
                            }
                        };
                        let buttons = buttons()
                            .child(ui::pill_button(tr!("Từ chối"), false, answer(false)))
                            .child(ui::pill_button(tr!("Đồng ý"), true, answer(true)));
                        (words, buttons)
                    }
                    Line::Waits(ask) => {
                        let conversation = conversation.clone();
                        let words = match ask {
                            Ask::Erase => tr!("Đang chờ {name} đồng ý xóa ở cả hai phía.", name),
                            Ask::Restore => tr!("Đang chờ {name} đồng ý khôi phục tin nhắn.", name),
                        };
                        let buttons = buttons().child(ui::pill_button(tr!("Hủy yêu cầu"), false, move || {
                            let conversation = conversation.clone();
                            ui::attempt(busy, error, async move { chat::withdraw_ask(&conversation).await });
                        }));
                        (words, buttons)
                    }
                    Line::Empty { declined } => {
                        let words = if declined {
                            tr!("{name} đã từ chối khôi phục. Bạn nhờ lại được sau một ngày.", name)
                        } else {
                            tr!("Bạn đã xóa tin nhắn ở phía mình. {name} đồng ý thì bạn xem lại được.", name)
                        };
                        (words, buttons().child(restore_button(&conversation, busy, error)))
                    }
                };
                view()
                    .items_center()
                    .gap_2()
                    .child(ui::hint(words).text_center())
                    .child(ui::error_line(error))
                    .child(buttons)
                    .into_element()
            }))
        },
    )
}

fn restore_button(
    conversation: &str,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement + use<> {
    let conversation = conversation.to_owned();
    ui::pill_button(tr!("Nhờ khôi phục"), true, move || {
        let conversation = conversation.clone();
        ui::attempt(busy, error, async move { chat::ask_restore(&conversation).await });
    })
}

/// In the details: bringing back what was deleted, and deleting.
pub(super) fn actions(
    conversation: String,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let restorable = {
        let id = conversation.clone();
        computed(move || {
            chat::conversation(&id).is_some_and(|of| {
                let waits = of.my_ask == Some(Ask::Restore) && !of.my_ask_declined;
                of.can_restore && can_ask(&of) && !waits
            })
        })
    };
    let asked = conversation.clone();
    ui::card()
        .px_2()
        .py_1()
        .items_start()
        .child(when(restorable, move || {
            let id = asked.clone();
            ui::text_button(tr!("Nhờ khôi phục tin nhắn đã xóa"), move || {
                let id = id.clone();
                ui::attempt(busy, error, async move {
                    chat::ask_restore(&id).await?;
                    // The chat says that it waits.
                    nav::close(&Route::Details(id));
                    Ok(())
                });
            })
        }))
        .child(ui::text_button(tr!("Xóa cuộc trò chuyện"), move || {
            if let Some(of) = untracked(|| chat::conversation(&conversation)) {
                ui::attempt(busy, error, clear(of));
            }
        }))
}
