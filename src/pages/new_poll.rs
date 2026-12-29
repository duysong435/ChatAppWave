//! Asking a group to choose.

use nsh_core::{element::NavPage, prelude::*};

use crate::{chat, nav, ui};

const MAX_OPTIONS: usize = 10;
/// The server takes 300; the text of a whole message is at most 4000.
const LONGEST: u32 = 200;

pub(crate) fn new_poll(conversation: String) -> NavPage {
    let question = signal(String::new());
    let options: [Signal<String>; MAX_OPTIONS] = std::array::from_fn(|_| signal(String::new()));
    let fields = signal(2_usize);
    let multiple = signal(false);
    let written = move || -> Vec<String> {
        let texts = options.iter().map(|option| option.get().trim().to_owned());
        texts.filter(|text| !text.is_empty()).collect()
    };
    let ready = move || question.with(|question| !question.trim().is_empty()) && written().len() > 1;
    let submit = move || {
        dismiss_keyboard();
        chat::send_poll(&conversation, &question.get_untracked(), &untracked(written), multiple.get_untracked());
        nav::pop();
    };
    ui::page().title("Tạo bình chọn").header(ui::header("Tạo bình chọn", true)).child(ui::scroll_body(
        view()
            .child(ui::field("Câu hỏi", question).max_length(LONGEST))
            .child(ui::section("Lựa chọn"))
            .child(each(
                move || (0..fields.get()).collect::<Vec<_>>(),
                |at: &usize| *at,
                move |at, _| {
                    let at = at.get_untracked();
                    ui::field(LABELS[at], options[at]).max_length(LONGEST)
                },
            ))
            .child(when(
                move || fields.get() < MAX_OPTIONS,
                move || {
                    view()
                        .items_start()
                        .child(ui::text_button("Thêm lựa chọn", move || fields.update(|fields| *fields += 1)))
                },
            ))
            .child(ui::switch_row("Cho chọn nhiều đáp án", move || multiple.get(), move |on| multiple.set(on)))
            .child(ui::primary_button("Gửi bình chọn", ready, submit)),
    ))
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
