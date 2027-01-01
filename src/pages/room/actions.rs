//! What can be done with a message: a long press shows the reactions right over
//! it, and the other actions beside it.

use std::collections::BTreeSet;

use nsh_base::{button, theme};
use nsh_core::{color::rgba, element::StyleRefinement, prelude::*};

use super::{Editing, REACTIONS, Shared, panel::EMOJI, stop_editing};
use crate::{
    chat::{self, Delivery, Message, cards},
    icons,
    nav::{self, Route},
    report, secret, session, stars,
    stickers::{own, shelf},
    supabase::{ApiError, stickers},
    ui,
};

const GAP: f32 = 8.0;
const REACTION: f32 = 44.0;
/// The bar's padding is 6 on each side.
const BAR: f32 = REACTION + 12.0;
/// The width and height of all the reactions.
const MORE: (f32, f32) = (REACTION * 7.0 + 12.0, REACTION * 5.0);
const ACTION: f32 = 46.0;
/// The server lets a message be changed this long.
const EDITABLE_HOURS: i64 = 48;
/// How much of a message a reminder of it says.
const LONGEST_REMINDER: usize = 500;

/// The message whose actions show, and where its bubble was when pressed.
#[derive(Clone, PartialEq)]
pub(super) struct Menu {
    pub(super) message: Message,
    pub(super) bubble: Bounds<Points>,
}

/// Stays in the page, and shows over all of it while `shared.menu` is set.
pub(super) fn actions(conversation: SharedString, shared: Shared) -> impl IntoElement {
    // The page's: what a choice starts goes on when the menu is gone.
    let page = Owner::current();
    dynamic(move || match shared.menu.get() {
        Some(menu) => untracked(|| content(conversation.clone(), menu, shared, page)).into_element(),
        None => view().into_element(),
    })
}

/// The tops of the reactions and of the actions, `card` tall, for a bubble from
/// `top` to `bottom`, all kept between `start` and `end`. The reactions are right
/// over the bubble; the actions are under it, or over the reactions where there
/// is no room (the last message, over the composer).
fn place(top: f32, bottom: f32, card: f32, start: f32, end: f32) -> (f32, f32) {
    let bar = (top - GAP - BAR).min(end - BAR).max(start);
    let (under, over) = ((bottom + GAP).max(bar + BAR + GAP), bar - GAP - card);
    let card_top = if under + card <= end {
        under
    } else if over >= start {
        over
    } else {
        // A bubble as tall as the screen: over its end.
        (end - card).max(bar + BAR + GAP)
    };
    (bar, card_top)
}

/// Whether the words of an own message can be changed.
fn can_edit(message: &Message) -> bool {
    let recent = chrono::DateTime::parse_from_rfc3339(&message.created_at)
        .is_ok_and(|at| (chrono::Utc::now() - at.to_utc()).num_hours() < EDITABLE_HOURS);
    message.seq.is_some() && !message.forwarded && message.poll.is_none() && message.attachment.is_none() && message.sticker.is_none() && cards::of(&message.body).is_none() && recent
}

/// Runs in the page, which stays when the menu goes, and shows an error there.
fn go(
    page: Owner,
    error: Signal<Option<&'static str>>,
    work: impl Future<Output = Result<(), ApiError>> + 'static,
) {
    page.run(|| {
        spawn(async move {
            if let Err(problem) = work.await {
                let _ = error.try_set(Some(problem.message()));
            }
        });
    });
}

fn content(conversation: SharedString, Menu { message, bubble }: Menu, shared: Shared, page: Owner) -> impl IntoElement {
    let Shared { error, reply, draft, editing, notice, menu, picked, .. } = shared;
    let close = move || menu.set(None);
    on_back_press(move || {
        close();
        true
    });
    let id: SharedString = message.id.clone().into();
    let stored = message.seq.is_some();
    // What the server would have to read, or would learn.
    let open = stored && !untracked(|| secret::is(&conversation));
    let mine = message.sender_id == session::user_id();
    let of = untracked(|| chat::conversation(&conversation));
    // Without the composer there is nowhere to write a reply or a change.
    let can_write = untracked(|| super::can_write(&conversation));
    let is_pinned = untracked(|| chat::pins(&conversation)).contains(&message.id);

    let more = signal(false);
    let bar = open.then(|| reactions(conversation.clone(), id.clone(), shared, page, more));
    let all = {
        let (conversation, id) = (conversation.clone(), id.clone());
        move || all_reactions(conversation.clone(), id.clone(), shared, page)
    };
    let mut choices = Vec::new();
    if stored && can_write {
        let id = id.clone();
        choices.push(action(tr!("Trả lời"), false, move || {
            stop_editing(draft, editing);
            reply.set(Some(id.to_string()));
            close();
        }));
    }
    if mine && can_edit(&message) && can_write {
        let (id, body) = (message.id.clone(), message.body.to_string());
        choices.push(action(tr!("Sửa"), false, move || {
            close();
            stop_editing(draft, editing);
            reply.set(None);
            batch(|| {
                editing.set(Some(Editing { id: id.clone(), before: draft.get_untracked() }));
                draft.set(body.clone());
            });
        }));
    }
    if !message.body.is_empty() {
        let body = message.body.to_string();
        choices.push(action(tr!("Sao chép"), false, move || {
            drop(set_clipboard_text(body.clone()));
            close();
        }));
    }
    if stored {
        let id = message.id.clone();
        choices.push(action(tr!("Chọn nhiều tin"), false, move || {
            dismiss_keyboard();
            picked.set(Some(BTreeSet::from([id.clone()])));
            close();
        }));
    }
    if open && !message.once {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(tr!("Chuyển tiếp"), false, move || {
            close();
            nav::push(Route::Forward(conversation.to_string(), vec![id.to_string()]));
        }));
    }
    if let Some(sticker) = message.attachment.clone().filter(|file| stored && !mine && file.is_sticker()) {
        choices.push(action(tr!("Thêm vào sticker của tôi"), false, move || {
            close();
            let sticker = sticker.clone();
            go(page, error, async move {
                own::take(&sticker).await?;
                let _ = notice.try_set(Some(tr!("Đã thêm vào sticker của bạn.")));
                Ok(())
            });
        }));
    }
    if let Some(sticker) = message.sticker.clone().filter(|sticker| stored && !untracked(|| shelf::holds(sticker))) {
        choices.push(action(tr!("Xem bộ sticker"), false, move || {
            close();
            let sticker = sticker.clone();
            go(page, error, async move {
                match stickers::pack_of(&session::token().await?, &sticker).await? {
                    Some(pack) => nav::push(Route::StickerPack(pack)),
                    None => drop(notice.try_set(Some(tr!("Bộ sticker này không còn trong kho.")))),
                }
                Ok(())
            });
        }));
    }
    if open && !message.once && of.as_ref().is_some_and(|c| !c.is_saved) {
        let message = message.clone();
        choices.push(action(tr!("Lưu lại"), false, move || {
            close();
            let message = message.clone();
            go(page, error, async move {
                let saved = chat::open_saved().await?;
                chat::forward(&message, &[saved]);
                let _ = notice.try_set(Some(tr!("Đã lưu vào Tin nhắn đã lưu.")));
                Ok(())
            });
        }));
    }
    if open {
        let line = format!("⏰ {}: {}", untracked(|| chat::who(&conversation, &message.sender_id)), chat::summary(&message));
        let line: String = line.chars().take(LONGEST_REMINDER).collect();
        choices.push(action(tr!("Nhắc tôi"), false, move || {
            close();
            let line = line.clone();
            go(page, error, async move {
                let saved = chat::open_saved().await?;
                nav::push(Route::Schedule(saved, Some(line)));
                Ok(())
            });
        }));
    }
    if open {
        let id = id.clone();
        let starred = untracked(|| stars::on(&id));
        choices.push(action(if starred { tr!("Bỏ dấu sao") } else { tr!("Đánh dấu sao") }, false, move || {
            close();
            let id = id.clone();
            go(page, error, async move { stars::set(&id, !starred).await });
        }));
    }
    if stored && !message.reactions.is_empty() && of.as_ref().is_some_and(|c| c.is_group) {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(tr!("Xem cảm xúc"), false, move || {
            close();
            nav::push(Route::Reacted(conversation.to_string(), id.to_string()));
        }));
    }
    if mine && stored && of.as_ref().is_some_and(|c| c.is_group) {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(tr!("Ai đã xem"), false, move || {
            close();
            nav::push(Route::Readers(conversation.to_string(), id.to_string()));
        }));
    }
    // Who answers a quiz must not read the answers first.
    if stored && message.poll.is_some_and(|poll| !poll.hidden && (!poll.quiz || poll.answer.is_some())) {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(tr!("Ai đã chọn"), false, move || {
            close();
            nav::push(Route::Voters(conversation.to_string(), id.to_string()));
        }));
    }
    if mine && stored && message.poll.is_some_and(|poll| !poll.is_over()) {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(tr!("Kết thúc bình chọn"), false, move || {
            close();
            let (conversation, id) = (conversation.clone(), id.clone());
            go(page, error, async move { chat::close_poll(&conversation, &id).await });
        }));
    }
    if open && of.is_some_and(|c| c.can_pin()) {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(if is_pinned { tr!("Bỏ ghim") } else { tr!("Ghim") }, false, move || {
            close();
            let (conversation, id) = (conversation.clone(), id.clone());
            go(page, error, async move { chat::pin(&conversation, &id, !is_pinned).await });
        }));
    }
    if message.delivery == Delivery::Failed {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(tr!("Gửi lại"), false, move || {
            close();
            chat::retry(&conversation, &id);
        }));
    }
    if !stored {
        choices.push(action(tr!("Xóa tin chưa gửi"), true, move || {
            close();
            chat::discard(&conversation, &id);
        }));
    } else if mine {
        choices.push(action(tr!("Thu hồi"), true, move || {
            close();
            let (conversation, id) = (conversation.clone(), id.clone());
            go(page, error, async move {
                if ui::confirm(tr!("Thu hồi tin nhắn này với mọi người?"), tr!("Thu hồi")).await {
                    chat::recall(&conversation, &id).await?;
                }
                Ok(())
            });
        }));
    } else {
        let sender = message.sender_id.clone();
        choices.push(action(tr!("Báo cáo"), true, move || {
            close();
            let (sender, id) = (sender.clone(), id.clone());
            // Who looks at reports could not read a secret one.
            go(page, error, async move { report::ask(&sender, open.then_some(&*id)).await });
        }));
    }

    let card = ACTION * choices.len() as f32 + 12.0;
    let room = move || (safe_area().top.0 + GAP, window().height.0 - safe_area().bottom.0.max(keyboard_height().0) - GAP);
    // Those that do not fit are scrolled to.
    let card = computed(move || {
        let (start, end) = room();
        card.min(end - start - BAR - GAP)
    });
    let tops = computed(move || {
        let (start, end) = room();
        place(bubble.origin.y.0, bubble.origin.y.0 + bubble.size.height.0, card.get(), start, end)
    });
    // On the side of the bubble.
    let aside = move |s: StyleRefinement| if mine { s.right(px(12.0)) } else { s.left(px(12.0)) };
    overlay()
        .absolute()
        .inset_0()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(rgba(0x0000_0055))
                .role(AccessibilityRole::Button).label(tr!("Đóng"))
                .on_press(close),
        )
        .child(bar.map(|bar| {
            bar.absolute().style_with(move |s| aside(s).top(px(tops.get().0)))
        }))
        // In the place of the actions, once asked for.
        .child(when(move || more.get(), move || {
            view()
                .absolute()
                .style_with(move |s| aside(s).top(px(tops.get().1)))
                .w(px(MORE.0))
                .h(px(MORE.1))
                .rounded(px(24.0))
                .bg(move || theme().card)
                .shadow_lg()
                .overflow_hidden()
                .child(all())
        }))
        .child(
            view()
                .absolute()
                .style_with(move |s| aside(s).top(px(tops.get().1)))
                .style_when(move || more.get(), |s| s.hidden())
                .w(px(200.0))
                .h(move || px(card.get()))
                .rounded(px(24.0))
                .bg(move || theme().card)
                .shadow_lg()
                .overflow_hidden()
                .child(scroll().flex_1().child(view().py(px(6.0)).children(choices))),
        )
}

/// The reactions given most, and a way to the others.
fn reactions(conversation: SharedString, id: SharedString, shared: Shared, page: Owner, more: Signal<bool>) -> View {
    let mut row = view()
        .flex_row()
        .p(px(6.0))
        .rounded(px(BAR / 2.0))
        .bg(move || theme().card)
        .shadow_lg();
    for emoji in REACTIONS {
        row = row.child(reaction(emoji, conversation.clone(), id.clone(), shared, page));
    }
    row.child(
        button()
            .accessibility_label(tr!("Cảm xúc khác"))
            .size(px(REACTION))
            .items_center()
            .justify_center()
            .active(|s| s.opacity(0.6))
            .on_press(move || more.update(|more| *more = !*more))
            .child(ui::icon(icons::PLUS, 22.0).text_color(move || theme().muted_foreground)),
    )
}

fn all_reactions(conversation: SharedString, id: SharedString, shared: Shared, page: Owner) -> impl IntoElement {
    let others = EMOJI.iter().filter(|emoji| !REACTIONS.contains(emoji));
    let others = others.map(|emoji| reaction(emoji, conversation.clone(), id.clone(), shared, page).into_element());
    scroll().flex_1().child(view().flex_row().flex_wrap().p(px(6.0)).children(others.collect::<Vec<_>>()))
}

/// The one the user gave is marked; pressing it takes it back.
fn reaction(
    emoji: &'static str,
    conversation: SharedString,
    id: SharedString,
    Shared { error, menu, .. }: Shared,
    page: Owner,
) -> impl IntoElement {
    let given = {
        let (conversation, id) = (conversation.clone(), id.clone());
        computed(move || chat::reaction_of(&conversation, &id, &session::user_id()))
    };
    button()
        .size(px(REACTION))
        .items_center()
        .justify_center()
        .rounded(px(REACTION / 2.0))
        .bg(move || {
            let mine = given.with(|given| given.as_deref() == Some(emoji));
            if mine { theme().accent } else { theme().card }
        })
        .active(|s| s.opacity(0.6))
        .on_press(move || {
            menu.set(None);
            let (conversation, id) = (conversation.clone(), id.clone());
            go(page, error, async move { chat::react(&conversation, &id, emoji).await });
        })
        .child(text(emoji).text_size(px(26.0)))
}

pub(super) fn action(label: &'static str, destroys: bool, on_press: impl Fn() + 'static) -> AnyElement {
    button()
        .on_press(on_press)
        .h(px(ACTION))
        .justify_center()
        .px_5()
        .active(|s| s.bg(move || theme().muted))
        .child(text(label).text_size(px(17.0)).text_color(move || {
            if destroys { theme().destructive } else { theme().foreground }
        }))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_is_beside_the_bubble() {
        // In the middle: reactions right over it, actions right under.
        assert_eq!(place(300.0, 340.0, 196.0, 40.0, 760.0), (300.0 - GAP - BAR, 348.0));
        // The last message: the actions go over the reactions.
        let bar = 680.0 - GAP - BAR;
        assert_eq!(place(680.0, 720.0, 196.0, 40.0, 760.0), (bar, bar - GAP - 196.0));
        // The first, under the status bar, and one taller than the screen: nothing overlaps.
        assert_eq!(place(50.0, 90.0, 196.0, 40.0, 760.0), (40.0, 40.0 + BAR + GAP));
        assert_eq!(place(-200.0, 900.0, 196.0, 40.0, 760.0), (40.0, 564.0));
    }
}
