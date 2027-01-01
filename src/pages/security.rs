//! Changing the password, and deleting the account. Both ask for the current
//! password: a phone left unlocked is not enough. An account made with Google
//! has none until the user sets one here: Google is asked again instead.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use super::{auth::MIN_PASSWORD, proof::Proof};
use crate::{
    session,
    supabase::{
        ApiError,
        auth::{self, Login},
        db, stickers,
        storage::{self, Bucket},
    },
    ui,
};

/// Deletes what the user uploaded: the database cannot, when the account goes.
async fn delete_files(token: &str) -> Result<(), ApiError> {
    // As many times as there are pages; one that stays must not be a loop
    // without end.
    for _ in 0..200 {
        let mut files = db::my_files(token).await?;
        files.extend(stickers::files(token).await?);
        if files.is_empty() {
            return Ok(());
        }
        for bucket in [Bucket::Media, Bucket::Avatars, Bucket::Stickers] {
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
    let new = signal(String::new());
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let saved = signal(false);
    let proof = Proof::new(busy, error);
    let Proof { by_password: has_password, account, confirmed, .. } = proof;

    let ready = move || !busy.get() && proof.given();
    let change = move || {
        saved.set(false);
        dismiss_keyboard();
        if new.with_untracked(|text| text.chars().count() < MIN_PASSWORD) {
            error.set(Some(tr!("Mật khẩu mới cần ít nhất 8 ký tự.")));
            return;
        }
        ui::attempt(busy, error, async move {
            let secret = new.get_untracked();
            let token = proof.token().await?;
            auth::change_password(&token, &secret).await?;
            proof.clear();
            let _ = new.try_set(String::new());
            let _ = has_password.try_set(true);
            let _ = saved.try_set(true);
            Ok(())
        });
    };
    let delete = move || {
        saved.set(false);
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            if ui::confirm(tr!("Xóa tài khoản và mọi tin nhắn của bạn? Không thể khôi phục."), tr!("Xóa tài khoản")).await {
                let token = proof.token().await?;
                delete_files(&token).await?;
                db::delete_account(&token).await?;
                session::forget();
            }
            Ok(())
        });
    };

    ui::titled_page(tr!("Tài khoản")).child(ui::grouped_body(
        view()
            .child(when(
                move || account.with(Option::is_some),
                move || {
                    let login = account.with_untracked(|account| account.as_ref().map(|account| account.login.clone()));
                    let by_phone = matches!(login, Some(Login::Phone(_)));
                    part(if by_phone { tr!("Số điện thoại đăng nhập") } else { "Email" }).child(
                        text(login.map(|login| login.to_string()).unwrap_or_default())
                            .text_size(px(16.0))
                            .text_color(move || theme().card_foreground),
                    )
                },
            ))
            .child(proof.fields(
                tr!("Bạn đăng nhập bằng Google và chưa có mật khẩu. Xác nhận trước khi tạo mật khẩu hoặc xóa tài khoản."),
            ))
            .child(
                part(tr!("Đặt mật khẩu"))
                    .child(ui::field(tr!("Mật khẩu mới"), new).masked(true))
                    .child(ui::primary_button(
                        move || if has_password.get() { tr!("Đổi mật khẩu") } else { tr!("Tạo mật khẩu") },
                        ready,
                        change,
                    ))
                    .child(when(saved, || ui::hint(tr!("Đã lưu mật khẩu mới.")))),
            )
            .child(
                part(tr!("Xóa tài khoản"))
                    .child(ui::hint(move || {
                        if has_password.get() {
                            tr!("Nhập mật khẩu hiện tại ở trên. Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người.")
                        } else if confirmed.get().is_some() {
                            tr!("Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người.")
                        } else {
                            tr!("Xác nhận bằng Google ở trên. Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người.")
                        }
                    }))
                    .child(ui::danger_button(tr!("Xóa tài khoản"), ready, delete)),
            ),
    ))
}
