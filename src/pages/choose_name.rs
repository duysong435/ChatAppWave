//! What an account made with Google still lacks: a username. The name is
//! Google's until the user writes another.

use nsh_core::prelude::*;

use super::{
    auth::{frame, valid_username},
    consent::{self, consent},
};
use crate::{
    google, session,
    supabase::auth::{self as api, Session},
    ui,
};

/// Somebody new, who is signed in once they have a username.
#[derive(Clone, PartialEq)]
pub(super) struct Newcomer {
    pub(super) session: Session,
    pub(super) shown: String,
}

/// `newcomer` is emptied to go back.
pub(super) fn choose_name(newcomer: Signal<Option<Newcomer>>) -> impl IntoElement {
    let known = newcomer.with_untracked(|new| new.as_ref().map(|new| new.shown.clone())).unwrap_or_default();
    // Google knows no name: the server put the username there.
    let known = if google::is_made_up(&known) { String::new() } else { known };
    let username = signal(google::username_of(&known));
    let shown = signal(known);
    let agreed = signal(false);
    let busy = signal(false);
    let error = signal(None::<&'static str>);

    let submit = move || {
        let Some(Newcomer { session, .. }) = newcomer.get_untracked() else {
            return;
        };
        let name = username.get_untracked().trim().to_lowercase();
        let shown = shown.get_untracked().trim().to_owned();
        let problem = if shown.is_empty() {
            Some(tr!("Nhập tên hiển thị, ví dụ Nguyễn Văn A."))
        } else if !valid_username(&name) {
            Some(tr!("Tên người dùng: 3-20 ký tự, chỉ gồm a-z, 0-9 và _."))
        } else if !agreed.get_untracked() {
            Some(tr!(consent::MISSING))
        } else {
            None
        };
        if problem.is_some() {
            error.set(problem);
            return;
        }
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            // First: without it the account is not made.
            api::agree(&session.access_token, consent::VERSION).await?;
            api::finish_sign_up(&session.access_token, &name, &shown).await?;
            // Last: it takes this page away, with its signals.
            session::begin(session);
            Ok(())
        });
    };
    let back = move || {
        if let Some(Newcomer { session, .. }) = newcomer.get_untracked() {
            session::drop_on_server(session);
        }
        newcomer.set(None);
    };

    frame(
        tr!("Chọn tên của bạn"),
        view()
            .gap_4()
            .child(ui::hint(tr!("Bạn bè thấy tên hiển thị, và tìm bạn bằng tên người dùng.")))
            .child(names(shown, username))
            .child(consent(agreed, error))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || if busy.get() { tr!("Đang xử lý…") } else { tr!("Vào Wave") },
                move || !busy.get(),
                submit,
            ))
            .child(view().items_center().child(ui::text_button(tr!("Quay lại"), back))),
    )
}

/// The two names of an account.
pub(super) fn names(shown: Signal<String>, username: Signal<String>) -> View {
    view()
        .gap_4()
        .child(
            ui::field(tr!("Tên hiển thị (ví dụ: Nguyễn Văn A)"), shown)
                .auto_capitalize(AutoCapitalize::Words)
                .auto_correct(false)
                .max_length(50_u32),
        )
        .child(
            ui::field(tr!("Tên người dùng (để bạn bè tìm)"), username)
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false),
        )
}
