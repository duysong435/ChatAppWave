//! Over the message field: people to name, and quick messages. Under it, in the place of the
//! keyboard: stickers, and emoji to send large.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::packs::{self, Preview};
use crate::{
    chat::{
        self,
        words::{self, EVERYONE},
    },
    icons, media,
    language,
    nav::{self, Route},
    pages::{chats::plain, quick::row},
    quick,
    stickers::{Sticker, own},
    supabase::quick::Quick,
    ui,
};

/// About a keyboard's.
pub(super) const HEIGHT: f32 = 270.0;
const TILE: f32 = 68.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    /// The stickers the user made.
    Own,
    Stickers,
    Emoji,
}

/// Also what a message can be given: the server knows them.
pub(in crate::pages) const EMOJI: [&str; 48] = [
    "😀", "😂", "🤣", "😊", "😍", "🥰", "😘", "😎", "🤩", "🥳", "😇", "🤔", "🙄", "😴", "😋", "😜", "😢", "😭", "😤",
    "😡", "😱", "🥶", "🤒", "🤗", "👍", "👎", "👏", "🙏", "💪", "👌", "✌️", "🤝", "❤️", "💔", "🔥", "🎉", "🎂", "🌹",
    "⭐", "💯", "✅", "❌", "☕", "🍻", "🍜", "⚽", "🚗", "🏖️",
];

/// The people whose name begins as the user writes after an "@".
pub(super) fn people(conversation: SharedString, draft: Signal<String>) -> impl IntoElement {
    let fitting = computed(move || {
        let Some(begun) = draft.with(|draft| words::naming(draft).map(plain)) else {
            return Vec::new();
        };
        let people = chat::nameable(&conversation);
        // Everybody is more than one.
        let everyone = (people.len() > 1).then(|| (String::new(), language::either(EVERYONE[0], EVERYONE[1]).to_owned()));
        let fits = |name: &str| {
            let name = plain(name);
            name.starts_with(&begun) || name.contains(&format!(" {begun}"))
        };
        people.into_iter().chain(everyone).filter(|(_, name)| fits(name)).collect::<Vec<_>>()
    });
    when(
        move || fitting.with(|fitting| !fitting.is_empty()),
        move || {
            super::strip(scroll())
                .max_h(px(220.0))
                .keyboard_taps(KeyboardTaps::Handled)
                .child(each(
                    move || fitting.get(),
                    |(user, _): &(String, String)| user.clone(),
                    move |person, _| {
                        let (user, name) = person.get_untracked();
                        let (shown, chosen) = (name.clone(), name.clone());
                        button()
                            .accessibility_label(tr!("Nhắc {name}", name))
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_2()
                            .active(|s| s.bg(move || theme().muted))
                            .on_press(move || {
                                let written = words::complete(&draft.get_untracked(), &chosen);
                                draft.set(written);
                            })
                            .child(ui::avatar(
                                move || shown.clone(),
                                move || Some(user.clone()).filter(|user| !user.is_empty()),
                            ))
                            .child(text(name).text_size(px(16.0)).text_color(move || theme().foreground))
                    },
                ))
        },
    )
}

/// The quick messages whose name begins as the user writes after a "/".
pub(super) fn quick(draft: Signal<String>) -> impl IntoElement {
    let begun = computed(move || draft.with(|draft| quick::begun(draft)));
    effect(move || {
        // Fetched when they are first asked for.
        if begun.with(Option::is_some) && untracked(quick::all).is_none() {
            spawn(async {
                if let Err(error) = quick::refresh().await {
                    log::warn!("the quick messages are not known: {error:?}");
                }
            });
        }
    });
    let fitting = computed(move || {
        let Some(begun) = begun.get() else {
            return Vec::new();
        };
        let mut all = quick::all().unwrap_or_default();
        all.retain(|quick| plain(&quick.name).starts_with(&plain(&begun)));
        all
    });
    let none = computed(move || {
        begun.with(|begun| begun.as_deref() == Some("")) && quick::all().is_some_and(|all| all.is_empty())
    });
    view()
        .child(when(none, || {
            super::strip(view()).px_2().child(ui::text_button(tr!("Tạo tin nhắn nhanh"), || nav::push(Route::QuickMessage(None))))
        }))
        .child(when(
            move || fitting.with(|fitting| !fitting.is_empty()),
            move || {
                super::strip(scroll())
                    .max_h(px(220.0))
                    .keyboard_taps(KeyboardTaps::Handled)
                    .child(each(
                        move || fitting.get(),
                        |quick: &Quick| quick.name.clone(),
                        move |quick, _| {
                            let quick = quick.get_untracked();
                            let body = quick.body.clone();
                            row(&quick, move || draft.set(body.clone()))
                        },
                    ))
            },
        ))
}

/// Stickers and emoji, each of which is a message.
pub(super) fn emoji(
    tab: Signal<Tab>,
    is_secret: Memo<bool>,
    error: Signal<Option<&'static str>>,
    preview: Signal<Option<Preview>>,
    send: impl Fn(&'static str) + Clone + 'static,
    send_sticker: impl Fn(&Sticker) + Clone + 'static,
    send_own: impl Fn(&str) + Clone + 'static,
) -> impl IntoElement {
    if is_secret.get_untracked() {
        tab.set(Tab::Emoji);
    }
    let choice = move |label: &'static str, of: Tab| ui::chip(label, move || tab.get() == of, move || tab.set(of));
    let card = super::strip(view())
        .child(
            view()
                .flex_row()
                .gap_2()
                .px_3()
                .pt_3()
                // The server would know which sticker it is.
                .child(when(move || !is_secret.get(), move || {
                    view().flex_row().gap_2().child(choice(tr!("Của tôi"), Tab::Own)).child(choice("Sticker", Tab::Stickers))
                }))
                .child(choice("Emoji", Tab::Emoji)),
        )
        .child(dynamic(move || match tab.get() {
            Tab::Own => own_pictures(error, send_own.clone()).into_element(),
            Tab::Stickers => packs::packs(preview, send_sticker.clone()).into_element(),
            Tab::Emoji => faces(send.clone()).into_element(),
        }));
    view().pb_safe_area_plus(px(10.0)).child(card)
}

/// What the user made, after the way to make another.
fn own_pictures(error: Signal<Option<&'static str>>, send: impl Fn(&str) + Clone + 'static) -> impl IntoElement {
    let failed = signal(false);
    let load = move || {
        failed.set(false);
        spawn(async move {
            if let Err(problem) = own::refresh().await {
                log::warn!("the user's stickers are not known: {problem:?}");
                let _ = failed.try_set(true);
            }
        });
    };
    load();
    let add = button()
        .accessibility_label(tr!("Tạo sticker"))
        .on_press(|| nav::push(Route::NewSticker))
        .p(px(6.0))
        .active(|s| s.opacity(0.5))
        .child(
            view()
                .size(px(TILE))
                .rounded(px(20.0))
                .items_center()
                .justify_center()
                .bg(move || theme().accent)
                .child(ui::icon(icons::PLUS, 28.0).text_color(move || theme().primary)),
        );
    let none = move || own::all().is_none_or(|own| own.is_empty());
    let state = move || match own::all() {
        None if failed.get() => tr!("Không tải được sticker của bạn."),
        None => tr!("Đang tải…"),
        Some(own) if own.is_empty() => tr!("Chạm dấu cộng để tạo sticker từ ảnh của bạn."),
        Some(_) => tr!("Nhấn giữ sticker để xóa."),
    };
    scroll().h(px(HEIGHT)).keyboard_taps(KeyboardTaps::Handled).child(
        view()
            .py_2()
            .child(
                view().flex_row().flex_wrap().px_2().child(add).child(each(
                    move || own::all().unwrap_or_default(),
                    |id: &String| id.clone(),
                    move |id, _| own_picture(id.get_untracked(), error, send.clone()),
                )),
            )
            .child(view().px_4().pt_1().child(ui::hint(state)))
            .child(when(
                move || none() && failed.get(),
                move || view().items_start().px_2().child(ui::text_button(tr!("Thử lại"), load)),
            )),
    )
}

fn own_picture(id: String, error: Signal<Option<&'static str>>, send: impl Fn(&str) + 'static) -> impl IntoElement {
    let picture = own::picture(&id);
    media::want(&picture);
    let of = picture.clone();
    let path = computed(move || if let media::File::Here(path) = media::file(&of) { Some(path) } else { None });
    let removed = id.clone();
    // A button knows no long press.
    view()
        .role(AccessibilityRole::Button)
        .label(tr!("Sticker của tôi"))
        .p(px(6.0))
        .active(|s| s.opacity(0.5))
        .on_press(move || {
            // One that is not here yet would be sent unseen.
            if path.with_untracked(Option::is_some) {
                send(&id);
            } else {
                media::want_again(&picture);
            }
        })
        .on_long_press(move || {
            haptic(Haptic::Impact(HapticImpact::Medium));
            let id = removed.clone();
            spawn(async move {
                if ui::confirm(tr!("Xóa sticker này? Tin nhắn đã gửi vẫn giữ sticker."), tr!("Xóa")).await
                    && let Err(problem) = own::remove(&id).await
                {
                    let _ = error.try_set(Some(problem.message()));
                }
            });
        })
        .child(
            view().size(px(TILE)).rounded(px(20.0)).bg(move || {
                if path.with(Option::is_some) { AdaptiveColor::TRANSPARENT } else { theme().accent }
            })
            .child(when(
                move || path.with(Option::is_some),
                move || image(move || path.get().unwrap_or_default()).size(px(TILE)),
            )),
        )
}

fn faces(send: impl Fn(&'static str) + Clone + 'static) -> impl IntoElement {
    let faces = EMOJI.map(|emoji| {
        let send = send.clone();
        button()
            .on_press(move || send(emoji))
            .size(px(56.0))
            .items_center()
            .justify_center()
            .active(|s| s.opacity(0.5))
            .child(text(emoji).text_size(px(36.0)))
    });
    scroll()
        .h(px(HEIGHT))
        .keyboard_taps(KeyboardTaps::Handled)
        .child(view().flex_row().flex_wrap().justify_center().py_2().children(faces))
}
