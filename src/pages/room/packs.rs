//! The stickers of the panel: those sent last, then every pack at hand, in one
//! list under a strip that leads to each. A long press shows one large. Over
//! the message field: stickers like the emoji that is written.

use nsh_base::{button, theme};
use nsh_core::{
    color::rgba,
    element::{RevealOptions, ViewableItems},
    prelude::*,
};

use super::{actions::action, panel::HEIGHT};
use crate::{
    chat::words::only_emoji,
    icons,
    nav::{self, Route},
    stickers::{Pack, Sticker, basic, pictures, shelf},
    ui,
};

const TILE: f32 = 68.0;
/// With what is around a picture.
const CELL: f32 = TILE + 12.0;
const LARGE: f32 = 200.0;
/// As many as a strip over the field shows without scrolling far.
const SUGGESTED: usize = 20;

/// A sticker shown large, and the pack from the store it is in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Preview {
    sticker: Sticker,
    pack: Option<Pack>,
}

#[derive(Clone, Debug, PartialEq)]
struct Section {
    /// The id of a pack; none: those sent last.
    pack: Option<String>,
    title: String,
    stickers: Vec<Sticker>,
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Title(String),
    Stickers(Vec<Sticker>),
}

fn sections(recent: Vec<Sticker>, kept: Vec<Pack>) -> Vec<Section> {
    let recent = Section { pack: None, title: "Gần đây".to_owned(), stickers: recent };
    let packs = std::iter::once(basic::pack()).chain(kept);
    let packs = packs.map(|pack| Section { pack: Some(pack.id), title: pack.title, stickers: pack.stickers });
    std::iter::once(recent).chain(packs).filter(|section| !section.stickers.is_empty()).collect()
}

/// The rows of all sections, and the first of each.
fn lay_out(sections: &[Section], columns: usize) -> (Vec<Row>, Vec<usize>) {
    let (mut rows, mut starts) = (Vec::new(), Vec::new());
    for section in sections {
        starts.push(rows.len());
        rows.push(Row::Title(section.title.clone()));
        rows.extend(section.stickers.chunks(columns.max(1)).map(|row| Row::Stickers(row.to_vec())));
    }
    (rows, starts)
}

/// Which section the strip marks while the rows from `first` to `last` show.
/// The one that was `asked` for stays while it is in sight: the last ones
/// cannot come to the top.
fn section_at(starts: &[usize], first: usize, last: usize, asked: Option<usize>) -> usize {
    let seen = |at: usize| {
        let end = starts.get(at + 1).copied().unwrap_or(usize::MAX);
        starts.get(at).is_some_and(|start| *start <= last && first < end)
    };
    asked
        .filter(|at| seen(*at))
        .unwrap_or_else(|| starts.iter().rposition(|start| *start <= first).unwrap_or_default())
}

/// What is under the choice "Sticker" of the panel.
pub(super) fn packs(preview: Signal<Option<Preview>>, send: impl Fn(&Sticker) + Clone + 'static) -> impl IntoElement {
    // Another device may have added some.
    spawn(async {
        if let Err(problem) = shelf::refresh().await {
            log::warn!("the packs at hand may be old: {problem:?}");
        }
    });
    // Those sent last do not move under the finger that sends them.
    let recent = untracked(shelf::recent);
    let sections = computed(move || sections(recent.clone(), shelf::packs()));
    let columns = computed(|| {
        // The card is 12 from both edges.
        ((window().width.0 - 24.0) / CELL).floor().max(1.0) as usize
    });
    let rows = computed(move || sections.with(|sections| lay_out(sections, columns.get())));
    let list_of = element_ref();

    let marked = signal(0_usize);
    let asked = signal(None::<usize>);
    let strip = scroll().horizontal().flex_1().keyboard_taps(KeyboardTaps::Handled).child(
        view().flex_row().gap_1().child(each(
            move || sections.get().into_iter().enumerate().collect::<Vec<_>>(),
            |(_, section): &(usize, Section)| section.pack.clone(),
            {
                let list_of = list_of.clone();
                move |section, _| {
                    let at = computed(move || section.with(|(at, _)| *at));
                    let Section { pack, title, stickers } = section.get_untracked().1;
                    let picture = match (pack, stickers.first()) {
                        (Some(_), Some(sticker)) => pictures::picture(&sticker.id, 28.0).into_element(),
                        _ => ui::icon(icons::CLOCK, 24.0).text_color(move || theme().muted_foreground).into_element(),
                    };
                    let list_of = list_of.clone();
                    shelf_button(title, computed(move || marked.get() == at.get()), picture, move || {
                        let at = at.get_untracked();
                        let Some(row) = rows.with_untracked(|(_, starts)| starts.get(at).copied()) else {
                            return;
                        };
                        asked.set(Some(at));
                        marked.set(at);
                        list_of.scroll_to_index(row as u32, percentage(0.0), px(0.0), false);
                    })
                }
            },
        )),
    );
    let store = button()
        .accessibility_label("Kho sticker")
        .on_press(|| nav::push(Route::StickerStore))
        .size(px(44.0))
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.5))
        .child(ui::icon(icons::STOREFRONT, 24.0).text_color(move || theme().primary));

    let follow = move |shown: &ViewableItems| {
        let Some((first, last)) = shown.viewable else {
            return;
        };
        let before = asked.get_untracked();
        let at = rows.with_untracked(|(_, starts)| section_at(starts, first, last, before));
        if before != Some(at) {
            asked.set(None);
        }
        if marked.get_untracked() != at {
            marked.set(at);
        }
    };
    let row = move |at: Position| {
        let row = computed(move || rows.with(|(rows, _)| rows.get(at.index()).cloned()));
        let send = send.clone();
        dynamic(move || match row.get() {
            Some(Row::Title(title)) => text(title)
                .number_of_lines(1)
                .px_4()
                .pt_3()
                .pb_1()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground)
                .into_element(),
            Some(Row::Stickers(stickers)) => {
                let cells = stickers.into_iter().map(|sticker| cell(sticker, TILE, preview, send.clone()));
                // As wide as a full one, so that the last starts where the others do.
                let width = px(CELL * columns.get_untracked() as f32);
                view()
                    .items_center()
                    .child(view().w(width).flex_row().children(cells.collect::<Vec<_>>()))
                    .into_element()
            }
            None => view().into_element(),
        })
    };
    view()
        .h(px(HEIGHT))
        .child(view().flex_row().items_center().gap_1().px_3().pt_2().child(strip).child(store))
        .child(
            list(move || rows.with(|(rows, _)| rows.len()), row)
                .element_ref(&list_of)
                .estimated_item_size(px(CELL))
                .on_viewable_items_change(follow)
                .keyboard_taps(KeyboardTaps::Handled)
                .flex_1(),
        )
}

/// A sticker that a press sends, and a long press shows large.
fn cell(
    sticker: Sticker,
    side: f32,
    preview: Signal<Option<Preview>>,
    send: impl Fn(&Sticker) + 'static,
) -> AnyElement {
    let picture = pictures::picture(&sticker.id, side);
    let held = sticker.clone();
    // A button knows no long press.
    view()
        .role(AccessibilityRole::Button)
        .label(sticker.label())
        .p(px(6.0))
        .active(|s| s.opacity(0.5))
        .on_press(move || send(&sticker))
        .on_long_press(move || {
            haptic(Haptic::Impact(HapticImpact::Medium));
            dismiss_keyboard();
            let pack = untracked(shelf::packs).into_iter().find(|pack| pack.stickers.contains(&held));
            preview.set(Some(Preview { sticker: held.clone(), pack }));
        })
        .child(picture)
        .into_element()
}

/// Goes to the stickers sent last, or to a pack.
fn shelf_button(
    label: String,
    marked: Memo<bool>,
    picture: impl IntoElement,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    let frame = element_ref();
    let shown = frame.clone();
    effect(move || {
        if marked.get() {
            shown.reveal(RevealOptions::default());
        }
    });
    button()
        .element_ref(&frame)
        .accessibility_label(move || {
            Some(if marked.get() { format!("{label}, đang chọn").into() } else { label.clone() })
        })
        .on_press(on_press)
        .size(px(44.0))
        .rounded(px(14.0))
        .items_center()
        .justify_center()
        .bg(move || if marked.get() { theme().accent } else { AdaptiveColor::TRANSPARENT })
        .active(|s| s.opacity(0.5))
        .child(picture)
}

/// A sticker over the whole screen, while `preview` is set.
pub(super) fn large(preview: Signal<Option<Preview>>, send: impl Fn(&Sticker) + Clone + 'static) -> impl IntoElement {
    let close = move || preview.set(None);
    dynamic(move || {
        let Some(Preview { sticker, pack }) = preview.get() else {
            return view().into_element();
        };
        on_back_press(move || {
            close();
            true
        });
        let words = only_emoji(&sticker.words).then(|| text(sticker.words.clone()).text_size(px(32.0)));
        let picture = view().label("Sticker phóng to").child(pictures::picture(&sticker.id, LARGE));
        let send = send.clone();
        let send = action("Gửi sticker", false, move || {
            close();
            send(&sticker);
        });
        let look = pack.map(|pack| {
            action("Xem bộ sticker", false, move || {
                close();
                nav::push(Route::StickerPack(pack.clone()));
            })
        });
        overlay()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .gap_4()
            .child(
                view()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x0000_0099))
                    .role(AccessibilityRole::Button)
                    .label("Đóng")
                    .on_press(close),
            )
            .child(picture)
            .child(words)
            .child(
                view()
                    .w(px(220.0))
                    .py(px(6.0))
                    .rounded(px(24.0))
                    .bg(move || theme().card)
                    .overflow_hidden()
                    .child(send)
                    .child(look),
            )
            .into_element()
    })
}

/// Whether two are one emoji: not every keyboard writes how it looks (U+FE0F),
/// and skin is no matter here.
fn same_emoji(one: &str, other: &str) -> bool {
    let bare = |text: &str| text.trim().chars().filter(|c| !matches!(*c, '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')).collect::<String>();
    bare(one) == bare(other)
}

/// The stickers at hand that are like what is written; none unless that is an emoji.
fn like(written: &str) -> Vec<Sticker> {
    if !only_emoji(written) {
        return Vec::new();
    }
    let packs = shelf::packs().into_iter().chain([basic::pack()]).flat_map(|pack| pack.stickers);
    let mut found: Vec<Sticker> = Vec::new();
    for sticker in shelf::recent().into_iter().chain(packs) {
        if same_emoji(&sticker.words, written) && found.iter().all(|known| known.id != sticker.id) {
            found.push(sticker);
        }
    }
    found.truncate(SUGGESTED);
    found
}

/// Over the field: stickers to send in the place of the emoji written there.
pub(super) fn suggested(
    draft: Signal<String>,
    preview: Signal<Option<Preview>>,
    send: impl Fn(&Sticker) + Clone + 'static,
) -> impl IntoElement {
    let found = computed(move || draft.with(|draft| like(draft)));
    when(
        move || found.with(|found| !found.is_empty()),
        move || {
            let send = send.clone();
            super::strip(scroll()).horizontal().flex_grow(0.0).keyboard_taps(KeyboardTaps::Handled).child(
                view().flex_row().px_2().py_1().child(each(
                    move || found.get(),
                    |sticker: &Sticker| sticker.id.clone(),
                    move |sticker, _| {
                        let send = send.clone();
                        cell(sticker.get_untracked(), 56.0, preview, move |sticker| {
                            draft.set(String::new());
                            send(sticker);
                        })
                    },
                )),
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(count: usize) -> Vec<Sticker> {
        (0..count).map(|n| Sticker { id: n.to_string(), words: "🦊".to_owned() }).collect()
    }

    #[test]
    fn packs_follow_each_other_under_their_titles() {
        let kept = Pack { id: "p1".to_owned(), title: "Động vật".to_owned(), stickers: some(5), ..Pack::default() };
        let all = sections(Vec::new(), vec![kept.clone()]);
        assert_eq!(all.iter().map(|section| &*section.title).collect::<Vec<_>>(), ["Cơ bản", "Động vật"]);
        let all = sections(some(1), vec![kept]);
        // 1, 30 and 5 stickers, 4 in a row.
        let (rows, starts) = lay_out(&all, 4);
        assert_eq!((rows.len(), &starts[..]), (3 + 1 + 8 + 2, &[0, 2, 11][..]));
        assert_eq!(rows[11], Row::Title("Động vật".to_owned()));
        assert_eq!(rows[13], Row::Stickers(some(5)[4..].to_vec()));
    }

    #[test]
    fn the_strip_marks_what_is_on_top_or_was_asked_for() {
        let starts = [0, 2, 11];
        assert_eq!(section_at(&starts, 0, 3, None), 0);
        assert_eq!(section_at(&starts, 2, 5, None), 1);
        // The last one is in sight, but cannot come to the top.
        assert_eq!(section_at(&starts, 9, 12, None), 1);
        assert_eq!(section_at(&starts, 9, 12, Some(2)), 2);
        assert_eq!(section_at(&starts, 5, 8, Some(2)), 1);
        assert_eq!(section_at(&starts, 5, 8, Some(7)), 1);
    }

    #[test]
    fn an_emoji_is_the_same_however_it_is_written() {
        assert!(same_emoji("❤️", "❤") && same_emoji("👍🏽 ", "👍"));
        assert!(!same_emoji("❤", "💔"));
    }
}
