//! The second step of signing in, for whoever turned two-step verification on:
//! the code of their authenticator app, or the recovery code.

use nsh_core::prelude::*;

use super::{auth::frame, proof::code_field};
use crate::{
    session,
    supabase::{
        ApiError,
        auth::{Entry, Session},
        factors,
    },
    ui,
};

/// `waiting` is emptied to go back. `then` goes on with the session; it shows
/// another page last, which takes this one away with its signals.
pub(super) fn enter_code<F>(waiting: Signal<Option<Entry>>, then: impl Fn(Session) -> F + Copy + 'static) -> impl IntoElement
where
    F: Future<Output = Result<(), ApiError>> + 'static,
{
    let code = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    // A code works once: its session is kept for another try at what follows.
    let passed = signal(None::<Session>);

    let submit = move || {
        let Some(Entry { session, factor: Some(factor) }) = waiting.get_untracked() else {
            return;
        };
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            let session = match passed.get_untracked() {
                Some(session) => session,
                None => factors::pass(session, &factor, &code.get_untracked()).await?,
            };
            passed.set(Some(session.clone()));
            then(session).await
        });
    };
    let back = move || {
        let session = passed.get_untracked().or(waiting.get_untracked().map(|entry| entry.session));
        if let Some(session) = session {
            session::drop_on_server(session);
        }
        waiting.set(None);
    };

    frame(
        tr!("Xác minh hai bước"),
        view()
            .gap_4()
            .child(ui::hint(tr!("Nhập mã 6 số đang hiện trong ứng dụng xác thực của bạn.")))
            .child(
                code_field(tr!("Mã xác minh"), code)
                    .disabled(move || passed.with(Option::is_some))
                    .return_key_type(ReturnKeyType::Go)
                    .on_submit(move |_: &str| submit()),
            )
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || if busy.get() { tr!("Đang xử lý…") } else { tr!("Tiếp tục") },
                move || !busy.get() && code.with(|text| !text.is_empty()),
                submit,
            ))
            .child(ui::hint(
                tr!("Mất điện thoại? Nhập mã khôi phục 20 số vào ô trên. Mã này tắt xác minh hai bước; vào được rồi thì bật lại trong tab Tài khoản."),
            ))
            .child(view().items_center().child(ui::text_button(tr!("Quay lại"), back))),
    )
}
