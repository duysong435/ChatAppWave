//! Moments: the faces over the feed that lead to them, and the page that shows
//! those of one person one after the other.

mod viewers;
mod write;

use std::time::Duration;

pub(crate) use viewers::viewers;
pub(crate) use write::write_moment;

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::{
    account::me,
    wall::{chat_with, name_of},
};
use crate::{
    icons,
    look::LOOKS,
    media::{self, File},
    moments,
    nav::{self, Route},
    report, session,
    supabase::moments::Moment,
    ui,
};

/// How long one shows, and how often the bar over it moves.
const SHOWN: f32 = 6.0;
const STEP: f32 = 0.1;

/// The faces of the user and of the friends who have moments.
pub(super) fn faces() -> impl IntoElement {
    let mine = computed(|| !moments::of(&session::user_id()).is_empty());
    let me = session::user_id();
    scroll().horizontal().flex_grow(0.0).child(
        view()
            .flex_row()
            .gap_3()
            .child(face(|| tr!("Thêm mới").to_owned(), me.clone(), || false, true, || nav::push(Route::WriteMoment)))
            .child(when(mine, move || {
                let of = me.clone();
                face(|| tr!("Của bạn").to_owned(), me.clone(), || false, false, move || {
                    nav::push(Route::Moments(of.clone()));
                })
            }))
            .child(each(
                moments::friends,
                |(user, _)| user.clone(),
                |one, _| {
                    let (user, _) = one.get_untracked();
                    let (named, of) = (user.clone(), user.clone());
                    face(move || name_of(&named), user, move || one.get().1, false, move || {
                        nav::push(Route::Moments(of.clone()));
                    })
                },
            )),
    )
}

/// One face with a name under it; a ring in color says that something is new.
fn face(
    name: impl Fn() -> String + Clone + 'static,
    user: String,
    new: impl Fn() -> bool + 'static,
    adds: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let new = computed(new);
    let (label, shown) = (name.clone(), name.clone());
    // The initial is of who it is, not of what is under it.
    let own = user == session::user_id();
    let initial = move || if own { me::name() } else { name() };
    button()
        .on_press(on_press)
        .accessibility_label(move || {
            let news = if new.get() { tr!(", có khoảnh khắc mới") } else { "" };
            Some(SharedString::from(tr!("Khoảnh khắc: {0}{news}", label(), news)))
        })
        .w(px(72.0))
        .items_center()
        .gap(px(6.0))
        .active(|s| s.opacity(0.6))
        .child(
            view()
                .p(px(3.0))
                .rounded(px(26.0))
                .border_2()
                .border_color(move || match (adds, new.get()) {
                    (true, _) => AdaptiveColor::TRANSPARENT,
                    (_, true) => theme().primary,
                    _ => theme().border,
                })
                .child(ui::small_avatar(initial, move || Some(user.clone()), 58.0))
                .child(adds.then(|| {
                    view()
                        .absolute()
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .size(px(24.0))
                        .rounded(px(12.0))
                        .items_center()
                        .justify_center()
                        .bg(move || theme().primary)
                        .child(ui::icon(icons::PLUS, 15.0).text_color(move || theme().primary_foreground))
                })),
        )
        .child(
            text(shown).number_of_lines(1).text_xs().text_color(move || {
                if new.get() { theme().foreground } else { theme().muted_foreground }
            }),
        )
}

pub(crate) fn shown(user: String) -> NavPage {
    let mine = user == session::user_id();
    let title = if mine { tr!("Khoảnh khắc của bạn").to_owned() } else { untracked(|| name_of(&user)) };
    let all = computed(move || moments::of(&user));
    // From the first that is new, or from the start.
    let first = all.with_untracked(|all| all.iter().position(|one| !one.seen).unwrap_or(0));
    let (at, gone) = (signal(first), signal(0.0_f32));
    let now = computed(move || all.with(|all| all.get(at.get()).cloned()));
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let go = move |to: usize| {
        batch(|| {
            at.set(to);
            gone.set(0.0);
        });
    };
    let next = move || {
        let to = at.get_untracked() + 1;
        if to < all.with_untracked(Vec::len) { go(to) } else { nav::pop() }
    };
    let here = untracked(nav::routes).last().cloned();
    effect(move || {
        if let Some(one) = now.get() {
            if let Some(file) = one.file() {
                media::want(&file);
            }
            untracked(|| moments::see(&one.id));
        }
    });
    spawn(async move {
        loop {
            timer(Duration::from_secs_f32(STEP)).await;
            let Some(one) = now.get_untracked() else {
                // The last one was deleted, or there is none.
                if untracked(nav::routes).last() == here.as_ref() {
                    nav::pop();
                }
                return;
            };
            // It waits for its picture, for what the user does, and under other pages.
            let ready = one.file().is_none_or(|file| !matches!(untracked(|| media::file(&file)), File::Loading));
            if !ready || busy.get_untracked() || untracked(nav::routes).last() != here.as_ref() {
                continue;
            }
            let so_far = gone.get_untracked() + STEP / SHOWN;
            if so_far >= 1.0 { next() } else { gone.set(so_far) }
        }
    });
    let zone = |label: &'static str, on_press: Box<dyn Fn()>| button().accessibility_label(label).on_press(on_press);
    let page = Owner::current();
    ui::titled_page(title).child(
        view()
            .flex_1()
            .bg(move || theme().background)
            .child(bars(all, at, gone))
            .child(
                view()
                    .flex_1()
                    .child(dynamic(move || match now.get() {
                        Some(one) => content(&one).into_element(),
                        None => view().into_element(),
                    }))
                    .child(
                        view()
                            .absolute()
                            .inset_0()
                            .flex_row()
                            .child(
                                zone(
                                    tr!("Khoảnh khắc trước"),
                                    Box::new(move || go(at.get_untracked().saturating_sub(1))),
                                )
                                .w(percentage(0.3)),
                            )
                            .child(zone(tr!("Khoảnh khắc sau"), Box::new(next)).flex_1()),
                    ),
            )
            .child(ui::error_line(error))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .pt_2()
                    .pb_safe_area_plus(px(8.0))
                    .child(
                        ui::hint(move || now.get().map(|one| ui::moment(&one.created_at)).unwrap_or_default()).flex_1(),
                    )
                    .child(dynamic(move || {
                        let Some(one) = now.get() else {
                            return view().into_element();
                        };
                        if mine { own(one, busy, error, page) } else { theirs(one, busy, error, page) }
                    })),
            ),
    )
}

/// How far the page is in the moments of this person.
fn bars(all: Memo<Vec<Moment>>, at: Signal<usize>, gone: Signal<f32>) -> impl IntoElement {
    let count = computed(move || all.with(Vec::len));
    view().px_3().py_2().child(dynamic(move || {
        let bar = |one: usize| {
            view()
                .flex_1()
                .h(px(3.0))
                .rounded(px(1.5))
                .overflow_hidden()
                .bg(move || theme().border)
                .child(view().h_full().bg(move || theme().primary).w(move || {
                    percentage(match at.get().cmp(&one) {
                        std::cmp::Ordering::Greater => 1.0,
                        std::cmp::Ordering::Equal => gone.get(),
                        std::cmp::Ordering::Less => 0.0,
                    })
                }))
        };
        view().flex_row().gap_1().children((0..count.get()).map(bar).collect::<Vec<_>>())
    }))
}

fn content(one: &Moment) -> impl IntoElement + use<> {
    let words = one.body.clone();
    let Some(picture) = one.file() else {
        return colored(one.color)
            .flex_1()
            .items_center()
            .justify_center()
            .p_6()
            .child(big_words(move || words.clone()))
            .into_element();
    };
    let of = picture.clone();
    let file = computed(move || media::file(&of));
    view()
        .flex_1()
        .child(view().flex_1().items_center().justify_center().bg(rgb(0x0000_0000)).child(dynamic(move || {
            match file.get() {
                File::Here(path) => {
                    image(move || path.clone()).w_full().flex_1().object_fit(ResizeMode::Contain).into_element()
                }
                File::Loading => ui::hint(tr!("Đang tải ảnh…")).into_element(),
                File::Failed => ui::hint(tr!("Không tải được ảnh.")).into_element(),
            }
        })))
        .child((!words.is_empty()).then(|| {
            text(words).p_4().text_center().text_size(px(17.0)).text_color(move || theme().foreground)
        }))
        .into_element()
}

/// Something on one of the colors that words may have behind them.
fn colored(color: usize) -> View {
    // A newer app may know more of them.
    let look = LOOKS[color % LOOKS.len()];
    view().bg_linear_to_br().gradient_from(move || look.from()).gradient_to(move || look.to())
}

fn big_words(words: impl Fn() -> String + 'static) -> Text {
    text(words).text_center().text_size(px(26.0)).font_weight(FontWeight::SEMIBOLD).text_color(ui::on_wave)
}

type Problem = Signal<Option<&'static str>>;

fn own(one: Moment, busy: Signal<bool>, error: Problem, page: Owner) -> AnyElement {
    let seen = tr!("{0} người đã xem", one.views);
    let id = one.id.clone();
    view()
        .flex_row()
        .items_center()
        .child(ui::text_button(seen, move || nav::push(Route::MomentViewers(id.clone()))))
        .child(ui::icon_button(icons::TRASH, tr!("Xóa khoảnh khắc này"), move || {
            let one = one.clone();
            page.run(|| {
                ui::attempt(busy, error, async move {
                    if ui::confirm(tr!("Xóa khoảnh khắc này?"), tr!("Xóa")).await {
                        moments::delete(&one).await?;
                    }
                    Ok(())
                });
            });
        }))
        .into_element()
}

fn theirs(one: Moment, busy: Signal<bool>, error: Problem, page: Owner) -> AnyElement {
    let (author, here) = (one.author_id.clone(), page);
    view()
        .flex_row()
        .items_center()
        .child(ui::text_button(tr!("Nhắn tin"), move || {
            let author = author.clone();
            here.run(|| {
                ui::attempt(busy, error, async move {
                    nav::replace_all(Route::Room(chat_with(&author).await?));
                    Ok(())
                });
            });
        }))
        .child(ui::icon_button(icons::DOTS_THREE, tr!("Tùy chọn khoảnh khắc"), move || {
            let one = one.clone();
            page.run(|| {
                ui::attempt(busy, error, async move {
                    let sheet = alert_dialog().title(tr!("Khoảnh khắc")).action_sheet().action("report", tr!("Báo cáo khoảnh khắc"));
                    let answer = sheet.cancel("cancel", tr!("Hủy")).show().await.ok().and_then(|answer| answer.action);
                    if answer.as_deref() == Some("report") {
                        report::ask_post(&one.author_id, &one.id, tr!("Báo cáo khoảnh khắc này vì")).await?;
                    }
                    Ok(())
                });
            });
        }))
        .into_element()
}
