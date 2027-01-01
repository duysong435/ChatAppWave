//! Google led to an account that was there before. Anybody could have made it
//! with that address, so its password is asked for once: who knows it keeps
//! everything as it is, and who does not has the others signed out.

use nsh_core::{element::AutoFill, prelude::*};

use super::auth::frame;
use crate::{
    session,
    supabase::auth::{self as api, Session},
    ui,
};

/// `joining` is emptied to go back.
pub(super) fn join_google(joining: Signal<Option<Session>>) -> impl IntoElement {
    let password = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);

    let submit = move || {
        let Some(session) = joining.get_untracked() else {
            return;
        };
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            if api::settle_google(&session.access_token, Some(&password.get_untracked())).await? {
                // Last: it takes this page away, with its signals.
                session::begin(session);
            } else {
                let _ = error.try_set(Some(tr!("Mật khẩu không đúng.")));
            }
            Ok(())
        });
    };
    let without = move || {
        let Some(session) = joining.get_untracked() else {
            return;
        };
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            let question = tr!("Tiếp tục bằng Google? Mật khẩu cũ và số điện thoại đăng nhập bị xóa, mọi thiết bị khác bị đăng xuất. Tin nhắn và bạn bè vẫn còn.");
            if ui::confirm(question, tr!("Tiếp tục")).await {
                api::settle_google(&session.access_token, None).await?;
                session::begin(session);
            }
            Ok(())
        });
    };
    let back = move || {
        if let Some(session) = joining.get_untracked() {
            session::drop_on_server(session);
        }
        joining.set(None);
    };

    frame(
        tr!("Email này đã có tài khoản"),
        view()
            .gap_4()
            .child(ui::hint(
                tr!("Nhập mật khẩu Wave của tài khoản đó, chỉ lần này. Mật khẩu được giữ nguyên và không thiết bị nào bị đăng xuất."),
            ))
            .child(ui::field(tr!("Mật khẩu"), password).masked(true).auto_fill(AutoFill::Password))
            .child(ui::error_line(error))
            .child(ui::primary_button(
                move || if busy.get() { tr!("Đang xử lý…") } else { tr!("Vào Wave") },
                move || !busy.get() && password.with(|text| !text.is_empty()),
                submit,
            ))
            .child(view().items_center().child(ui::text_button(tr!("Tôi không biết mật khẩu"), without)))
            .child(view().items_center().child(ui::text_button(tr!("Quay lại"), back))),
    )
}
