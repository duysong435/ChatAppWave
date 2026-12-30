//! Changing the password, and deleting the account. Both ask for the current
//! password: a phone left unlocked is not enough. An account made with Google
//! has none until the user sets one here: Google is asked again instead.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*, time::unix_ms};

use crate::{
    google,
    pages::auth::{MIN_PASSWORD, google_button},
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

/// How long Google's word is good for. The server deletes no account later than
/// ten minutes after it, and by then the files would be gone already.
const GOOD_MS: f64 = 9.0 * 60_000.0;

/// How the user shows that it is them.
#[derive(Clone, Copy)]
struct Proof {
    /// The password, or else Google.
    by_password: Signal<bool>,
    password: Signal<String>,
    /// When Google said so.
    confirmed: Signal<Option<f64>>,
}

impl Proof {
    fn given(self) -> bool {
        if self.by_password.get() {
            self.password.with(|text| !text.is_empty())
        } else {
            self.confirmed.get().is_some()
        }
    }

    /// A token of a session begun just now.
    async fn token(self) -> Result<String, ApiError> {
        if self.by_password.get_untracked() {
            return session::confirm_password(&self.password.get_untracked()).await;
        }
        if self.confirmed.get_untracked().is_none_or(|at| unix_ms() - at > GOOD_MS) {
            self.confirmed.set(None);
            return Err(ApiError::Refused { status: 400, code: "CW007".to_owned() });
        }
        session::token().await
    }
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
    // As accounts have been before Google, until the server says otherwise.
    let has_password = signal(true);
    let confirmed = signal(None::<f64>);
    let proof = Proof { by_password: has_password, password: current, confirmed };
    // Of somebody who left this page before Google answered.
    google::forget();
    spawn(async move {
        let Ok(token) = session::token().await else {
            return;
        };
        if let Ok(has) = auth::has_password(&token).await {
            let _ = has_password.try_set(has);
        }
        // Only to show it: without a network it is left out.
        if let Ok(address) = auth::login(&token).await {
            let _ = login.try_set(Some(address));
        }
    });
    google::when_back(busy, error, move |session| async move {
        session::confirm_google(session).await?;
        let _ = confirmed.try_set(Some(unix_ms()));
        Ok(())
    });
    let ask_google = move || {
        saved.set(false);
        dismiss_keyboard();
        ui::attempt(busy, error, async move {
            let email = login.with_untracked(|login| login.as_ref().map(ToString::to_string));
            google::ask(email.as_deref()).await
        });
    };

    let ready = move || !busy.get() && proof.given();
    let change = move || {
        saved.set(false);
        dismiss_keyboard();
        if new.with_untracked(|text| text.chars().count() < MIN_PASSWORD) {
            error.set(Some("Mật khẩu mới cần ít nhất 8 ký tự."));
            return;
        }
        ui::attempt(busy, error, async move {
            let secret = new.get_untracked();
            let token = proof.token().await?;
            auth::change_password(&token, &secret).await?;
            let _ = current.try_set(String::new());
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
            if ui::confirm("Xóa tài khoản và mọi tin nhắn của bạn? Không thể khôi phục.", "Xóa tài khoản").await {
                let token = proof.token().await?;
                delete_files(&token).await?;
                db::delete_account(&token).await?;
                session::forget();
            }
            Ok(())
        });
    };

    ui::titled_page("Tài khoản").child(ui::grouped_body(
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
                when(has_password, move || {
                    part("Mật khẩu hiện tại")
                        .child(ui::field("Mật khẩu hiện tại", current).masked(true))
                        .child(ui::error_line(error))
                        .child(when(saved, || ui::hint("Đã lưu mật khẩu mới.")))
                })
                .otherwise(move || {
                    part("Xác nhận đó là bạn")
                        .child(
                            when(move || confirmed.get().is_some(), || {
                                ui::hint("Đã xác nhận. Bạn tạo mật khẩu hoặc xóa tài khoản được trong ít phút tới.")
                            })
                            .otherwise(move || {
                                view()
                                    .gap_3()
                                    .child(ui::hint(
                                        "Bạn đăng nhập bằng Google và chưa có mật khẩu. Xác nhận trước khi tạo mật khẩu hoặc xóa tài khoản.",
                                    ))
                                    .child(google_button("Xác nhận bằng Google", move || !busy.get(), ask_google))
                            }),
                        )
                        .child(ui::error_line(error))
                }),
            )
            .child(
                part("Đặt mật khẩu")
                    .child(ui::field("Mật khẩu mới", new).masked(true))
                    .child(ui::primary_button(
                        move || if has_password.get() { "Đổi mật khẩu" } else { "Tạo mật khẩu" },
                        ready,
                        change,
                    )),
            )
            .child(
                part("Xóa tài khoản")
                    .child(ui::hint(move || {
                        if has_password.get() {
                            "Nhập mật khẩu hiện tại ở trên. Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người."
                        } else if confirmed.get().is_some() {
                            "Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người."
                        } else {
                            "Xác nhận bằng Google ở trên. Hồ sơ, bạn bè và mọi tin nhắn bạn đã gửi sẽ bị xóa với tất cả mọi người."
                        }
                    }))
                    .child(ui::danger_button("Xóa tài khoản", ready, delete)),
            ),
    ))
}
