//! Changing the user's own picture, name, words about them and phone number.

use nsh_core::{
    element::NavPage,
    geometry::DevicePixels,
    picker::{PickRequest, PickedFile},
    prelude::*,
};

use super::me;
use crate::{
    about, chat, people, phone, session,
    supabase::{
        ApiError, db, phones,
        storage::{self, Bucket},
    },
    ui,
};

/// The longer side of a person's picture.
const PICTURE_SIZE: i32 = 512;

/// As the server allows.
const BIO_LENGTH: u32 = 150;

pub(crate) fn profile() -> NavPage {
    let name = signal(untracked(me::name));
    // As the server has it; `None` until known, and then it is not changed.
    let bio_saved = computed(|| about::of(&session::user_id()).map(|about| about.bio));
    let bio = signal(bio_saved.get_untracked().unwrap_or_default());
    let phone_text = signal(String::new());
    // As `bio_saved`.
    let phone_saved = signal(None::<Option<String>>);
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    let saved = signal(false);

    if name.with_untracked(String::is_empty) {
        ui::attempt(busy, error, async move {
            me::refresh().await?;
            let _ = name.try_set(untracked(me::name));
            Ok(())
        });
    }
    if bio_saved.with_untracked(Option::is_none) {
        spawn(async move {
            match about::refresh(&session::user_id()).await {
                Ok(()) => {
                    let _ = bio.try_set(untracked(|| about::of(&session::user_id())).map(|of| of.bio).unwrap_or_default());
                }
                Err(error) => log::warn!("the user's words about them are not known: {error:?}"),
            }
        });
    }
    spawn(async move {
        let known = async { phones::mine(&session::token().await?).await }.await;
        if let Ok(number) = known {
            let _ = phone_text.try_set(number.clone().unwrap_or_default());
            let _ = phone_saved.try_set(Some(number));
        }
    });
    let picture = computed(|| people::picture(&session::user_id()));
    let save = move || {
        saved.set(false);
        dismiss_keyboard();
        let typed = phone_text.with_untracked(|text| text.trim().to_owned());
        let number = phone::normalize(&typed);
        if number.is_none() && !typed.is_empty() {
            error.set(Some("Số điện thoại không đúng. Ví dụ: 0912 345 678."));
            return;
        }
        let before = phone_saved.get_untracked();
        let words = bio.with_untracked(|bio| bio.trim().to_owned());
        let new_words = bio_saved.with_untracked(|before| before.as_ref().is_some_and(|before| *before != words));
        ui::attempt(busy, error, async move {
            let token = session::token().await?;
            db::rename_self(&token, &session::user_id(), name.get_untracked().trim()).await?;
            if new_words {
                about::set_bio(&words).await?;
            }
            if before.is_some_and(|before| before != number) {
                phones::set(&token, number.as_deref()).await?;
                let _ = phone_saved.try_set(Some(number));
            }
            let _ = saved.try_set(true);
            me::refresh().await?;
            about::refresh(&session::user_id()).await?;
            chat::refresh_conversations().await
        });
    };

    ui::page().title("Hồ sơ").header(ui::header("Hồ sơ", true)).child(ui::scroll_body(
        view()
            .child(
                view()
                    .items_center()
                    .child(ui::disc(move || name.get(), picture, 120.0))
                    .child(ui::text_button(
                        move || if picture.with(Option::is_some) { "Đổi ảnh đại diện" } else { "Chọn ảnh đại diện" },
                        move || ui::attempt(busy, error, choose_picture()),
                    ))
                    .child(when(
                        move || picture.with(Option::is_some),
                        move || {
                            ui::text_button("Gỡ ảnh", move || ui::attempt(busy, error, set_picture(None)))
                        },
                    )),
            )
            .child(ui::section("Tên hiển thị"))
            .child(ui::field("Tên hiển thị", name).max_length(50_u32))
            .child(when(
                move || bio_saved.with(Option::is_some),
                move || {
                    view()
                        .gap_3()
                        .child(ui::section("Giới thiệu"))
                        .child(ui::field("Vài dòng về bạn", bio).multiline(true).max_length(BIO_LENGTH).max_h(px(110.0)))
                        .child(ui::hint("Hiện trên trang cá nhân. Mọi người dùng Wave đều xem được."))
                },
            ))
            .child(when(
                move || phone_saved.with(Option::is_some),
                move || {
                    view()
                        .gap_3()
                        .child(ui::section("Số điện thoại"))
                        .child(ui::field("Số điện thoại", phone_text).keyboard_type(KeyboardType::Phone).max_length(24_u32))
                        .child(ui::hint(
                            "Không bắt buộc. Ai có số này sẽ tìm được bạn; người khác không thấy số. Để trống nếu không muốn.",
                        ))
                },
            ))
            .child(ui::error_line(error))
            .child(when(saved, || ui::hint("Đã lưu.")))
            .child(ui::primary_button(
                "Lưu",
                move || !busy.get() && name.with(|name| !name.trim().is_empty()),
                save,
            )),
    ))
}

async fn choose_picture() -> Result<(), ApiError> {
    let mut request = PickRequest::new(false, 1);
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
    request.quality = Some(percentage(0.8));
    match pick_images(request).await.into_iter().next() {
        Some(file) => set_picture(Some(file)).await,
        None => Ok(()),
    }
}

/// Shows a new picture of the user, or none, and deletes the old one.
async fn set_picture(file: Option<PickedFile>) -> Result<(), ApiError> {
    let token = session::token().await?;
    let me = session::user_id();
    let old = people::picture(&me);
    let new = match file {
        Some(file) => {
            let path = format!("{me}/{}", uuid::Uuid::new_v4());
            let bytes = file.data.bytes().to_vec();
            storage::upload(&token, Bucket::Avatars, &path, &file.mime, bytes).await?;
            Some(path)
        }
        None => None,
    };
    db::set_picture(&token, &me, new.as_deref()).await?;
    people::learn_pictures(std::iter::once((me, new)));
    if let Some(old) = old
        && let Err(error) = storage::delete(&token, Bucket::Avatars, &[old]).await
    {
        log::warn!("the old picture stays: {error:?}");
    }
    Ok(())
}
