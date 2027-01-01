//! Two-step verification: turning it on with an authenticator app, off, and the
//! recovery code for when that app is lost.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use super::{invite::code as scannable, proof::Proof};
use crate::{
    language,
    session,
    supabase::{
        ApiError,
        factors::{self, NewFactor},
    },
    ui,
};

#[derive(Clone, Copy)]
struct Page {
    proof: Proof,
    /// The authenticator app being added.
    adding: Signal<Option<NewFactor>>,
    /// The recovery code, on the page where it was made.
    recovery: Signal<Option<String>>,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
    /// Of the page: its parts change places while work goes on.
    owner: Owner,
}

impl Page {
    fn attempt(self, work: impl Future<Output = Result<(), ApiError>> + 'static) {
        self.owner.run(|| ui::attempt(self.busy, self.error, work));
    }
}

pub(crate) fn two_step() -> NavPage {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let page = Page { proof: Proof::new(busy, error), adding: signal(None), recovery: signal(None), busy, error, owner: Owner::current() };
    let factor = move || page.proof.account.with(|account| account.as_ref().map(|account| account.factor.is_some()));
    ui::titled_page(tr!("Xác minh hai bước")).child(ui::grouped_body(
        view().child(when(move || page.adding.with(Option::is_some), move || add(page))
            .otherwise(move || {
                when(move || factor() == Some(true), move || on(page)).otherwise(move || {
                    when(move || factor() == Some(false), move || off(page))
                        .otherwise(|| ui::hint(tr!("Đang tải…")).text_center())
                })
            })),
    ))
}

fn part(title: &'static str) -> View {
    ui::card().px_4().pb_4().gap_3().child(ui::section(title))
}

fn off(page: Page) -> View {
    let Page { proof, adding, busy, .. } = page;
    let start = move || {
        dismiss_keyboard();
        page.attempt(async move {
            let new = factors::add(&proof.token().await?).await?;
            proof.clear();
            // Last: it takes this part of the page away.
            let _ = adding.try_set(Some(new));
            Ok(())
        });
    };
    view()
        .gap_3()
        .child(part(tr!("Đang tắt")).child(ui::hint(
            tr!("Khi bật, đăng nhập bằng mật khẩu hay Google đều cần thêm mã 6 số từ một ứng dụng xác thực, ví dụ Google Authenticator. Người khác biết mật khẩu của bạn cũng không vào được."),
        )))
        .child(proof.fields(tr!("Bạn đăng nhập bằng Google và chưa có mật khẩu. Xác nhận trước khi bật.")))
        .child(
            view()
                .gap_3()
                .child(ui::primary_button(tr!("Bật xác minh hai bước"), move || !busy.get() && proof.given(), start))
                .child(ui::hint(tr!("Bật xong thì các thiết bị khác bị đăng xuất.")).text_center()),
        )
}

/// The secret goes into the authenticator app, and its first code comes back.
fn add(page: Page) -> View {
    let Page { proof, adding, recovery, busy, error, .. } = page;
    let Some(NewFactor { id, secret, uri }) = adding.get_untracked() else {
        return view();
    };
    let code = signal(String::new());
    let copied = signal(false);
    let link = uri.clone();
    let open = move || {
        let link = link.clone();
        spawn(async move {
            if !open_url(link).await {
                let _ = error.try_set(Some(tr!("Máy chưa có ứng dụng xác thực. Cài một ứng dụng rồi thử lại.")));
            }
        });
    };
    // Two even lines: on one it does not fit most phones.
    let shown = factors::in_groups(&secret, 16).split(' ').map(|row| factors::in_groups(row, 4)).collect::<Vec<_>>().join("\n");
    let confirm = move || {
        dismiss_keyboard();
        let id = id.clone();
        page.attempt(async move {
            let session = factors::verify(&session::token().await?, &id, code.get_untracked().trim()).await?;
            let token = session.access_token.clone();
            session::go_on(session);
            batch(|| {
                proof.set_factor(Some(id));
                let _ = adding.try_set(None);
            });
            let made = factors::new_recovery_code(&token).await?;
            let _ = recovery.try_set(Some(made));
            Ok(())
        });
    };
    view()
        .gap_3()
        .child(
            part(tr!("1. Thêm Wave vào ứng dụng xác thực"))
                .child(ui::primary_button(tr!("Mở ứng dụng xác thực"), || true, open))
                .child(ui::hint(tr!("Hoặc chọn nhập khóa trong ứng dụng đó, rồi điền khóa này:")))
                .child(text(shown).text_size(px(16.0)).text_center().text_color(move || theme().card_foreground))
                .child(view().items_center().child(ui::pill_button(tr!("Sao chép khóa"), false, move || {
                    drop(set_clipboard_text(secret.clone()));
                    copied.set(true);
                })))
                .child(when(copied, || ui::hint(tr!("Đã sao chép.")).text_center()))
                .child(ui::hint(tr!("Ứng dụng xác thực ở điện thoại khác thì quét mã này:")))
                .child(view().items_center().child(scannable(&uri, tr!("Mã QR cho ứng dụng xác thực")))),
        )
        .child(
            part(tr!("2. Nhập mã 6 số ứng dụng đó hiện"))
                .child(
                    ui::field(tr!("Mã 6 số"), code)
                        .keyboard_type(KeyboardType::Number)
                        .auto_correct(false)
                        .max_length(factors::CODE as u32),
                )
                .child(ui::error_line(error))
                .child(ui::primary_button(
                    tr!("Xác nhận"),
                    move || !busy.get() && code.with(|text| text.trim().len() == factors::CODE),
                    confirm,
                ))
                .child(view().items_center().child(ui::text_button(tr!("Hủy"), move || {
                    error.set(None);
                    adding.set(None);
                }))),
        )
}

fn on(page: Page) -> View {
    let Page { proof, recovery, busy, .. } = page;
    let ready = move || !busy.get() && proof.given();
    let renew = move || {
        dismiss_keyboard();
        page.attempt(async move {
            let made = factors::new_recovery_code(&proof.token().await?).await?;
            proof.clear();
            let _ = recovery.try_set(Some(made));
            Ok(())
        });
    };
    let turn_off = move || {
        dismiss_keyboard();
        page.attempt(async move {
            if ui::confirm(tr!("Tắt xác minh hai bước? Biết mật khẩu là đủ để vào tài khoản của bạn."), language::either("Tắt", "Turn off")).await {
                let factor = proof.account.with_untracked(|account| account.as_ref().and_then(|account| account.factor.clone()));
                let token = proof.token().await?;
                if let Some(factor) = factor {
                    factors::remove(&token, &factor).await?;
                }
                proof.clear();
                let _ = recovery.try_set(None);
                proof.set_factor(None);
            }
            Ok(())
        });
    };
    view()
        .gap_3()
        .child(when(move || recovery.with(Option::is_some), move || {
            let made = recovery.get_untracked().unwrap_or_default();
            let copied = signal(false);
            part(tr!("Mã khôi phục của bạn"))
                .child(
                    text(factors::in_groups(&made, 4))
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_center()
                        .text_color(move || theme().card_foreground),
                )
                .child(ui::hint(
                    tr!("Ghi lại và cất ở nơi an toàn, ngoài điện thoại này. Mã chỉ hiện một lần. Mất ứng dụng xác thực mà không có mã này thì không vào được tài khoản."),
                ))
                .child(view().items_center().child(ui::pill_button(tr!("Sao chép mã"), false, move || {
                    drop(set_clipboard_text(made.clone()));
                    copied.set(true);
                })))
                .child(when(copied, || ui::hint(tr!("Đã sao chép.")).text_center()))
        }))
        .child(part(tr!("Đang bật")).child(ui::hint(
            tr!("Đăng nhập cần thêm mã từ ứng dụng xác thực. Muốn đổi mã khôi phục hoặc tắt thì xác nhận đó là bạn."),
        )))
        .child(proof.fields(tr!("Bạn đăng nhập bằng Google và chưa có mật khẩu. Xác nhận trước khi đổi.")))
        .child(
            view()
                .gap_3()
                .child(ui::primary_button(tr!("Tạo mã khôi phục mới"), ready, renew))
                .child(ui::danger_button(tr!("Tắt xác minh hai bước"), ready, turn_off)),
        )
}
