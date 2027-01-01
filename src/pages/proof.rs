//! Showing again that it is the user, before what a phone left unlocked must not
//! be enough for: the password, or Google for an account without one; and the
//! code of two-step verification where that is on.

use nsh_core::{prelude::*, time::unix_ms};

use super::auth::google_button;
use crate::{
    google, session,
    supabase::{
        ApiError,
        auth::{self, Account, Entry},
        factors,
    },
    ui,
};

/// How long Google's word is good for. The server deletes no account later than
/// ten minutes after it, and by then the files would be gone already.
const GOOD_MS: f64 = 9.0 * 60_000.0;

/// How the user shows that it is them.
#[derive(Clone, Copy)]
pub(super) struct Proof {
    /// The password, or else Google.
    pub(super) by_password: Signal<bool>,
    /// What the server says of the account; `None` until it did.
    pub(super) account: Signal<Option<Account>>,
    password: Signal<String>,
    code: Signal<String>,
    /// When Google said so.
    pub(super) confirmed: Signal<Option<f64>>,
    /// The session from Google, as long as it owes the code.
    owing: Signal<Option<Entry>>,
    busy: Signal<bool>,
    error: Signal<Option<&'static str>>,
}

impl Proof {
    /// Of the page that calls it.
    pub(super) fn new(busy: Signal<bool>, error: Signal<Option<&'static str>>) -> Self {
        let proof = Self {
            // As accounts have been before Google, until the server says otherwise.
            by_password: signal(true),
            account: signal(None),
            password: signal(String::new()),
            code: signal(String::new()),
            confirmed: signal(None),
            owing: signal(None),
            busy,
            error,
        };
        // Of somebody who left such a page before Google answered.
        google::forget();
        spawn(async move {
            let Ok(token) = session::token().await else {
                return;
            };
            if let Ok(has) = auth::has_password(&token).await {
                let _ = proof.by_password.try_set(has);
            }
            match auth::account(&token).await {
                Ok(account) => drop(proof.account.try_set(Some(account))),
                Err(problem) => log::warn!("the account is unknown: {problem:?}"),
            }
        });
        google::when_back(busy, error, move |entry| async move {
            if entry.factor.is_some() {
                session::same_user(&entry).await?;
                let _ = proof.owing.try_set(Some(entry));
            } else {
                session::confirm_google(entry, "").await?;
            }
            let _ = proof.confirmed.try_set(Some(unix_ms()));
            Ok(())
        });
        cleanup(move || {
            if let Some(entry) = untracked(|| proof.owing.try_get()).flatten() {
                session::drop_on_server(entry.session);
            }
        });
        proof
    }

    /// Whether the code is to be typed, too.
    fn owes(self) -> bool {
        if self.by_password.get() {
            self.account.with(|account| account.as_ref().is_some_and(|account| account.factor.is_some()))
        } else {
            self.owing.with(Option::is_some)
        }
    }

    pub(super) fn given(self) -> bool {
        let first = if self.by_password.get() {
            self.password.with(|text| !text.is_empty())
        } else {
            self.confirmed.get().is_some()
        };
        first && (!self.owes() || self.code.with(|text| !text.is_empty()))
    }

    /// A token of a session begun just now.
    pub(super) async fn token(self) -> Result<String, ApiError> {
        let code = self.code.get_untracked();
        if self.by_password.get_untracked() {
            let token = session::confirm_password(&self.password.get_untracked(), &code).await;
            return match token {
                Ok(token) => {
                    self.passed(&code);
                    Ok(token)
                }
                Err(problem) => {
                    // Turned on elsewhere since this page opened.
                    if problem.is("no_code")
                        && !untracked(move || self.owes())
                        && let Ok(account) = auth::account(&session::token().await?).await
                    {
                        let _ = self.account.try_set(Some(account));
                    }
                    Err(problem)
                }
            };
        }
        if self.confirmed.get_untracked().is_none_or(|at| unix_ms() - at > GOOD_MS) {
            self.confirmed.set(None);
            if let Some(entry) = self.owing.get_untracked() {
                session::drop_on_server(entry.session);
                self.owing.set(None);
            }
            return Err(ApiError::Refused { status: 400, code: "CW007".to_owned() });
        }
        match self.owing.get_untracked() {
            Some(entry) => {
                let token = session::confirm_google(entry, &code).await?;
                let _ = self.owing.try_set(None);
                self.passed(&code);
                Ok(token)
            }
            None => session::token().await,
        }
    }

    /// The code worked, which it does once.
    fn passed(self, code: &str) {
        let _ = self.code.try_set(String::new());
        if factors::is_recovery(code) {
            self.set_factor(None);
        }
    }

    /// The authenticator app the account has from now on.
    pub(super) fn set_factor(self, factor: Option<String>) {
        if let Some(Some(account)) = untracked(|| self.account.try_get()) {
            let _ = self.account.try_set(Some(Account { factor, ..account }));
        }
    }

    /// After what it was given for: the password is not kept.
    pub(super) fn clear(self) {
        let _ = self.password.try_set(String::new());
    }

    /// Where the user gives it. `why`: for whom has to ask Google.
    pub(super) fn fields(self, why: &'static str) -> impl IntoElement {
        let ask_google = move || {
            dismiss_keyboard();
            ui::attempt(self.busy, self.error, async move {
                let login = self.account.with_untracked(|account| account.as_ref().map(|account| account.login.to_string()));
                google::ask(login.as_deref()).await
            });
        };
        let part = |title: &'static str| ui::card().px_4().pb_4().gap_3().child(ui::section(title));
        let code = move || {
            when(move || self.owes(), move || code_field(tr!("Mã xác minh hai bước"), self.code))
        };
        when(self.by_password, move || {
            part(tr!("Mật khẩu hiện tại"))
                .child(ui::field(tr!("Mật khẩu hiện tại"), self.password).masked(true))
                .child(code())
                .child(ui::error_line(self.error))
        })
        .otherwise(move || {
            part(tr!("Xác nhận đó là bạn"))
                .child(
                    when(move || self.confirmed.get().is_some(), move || {
                        view()
                            .gap_3()
                            .child(ui::hint(move || {
                                if self.owes() {
                                    tr!("Google đã xác nhận. Nhập thêm mã xác minh hai bước.")
                                } else {
                                    tr!("Đã xác nhận. Bạn có vài phút để làm tiếp.")
                                }
                            }))
                            .child(code())
                    })
                    .otherwise(move || {
                        view()
                            .gap_3()
                            .child(ui::hint(why))
                            .child(google_button(tr!("Xác nhận bằng Google"), move || !self.busy.get(), ask_google))
                    }),
                )
                .child(ui::error_line(self.error))
        })
    }
}

/// For a code of the authenticator app, or the recovery code.
pub(super) fn code_field(label: &'static str, code: Signal<String>) -> Input {
    ui::field(label, code).keyboard_type(KeyboardType::Number).auto_correct(false).max_length(30_u32)
}
