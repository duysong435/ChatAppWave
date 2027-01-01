//! Sign in, or make an account: with a password, or with Google.

use nsh_base::{button, theme};
use nsh_core::{element::AutoFill, prelude::*};

use super::{
    choose_name::{Newcomer, choose_name},
    confirm_phone::{Pending, confirm_phone},
    consent::{self, consent, policy_link},
    enter_code::enter_code,
    join_google::join_google,
    recover::recover,
};
use crate::{
    google, icons,
    language::{self, Language},
    session,
    supabase::{
        ApiError,
        auth::{self as api, Entry, Login, Session},
        db,
    },
    ui,
};

pub(crate) const MIN_PASSWORD: usize = 8;
pub(super) const NO_LOGIN: &str = "Nhập email hoặc số điện thoại hợp lệ.";

pub(super) const BAD_USERNAME: &str = "Tên người dùng: 3-20 ký tự, chỉ gồm a-z, 0-9 và _.";

pub(super) fn valid_username(name: &str) -> bool {
    (3..=20).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn auth() -> impl IntoElement {
    let login = signal(String::new());
    let recovering = signal(false);
    let pending = signal(None::<Pending>);
    let newcomer = signal(None::<Newcomer>);
    let joining = signal(None::<Session>);
    // Whoever still owes the code of two-step verification, and whether Google
    // sent them.
    let waiting = signal(None::<Entry>);
    let by_google = signal(false);
    let busy = signal(false);
    let error = signal(None::<&'static str>);
    // Here, not with the button: the system may have ended the app meanwhile.
    google::when_back(busy, error, move |entry| async move {
        let _ = recovering.try_set(false);
        let _ = pending.try_set(None);
        if entry.factor.is_some() {
            let _ = by_google.try_set(true);
            let _ = waiting.try_set(Some(entry));
            return Ok(());
        }
        from_google(entry.session, joining, newcomer).await
    });
    let with_code = move |session: Session| async move {
        if by_google.get_untracked() {
            return from_google(session, joining, newcomer).await;
        }
        session::begin(session);
        Ok(())
    };
    // Nothing is owed any more once a page after the code shows.
    effect(move || {
        if joining.with(Option::is_some) || newcomer.with(Option::is_some) {
            waiting.set(None);
        }
    });
    when(move || newcomer.with(Option::is_some), move || choose_name(newcomer)).otherwise(move || {
        when(move || joining.with(Option::is_some), move || join_google(joining)).otherwise(move || {
            when(move || waiting.with(Option::is_some), move || enter_code(waiting, with_code)).otherwise(move || {
                when(recovering, move || recover(login, recovering)).otherwise(move || {
                    when(move || pending.with(Option::is_some), move || confirm_phone(pending)).otherwise(move || {
                        let owes = move |entry| {
                            by_google.set(false);
                            waiting.set(Some(entry));
                        };
                        sign_in(login, recovering, pending, owes, busy, error)
                    })
                })
            })
        })
    })
}

/// Goes on with a session from Google: into the app, or to what is to be asked
/// first.
async fn from_google(
    session: Session,
    joining: Signal<Option<Session>>,
    newcomer: Signal<Option<Newcomer>>,
) -> Result<(), ApiError> {
    if api::google_waits(&session.access_token).await? {
        let _ = joining.try_set(Some(session));
        return Ok(());
    }
    match db::profile(&session.access_token, &session.user_id).await? {
        Some(me) if google::is_made_up(&me.username) => {
            let _ = newcomer.try_set(Some(Newcomer { session, shown: me.display_name }));
        }
        // Last: it takes this page away, with its signals.
        _ => session::begin(session),
    }
    Ok(())
}

/// The way in with Google, where the server has it.
/// The way to the other language, in its own words: who cannot read this one has
/// no settings yet.
fn other_language() -> impl IntoElement {
    let (other, name) = match language::is_english() {
        true => (Language::Vietnamese, "Tiếng Việt"),
        false => (Language::English, "English"),
    };
    ui::text_button(name, move || language::choose(Some(other)))
}

fn with_google(busy: Signal<bool>, error: Signal<Option<&'static str>>) -> impl IntoElement {
    let offered = signal(false);
    spawn(async move {
        let _ = offered.try_set(api::has_google().await.unwrap_or(false));
    });
    when(offered, move || {
        let line = || view().flex_1().h(px(1.0)).bg(move || theme().border);
        view()
            .gap_4()
            .child(view().flex_row().items_center().gap_3().child(line()).child(ui::hint(tr!("hoặc"))).child(line()))
            .child(google_button(tr!("Tiếp tục với Google"), move || !busy.get(), move || {
                dismiss_keyboard();
                ui::attempt(busy, error, google::ask(None));
            }))
    })
}

/// A button as Google asks for it: its mark in its own colors, on a plain ground.
pub(super) fn google_button(
    label: &'static str,
    enabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .disabled(move || !enabled())
        .on_press(on_press)
        .flex_row()
        .items_center()
        .justify_center()
        .gap_3()
        .px_5()
        .min_h(px(50.0))
        .rounded(px(25.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .active(|s| s.opacity(0.7))
        .disabled_style(|s| s.opacity(0.4))
        .child(ui::icon(icons::GOOGLE, 20.0))
        .child(
            text(label)
                .text_size(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().card_foreground),
        )
}

/// An e-mail address or a phone number, as the user likes.
pub(super) fn login_field(login: Signal<String>) -> Input {
    ui::field(tr!("Email hoặc số điện thoại"), login)
        .keyboard_type(KeyboardType::Email)
        .auto_capitalize(AutoCapitalize::None)
        .auto_correct(false)
        .auto_fill(AutoFill::Username)
}

/// The signed-out pages: the name of the app, what the page is for, and it.
pub(super) fn frame(title: impl IntoReactive<SharedString>, content: View) -> impl IntoElement {
    scroll()
        .flex_1()
        .bg(move || theme().background)
        .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
        .keyboard_taps(KeyboardTaps::Handled)
        .child(
            view().p_safe_area().child(
                view()
                    .px_6()
                    .pt(px(56.0))
                    .pb_6()
                    .gap_4()
                    .child(
                        view()
                            .items_center()
                            .gap_1()
                            .pb_4()
                            .child(
                                ui::wave(view())
                                    .size(px(88.0))
                                    .rounded(px(26.0))
                                    .items_center()
                                    .justify_center()
                                    .child(ui::icon(icons::WAVE, 58.0).text_color(ui::on_wave)),
                            )
                            .child(
                                text("Wave")
                                    .pt_4()
                                    .text_size(px(32.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(ui::hint(title).text_size(px(16.0)).text_center()),
                    )
                    .child(content),
            ),
        )
}

fn sign_in(
    login: Signal<String>,
    recovering: Signal<bool>,
    pending: Signal<Option<Pending>>,
    owes: impl Fn(Entry) + Copy + 'static,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
) -> impl IntoElement {
    let signing_up = signal(false);
    // What others see, as the user likes; the server makes a username of it.
    let shown = signal(String::new());
    let password = signal(String::new());
    let agreed = signal(false);
    let notice = signal(None::<&'static str>);

    let submit = move || {
        if busy.get_untracked() {
            return;
        }
        let to = Login::parse(&login.get_untracked());
        let shown = shown.get_untracked().trim().to_owned();
        let secret = password.get_untracked();
        let new = signing_up.get_untracked();
        let problem = if to.is_none() {
            Some(tr!(NO_LOGIN))
        } else if new && shown.is_empty() {
            Some(tr!("Nhập tên hiển thị, ví dụ Nguyễn Văn A."))
        } else if new && secret.chars().count() < MIN_PASSWORD {
            Some(tr!("Mật khẩu cần ít nhất 8 ký tự."))
        } else if new && !agreed.get_untracked() {
            Some(tr!(consent::MISSING))
        } else if secret.is_empty() {
            Some(tr!("Nhập mật khẩu."))
        } else {
            None
        };
        notice.set(None);
        error.set(problem);
        let (None, Some(to)) = (problem, to) else {
            return;
        };
        dismiss_keyboard();
        busy.set(true);
        spawn(async move {
            let result = if new {
                api::sign_up(&to, &secret, &shown, consent::VERSION)
                    .await
                    .map(|session| session.map(|session| Entry { session, factor: None }))
            } else {
                match (api::sign_in(&to, &secret).await, &to) {
                    // Left before the code came: here is another.
                    (Err(problem), Login::Phone(phone)) if problem.is("phone_not_confirmed") => {
                        api::resend_code(phone).await.map(|()| None)
                    }
                    (result, _) => result.map(Some),
                }
            };
            busy.set(false);
            match result {
                // Last: these take this page away, with its signals.
                Ok(Some(entry)) if entry.factor.is_some() => owes(entry),
                Ok(Some(entry)) => session::begin(entry.session),
                Ok(None) if let Login::Phone(phone) = &to => pending.set(Some(Pending {
                    phone: phone.clone(),
                    password: secret,
                    shown: new.then_some(shown),
                })),
                Ok(None) => {
                    signing_up.set(false);
                    notice.set(Some(tr!("Đã gửi email xác nhận. Mở email rồi đăng nhập.")));
                }
                Err(problem) => error.set(Some(problem.message())),
            }
        });
    };

    frame(
        move || if signing_up.get() { tr!("Tạo tài khoản mới") } else { tr!("Đăng nhập để trò chuyện") },
        view()
                        .gap_4()
                        .child(
                            login_field(login),
                        )
                        .child(when(signing_up, move || {
                            view()
                                .gap_2()
                                .child(
                                    ui::field(tr!("Tên hiển thị (ví dụ: Nguyễn Văn A)"), shown)
                                        .auto_capitalize(AutoCapitalize::Words)
                                        .auto_correct(false)
                                        .max_length(50_u32),
                                )
                                .child(ui::hint(tr!("Tên người dùng được tạo tự động từ tên này. Bạn đổi được sau, trong Hồ sơ.")))
                        }))
                        .child(
                            ui::field(tr!("Mật khẩu"), password)
                                .masked(true)
                                .return_key_type(ReturnKeyType::Go)
                                .on_submit(move |_: &str| submit()),
                        )
                        .child(when(signing_up, move || consent(agreed, error)))
                        .child(ui::error_line(error))
                        .child(when(
                            move || notice.get().is_some(),
                            move || ui::hint(move || notice.get().unwrap_or_default()),
                        ))
                        .child(ui::primary_button(
                            move || match (busy.get(), signing_up.get()) {
                                (true, _) => tr!("Đang xử lý…"),
                                (_, true) => tr!("Tạo tài khoản"),
                                _ => tr!("Đăng nhập"),
                            },
                            move || !busy.get(),
                            submit,
                        ))
                        .child(with_google(busy, error))
                        .child(
                            view()
                                .items_center()
                                .child(ui::text_button(
                                    move || {
                                        if signing_up.get() { tr!("Đã có tài khoản") } else { tr!("Chưa có tài khoản") }
                                    },
                                    move || {
                                        error.set(None);
                                        notice.set(None);
                                        signing_up.update(|new| *new = !*new);
                                    },
                                ))
                                .child(when(
                                    move || !signing_up.get(),
                                    move || {
                                        view()
                                            .items_center()
                                            .child(ui::text_button(tr!("Quên mật khẩu"), move || recovering.set(true)))
                                            .child(policy_link(error))
                                            .child(other_language())
                                    },
                                )),
                        ),
    )
}
