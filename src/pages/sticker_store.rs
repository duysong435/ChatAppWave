//! The store of stickers: every pack on the server, those the user keeps or
//! shared, and what is in one.

use std::time::Duration;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::room::words;
use crate::{
    icons,
    nav::{self, Route},
    report, session,
    stickers::{
        Pack,
        credits::{self, Credit, License},
        pictures, shelf,
    },
    supabase::{
        ApiError,
        stickers::{self, PAGE, Which},
    },
    ui,
};

/// How many of a pack show in the list.
const SAMPLES: usize = 5;

/// How often the user's own packs changed, for the lists on other pages.
#[derive(Clone, Copy, Default)]
struct Changes(u32);

pub(super) fn changed() {
    global::<Changes>().update(|changes| changes.0 += 1);
}

pub(crate) fn sticker_store() -> NavPage {
    let which = signal(Which::All);
    let query = signal(String::new());
    let found = signal(None::<Vec<Pack>>);
    let more = signal(false);
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let again = signal(0_u32);

    let wanted = computed(move || query.with(|query| query.trim().to_owned()));
    // A rerun cancels the search before it.
    effect(move || {
        let (which, wanted) = (which.get(), wanted.get());
        let _ = (again.get(), global::<Changes>().get());
        found.set(None);
        more.set(false);
        error.set(None);
        spawn(async move {
            if which == Which::Kept {
                // Those are on the device, and only brought up to date.
                if let Err(problem) = shelf::refresh().await {
                    let _ = error.try_set(Some(problem.message()));
                }
                return;
            }
            if !wanted.is_empty() {
                timer(Duration::from_millis(300)).await;
            }
            match packs(which, &wanted, 0).await {
                Ok(list) => {
                    more.set(which == Which::All && list.len() == PAGE);
                    found.set(Some(list));
                }
                Err(problem) => error.set(Some(problem.message())),
            }
        });
    });
    let further = move || {
        let known = found.with_untracked(|found| found.as_ref().map_or(0, Vec::len));
        ui::attempt(busy, error, async move {
            let list = packs(Which::All, &wanted.get_untracked(), known).await?;
            let _ = more.try_set(list.len() == PAGE);
            let mut all = found.try_get().flatten().unwrap_or_default();
            // Packs change places as people keep them.
            for pack in list {
                if all.iter().all(|known| known.id != pack.id) {
                    all.push(pack);
                }
            }
            let _ = found.try_set(Some(all));
            Ok(())
        });
    };
    let shown = computed(move || {
        if which.get() == Which::Kept {
            let query = wanted.with(|wanted| super::chats::plain(wanted));
            let fits = |pack: &Pack| super::chats::plain(&pack.title).contains(&query);
            return Some(shelf::packs().into_iter().filter(fits).collect());
        }
        found.get()
    });
    let none = move || match which.get() {
        _ if !wanted.with(String::is_empty) => tr!("Không tìm thấy bộ nào."),
        Which::All => tr!("Kho chưa có bộ nào."),
        Which::Kept => tr!("Bạn chưa tải bộ nào. Bộ đã tải hiện trong bảng sticker khi nhắn tin."),
        Which::Mine => tr!("Bạn chưa đăng bộ nào."),
    };
    let choice = move |label: &'static str, of: Which| ui::chip(label, move || which.get() == of, move || which.set(of));

    ui::titled_page("Kho sticker").child(ui::grouped_body(
        view()
            .child(ui::search_field(tr!("Tìm bộ sticker"), query))
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .child(choice(tr!("Tất cả"), Which::All))
                    .child(choice(tr!("Đã tải"), Which::Kept))
                    .child(choice(tr!("Của tôi"), Which::Mine)),
            )
            .child(ui::card().child(ui::setting(
                icons::PLUS,
                ui::tile::TEAL,
                tr!("Đăng bộ sticker của bạn"),
                || tr!("Từ sticker bạn tạo hoặc ảnh trong máy").to_owned(),
                || nav::push(Route::NewPack),
            )))
            .child(ui::error_line(error))
            .child(when(
                move || error.with(Option::is_some) && shown.with(Option::is_none),
                move || view().items_center().child(ui::text_button(tr!("Thử lại"), move || again.update(|again| *again += 1))),
            ))
            .child(when(
                move || error.with(Option::is_none) && shown.with(Option::is_none),
                || ui::hint(tr!("Đang tải…")),
            ))
            .child(when(move || shown.with(|shown| shown.as_ref().is_some_and(Vec::is_empty)), move || ui::hint(none)))
            .child(each(
                move || shown.get().unwrap_or_default(),
                |pack: &Pack| pack.id.clone(),
                move |pack, _| row(pack.get_untracked(), error),
            ))
            .child(when(more, move || {
                view().items_center().child(ui::text_button(
                    move || if busy.get() { tr!("Đang tải…") } else { tr!("Xem thêm") },
                    further,
                ))
            })),
    ))
}

async fn packs(which: Which, query: &str, offset: usize) -> Result<Vec<Pack>, ApiError> {
    stickers::packs(&session::token().await?, which, query, offset).await
}

/// Who made a pack, and how many are in it.
fn about(pack: &Pack) -> String {
    let author = pack.author.as_deref().unwrap_or("Wave");
    tr!("{author} · {0} sticker", pack.stickers.len(), author)
}

fn row(pack: Pack, error: Signal<Option<&'static str>>) -> impl IntoElement {
    let samples = pack.stickers.iter().take(SAMPLES).map(|sticker| pictures::picture(&sticker.id, 44.0));
    let samples = view().flex_row().gap_1().overflow_hidden().children(samples.map(IntoElement::into_element).collect::<Vec<_>>());
    let opened = pack.clone();
    ui::card()
        .flex_row()
        .items_center()
        .gap_2()
        .pr_4()
        .child(
            button()
                .accessibility_label(tr!("Bộ {0}", pack.title))
                .on_press(move || {
                    dismiss_keyboard();
                    nav::push(Route::StickerPack(opened.clone()));
                })
                .flex_1()
                .min_w(px(0.0))
                .gap_2()
                .pl_4()
                .py_3()
                .active(|s| s.opacity(0.6))
                .child(
                    view()
                        .child(
                            text(pack.title.clone())
                                .number_of_lines(1)
                                .text_size(px(17.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().card_foreground),
                        )
                        .child(ui::hint(about(&pack)).number_of_lines(1)),
                )
                .child(samples)
                .child(pack.hidden.then(|| ui::hint(tr!(HIDDEN)))),
        )
        .child(toggle(pack, error))
}

const HIDDEN: &str = "Đang bị ẩn vì có người báo cáo.";

fn toggle(pack: Pack, error: Signal<Option<&'static str>>) -> impl IntoElement {
    let busy = signal(false);
    let (id, title) = (pack.id.clone(), pack.title.clone());
    let has = computed(move || shelf::has(&id));
    let word = move || match (busy.get(), has.get()) {
        (true, _) => tr!("Đợi…"),
        (_, true) => tr!("Bỏ"),
        _ => tr!("Tải về"),
    };
    button()
        .accessibility_label(move || Some(tr!("{0} bộ {title}", if has.get() { tr!("Bỏ") } else { tr!("Tải") }, title).into()))
        .on_press(move || {
            let (pack, had) = (pack.clone(), has.get_untracked());
            ui::attempt(busy, error, async move {
                if had { shelf::take_away(&pack.id).await } else { shelf::add(&pack).await }
            });
        })
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .min_w(px(72.0))
        .min_h(px(40.0))
        .px(px(14.0))
        .rounded(px(20.0))
        .bg(move || if has.get() { theme().muted } else { theme().primary })
        .active(|s| s.opacity(0.6))
        .child(text(word).text_sm().font_weight(FontWeight::SEMIBOLD).text_color(
            move || if has.get() { theme().foreground } else { theme().primary_foreground },
        ))
}

/// What is in a pack.
pub(crate) fn sticker_pack(pack: Pack) -> NavPage {
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let shown = pack.stickers.iter().map(|sticker| {
        view().p(px(6.0)).label(sticker.label()).child(pictures::picture(&sticker.id, 72.0)).into_element()
    });
    let shown = shown.collect::<Vec<_>>();
    let mine = pack.author_id.as_ref().is_some_and(|author| *author == session::user_id());
    let id = pack.id.clone();
    let has = computed(move || shelf::has(&id));

    let (added, taken) = (pack.clone(), pack.id.clone());
    let add = move || {
        let pack = added.clone();
        ui::attempt(busy, error, async move { shelf::add(&pack).await });
    };
    let take_away = move || {
        let id = taken.clone();
        ui::attempt(busy, error, async move { shelf::take_away(&id).await });
    };
    let unshared = pack.id.clone();
    let unshare = move || {
        let id = unshared.clone();
        ui::attempt(busy, error, async move {
            let question = tr!("Gỡ bộ này khỏi kho? Ai đã tải vẫn giữ, và tin nhắn đã gửi vẫn hiện sticker.");
            if ui::confirm(question, tr!("Gỡ")).await {
                stickers::unshare(&session::token().await?, &id).await?;
                changed();
                nav::pop();
            }
            Ok(())
        });
    };
    let (reported, author) = (pack.id.clone(), pack.author_id.clone());
    let report = move || {
        let (id, author) = (reported.clone(), author.clone().unwrap_or_default());
        ui::attempt(busy, error, async move { report::ask_pack(&author, &id).await });
    };

    ui::titled_page(tr!("Bộ sticker")).child(ui::grouped_body(
        view()
            .child(
                view()
                    .child(
                        text(pack.title.clone())
                            .text_size(px(24.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(ui::hint(about(&pack))),
            )
            .child(pack.hidden.then(|| ui::hint(tr!(HIDDEN))))
            .child(ui::card().flex_row().flex_wrap().justify_center().py_3().children(shown))
            .child(ui::error_line(error))
            .child(progress(pack.clone(), has))
            .child(
                when(
                    move || has.get(),
                    move || ui::danger_button(tr!("Bỏ khỏi bảng sticker"), move || !busy.get(), take_away.clone()),
                )
                .otherwise(move || ui::primary_button(tr!("Tải về"), move || !busy.get(), add.clone())),
            )
            .child(mine.then(|| view().items_center().child(ui::text_button(tr!("Gỡ khỏi kho"), unshare))))
            .child(
                (!mine && pack.author_id.is_some())
                    .then(|| view().items_center().child(ui::text_button(tr!("Báo cáo bộ này"), report))),
            )
            .child(credits::of(&pack).map(|credit| credit_card(credit, error))),
    ))
}

/// How far a pack that was added is on the device.
fn progress(pack: Pack, has: Memo<bool>) -> impl IntoElement {
    let all = pack.stickers.len();
    let again = pack.clone();
    let here = computed(move || pictures::here(&pack));
    let missing = move || has.get() && here.get().0 < all;
    when(missing, move || {
        let again = again.clone();
        when(
            move || here.get().1,
            move || {
                let again = again.clone();
                view()
                    .items_center()
                    .child(ui::hint(tr!("Một số hình chưa tải được.")))
                    .child(ui::text_button(tr!("Tải lại"), move || pictures::want_all(&again)))
            },
        )
        .otherwise(move || ui::hint(move || tr!("Đang tải {0}/{all}…", here.get().0, all)))
    })
}

/// Who made the pictures, and what they let others do with them.
fn credit_card(credit: &'static Credit, error: Signal<Option<&'static str>>) -> impl IntoElement {
    let whole = signal(false);
    let (name, words) = match credit.license {
        License::At(name, _) => (name, ""),
        License::Whole(name, words) => (name, words),
    };
    let license = move || match credit.license {
        License::At(_, address) => words::open(address.to_owned(), error),
        License::Whole(..) => whole.update(|whole| *whole = !*whole),
    };
    view()
        .gap_1()
        .child(ui::hint(tr!("{0}. Giấy phép {name}. Wave đã cắt, đổi cỡ và nén lại hình.", tr!(credit.by), name)))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(ui::text_button(tr!("Nguồn hình"), move || words::open(credit.source.to_owned(), error)))
                .child(ui::text_button(tr!("Giấy phép"), license)),
        )
        .child(when(whole, move || ui::hint(flowing(words))))
}

/// A text whose lines were broken for a wider page, by paragraphs.
fn flowing(words: &str) -> String {
    let lines = words.lines().map(str::trim).collect::<Vec<_>>();
    let paragraphs = lines.split(|line| line.is_empty()).filter(|lines| !lines.is_empty());
    paragraphs.map(|lines| lines.join(" ")).collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_license_flows_by_paragraphs() {
        assert_eq!(super::flowing("\n  MIT\r\n\r\n\n  To use,\n  copy\n"), "MIT\n\nTo use, copy");
    }
}
