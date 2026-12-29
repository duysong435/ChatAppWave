//! The code sent by SMS that proves a phone number, the last step of signing
//! up with one.

use nsh_core::{element::AutoFill, prelude::*};

use super::auth::{frame, valid_username};
use crate::{
    session,
    supabase::auth::{self as api, Login, Session},
    ui,
};

/// An account that waits for its code.
#[derive(Clone, PartialEq)]
pub(super) struct Pending {
    pub(super) phone: String,
    pub(super) password: String,
    /// Username and shown name. `None`: signed up earlier, and only now back
    /// with the code.
    pub(super) names: Option<(String, String)>,
}

/// `pending` is emptied to go back.
pub(super) fn confirm_phone(pending: Signal<Option<Pending>>) -> impl IntoElement {
    let account = pending.get_untracked();
    let phone = account.as_ref().map(|account| account.phone.clone()).unwrap_or_default();
    let code = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let again = signal(false);
    // A code works once: its session is kept for another try at what follows.
    let verified = signal(None::<Session>);
    // Somebody took the username meanwhile.
    let taken = signal(false);
    let username = signal(String::new());

    let submit = move || {
        let Some(Pending { phone, password, names }) = pending.get_untracked() else {
            return;
        };
        let digits = code.get_untracked().trim().to_owned();
        let other = username.get_untracked().trim().to_lowercase();
        let problem = if digits.is_empty() {
            Some("Nhập mã trong tin nhắn SMS.")
        } else if taken.get_untracked() && !valid_username(&other) {
            Some("Tên người dùng: 3-20 ký tự, chỉ gồm a-z, 0-9 và _.")
        } else {
            None
        };
        if problem.is_some() {
            error.set(problem);
            return;
        }
        dismiss_keyboard();
        again.set(false);
        ui::attempt(busy, error, async move {
            let session = match verified.get_untracked() {
                Some(session) => session,
                None => api::verify_phone(&phone, &digits).await?,
            };
            verified.set(Some(session.clone()));
            // Whoever tried this number first chose the password of the
            // account, and the names: only the one with the code may.
            match api::change_password(&session.access_token, &password).await {
                Err(problem) if !problem.is("same_password") => return Err(problem),
                _ => {}
            }
            if let Some((name, shown)) = names {
                let name = if taken.get_untracked() { other } else { name };
                if let Err(problem) = api::finish_sign_up(&session.access_token, &name, &shown).await {
                    if problem.is("CW017") {
                        taken.set(true);
                    }
                    return Err(problem);
                }
            }
            // Last: it takes this page away, with its signals.
            session::begin(session);
            Ok(())
        });
    };
    let resend = move || {
        let Some(Pending { phone, .. }) = pending.get_untracked() else {
            return;
        };
        again.set(false);
        ui::attempt(busy, error, async move {
            api::resend_code(&phone).await?;
            code.set(String::new());
            again.set(true);
            Ok(())
        });
    };

    frame(
        "Xác nhận số điện thoại",
        view()
            .gap_4()
            .child(ui::hint(format!("Đã gửi mã xác nhận qua SMS đến {}.", Login::Phone(phone))))
            .child(
                ui::field("Mã trong SMS", code)
                    .disabled(move || verified.with(Option::is_some))
                    .keyboard_type(KeyboardType::Number)
                    .auto_correct(false)
                    .auto_fill(AutoFill::OneTimeCode)
                    .max_length(10_u32),
            )
            .child(when(taken, move || {
                ui::field("Tên người dùng khác", username)
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
            }))
            .child(ui::error_line(error))
            .child(when(again, || ui::hint("Đã gửi lại mã.")))
            .child(ui::primary_button(
                move || if busy.get() { "Đang xử lý…" } else { "Xác nhận" },
                move || !busy.get(),
                submit,
            ))
            .child(
                view()
                    .items_center()
                    .child(when(
                        move || verified.with(Option::is_none),
                        move || ui::text_button("Gửi lại mã", resend),
                    ))
                    .child(ui::text_button("Quay lại", move || pending.set(None))),
            ),
    )
}
