//! A new password for somebody who forgot theirs, by a code sent by e-mail.

use nsh_core::{element::AutoFill, prelude::*};

use super::auth::{MIN_PASSWORD, frame};
use crate::{
    session,
    supabase::auth::{self as api, Session},
    ui,
};

/// `open` is set to false to go back to signing in.
pub(super) fn recover(email: Signal<String>, open: Signal<bool>) -> impl IntoElement {
    let sent = signal(false);
    let code = signal(String::new());
    let password = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    // A code works once: its session is kept for a second try at a password.
    let verified = signal(None::<Session>);

    let send = move || {
        let mail = email.get_untracked().trim().to_owned();
        if !mail.contains('@') {
            error.set(Some("Nhập email hợp lệ."));
            return;
        }
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            api::recover(&mail).await?;
            code.set(String::new());
            verified.set(None);
            sent.set(true);
            Ok(())
        });
    };
    let change = move || {
        let mail = email.get_untracked().trim().to_owned();
        let digits = code.get_untracked().trim().to_owned();
        let new = password.get_untracked();
        let problem = if digits.is_empty() {
            Some("Nhập mã trong email.")
        } else if new.chars().count() < MIN_PASSWORD {
            Some("Mật khẩu cần ít nhất 8 ký tự.")
        } else {
            None
        };
        if problem.is_some() {
            error.set(problem);
            return;
        }
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            let session = match verified.get_untracked() {
                Some(session) => session,
                None => api::verify_recovery(&mail, &digits).await?,
            };
            verified.set(Some(session.clone()));
            match api::change_password(&session.access_token, &new).await {
                // The password they had: they are in either way.
                Err(problem) if !problem.is("same_password") => return Err(problem),
                _ => {}
            }
            // Last: it takes this page away, with its signals.
            session::begin(session);
            Ok(())
        });
    };

    frame(
        "Đặt lại mật khẩu",
        view()
            .gap_4()
            .child(
                ui::field("Email", email)
                    .disabled(sent)
                    .keyboard_type(KeyboardType::Email)
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .auto_fill(AutoFill::Email),
            )
            .child(when(sent, move || {
                view()
                    .gap_4()
                    .child(ui::hint("Nếu email này có tài khoản, mã đã được gửi tới đó."))
                    .child(
                        ui::field("Mã trong email", code)
                            .keyboard_type(KeyboardType::Number)
                            .auto_correct(false),
                    )
                    .child(ui::field("Mật khẩu mới", password).masked(true))
            }))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || match (busy.get(), sent.get()) {
                    (true, _) => "Đang xử lý…",
                    (_, true) => "Đổi mật khẩu",
                    _ => "Gửi mã",
                },
                move || !busy.get(),
                move || if sent.get_untracked() { change() } else { send() },
            ))
            .child(
                view()
                    .items_center()
                    .child(when(sent, move || {
                        ui::text_button("Đổi email hoặc gửi lại mã", move || {
                            error.set(None);
                            sent.set(false);
                        })
                    }))
                    .child(ui::text_button("Quay lại đăng nhập", move || open.set(false))),
            ),
    )
}
