//! The user's own page: who they are, and the way to every setting.

pub(super) mod me;
mod profile;
mod sounds;
mod theme;

pub(crate) use profile::profile;
pub(crate) use sounds::sound_choice;
pub(crate) use theme::theme_choice;

use nsh_base::{button, theme};
use nsh_core::{
    notifications::NotificationPermission, platform::Lifecycle,
    prelude::*,
};

use super::consent::open_policy;
use crate::{
    secret,
    appearance, chat, chat_head, icons, lock,
    nav::{self, Route},
    people,
    permit::{self, Need},
    quiet, session,
    sounds::{self as chosen_sounds, Kind},
    ui,
};

pub(super) fn account() -> impl IntoElement {
    let error = signal(None::<&'static str>);
    let opening = signal(false);
    ui::attempt(signal(false), error, me::refresh());
    let picture = computed(|| people::picture(&session::user_id()));

    ui::grouped_tab(
        view()
            .child(
                button()
                    .on_press(|| nav::push(Route::Profile))
                    .items_center()
                    .gap_1()
                    .pb_2()
                    .active(|s| s.opacity(0.7))
                    .child(ui::disc(me::name, picture, 104.0, || false))
                    .child(
                        text(me::name)
                            .number_of_lines(1)
                            .pt_2()
                            .text_size(px(24.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(when(
                        || !me::username().is_empty(),
                        || ui::hint(|| format!("@{}", me::username())),
                    )),
            )
            .child(ui::error_line(error))
            .child(ui::card().child(ui::setting(
                icons::USER_CIRCLE_FILL,
                ui::tile::VIOLET,
                "Trang cá nhân",
                || "Đăng bài và xem lại bài của bạn".to_owned(),
                || nav::push(Route::Wall(session::user_id())),
            )).child(ui::setting(
                icons::BOOKMARK_SIMPLE_FILL,
                ui::tile::BLUE,
                "Tin nhắn đã lưu",
                || "Ghi chú, ảnh và file cho riêng bạn".to_owned(),
                move || {
                    ui::attempt(opening, error, async {
                        nav::open_room(&chat::open_saved().await?);
                        Ok(())
                    });
                },
            )))
            .child(
                ui::card()
                    .child(ui::setting(
                        icons::STAR_FILL,
                        ui::tile::ORANGE,
                        "Tin đánh dấu sao",
                        || "Tin bạn muốn tìm lại nhanh".to_owned(),
                        || nav::push(Route::Starred),
                    ))
                    .child(ui::setting(
                        icons::CHAT_CIRCLE_DOTS_FILL,
                        ui::tile::GREEN,
                        "Tin nhắn nhanh",
                        || "Gõ / trong ô nhập để điền sẵn".to_owned(),
                        || nav::push(Route::QuickMessages),
                    ))
                    .child(ui::setting(
                        icons::KEY_FILL,
                        ui::tile::ORANGE,
                        "Tài khoản",
                        || "Email, mật khẩu, xóa tài khoản".to_owned(),
                        || nav::push(Route::Security),
                    ))
                    .child(ui::setting(
                        icons::PASSWORD_FILL,
                        ui::tile::RED,
                        "Xác minh hai bước",
                        || "Hỏi thêm mã khi đăng nhập".to_owned(),
                        || nav::push(Route::TwoStep),
                    ))
                    .child(ui::setting(
                        icons::LOCK_FILL,
                        ui::tile::GREEN,
                        "Quyền riêng tư",
                        || "Trạng thái hoạt động, người lạ, đã chặn".to_owned(),
                        || nav::push(Route::Blocked),
                    ))
                    .child(ui::setting(
                        icons::SHIELD_CHECK_FILL,
                        ui::tile::BLUE,
                        "Khóa ứng dụng",
                        || if lock::on() { "Đang bật" } else { "Đang tắt" }.to_owned(),
                        || nav::push(Route::Lock),
                    ))
                    .child(ui::setting(
                        icons::CHATS_CIRCLE_FILL,
                        ui::tile::TEAL,
                        "Trò chuyện bí mật",
                        || "Máy chủ cũng không đọc được".to_owned(),
                        || nav::push(Route::Secret),
                    ))
                    .child(ui::setting(
                        icons::EYE_SLASH_FILL,
                        ui::tile::VIOLET,
                        "Trò chuyện ẩn",
                        || "Mở bằng mã PIN riêng".to_owned(),
                        || nav::push(Route::Hidden(None)),
                    ))
                    .child(ui::setting(
                        icons::DEVICES_FILL,
                        ui::tile::TEAL,
                        "Thiết bị đăng nhập",
                        || "Xem và đăng xuất các thiết bị khác".to_owned(),
                        || nav::push(Route::Devices),
                    )),
            )
            .child(ui::card().child(notifications(error)).child(bubbles()).child(chosen_sounds::AVAILABLE.then(|| {
                ui::setting(
                    icons::SPEAKER_HIGH_FILL,
                    ui::tile::ORANGE,
                    "Âm thanh",
                    || {
                        let label = |kind| chosen_sounds::heard(kind, None).label;
                        format!("Tin nhắn: {} · Cuộc gọi: {}", label(Kind::Messages), label(Kind::Calls))
                    },
                    || nav::push(Route::Sounds(None)),
                )
            })).child(ui::setting(
                icons::CIRCLE_HALF_FILL,
                ui::tile::VIOLET,
                "Giao diện",
                || appearance::label().to_owned(),
                || nav::push(Route::Theme),
            )).child(ui::setting(
                icons::HARD_DRIVES_FILL,
                ui::tile::GRAY,
                "Bộ nhớ",
                || "Ảnh, video và tệp trên máy này".to_owned(),
                || nav::push(Route::Kept),
            )))
            .child(ui::card().child(ui::setting(
                icons::FILE_TEXT,
                ui::tile::GRAY,
                "Chính sách quyền riêng tư",
                || "Wave lưu gì, giữ bao lâu".to_owned(),
                move || open_policy(error),
            )).child(ui::setting(
                icons::SIGN_OUT_FILL,
                ui::tile::GRAY,
                "Đăng xuất",
                || "Tin chưa gửi được sẽ mất".to_owned(),
                sign_out,
            ))),
    )
}

/// In the header: the way to the profile.
pub(super) fn edit_button() -> impl IntoElement {
    ui::title_button(icons::PENCIL_SIMPLE, "Sửa hồ sơ", || nav::push(Route::Profile))
}

/// Whether notifications show. A press turns them off for a while or on again;
/// where the system blocks them, it leads to allowing them. Nothing where the app
/// has none.
fn notifications(error: Signal<Option<&'static str>>) -> impl IntoElement {
    let permission = signal(NotificationPermission::Unavailable);
    let busy = signal(false);
    // Again when the user comes back from the system's settings.
    effect(move || {
        if lifecycle() == Lifecycle::Active {
            spawn(async move {
                let now = notification_permission().await;
                let _ = permission.try_set(now);
            });
        }
    });
    let note = move || match permission.get() {
        NotificationPermission::Granted => match quiet::all() {
            Some(until) => quiet::label(until.as_deref()),
            None => "Đang bật".to_owned(),
        },
        _ => "Đang tắt. Chạm để bật".to_owned(),
    };
    when(
        move || permission.get() != NotificationPermission::Unavailable,
        move || {
            ui::setting(icons::BELL_FILL, ui::tile::RED, "Thông báo", note, move || {
                if permission.get_untracked() == NotificationPermission::Granted {
                    ui::attempt(busy, error, async {
                        let minutes = match untracked(quiet::all) {
                            Some(_) if ui::confirm("Bật lại thông báo?", "Bật lại").await => Some(Some(0)),
                            Some(_) => None,
                            None => quiet::ask().await,
                        };
                        match minutes {
                            Some(minutes) => quiet::set(None, minutes).await,
                            None => Ok(()),
                        }
                    });
                    return;
                }
                spawn(async move {
                    let before = notification_permission().await;
                    let now = request_notification_permission().await;
                    let _ = permission.try_set(now);
                    // Otherwise the system has just asked.
                    if now != NotificationPermission::Granted && before == NotificationPermission::Denied {
                        permit::explain(Need::Notifications);
                    }
                });
            })
        },
    )
}

/// Which conversations float over other apps; the system's settings have the
/// choice. Nothing where the phone has no bubbles.
fn bubbles() -> impl IntoElement {
    let setting = signal(chat_head::setting());
    // Again when the user comes back from there.
    effect(move || {
        if lifecycle() == Lifecycle::Active {
            setting.set(chat_head::setting());
        }
    });
    let note = move || setting.get().map(|setting| setting.label().to_owned()).unwrap_or_default();
    when(
        move || setting.with(Option::is_some),
        move || {
            ui::setting(icons::CHATS_CIRCLE_FILL, ui::tile::GREEN, "Bong bóng chat", note, chat_head::open_settings)
        },
    )
}

fn sign_out() {
    spawn(async {
        let question = if untracked(secret::has_keys) {
            "Đăng xuất khỏi Wave? Tin chưa gửi được sẽ mất. Trò chuyện bí mật chỉ mở lại được bằng mã khôi phục."
        } else {
            "Đăng xuất khỏi Wave? Tin chưa gửi được sẽ mất."
        };
        if ui::confirm(question, "Đăng xuất").await {
            session::end();
        }
    });
}
