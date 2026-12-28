//! The user's own page: who they are, and the way to every setting.

mod me;
mod profile;
mod theme;

pub(crate) use profile::profile;
pub(crate) use theme::theme_choice;

use nsh_base::{button, theme};
use nsh_core::{
    element::ImageSrc, mobile::open_app_settings, notifications::NotificationPermission, platform::Lifecycle,
    prelude::*,
};

use crate::{
    appearance,
    nav::{self, Route},
    people, session, ui,
};

pub(super) fn account() -> impl IntoElement {
    let error = signal(None::<&'static str>);
    ui::attempt(signal(false), error, me::refresh());
    let picture = computed(|| people::picture(&session::user_id()));

    ui::tab_body(
        view()
            .child(
                button()
                    .on_press(|| nav::push(Route::Profile))
                    .items_center()
                    .gap_3()
                    .pt_4()
                    .pb_4()
                    .active(|s| s.opacity(0.7))
                    .child(ui::disc(me::name, picture, 120.0))
                    .child(
                        text(me::name)
                            .number_of_lines(1)
                            .text_size(px(28.0))
                            .text_color(move || theme().foreground),
                    )
                    .child(when(
                        || !me::username().is_empty(),
                        || ui::hint(|| format!("@{}", me::username())),
                    )),
            )
            .child(ui::error_line(error))
            .child(row(
                include_str!("account/devices.svg"),
                "Thiết bị đăng nhập",
                || "Xem và đăng xuất các thiết bị khác".to_owned(),
                || nav::push(Route::Devices),
            ))
            .child(row(
                include_str!("account/key.svg"),
                "Tài khoản",
                || "Email, mật khẩu, xóa tài khoản".to_owned(),
                || nav::push(Route::Security),
            ))
            .child(row(
                include_str!("account/lock.svg"),
                "Quyền riêng tư",
                || "Tài khoản đã chặn".to_owned(),
                || nav::push(Route::Blocked),
            ))
            .child(notifications())
            .child(row(
                include_str!("account/theme.svg"),
                "Giao diện",
                || appearance::label().to_owned(),
                || nav::push(Route::Theme),
            ))
            .child(row(
                include_str!("account/leave.svg"),
                "Đăng xuất",
                || "Tin chưa gửi được sẽ mất".to_owned(),
                sign_out,
            )),
    )
}

/// In the header: the way to the profile.
pub(super) fn edit_button() -> impl IntoElement {
    button().on_press(|| nav::push(Route::Profile)).accessibility_label("Sửa hồ sơ").p_2().active(|s| s.opacity(0.6)).child(
        svg(ImageSrc::svg_markup(include_str!("account/edit.svg"))).size(px(24.0)).text_color(move || theme().foreground),
    )
}

/// A setting: its icon, its name, and what is in it or how it is set.
fn row(
    icon: &'static str,
    title: &'static str,
    note: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .on_press(on_press)
        .accessibility_label(SharedString::from(title))
        .flex_row()
        .items_center()
        .gap_5()
        .px_2()
        .py_3()
        .rounded(move || theme().radius)
        .active(|s| s.bg(move || theme().muted))
        .child(svg(ImageSrc::svg_markup(icon)).size(px(26.0)).flex_shrink_0().text_color(move || theme().muted_foreground))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap_1()
                .child(text(title).text_size(px(17.0)).text_color(move || theme().foreground))
                .child(ui::hint(note)),
        )
}

/// Whether notifications show; only the system's settings change that. Nothing
/// where the app has none.
fn notifications() -> impl IntoElement {
    let permission = signal(NotificationPermission::Unavailable);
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
        NotificationPermission::Granted => "Đang bật".to_owned(),
        _ => "Đang tắt. Chạm để bật trong cài đặt máy".to_owned(),
    };
    when(
        move || permission.get() != NotificationPermission::Unavailable,
        move || {
            row(include_str!("account/bell.svg"), "Thông báo", note, || {
                spawn(async {
                    if !matches!(open_app_settings().await, Ok(true)) {
                        log::warn!("the system's settings did not open");
                    }
                });
            })
        },
    )
}

fn sign_out() {
    spawn(async {
        if ui::confirm("Đăng xuất khỏi ChatWave? Tin chưa gửi được sẽ mất.", "Đăng xuất").await {
            session::end();
        }
    });
}
