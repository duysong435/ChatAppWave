//! Asking a group to choose.

use nsh_base::{alert_dialog, button, theme};
use nsh_core::{element::NavPage, prelude::*};

use crate::{chat, icons, language, nav, supabase::db::Poll, ui};

const MAX_OPTIONS: usize = 10;
/// The server takes 300; the text of a whole message is at most 4000.
const LONGEST: u32 = 200;
/// After how many seconds it ends by itself.
const ENDS: [(Option<i64>, &str); 5] = [
    (None, "Khi tôi kết thúc"),
    (Some(3600), "Sau 1 giờ"),
    (Some(86_400), "Sau 1 ngày"),
    (Some(259_200), "Sau 3 ngày"),
    (Some(604_800), "Sau 7 ngày"),
];

pub(crate) fn new_poll(conversation: String) -> NavPage {
    let question = signal(String::new());
    let options: [Signal<String>; MAX_OPTIONS] = std::array::from_fn(|_| signal(String::new()));
    let fields = signal(2_usize);
    let multiple = signal(false);
    let hidden = signal(false);
    let quiz = signal(false);
    // The field with the right option.
    let right = signal(None::<usize>);
    let end = signal(0_usize);
    let written = move || -> Vec<String> {
        let texts = options.iter().map(|option| option.get().trim().to_owned());
        texts.filter(|text| !text.is_empty()).collect()
    };
    let ready = move || question.with(|question| !question.trim().is_empty()) && written().len() > 1
        && (!quiz.get() || right.get().is_some_and(|at| options[at].with(|option| !option.trim().is_empty())));
    let submit = move || {
        dismiss_keyboard();
        let quiz = quiz.get_untracked();
        // Fields left empty are not options.
        let before = |right: usize| {
            options[..right].iter().filter(|option| option.with_untracked(|option| !option.trim().is_empty())).count()
        };
        let poll = Poll {
            multiple: multiple.get_untracked() && !quiz,
            closed: false,
            until: ENDS[end.get_untracked()].0.map(|after| chrono::Utc::now().timestamp() + after),
            hidden: hidden.get_untracked(),
            quiz,
            answer: right.get_untracked().filter(|_| quiz).map(before),
        };
        chat::send_poll(&conversation, &question.get_untracked(), &untracked(written), poll);
        nav::pop();
    };
    ui::titled_page(tr!("Tạo bình chọn")).child(ui::scroll_body(
        view()
            .child(ui::field(tr!("Câu hỏi"), question).max_length(LONGEST))
            .child(ui::section(tr!("Lựa chọn")))
            .child(each(
                move || (0..fields.get()).collect::<Vec<_>>(),
                |at: &usize| *at,
                move |at, _| {
                    let at = at.get_untracked();
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(when(move || quiz.get(), move || right_mark(at, right)))
                        .child(view().flex_1().child(ui::field(tr!(LABELS[at]), options[at]).max_length(LONGEST)))
                },
            ))
            .child(when(
                move || fields.get() < MAX_OPTIONS,
                move || {
                    view()
                        .items_start()
                        .child(ui::text_button(tr!("Thêm lựa chọn"), move || fields.update(|fields| *fields += 1)))
                },
            ))
            .child(ui::switch_row(tr!("Đố vui: có một đáp án đúng"), move || quiz.get(), move |on| quiz.set(on)))
            .child(when(move || quiz.get(), || ui::hint(tr!("Đánh dấu đáp án đúng ở đầu dòng. Mỗi người trả lời một lần, rồi mới thấy đáp án."))))
            .child(when(
                move || !quiz.get(),
                move || ui::switch_row(tr!("Cho chọn nhiều đáp án"), move || multiple.get(), move |on| multiple.set(on)),
            ))
            .child(ui::switch_row(tr!("Ẩn người chọn"), move || hidden.get(), move |on| hidden.set(on)))
            .child(end_row(end))
            .child(ui::primary_button(tr!("Gửi bình chọn"), ready, submit)),
    ))
}

/// Says that the option in this field is the right one.
fn right_mark(at: usize, right: Signal<Option<usize>>) -> impl IntoElement {
    let chosen = move || right.get() == Some(at);
    button()
        .on_press(move || right.set(Some(at)))
        .accessibility_label(move || {
            Some(SharedString::from(tr!("{0} đúng{1}", tr!(LABELS[at]), if chosen() { tr!(", đã chọn") } else { "" })))
        })
        .p_2()
        .active(|s| s.opacity(0.6))
        .child(
            ui::changing_icon(move || if chosen() { icons::CHECK_CIRCLE_FILL } else { icons::CIRCLE }, 24.0)
                .text_color(move || if chosen() { theme().primary } else { theme().muted_foreground }),
        )
}

fn end_row(end: Signal<usize>) -> impl IntoElement {
    let now = move || tr!(ENDS[end.get()].1);
    button()
        .accessibility_label(move || Some(SharedString::from(tr!("Kết thúc: {0}", now()))))
        .on_press(move || {
            dismiss_keyboard();
            spawn(async move {
                let sheet = alert_dialog().title(language::either("Kết thúc bình chọn", "When the poll ends")).action_sheet();
                let sheet = ENDS.iter().fold(sheet, |sheet, (_, label)| sheet.action(*label, tr!(*label)));
                let Ok(answer) = sheet.cancel("cancel", tr!("Hủy")).show().await else {
                    return;
                };
                if let Some(at) = ENDS.iter().position(|(_, label)| answer.action.as_deref() == Some(*label)) {
                    let _ = end.try_set(at);
                }
            });
        })
        .flex_row()
        .items_center()
        .gap_3()
        .py_3()
        .active(|s| s.opacity(0.6))
        .child(text(language::either("Kết thúc", "Ends")).flex_1().text_size(px(16.0)).text_color(move || theme().foreground))
        .child(ui::hint(now))
        .child(ui::icon(icons::CARET_RIGHT, 16.0).text_color(move || theme().muted_foreground))
}

const LABELS: [&str; MAX_OPTIONS] = [
    "Lựa chọn 1",
    "Lựa chọn 2",
    "Lựa chọn 3",
    "Lựa chọn 4",
    "Lựa chọn 5",
    "Lựa chọn 6",
    "Lựa chọn 7",
    "Lựa chọn 8",
    "Lựa chọn 9",
    "Lựa chọn 10",
];
