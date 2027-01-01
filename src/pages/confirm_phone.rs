//! The code sent by SMS that proves a phone number, the last step of signing
//! up with one.

use nsh_core::{element::AutoFill, prelude::*};

use super::auth::frame;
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
    /// The shown name. `None`: signed up earlier, and only now back with the
    /// code.
    pub(super) shown: Option<String>,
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

    let submit = move || {
        let Some(Pending { phone, password, shown }) = pending.get_untracked() else {
            return;
        };
        let digits = code.get_untracked().trim().to_owned();
        if digits.is_empty() {
            error.set(Some(tr!("Nhập mã trong tin nhắn SMS.")));
            return;
        }
        dismiss_keyboard();
        again.set(false);
        ui::attempt(busy, error, async move {
            let session = match verified.get_untracked() {
                Some(session) => session,
                // Nobody was signed in to it before: it has no second step.
                None => api::verify_phone(&phone, &digits).await?.session,
            };
            verified.set(Some(session.clone()));
            // Whoever tried this number first chose the password of the
            // account, and the name: only the one with the code may.
            match api::change_password(&session.access_token, &password).await {
                Err(problem) if !problem.is("same_password") => return Err(problem),
                _ => {}
            }
            if let Some(shown) = shown {
                api::name_sign_up(&session.access_token, &shown).await?;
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
        tr!("Xác nhận số điện thoại"),
        view()
            .gap_4()
            .child(ui::hint(tr!("Đã gửi mã xác nhận qua SMS đến {0}.", Login::Phone(phone))))
            .child(
                ui::field(tr!("Mã trong SMS"), code)
                    .disabled(move || verified.with(Option::is_some))
                    .keyboard_type(KeyboardType::Number)
                    .auto_correct(false)
                    .auto_fill(AutoFill::OneTimeCode)
                    .max_length(10_u32),
            )
            .child(ui::error_line(error))
            .child(when(again, || ui::hint(tr!("Đã gửi lại mã."))))
            .child(ui::primary_button(
                move || if busy.get() { tr!("Đang xử lý…") } else { tr!("Xác nhận") },
                move || !busy.get(),
                submit,
            ))
            .child(
                view()
                    .items_center()
                    .child(when(
                        move || verified.with(Option::is_none),
                        move || ui::text_button(tr!("Gửi lại mã"), resend),
                    ))
                    .child(ui::text_button(tr!("Quay lại"), move || pending.set(None))),
            ),
    )
}
