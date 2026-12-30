//! Over the message field: people to name. Under it, in the place of the
//! keyboard: stickers, and emoji to send large.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::{
    chat::{
        self,
        words::{self, EVERYONE},
    },
    icons, media,
    nav::{self, Route},
    pages::chats::plain,
    stickers::{Pack, Sticker, basic, own, pictures, shelf},
    ui,
};

/// About a keyboard's.
const HEIGHT: f32 = 270.0;
const TILE: f32 = 68.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    /// The stickers the user made.
    Own,
    Stickers,
    Emoji,
}

const EMOJI: [&str; 48] = [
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
        let everyone = (people.len() > 1).then(|| (String::new(), EVERYONE.to_owned()));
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
                            .accessibility_label(format!("Nhắc {name}"))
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

/// Stickers and emoji, each of which is a message.
pub(super) fn emoji(
    tab: Signal<Tab>,
    error: Signal<Option<&'static str>>,
    send: impl Fn(&'static str) + Clone + 'static,
    send_sticker: impl Fn(&Sticker) + Clone + 'static,
    send_own: impl Fn(&str) + Clone + 'static,
) -> impl IntoElement {
    let choice = move |label: &'static str, of: Tab| ui::chip(label, move || tab.get() == of, move || tab.set(of));
    let card = super::strip(view())
        .child(
            view()
                .flex_row()
                .gap_2()
                .px_3()
                .pt_3()
                .child(choice("Của tôi", Tab::Own))
                .child(choice("Sticker", Tab::Stickers))
                .child(choice("Emoji", Tab::Emoji)),
        )
        .child(dynamic(move || match tab.get() {
            Tab::Own => own_pictures(error, send_own.clone()).into_element(),
            Tab::Stickers => packs(send_sticker.clone()).into_element(),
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
        .accessibility_label("Tạo sticker")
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
        None if failed.get() => "Không tải được sticker của bạn.",
        None => "Đang tải…",
        Some(own) if own.is_empty() => "Chạm dấu cộng để tạo sticker từ ảnh của bạn.",
        Some(_) => "Nhấn giữ sticker để xóa.",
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
                move || view().items_start().px_2().child(ui::text_button("Thử lại", load)),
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
        .label("Sticker của tôi")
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
                if ui::confirm("Xóa sticker này? Tin nhắn đã gửi vẫn giữ sticker.", "Xóa").await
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

/// The stickers sent last or a pack, under the way to each of them.
fn packs(send: impl Fn(&Sticker) + Clone + 'static) -> impl IntoElement {
    // Another device may have added some.
    spawn(async {
        if let Err(problem) = shelf::refresh().await {
            log::warn!("the packs at hand may be old: {problem:?}");
        }
    });
    // The id of a pack; none: those sent last.
    let shown = signal(untracked(shelf::recent).is_empty().then(|| basic::ID.to_owned()));
    let strip = scroll().horizontal().flex_1().keyboard_taps(KeyboardTaps::Handled).child(
        view()
            .flex_row()
            .gap_1()
            .child(when(
                || !shelf::recent().is_empty(),
                move || {
                    let clock = ui::icon(icons::CLOCK, 24.0).text_color(move || theme().muted_foreground);
                    shelf_button("Gần đây", shown, None, clock)
                },
            ))
            .child(each(
                || std::iter::once(basic::pack()).chain(shelf::packs()).collect::<Vec<_>>(),
                |pack: &Pack| pack.id.clone(),
                move |pack, _| {
                    let pack = pack.get_untracked();
                    let first = pack.stickers.first().map(|sticker| pictures::picture(&sticker.id, 28.0));
                    shelf_button(pack.title, shown, Some(pack.id), view().child(first))
                },
            )),
    );
    // A pack that was taken away meanwhile leaves its place to the first.
    let chosen = computed(move || {
        let id = shown.get()?;
        Some(shelf::packs().into_iter().find(|pack| pack.id == id).unwrap_or_else(basic::pack))
    });
    let store = button()
        .accessibility_label("Kho sticker")
        .on_press(|| nav::push(Route::StickerStore))
        .size(px(44.0))
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.5))
        .child(ui::icon(icons::STOREFRONT, 24.0).text_color(move || theme().primary));
    view()
        .h(px(HEIGHT))
        .child(view().flex_row().items_center().gap_1().px_3().pt_2().child(strip).child(store))
        .child(dynamic(move || {
            // Those sent last do not move under the finger that sends them.
            let stickers = match chosen.get() {
                Some(pack) => pack.stickers,
                None => untracked(shelf::recent),
            };
            let pictures = stickers.into_iter().map(|sticker| {
                let send = send.clone();
                let picture = pictures::picture(&sticker.id, TILE);
                button()
                    .accessibility_label(sticker.label())
                    .on_press(move || {
                        shelf::sent(&sticker);
                        send(&sticker);
                    })
                    .p(px(6.0))
                    .active(|s| s.opacity(0.5))
                    .child(picture)
                    .into_element()
            });
            scroll()
                .flex_1()
                .keyboard_taps(KeyboardTaps::Handled)
                .child(view().flex_row().flex_wrap().justify_center().py_2().children(pictures.collect::<Vec<_>>()))
        }))
}

/// Shows a pack, or the stickers sent last, in the panel.
fn shelf_button(
    label: impl Into<SharedString>,
    shown: Signal<Option<String>>,
    of: Option<String>,
    picture: impl IntoElement,
) -> impl IntoElement {
    let label = label.into();
    let to = of.clone();
    let chosen = computed(move || shown.with(|shown| *shown == of));
    button()
        .accessibility_label(move || {
            Some(if chosen.get() { format!("{label}, đang chọn").into() } else { label.clone() })
        })
        .on_press(move || shown.set(to.clone()))
        .size(px(44.0))
        .rounded(px(14.0))
        .items_center()
        .justify_center()
        .bg(move || if chosen.get() { theme().accent } else { AdaptiveColor::TRANSPARENT })
        .active(|s| s.opacity(0.5))
        .child(picture)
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
