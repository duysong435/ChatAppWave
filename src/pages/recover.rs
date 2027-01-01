//! A new password for somebody who forgot theirs, by a code sent by
//! e-mail or SMS.

use nsh_core::prelude::*;

use super::{
    auth::{MIN_PASSWORD, NO_LOGIN, frame, login_field},
    enter_code::enter_code,
};
use crate::{
    session,
    supabase::{
        ApiError,
        auth::{self as api, Entry, Login, Session},
    },
    ui,
};

/// `open` is set to false to go back to signing in.
pub(super) fn recover(login: Signal<String>, open: Signal<bool>) -> impl IntoElement {
    let sent = signal(false);
    let code = signal(String::new());
    let password = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    // A code works once: its session is kept for a second try at a password.
    let verified = signal(None::<Session>);
    // The same, while it owes the code of two-step verification.
    let waiting = signal(None::<Entry>);

    let send = move || {
        let Some(to) = Login::parse(&login.get_untracked()) else {
            error.set(Some(tr!(NO_LOGIN)));
            return;
        };
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            api::recover(&to).await?;
            code.set(String::new());
            verified.set(None);
            sent.set(true);
            Ok(())
        });
    };
    let change = move || {
        let Some(to) = Login::parse(&login.get_untracked()) else {
            return;
        };
        let digits = code.get_untracked().trim().to_owned();
        let new = password.get_untracked();
        let problem = if digits.is_empty() {
            Some(tr!("Nhập mã đã nhận."))
        } else if new.chars().count() < MIN_PASSWORD {
            Some(tr!("Mật khẩu cần ít nhất 8 ký tự."))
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
                None => match api::verify_recovery(&to, &digits).await? {
                    // Without it the server takes no other password.
                    entry @ Entry { factor: Some(_), .. } => {
                        waiting.set(Some(entry));
                        return Ok(());
                    }
                    entry => entry.session,
                },
            };
            verified.set(Some(session.clone()));
            finish(session, &new).await
        });
    };
    let with_code = move |session: Session| async move {
        verified.set(Some(session.clone()));
        if let Err(problem) = finish(session, &password.get_untracked()).await {
            // Back to where another password can be typed.
            batch(|| {
                error.set(Some(problem.message()));
                waiting.set(None);
            });
        }
        Ok(())
    };

    let form = move || frame(
        tr!("Đặt lại mật khẩu"),
        view()
            .gap_4()
            .child(
                login_field(login).disabled(sent),
            )
            .child(when(sent, move || {
                view()
                    .gap_4()
                    .child(ui::hint(tr!("Nếu email hoặc số này có tài khoản, mã đã được gửi tới đó.")))
                    .child(
                        ui::field(tr!("Mã đã nhận"), code)
                            .keyboard_type(KeyboardType::Number)
                            .auto_correct(false),
                    )
                    .child(ui::field(tr!("Mật khẩu mới"), password).masked(true))
            }))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || match (busy.get(), sent.get()) {
                    (true, _) => tr!("Đang xử lý…"),
                    (_, true) => tr!("Đổi mật khẩu"),
                    _ => tr!("Gửi mã"),
                },
                move || !busy.get(),
                move || if sent.get_untracked() { change() } else { send() },
            ))
            .child(
                view()
                    .items_center()
                    .child(when(sent, move || {
                        ui::text_button(tr!("Sửa lại hoặc gửi lại mã"), move || {
                            error.set(None);
                            sent.set(false);
                        })
                    }))
                    .child(ui::text_button(tr!("Quay lại đăng nhập"), move || open.set(false))),
            ),
    );
    when(move || waiting.with(Option::is_some), move || enter_code(waiting, with_code)).otherwise(form)
}

/// The new password, and in.
async fn finish(session: Session, password: &str) -> Result<(), ApiError> {
    match api::change_password(&session.access_token, password).await {
        // The password they had: they are in either way.
        Err(problem) if !problem.is("same_password") => return Err(problem),
        _ => {}
    }
    // Last: it takes this page away, with its signals.
    session::begin(session);
    Ok(())
}
