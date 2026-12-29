//! Changing the password, and deleting the account. Both ask for the current
//! password: a phone left unlocked is not enough.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use crate::{
    pages::auth::MIN_PASSWORD,
    session,
    supabase::{
        ApiError,
        auth::{self, Login},
        db,
        storage::{self, Bucket},
    },
    ui,
};

/// Deletes what the user uploaded: the database cannot, when the account goes.
async fn delete_files(token: &str) -> Result<(), ApiError> {
    // As many times as there are pages; one that stays must not be a loop
    // without end.
    for _ in 0..200 {
        let files = db::my_files(token).await?;
        if files.is_empty() {
            return Ok(());
        }
        for bucket in [Bucket::Media, Bucket::Avatars] {
            let paths: Vec<String> =
                files.iter().filter(|f| f.bucket == bucket.id()).map(|f| f.path.clone()).collect();
            if !paths.is_empty() {
                storage::delete(token, bucket, &paths).await?;
            }
        }
    }
    Err(ApiError::Unexpected)
}

/// One subject of the page, in a card.
fn part(title: &'static str) -> View {
    ui::card().px_4().pb_4().gap_3().child(ui::section(title))
}

pub(crate) fn security() -> NavPage {
    let current = signal(String::new());
    let new = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let saved = signal(false);
    let login = signal(None::<Login>);
    // Only to show it: without a network it is left out.
    spawn(async move {
        if let Ok(token) = session::token().await
            && let Ok(address) = auth::login(&token).await
        {
            let _ = login.try_set(Some(address));
        }
    });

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
                delete_files(&token).await?;
                db::delete_account(&token).await?;
                session::forget();
            }
            Ok(())
        });
    };

    ui::page().title("Tài khoản").header(ui::header("Tài khoản", true)).child(ui::grouped_body(
        view()
            .child(when(
                move || login.with(Option::is_some),
                move || {
                    let by_phone = login.with_untracked(|login| matches!(login, Some(Login::Phone(_))));
                    part(if by_phone { "Số điện thoại đăng nhập" } else { "Email" }).child(
                        text(move || login.with(|login| login.as_ref().map(ToString::to_string).unwrap_or_default()))
                            .text_size(px(16.0))
                            .text_color(move || theme().card_foreground),
                    )
                },
            ))
            .child(
                part("Mật khẩu hiện tại")
                    .child(ui::field("Mật khẩu hiện tại", current).masked(true))
                    .child(ui::error_line(error))
                    .child(when(saved, || ui::hint("Đã đổi mật khẩu."))),
            )
            .child(
                part("Đổi mật khẩu")
                    .child(ui::field("Mật khẩu mới", new).masked(true))
                    .child(ui::primary_button("Đổi mật khẩu", ready, change)),
            )
            .child(
                part("Xóa tài khoản")
                    .child(ui::hint(
                        "Nhập mật khẩu hiện tại ở trên. Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người.",
                    ))
                    .child(ui::danger_button("Xóa tài khoản", ready, delete)),
            ),
    ))
}
