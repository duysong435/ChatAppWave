//! What can be done with a message: a long press shows the reactions right over
//! it, and the other actions beside it.

use nsh_base::{button, theme};
use nsh_core::{color::rgba, element::StyleRefinement, prelude::*};

use super::{REACTIONS, Shared};
use crate::{
    chat::{self, Delivery, Message},
    session, ui,
};

const GAP: f32 = 8.0;
const REACTION: f32 = 44.0;
/// The bar's padding is 6 on each side.
const BAR: f32 = REACTION + 12.0;
const ACTION: f32 = 46.0;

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

fn content(conversation: SharedString, Menu { message, bubble }: Menu, shared: Shared, page: Owner) -> impl IntoElement {
    let Shared { error, reply, menu, .. } = shared;
    let close = move || menu.set(None);
    on_back_press(move || {
        close();
        true
    });
    let id: SharedString = message.id.clone().into();
    let stored = message.seq.is_some();
    let mine = message.sender_id == session::user_id();
    let of = untracked(|| chat::conversation(&conversation));
    let is_pinned = of.as_ref().is_some_and(|c| c.pinned_id.as_ref() == Some(&message.id));

    let bar = stored.then(|| reactions(conversation.clone(), id.clone(), shared, page));
    let mut choices = Vec::new();
    if stored {
        let id = id.clone();
        choices.push(action("Trả lời", false, move || {
            reply.set(Some(id.to_string()));
            close();
        }));
    }
    if !message.body.is_empty() {
        let body = message.body.to_string();
        choices.push(action("Sao chép", false, move || {
            drop(set_clipboard_text(body.clone()));
            close();
        }));
    }
    if stored && of.is_some_and(|c| c.can_pin()) {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action(if is_pinned { "Bỏ ghim" } else { "Ghim" }, false, move || {
            close();
            let (conversation, id) = (conversation.clone(), id.clone());
            page.run(|| {
                spawn(async move {
                    if let Err(problem) = chat::pin(&conversation, &id, !is_pinned).await {
                        let _ = error.try_set(Some(problem.message()));
                    }
                });
            });
        }));
    }
    if message.delivery == Delivery::Failed {
        let (conversation, id) = (conversation.clone(), id.clone());
        choices.push(action("Gửi lại", false, move || {
            close();
            chat::retry(&conversation, &id);
        }));
    }
    if !stored {
        choices.push(action("Xóa tin chưa gửi", true, move || {
            close();
            chat::discard(&conversation, &id);
        }));
    } else if mine {
        choices.push(action("Thu hồi", true, move || {
            close();
            let (conversation, id) = (conversation.clone(), id.clone());
            page.run(|| {
                spawn(async move {
                    if ui::confirm("Thu hồi tin nhắn này với mọi người?", "Thu hồi").await
                        && let Err(problem) = chat::recall(&conversation, &id).await
                    {
                        let _ = error.try_set(Some(problem.message()));
                    }
                });
            });
        }));
    }

    let card = ACTION * choices.len() as f32 + 12.0;
    let tops = computed(move || {
        let (start, end) = (safe_area().top.0 + GAP, window().height.0 - safe_area().bottom.0.max(keyboard_height().0) - GAP);
        place(bubble.origin.y.0, bubble.origin.y.0 + bubble.size.height.0, card, start, end)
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
                .role(AccessibilityRole::Button).label("Đóng")
                .on_press(close),
        )
        .child(bar.map(|bar| {
            bar.absolute().style_with(move |s| aside(s).top(px(tops.get().0)))
        }))
        .child(
            view()
                .absolute()
                .style_with(move |s| aside(s).top(px(tops.get().1)))
                .w(px(200.0))
                .py(px(6.0))
                .rounded(px(16.0))
                .bg(move || theme().background)
                .shadow_lg()
                .overflow_hidden()
                .children(choices),
        )
}

/// The reactions to choose from. The one the user gave is marked; pressing it
/// takes it back.
fn reactions(
    conversation: SharedString,
    id: SharedString,
    Shared { error, menu, .. }: Shared,
    page: Owner,
) -> View {
    let close = move || menu.set(None);
    let given = {
        let (conversation, id) = (conversation.clone(), id.clone());
        computed(move || chat::reaction_of(&conversation, &id, &session::user_id()))
    };
    let mut row = view()
        .flex_row()
        .p(px(6.0))
        .rounded(px(BAR / 2.0))
        .bg(move || theme().background)
        .shadow_lg();
    for emoji in REACTIONS {
        let (conversation, id) = (conversation.clone(), id.clone());
        row = row.child(
            button()
                .size(px(REACTION))
                .items_center()
                .justify_center()
                .rounded(px(REACTION / 2.0))
                .bg(move || {
                    let mine = given.with(|given| given.as_deref() == Some(emoji));
                    if mine { theme().accent } else { theme().background }
                })
                .active(|s| s.opacity(0.6))
                .on_press(move || {
                    close();
                    let (conversation, id) = (conversation.clone(), id.clone());
                    page.run(|| {
                        spawn(async move {
                            if let Err(problem) = chat::react(&conversation, &id, emoji).await {
                                let _ = error.try_set(Some(problem.message()));
                            }
                        });
                    });
                })
                .child(text(emoji).text_size(px(26.0))),
        );
    }
    row
}

fn action(label: &'static str, destroys: bool, on_press: impl Fn() + 'static) -> AnyElement {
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
