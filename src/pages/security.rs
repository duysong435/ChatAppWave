//! Changing the password, and deleting the account. Both ask for the current
//! password: a phone left unlocked is not enough.

use nsh_core::{element::NavPage, prelude::*};

use crate::{
    pages::auth::MIN_PASSWORD,
    session,
    supabase::{auth, db},
    ui,
};

pub(crate) fn security() -> NavPage {
    let current = signal(String::new());
    let new = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let saved = signal(false);

    let ready = move || !busy.get() && current.with(|text| !text.is_empty());
    let change = move || {
        saved.set(false);
        dismiss_keyboard();
        if new.with_untracked(|text| text.chars().count() < MIN_PASSWORD) {
            error.set(Some("Mật khẩu mới cần ít nhất 8 ký tự."));
            return;
        }
        ui::attempt(busy, error, async move {
            let (old, secret) = (current.get_untracked(), new.get_untracked());
            let token = session::confirm_password(&old).await?;
            auth::change_password(&token, &secret).await?;
            let _ = current.try_set(String::new());
            let _ = new.try_set(String::new());
            let _ = saved.try_set(true);
            Ok(())
        });
    };
    let delete = move || {
        saved.set(false);
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            let password = current.get_untracked();
            if ui::confirm("Xóa tài khoản và mọi tin nhắn của bạn? Không thể khôi phục.", "Xóa tài khoản").await {
                let token = session::confirm_password(&password).await?;
                db::delete_account(&token).await?;
                session::forget();
            }
            Ok(())
        });
    };

    ui::page().title("Bảo mật").header(ui::header("Bảo mật", true)).child(ui::scroll_body(
        view()
            .child(ui::section("Mật khẩu hiện tại"))
            .child(ui::field("Mật khẩu hiện tại", current).masked(true))
            .child(ui::error_line(error))
            .child(when(saved, || ui::hint("Đã đổi mật khẩu.")))
            .child(ui::section("Đổi mật khẩu"))
            .child(ui::field("Mật khẩu mới", new).masked(true))
            .child(ui::primary_button("Đổi mật khẩu", ready, change))
            .child(ui::section("Xóa tài khoản"))
            .child(ui::hint(
                "Nhập mật khẩu hiện tại ở trên. Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người.",
            ))
            .child(ui::danger_button("Xóa tài khoản", ready, delete)),
    ))
}
