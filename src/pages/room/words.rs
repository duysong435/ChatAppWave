//! The words of a bubble: names stand out, links open, and a few emoji alone
//! are large.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::{
    chat::{
        self, Message,
        cards::{self, Card},
        words::{Piece, Style, address, cover, only_emoji, styled},
    },
    icons, invite, preview,
    language,
    stickers::pictures,
    ui,
};

pub(super) const STICKER: f32 = 140.0;

/// `alone`: nothing else is in the bubble.
pub(super) fn is_large(message: &Message) -> bool {
    !message.recalled
        && !message.forwarded
        && message.reply_to.is_none()
        && message.poll.is_none()
        && message.attachment.as_ref().map_or_else(
            || shown_sticker(message).is_some() || only_emoji(&message.body),
            |file| file.is_sticker() || file.is_round(),
        )
}

/// The sticker a message shows as (tracked); none for one whose picture could
/// not be fetched: its words show.
fn shown_sticker(message: &Message) -> Option<String> {
    message.sticker.as_ref().filter(|id| !message.recalled && pictures::shows(id)).map(ToString::to_string)
}

/// `hold`: what a long press on the bubble does. A link takes the presses on it,
/// so it has to be told.
pub(super) fn content(
    message: Memo<Option<Message>>,
    mine: Memo<bool>,
    large: Memo<bool>,
    hold: impl Fn() + Copy + 'static,
    error: Signal<Option<&'static str>>,
    is_secret: Memo<bool>,
) -> impl IntoElement {
    let recalled = move || message.with(|m| m.as_ref().is_some_and(|m| m.recalled));
    let color = move || match (recalled(), mine.get()) {
        (true, _) => theme().muted_foreground,
        (_, true) => ui::on_wave(),
        _ => theme().card_foreground,
    };
    // What is covered shows after a tap, until the message is out of sight.
    let uncovered = signal(false);
    // Empty while it is all plain.
    let parts = computed(move || {
        let parts = message.with(|m| {
            m.as_ref().filter(|m| !m.recalled && cards::of(&m.body).is_none()).map(|m| styled(&m.body, &chat::names_in(m))).unwrap_or_default()
        });
        if parts.iter().all(|part| matches!(part, (Style { bold: false, italic: false, strike: false, mono: false, secret: false }, Piece::Plain(_)))) { Vec::new() } else { parts }
    });
    let link = computed(move || {
        parts.with(|parts| {
            parts.iter().find_map(|(style, part)| match part {
                // Its card would tell what is covered.
                Piece::Link(link) if !style.secret || uncovered.get() => Some(address(link)),
                _ => None,
            })
        })
    });
    // One that could not be fetched before is asked for again.
    if let Some(id) = message.with_untracked(|m| m.as_ref().and_then(|m| m.sticker.clone())) {
        pictures::want(&id);
    }
    let shown_card = computed(move || {
        message.with(|m| m.as_ref().filter(|m| !m.recalled && m.poll.is_none() && m.attachment.is_none()).and_then(|m| cards::of(&m.body)))
    });
    let sticker = computed(move || message.with(|m| m.as_ref().and_then(shown_sticker)));
    let rich = move || {
        dynamic(move || {
            let mut line = text("").text_size(px(16.0)).text_color(color);
            for (style, part) in parts.get() {
                if style.secret && !uncovered.get() {
                    let (Piece::Plain(words) | Piece::Name(words) | Piece::Link(words)) = part;
                    line = line.child(
                        text(cover(&words)).on_press(move || uncovered.set(true)).on_long_press(hold),
                    );
                    continue;
                }
                let part = match part {
                    Piece::Plain(words) => text(words),
                    Piece::Name(name) => text(name).font_weight(FontWeight::BOLD),
                    Piece::Link(link) => {
                        let leads_to = address(&link);
                        text(link).underline().on_press(move || open(leads_to.clone(), error)).on_long_press(hold)
                    }
                };
                line = line.child(in_style(part, style));
            }
            line.into_element()
        })
    };
    view()
        .flex_shrink(1.0)
        .max_w_full()
        .child(
            when(move || sticker.with(Option::is_some), move || {
                dynamic(move || match sticker.get() {
                    Some(sticker) => view().label("Sticker").child(pictures::picture(&sticker, STICKER)).into_element(),
                    None => view().into_element(),
                })
            }),
        )
        .child(
            when(move || parts.with(|parts| !parts.is_empty()), rich).otherwise(move || {
                when(move || sticker.with(Option::is_none) && shown_card.with(Option::is_none), move || {
                text(move || {
                    if recalled() {
                        return tr!("Tin nhắn đã thu hồi").into();
                    }
                    message.with(|m| m.as_ref().map(|m| language::call(&m.body)).unwrap_or_default())
                })
                .text_size(move || if large.get() { px(44.0) } else { px(16.0) })
                .text_color(color)
                })
            }),
        )
        .child(dynamic(move || match shown_card.get() {
            Some(shown) => place_or_person(shown, color, hold, error).into_element(),
            None => view().into_element(),
        }))
        // The server is who looks at the page a link leads to.
        .child(when(move || !is_secret.get(), move || card(link, color, hold, error)))
}

fn place_or_person(
    shown: Card,
    color: impl Fn() -> AdaptiveColor + Copy + 'static,
    hold: impl Fn() + Copy + 'static,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let (icon, title, note, link) = match shown {
        Card::Place(place) => (icons::MAP_PIN_FILL, tr!("Vị trí").to_owned(), tr!("Mở bản đồ").to_owned(), cards::map(place)),
        Card::Person { name, username } => {
            (icons::IDENTIFICATION_CARD_FILL, name, format!("@{username}"), invite::link_to_person(&username))
        }
    };
    view()
        .role(AccessibilityRole::Link)
        .flex_row()
        .items_center()
        .gap_3()
        .py_1()
        .min_w(px(180.0))
        .active(|s| s.opacity(0.6))
        .on_press(move || open(link.clone(), error))
        .on_long_press(hold)
        .child(ui::icon(icon, 36.0).text_color(color))
        .child(
            view()
                .flex_shrink(1.0)
                .child(text(title).number_of_lines(2).text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD).text_color(color))
                .child(text(note).text_sm().number_of_lines(1).opacity(0.8).text_color(color)),
        )
}

fn in_style(mut words: Text, style: Style) -> Text {
    if style.bold {
        words = words.font_weight(FontWeight::BOLD);
    }
    if style.italic {
        words = words.italic();
    }
    if style.strike {
        words = words.line_through();
    }
    if style.mono {
        words = words.font_family("monospace");
    }
    words
}

/// What the first link leads to, once that is known.
fn card(
    link: Memo<Option<String>>,
    color: impl Fn() -> AdaptiveColor + Copy + 'static,
    hold: impl Fn() + Copy + 'static,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    effect(move || {
        if let Some(link) = link.get().filter(|link| invite::code_of(link).is_none()) {
            preview::want(link);
        }
    });
    let of = computed(move || link.with(|link| link.as_ref().and_then(|link| preview::of(link))));
    let said = move |what: fn(&preview::Preview) -> &str| {
        move || of.with(|of| of.as_ref().map(|of| what(of).to_owned()).unwrap_or_default())
    };
    when(
        move || of.with(Option::is_some),
        move || {
            view()
                .role(AccessibilityRole::Link)
                .mt_2()
                .pl_3()
                .border_l(px(2.0))
                .border_color(color)
                .active(|s| s.opacity(0.6))
                .on_press(move || {
                    if let Some(link) = link.get_untracked() {
                        open(link, error);
                    }
                })
                .on_long_press(hold)
                .child(text(said(|of| &of.host)).text_xs().opacity(0.75).text_color(color))
                .child(
                    text(said(|of| &of.title))
                        .text_sm()
                        .number_of_lines(2)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color),
                )
                .child(when(
                    move || of.with(|of| of.as_ref().is_some_and(|of| !of.description.is_empty())),
                    move || text(said(|of| &of.description)).text_sm().number_of_lines(3).opacity(0.85).text_color(color),
                ))
        },
    )
}

pub(in crate::pages) fn open(link: String, error: Signal<Option<&'static str>>) {
    if invite::open(&link) {
        return;
    }
    spawn(async move {
        if !open_url(link).await {
            let _ = error.try_set(Some(tr!("Không mở được liên kết này.")));
        }
    });
}
