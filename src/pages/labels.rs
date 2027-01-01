//! The user's labels: putting them on a chat, and making and changing them.

use std::collections::BTreeSet;

use nsh_base::{button, theme};
use nsh_core::{element::NavPage, prelude::*};

use super::{
    chats::{listed, plain},
    forward,
};
use crate::{
    icons,
    labels::{self, LONGEST, MAX},
    language,
    nav::{self, Route},
    supabase::labels::Label,
    ui,
};

/// The labels, to put on `conversation`; without one, to be changed.
pub(crate) fn labels(conversation: Option<String>) -> NavPage {
    let error = signal(None::<&'static str>);
    let busy = signal(false);
    let (of, first) = (conversation.clone(), conversation.clone());
    let none = computed(|| labels::all().is_empty());
    let full = computed(|| labels::all().len() >= MAX);
    ui::titled_page(if conversation.is_some() { tr!("Gắn nhãn") } else { tr!("Nhãn") }).child(ui::grouped_body(
        view()
            .gap_4()
            .child(when(none, || {
                ui::hint(tr!("Nhãn giúp chia các cuộc trò chuyện thành nhóm, như Gia đình hay Công việc. Chỉ bạn thấy nhãn của mình."))
            }))
            .child(ui::error_line(error))
            .child(ui::card().child(each(
                labels::all,
                |label: &Label| label.id.clone(),
                move |label, _| row(label, of.clone(), busy, error),
            )))
            .child(
                when(full, || ui::hint(tr!("Bạn có tối đa 20 nhãn."))).otherwise(move || {
                    let first = first.clone();
                    ui::primary_button(tr!("Tạo nhãn mới"), || true, move || {
                        nav::push(Route::Label(None, first.clone()));
                    })
                }),
            ),
    ))
}

fn row(
    label: ReadSignal<Label>,
    of: Option<String>,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let choosing = of.is_some();
    let asked = of.clone();
    let on = computed(move || asked.as_ref().is_some_and(|of| label.with(|label| label.chats.contains(of))));
    let name = move || label.with(|label| label.name.clone());
    button()
        .accessibility_label(move || {
            Some(SharedString::from(if on.get() { tr!("{0}, đã gắn", name()) } else { name() }))
        })
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py(px(14.0))
        .active(|s| s.bg(move || theme().muted))
        .on_press(move || {
            let id = label.with_untracked(|label| label.id.clone());
            match of.clone() {
                Some(of) => {
                    let on = !on.get_untracked();
                    ui::attempt(busy, error, async move { labels::put(&id, &of, on).await });
                }
                None => nav::push(Route::Label(Some(id), None)),
            }
        })
        .child(ui::icon(icons::TAG_FILL, 22.0).text_color(move || ui::tone_ink(label.with(|label| label.color))))
        .child(
            text(name).flex_1().number_of_lines(1).text_size(px(16.0)).text_color(move || theme().card_foreground),
        )
        .child(if choosing {
            ui::changing_icon(move || if on.get() { icons::CHECK_CIRCLE_FILL } else { icons::CIRCLE }, 24.0)
                .text_color(move || if on.get() { theme().primary } else { theme().muted_foreground })
                .into_element()
        } else {
            ui::hint(move || tr!("{0} cuộc trò chuyện", label.with(|label| label.chats.len()))).into_element()
        })
}

/// Making a label, which `first` gets at once, or changing the one with this id.
pub(crate) fn label(id: Option<String>, first: Option<String>) -> NavPage {
    let known = id.as_deref().and_then(|id| untracked(|| labels::find(id)));
    let is_new = known.is_none();
    let Label { id, name, color, chats } = known.unwrap_or_else(|| Label {
        id: uuid::Uuid::new_v4().to_string(),
        name: String::new(),
        color: untracked(labels::all).len() % ui::TONE_COUNT,
        chats: first.into_iter().collect(),
    });
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let name = signal(name);
    let color = signal(color);
    let picked = signal(chats.into_iter().collect::<BTreeSet<String>>());
    let query = signal(String::new());
    let shown = computed(move || {
        let wanted = query.with(|query| plain(query.trim()));
        listed()
            .filter(|of| plain(&of.title).contains(&wanted))
            .map(|of| of.id)
            .collect::<Vec<_>>()
    });
    let own = id.clone();
    let taken = computed(move || {
        let wanted = name.with(|name| name.trim().to_lowercase());
        labels::all().iter().any(|label| label.id != own && label.name.to_lowercase() == wanted)
    });
    let gone = id.clone();
    let save = move || {
        dismiss_keyboard();
        let label = Label {
            id: id.clone(),
            name: name.with_untracked(|name| name.trim().to_owned()),
            color: color.get_untracked(),
            chats: picked.get_untracked().into_iter().collect(),
        };
        let route = nav_route(is_new, &label.id);
        ui::attempt(busy, error, async move {
            labels::save(label).await?;
            close(route);
            Ok(())
        });
    };
    let delete = move || {
        let id = gone.clone();
        ui::attempt(busy, error, async move {
            if ui::confirm(tr!("Xóa nhãn này? Các cuộc trò chuyện vẫn còn."), tr!("Xóa nhãn")).await {
                labels::delete(&id).await?;
                close(nav_route(false, &id));
            }
            Ok(())
        });
    };
    ui::titled_page(if is_new { tr!("Nhãn mới") } else { language::either("Sửa nhãn", "Edit label") }).child(ui::scroll_body(
        view()
            .child(ui::field(tr!("Tên nhãn"), name).max_length(LONGEST))
            .child(when(taken, || ui::hint(tr!("Bạn đã có nhãn tên này."))))
            .child(view().flex_row().justify_between().py_2().children((0..ui::TONE_COUNT).map(|at| dot(at, color))))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                tr!("Lưu"),
                move || !busy.get() && !taken.get() && name.with(|name| !name.trim().is_empty()),
                save,
            ))
            .child(when(move || !is_new, move || {
                ui::danger_button(tr!("Xóa nhãn"), move || !busy.get(), delete.clone())
            }))
            .child(ui::section(tr!("Cuộc trò chuyện")))
            .child(ui::search_field(tr!("Tìm người hoặc nhóm"), query))
            .child(each(
                move || shown.get(),
                String::clone,
                move |id, _| forward::row(id.get_untracked(), picked),
            )),
    ))
}

/// The page as it was opened: a new label has no id there.
fn nav_route(is_new: bool, id: &str) -> Option<String> {
    (!is_new).then(|| id.to_owned())
}

/// Closes the page of this label, wherever the user went meanwhile.
fn close(id: Option<String>) {
    let open = untracked(nav::routes).into_iter().find(|route| matches!(route, Route::Label(of, _) if *of == id));
    if let Some(open) = open {
        nav::close(&open);
    }
}

const COLORS: [&str; ui::TONE_COUNT] = ["Đỏ", "Cam", "Tím", "Lục", "Ngọc", "Lam", "Hồng"];

fn color_name(at: usize) -> &'static str {
    tr!(COLORS[at])
}

fn dot(at: usize, color: Signal<usize>) -> impl IntoElement {
    let chosen = computed(move || color.get() == at);
    button()
        .accessibility_label(move || {
            Some(SharedString::from(if chosen.get() { tr!("{0}, đang chọn", color_name(at)) } else { color_name(at).to_owned() }))
        })
        .on_press(move || color.set(at))
        .size(px(40.0))
        .rounded(px(20.0))
        .items_center()
        .justify_center()
        .bg(move || ui::tone_ink(at))
        .active(|s| s.opacity(0.7))
        .child(when(chosen, || ui::icon(icons::CHECK, 22.0).text_color(move || theme().background)))
}
