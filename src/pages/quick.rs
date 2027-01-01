//! The user's quick messages: the list, and making and changing one.

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    nav::{self, Route},
    quick::{self, LONGEST, LONGEST_NAME, MAX},
    supabase::quick::Quick,
    ui,
};

pub(crate) fn quick_messages() -> NavPage {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let load = move || ui::attempt(busy, error, quick::refresh());
    load();
    let count = computed(|| quick::all().map(|all| all.len()));
    ui::titled_page(tr!("Tin nhắn nhanh")).child(ui::grouped_body(
        view()
            .gap_4()
            .child(ui::hint(tr!("Trong ô nhập, gõ / rồi chọn tin để điền sẵn. Chỉ bạn thấy các tin này.")))
            .child(ui::error_line(error))
            .child(when(move || error.get().is_some(), move || ui::text_button(tr!("Thử lại"), load)))
            .child(when(move || busy.get() && count.get().is_none(), || ui::hint(tr!("Đang tải…"))))
            .child(ui::card().child(each(
                || quick::all().unwrap_or_default(),
                |quick: &Quick| (quick.name.clone(), quick.body.clone()),
                |quick, _| {
                    let quick = quick.get_untracked();
                    let name = quick.name.clone();
                    row(&quick, move || nav::push(Route::QuickMessage(Some(name.clone()))))
                },
            )))
            .child(
                when(move || count.get().unwrap_or(0) >= MAX, || ui::hint(tr!("Bạn có tối đa 50 tin nhắn nhanh.")))
                    .otherwise(|| ui::primary_button(tr!("Tạo tin nhắn nhanh"), || true, || nav::push(Route::QuickMessage(None)))),
            ),
    ))
}

/// Also what the composer offers.
pub(super) fn row<F: Fn() + 'static>(quick: &Quick, on_press: F) -> impl IntoElement + use<F> {
    button()
        .accessibility_label(format!("/{}", quick.name))
        .px_4()
        .py(px(10.0))
        .gap(px(2.0))
        .active(|s| s.bg(move || theme().muted))
        .on_press(on_press)
        .child(
            text(format!("/{}", quick.name))
                .number_of_lines(1)
                .text_size(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().card_foreground),
        )
        .child(ui::hint(quick.body.replace('\n', " ")).number_of_lines(1))
}

/// Making one, or changing the one with this name.
pub(crate) fn quick_message(was: Option<String>) -> NavPage {
    let known = was.as_deref().and_then(|name| untracked(|| quick::find(name)));
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let name = signal(known.as_ref().map(|quick| quick.name.clone()).unwrap_or_default());
    let body = signal(known.map(|quick| quick.body).unwrap_or_default());
    let is_new = was.is_none();
    let route = Route::QuickMessage(was.clone());
    let own = was.clone();
    // Saving it would take the place of the other one.
    let taken = computed(move || {
        let wanted = name.with(|name| quick::as_name(name));
        own.as_ref() != Some(&wanted) && quick::find(&wanted).is_some()
    });
    let save = {
        let (was, route) = (was.clone(), route.clone());
        move || {
            dismiss_keyboard();
            let quick = Quick {
                name: name.with_untracked(|name| quick::as_name(name)),
                body: body.with_untracked(|body| body.trim().to_owned()),
            };
            let (was, route) = (was.clone(), route.clone());
            ui::attempt(busy, error, async move {
                quick::save(quick, was).await?;
                nav::close(&route);
                Ok(())
            });
        }
    };
    let delete = move || {
        let (was, route) = (was.clone().unwrap_or_default(), route.clone());
        ui::attempt(busy, error, async move {
            if ui::confirm(tr!("Xóa tin nhắn nhanh này?"), tr!("Xóa")).await {
                quick::delete(&was).await?;
                nav::close(&route);
            }
            Ok(())
        });
    };
    let written = move || name.with(|name| !quick::as_name(name).is_empty()) && body.with(|body| !body.trim().is_empty());
    ui::titled_page(if is_new { tr!("Tin nhắn nhanh mới") } else { tr!("Sửa tin nhắn nhanh") }).child(ui::scroll_body(
        view()
            .child(ui::field(tr!("Tên viết liền, như stk"), name).max_length(LONGEST_NAME))
            .child(when(taken, || ui::hint(tr!("Bạn đã có tin nhắn nhanh tên này."))))
            .child(ui::field(tr!("Nội dung"), body).multiline(true).max_length(LONGEST).max_h(px(200.0)))
            .child(ui::error_line(error))
            .child(ui::primary_button(tr!("Lưu"), move || !busy.get() && !taken.get() && written(), save))
            .child(when(move || !is_new, move || {
                ui::danger_button(tr!("Xóa tin nhắn nhanh"), move || !busy.get(), delete.clone())
            })),
    ))
}
