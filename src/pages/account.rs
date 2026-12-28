//! The user's own name, and signing out.

use nsh_core::{element::NavPage, prelude::*};

use crate::{chat, nav::{self, Route}, session, supabase::db, ui};

pub(crate) fn account() -> NavPage {
    let name = signal(String::new());
    let username = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let saved = signal(false);

    ui::attempt(busy, error, async move {
        let token = session::token().await?;
        if let Some(me) = db::profile(&token, &session::user_id()).await? {
            name.set(me.display_name);
            username.set(me.username);
        }
        Ok(())
    });
    let save = move || {
        saved.set(false);
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            let token = session::token().await?;
            db::rename_self(&token, &session::user_id(), name.get_untracked().trim()).await?;
            saved.set(true);
            chat::refresh_conversations().await
        });
    };

    ui::page().title("Tài khoản").header(ui::header("Tài khoản", true)).child(ui::scroll_body(
        view()
            .child(ui::hint(move || format!("@{}", username.get())))
            .child(ui::section("Tên hiển thị"))
            .child(ui::field("Tên hiển thị", name).max_length(50_u32))
            .child(ui::error_line(error))
            .child(when(saved, || ui::hint("Đã lưu.")))
            .child(ui::primary_button(
                "Lưu",
                move || !busy.get() && name.with(|name| !name.trim().is_empty()),
                save,
            ))
            .child(
                view()
                    .items_center()
                    .pt_4()
                    .child(ui::text_button("Đổi mật khẩu, xóa tài khoản", || nav::push(Route::Security)))
                    .child(ui::text_button("Đăng xuất", sign_out)),
            ),
    ))
}

fn sign_out() {
    spawn(async {
        if ui::confirm("Đăng xuất khỏi ChatWave? Tin chưa gửi được sẽ mất.", "Đăng xuất").await {
            session::end();
        }
    });
}
