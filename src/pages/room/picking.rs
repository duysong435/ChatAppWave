//! Choosing several messages, and what is done with all of them.

use std::collections::BTreeSet;

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{Shared, strip};
use crate::{
    chat::{self, Message},
    icons,
    nav::{self, Route},
    secret, session, ui,
};

/// Each becomes a message of its own where they are sent on to.
const MAX: usize = 30;

/// The ids of the chosen messages; `None` while nothing is being chosen.
pub(super) type Picked = Option<BTreeSet<String>>;

/// Whether a message can be chosen.
pub(super) fn fits(message: &Message) -> bool {
    message.seq.is_some() && !message.recalled && !message.is_event
}

/// Chooses these, an album's pictures together, or no longer.
pub(super) fn toggle(picked: Signal<Picked>, ids: &[String], notice: Signal<Option<&'static str>>) {
    let full = picked.with_untracked(|picked| {
        let Some(picked) = picked else {
            return false;
        };
        let new = ids.iter().filter(|id| !picked.contains(*id)).count();
        new > 0 && picked.len() + new > MAX
    });
    if full {
        notice.set(Some(tr!("Chọn được tối đa 30 tin.")));
        return;
    }
    picked.update(|picked| {
        if let Some(picked) = picked {
            if ids.iter().all(|id| picked.contains(id)) {
                picked.retain(|id| !ids.contains(id));
            } else {
                picked.extend(ids.iter().cloned());
            }
        }
    });
}

/// The chosen ones as they are now, in the conversation's order.
fn chosen(conversation: &str, picked: Signal<Picked>) -> Vec<Message> {
    let ids = picked.get().unwrap_or_default();
    let mut list: Vec<_> = ids.iter().filter_map(|id| chat::message(conversation, id)).filter(fits).collect();
    list.sort_by_key(|message| message.seq);
    list
}

/// In the place of the composer.
pub(super) fn bar(conversation: SharedString, Shared { picked, error, notice, .. }: Shared) -> impl IntoElement {
    let done = move || picked.set(None);
    // Android's back button, but not from under another page.
    let room = Route::Room(conversation.to_string());
    on_back_press(move || {
        let here = nav::is_on_top(&room);
        if here {
            done();
        }
        here
    });
    let (of, shut) = (conversation.clone(), conversation.clone());
    let list = computed(move || chosen(&of, picked));
    let any = move |fits: fn(&Message) -> bool| list.with(|list| !list.is_empty() && list.iter().all(fits));
    let busy = signal(false);
    let act = move |icon: &'static str, label: &'static str, on: Memo<bool>, run: Box<dyn Fn()>| {
        view()
            .style_when(move || !on.get(), |s| s.opacity(0.35))
            .child(ui::icon_button(icon, label, move || {
                if on.get_untracked() && !busy.get_untracked() {
                    run();
                }
            }))
    };
    let forward = {
        let conversation = conversation.clone();
        move || {
            let ids = list.with_untracked(|list| list.iter().map(|m| m.id.clone()).collect());
            done();
            nav::push(Route::Forward(conversation.to_string(), ids));
        }
    };
    let copy = move || {
        let words = list.with_untracked(|list| {
            list.iter().map(|m| m.body.to_string()).filter(|body| !body.is_empty()).collect::<Vec<_>>().join("\n")
        });
        drop(set_clipboard_text(words));
        notice.set(Some(tr!("Đã sao chép.")));
        done();
    };
    let recall = move || {
        let conversation = conversation.clone();
        let ids: Vec<String> = list.with_untracked(|list| list.iter().map(|m| m.id.clone()).collect());
        ui::attempt(busy, error, async move {
            if !ui::confirm(&tr!("Thu hồi {0} tin nhắn này với mọi người?", ids.len()), tr!("Thu hồi")).await {
                return Ok(());
            }
            for id in &ids {
                chat::recall(&conversation, id).await?;
            }
            let _ = picked.try_set(None);
            Ok(())
        });
    };
    view().pb_safe_area_plus(px(12.0)).child(
        strip(view())
            .flex_row()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .child(ui::icon_button(icons::X, tr!("Thôi chọn"), done))
            .child(
                text(move || tr!("{0} tin", list.with(Vec::len)))
                    .flex_1()
                    .text_size(px(16.0))
                    .text_color(move || theme().foreground),
            )
            .child(act(
                icons::COPY,
                tr!("Sao chép"),
                computed(move || list.with(|list| list.iter().any(|m| !m.body.is_empty()))),
                Box::new(copy),
            ))
            .child(act(
                icons::ARROW_BEND_UP_RIGHT,
                tr!("Chuyển tiếp"),
                computed(move || any(|m| !m.once) && !secret::is(&shut)),
                Box::new(forward),
            ))
            .child(act(
                icons::TRASH,
                tr!("Thu hồi"),
                computed(move || any(|m| m.sender_id == session::user_id())),
                Box::new(recall),
            )),
    )
}
