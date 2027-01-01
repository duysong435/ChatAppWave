//! Choosing the user's birthday, and whose is near.

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{birthdays, chat, nav, ui};

pub(crate) fn birthday() -> NavPage {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let known = untracked(birthdays::mine);
    let month = signal(known.map(|(month, _)| month));
    let day = signal(known.map(|(_, day)| day));
    let chosen = move || Some((month.get()?, day.get()?));
    let store = move |birthday: Option<(u32, u32)>| {
        ui::attempt(busy, error, async move {
            birthdays::set(birthday).await?;
            nav::pop();
            Ok(())
        });
    };
    let months = (1..=12).map(|at| {
        ui::chip(tr!("Tháng {at}", at), move || month.get() == Some(at), move || {
            batch(|| {
                month.set(Some(at));
                if day.get_untracked().is_some_and(|day| day > days_of(at)) {
                    day.set(None);
                }
            });
        })
    });
    ui::titled_page(tr!("Sinh nhật")).child(ui::scroll_body(
        view()
            .child(ui::hint(tr!("Chỉ bạn bè thấy ngày và tháng. Gần đến ngày, họ được nhắc trong tab Bạn bè.")))
            .child(view().flex_row().flex_wrap().gap_2().children(months))
            .child(dynamic(move || match month.get() {
                Some(month) => view()
                    .flex_row()
                    .flex_wrap()
                    .children((1..=days_of(month)).map(|at| day_button(at, day)).collect::<Vec<_>>())
                    .into_element(),
                None => view().into_element(),
            }))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                tr!("Lưu"),
                move || !busy.get() && chosen().is_some(),
                move || store(untracked(chosen)),
            ))
            .child(known.is_some().then(|| ui::text_button(tr!("Gỡ ngày sinh nhật"), move || store(None)))),
    ))
}

fn days_of(month: u32) -> u32 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn day_button(at: u32, day: Signal<Option<u32>>) -> impl IntoElement {
    let chosen = move || day.get() == Some(at);
    view().w(percentage(1.0 / 7.0)).h(px(46.0)).items_center().justify_center().child(
        button()
            .accessibility_label(move || {
                Some(SharedString::from(tr!("Ngày {at}{0}", if chosen() { tr!(", đang chọn") } else { "" }, at)))
            })
            .on_press(move || day.set(Some(at)))
            .size(px(42.0))
            .rounded(px(21.0))
            .items_center()
            .justify_center()
            .bg(move || if chosen() { theme().primary } else { AdaptiveColor::TRANSPARENT })
            .active(|s| s.opacity(0.6))
            .child(
                text(at.to_string())
                    .text_size(px(16.0))
                    .text_color(move || if chosen() { theme().primary_foreground } else { theme().foreground }),
            ),
    )
}

/// The friends whose birthday is near; pressing one opens the chat with them.
pub(super) fn soon(open_chat: impl Fn(&str) + Copy + 'static) -> impl IntoElement {
    spawn(async {
        if let Err(error) = birthdays::refresh().await {
            log::warn!("the birthdays are not known: {error:?}");
        }
    });
    when(
        || !birthdays::soon().is_empty(),
        move || {
            view().gap_3().child(ui::section(tr!("Sinh nhật"))).child(ui::card().child(each(
                birthdays::soon,
                Clone::clone,
                move |one, _| {
                    let (user, left) = one.get_untracked();
                    row(user, left, open_chat)
                },
            )))
        },
    )
}

fn row(user: String, left: i64, open_chat: impl Fn(&str) + 'static) -> impl IntoElement {
    let (named, face, asked) = (user.clone(), user.clone(), user.clone());
    let name = move || chat::name_of(&named);
    let shown = name.clone();
    let when = match left {
        0 => tr!("Hôm nay. Nhắn một lời chúc!").to_owned(),
        1 => tr!("Ngày mai").to_owned(),
        left => tr!("Còn {left} ngày", left),
    };
    button()
        .on_press(move || open_chat(&user))
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py(px(10.0))
        .active(|s| s.bg(move || theme().muted))
        .child(ui::avatar(move || chat::name_of(&asked), move || Some(face.clone())))
        .child(
            view()
                .flex_1()
                .gap(px(2.0))
                .child(
                    text(shown)
                        .number_of_lines(1)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(ui::hint(when)),
        )
        .child(text("🎂").text_size(px(24.0)))
}
