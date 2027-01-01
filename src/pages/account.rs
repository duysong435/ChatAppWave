//! The user's own page: who they are, and the way to every setting.

pub(super) mod me;
mod profile;
mod sounds;
mod language;
mod theme;

pub(crate) use profile::profile;
pub(crate) use sounds::sound_choice;
pub(crate) use language::language_choice;
pub(crate) use theme::theme_choice;

use nsh_base::{button, theme};
use nsh_core::{
    notifications::NotificationPermission, platform::Lifecycle,
    prelude::*,
};

use super::consent::open_policy;
use crate::{
    secret,
    appearance, chat, chat_head, icons, language as shown_language, lock,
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
                shown_language::either("Trang cá nhân", "My page"),
                || tr!("Đăng bài và xem lại bài của bạn").to_owned(),
                || nav::push(Route::Wall(session::user_id())),
            )).child(ui::setting(
                icons::BOOKMARK_SIMPLE_FILL,
                ui::tile::BLUE,
                tr!("Tin nhắn đã lưu"),
                || tr!("Ghi chú, ảnh và file cho riêng bạn").to_owned(),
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
                        tr!("Tin đánh dấu sao"),
                        || tr!("Tin bạn muốn tìm lại nhanh").to_owned(),
                        || nav::push(Route::Starred),
                    ))
                    .child(ui::setting(
                        icons::CHAT_CIRCLE_DOTS_FILL,
                        ui::tile::GREEN,
                        tr!("Tin nhắn nhanh"),
                        || tr!("Gõ / trong ô nhập để điền sẵn").to_owned(),
                        || nav::push(Route::QuickMessages),
                    ))
                    .child(ui::setting(
                        icons::KEY_FILL,
                        ui::tile::ORANGE,
                        tr!("Tài khoản"),
                        || tr!("Email, mật khẩu, xóa tài khoản").to_owned(),
                        || nav::push(Route::Security),
                    ))
                    .child(ui::setting(
                        icons::PASSWORD_FILL,
                        ui::tile::RED,
                        tr!("Xác minh hai bước"),
                        || tr!("Hỏi thêm mã khi đăng nhập").to_owned(),
                        || nav::push(Route::TwoStep),
                    ))
                    .child(ui::setting(
                        icons::LOCK_FILL,
                        ui::tile::GREEN,
                        tr!("Quyền riêng tư"),
                        || tr!("Trạng thái hoạt động, người lạ, đã chặn").to_owned(),
                        || nav::push(Route::Blocked),
                    ))
                    .child(ui::setting(
                        icons::SHIELD_CHECK_FILL,
                        ui::tile::BLUE,
                        tr!("Khóa ứng dụng"),
                        || if lock::on() { tr!("Đang bật") } else { tr!("Đang tắt") }.to_owned(),
                        || nav::push(Route::Lock),
                    ))
                    .child(ui::setting(
                        icons::CHATS_CIRCLE_FILL,
                        ui::tile::TEAL,
                        tr!("Trò chuyện bí mật"),
                        || tr!("Máy chủ cũng không đọc được").to_owned(),
                        || nav::push(Route::Secret),
                    ))
                    .child(ui::setting(
                        icons::EYE_SLASH_FILL,
                        ui::tile::VIOLET,
                        tr!("Trò chuyện ẩn"),
                        || tr!("Mở bằng mã PIN riêng").to_owned(),
                        || nav::push(Route::Hidden(None)),
                    ))
                    .child(ui::setting(
                        icons::DEVICES_FILL,
                        ui::tile::TEAL,
                        tr!("Thiết bị đăng nhập"),
                        || tr!("Xem và đăng xuất các thiết bị khác").to_owned(),
                        || nav::push(Route::Devices),
                    )),
            )
            .child(ui::card().child(notifications(error)).child(bubbles()).child(chosen_sounds::AVAILABLE.then(|| {
                ui::setting(
                    icons::SPEAKER_HIGH_FILL,
                    ui::tile::ORANGE,
                    tr!("Âm thanh"),
                    || {
                        let label = |kind| chosen_sounds::heard(kind, None).label;
                        tr!("Tin nhắn: {0} · Cuộc gọi: {1}", label(Kind::Messages), label(Kind::Calls))
                    },
                    || nav::push(Route::Sounds(None)),
                )
            })).child(ui::setting(
                icons::CIRCLE_HALF_FILL,
                ui::tile::VIOLET,
                tr!("Giao diện"),
                || appearance::label().to_owned(),
                || nav::push(Route::Theme),
            )).child(ui::setting(
                icons::TRANSLATE_FILL,
                ui::tile::GREEN,
                tr!("Ngôn ngữ"),
                || shown_language::label().to_owned(),
                || nav::push(Route::Language),
            )).child(ui::setting(
                icons::HARD_DRIVES_FILL,
                ui::tile::GRAY,
                tr!("Bộ nhớ"),
                || tr!("Ảnh, video và tệp trên máy này").to_owned(),
                || nav::push(Route::Kept),
            )))
            .child(ui::card().child(ui::setting(
                icons::FILE_TEXT,
                ui::tile::GRAY,
                tr!("Chính sách quyền riêng tư"),
                || tr!("Wave lưu gì, giữ bao lâu").to_owned(),
                move || open_policy(error),
            )).child(ui::setting(
                icons::SIGN_OUT_FILL,
                ui::tile::GRAY,
                tr!("Đăng xuất"),
                || tr!("Tin chưa gửi được sẽ mất").to_owned(),
                sign_out,
            ))),
    )
}

/// In the header: the way to the profile.
pub(super) fn edit_button() -> impl IntoElement {
    ui::title_button(icons::PENCIL_SIMPLE, tr!("Sửa hồ sơ"), || nav::push(Route::Profile))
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
            None => tr!("Đang bật").to_owned(),
        },
        _ => tr!("Đang tắt. Chạm để bật").to_owned(),
    };
    when(
        move || permission.get() != NotificationPermission::Unavailable,
        move || {
            ui::setting(icons::BELL_FILL, ui::tile::RED, tr!("Thông báo"), note, move || {
                if permission.get_untracked() == NotificationPermission::Granted {
                    ui::attempt(busy, error, async {
                        let minutes = match untracked(quiet::all) {
                            Some(_) if ui::confirm(tr!("Bật lại thông báo?"), tr!("Bật lại")).await => Some(Some(0)),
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
            ui::setting(icons::CHATS_CIRCLE_FILL, ui::tile::GREEN, tr!("Bong bóng chat"), note, chat_head::open_settings)
        },
    )
}

fn sign_out() {
    spawn(async {
        let question = if untracked(secret::has_keys) {
            tr!("Đăng xuất khỏi Wave? Tin chưa gửi được sẽ mất. Trò chuyện bí mật chỉ mở lại được bằng mã khôi phục.")
        } else {
            tr!("Đăng xuất khỏi Wave? Tin chưa gửi được sẽ mất.")
        };
        if ui::confirm(question, tr!("Đăng xuất")).await {
            session::end();
        }
    });
}
