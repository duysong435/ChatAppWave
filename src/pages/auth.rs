//! Sign in, or make an account.

use nsh_base::theme;
use nsh_core::{element::AutoFill, prelude::*};

use super::recover::recover;
use crate::{icons, session, supabase::auth as api, ui};

pub(crate) const MIN_PASSWORD: usize = 8;

fn valid_username(name: &str) -> bool {
    (3..=20).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn auth() -> impl IntoElement {
    let email = signal(String::new());
    let recovering = signal(false);
    when(recovering, move || recover(email, recovering))
        .otherwise(move || sign_in(email, recovering))
}

/// The signed-out pages: the name of the app, what the page is for, and it.
pub(super) fn frame(title: impl IntoReactive<SharedString>, content: View) -> impl IntoElement {
    scroll()
        .flex_1()
        .bg(move || theme().background)
        .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
        .keyboard_taps(KeyboardTaps::Handled)
        .child(
            view().p_safe_area().child(
                view()
                    .px_6()
                    .pt(px(56.0))
                    .pb_6()
                    .gap_4()
                    .child(
                        view()
                            .items_center()
                            .gap_1()
                            .pb_4()
                            .child(
                                ui::wave(view())
                                    .size(px(88.0))
                                    .rounded(px(26.0))
                                    .items_center()
                                    .justify_center()
                                    .child(ui::icon(icons::CHAT_CIRCLE_DOTS_FILL, 50.0).text_color(ui::on_wave)),
                            )
                            .child(
                                text("ChatWave")
                                    .pt_4()
                                    .text_size(px(32.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(ui::hint(title).text_size(px(16.0)).text_center()),
                    )
                    .child(content),
            ),
        )
}

fn sign_in(email: Signal<String>, recovering: Signal<bool>) -> impl IntoElement {
    let signing_up = signal(false);
    // What others see, as the user likes; the username is how they find them.
    let shown = signal(String::new());
    let username = signal(String::new());
    let password = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let notice = signal(None::<&'static str>);

    let submit = move || {
        if busy.get_untracked() {
            return;
        }
        let mail = email.get_untracked().trim().to_owned();
        let name = username.get_untracked().trim().to_lowercase();
        let shown = shown.get_untracked().trim().to_owned();
        let secret = password.get_untracked();
        let new = signing_up.get_untracked();
        let problem = if !mail.contains('@') {
            Some("Nhập email hợp lệ.")
        } else if new && shown.is_empty() {
            Some("Nhập tên hiển thị, ví dụ Nguyễn Văn A.")
        } else if new && !valid_username(&name) {
            Some("Tên người dùng: 3-20 ký tự, chỉ gồm a-z, 0-9 và _.")
        } else if new && secret.chars().count() < MIN_PASSWORD {
            Some("Mật khẩu cần ít nhất 8 ký tự.")
        } else if secret.is_empty() {
            Some("Nhập mật khẩu.")
        } else {
            None
        };
        notice.set(None);
        error.set(problem);
        if problem.is_some() {
            return;
        }
        dismiss_keyboard();
        busy.set(true);
        spawn(async move {
            let result = if new {
                api::sign_up(&mail, &secret, &name, &shown).await
            } else {
                api::sign_in(&mail, &secret).await.map(Some)
            };
            busy.set(false);
            match result {
                // Last: it takes this page away, with its signals.
                Ok(Some(session)) => session::begin(session),
                Ok(None) => {
                    signing_up.set(false);
                    notice.set(Some("Đã gửi email xác nhận. Mở email rồi đăng nhập."));
                }
                Err(problem) => error.set(Some(problem.message())),
            }
        });
    };

    frame(
        move || if signing_up.get() { "Tạo tài khoản mới" } else { "Đăng nhập để trò chuyện" },
        view()
                        .gap_4()
                        .child(
                            ui::field("Email", email)
                                .keyboard_type(KeyboardType::Email)
                                .auto_capitalize(AutoCapitalize::None)
                                .auto_correct(false)
                                .auto_fill(AutoFill::Email),
                        )
                        .child(when(signing_up, move || {
                            view()
                                .gap_4()
                                .child(
                                    ui::field("Tên hiển thị (ví dụ: Nguyễn Văn A)", shown)
                                        .auto_capitalize(AutoCapitalize::Words)
                                        .auto_correct(false)
                                        .max_length(50_u32),
                                )
                                .child(
                                    ui::field("Tên người dùng (để bạn bè tìm)", username)
                                        .auto_capitalize(AutoCapitalize::None)
                                        .auto_correct(false),
                                )
                        }))
                        .child(
                            ui::field("Mật khẩu", password)
                                .masked(true)
                                .return_key_type(ReturnKeyType::Go)
                                .on_submit(move |_: &str| submit()),
                        )
                        .child(ui::error_line(error))
                        .child(when(
                            move || notice.get().is_some(),
                            move || ui::hint(move || notice.get().unwrap_or_default()),
                        ))
                        .child(ui::primary_button(
                            move || match (busy.get(), signing_up.get()) {
                                (true, _) => "Đang xử lý…",
                                (_, true) => "Tạo tài khoản",
                                _ => "Đăng nhập",
                            },
                            move || !busy.get(),
                            submit,
                        ))
                        .child(
                            view()
                                .items_center()
                                .child(ui::text_button(
                                    move || {
                                        if signing_up.get() { "Đã có tài khoản" } else { "Chưa có tài khoản" }
                                    },
                                    move || {
                                        error.set(None);
                                        notice.set(None);
                                        signing_up.update(|new| *new = !*new);
                                    },
                                ))
                                .child(when(
                                    move || !signing_up.get(),
                                    move || {
                                        ui::text_button("Quên mật khẩu", move || recovering.set(true))
                                    },
                                )),
                        ),
    )
}
