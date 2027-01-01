//! Who is signed in. Only [`keep_fresh`] refreshes tokens: a refresh token
//! works once, so two refreshes at the same time would end the session. The
//! bubbles have the session too ([`follow`]), and refresh it in turn.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use nsh_core::{prelude::*, storage::Storage, time::unix_ms};

use crate::{
    about, birthdays, call, chat, chat_head, gallery, google, hidden, labels, lock, moments, nav, people, posts, push, quick,
    quiet, secret, snaps, stars,
    supabase::{
        ApiError,
        auth::{self, Entry, Session},
        db, factors, nearby,
    },
};

const KEY: &str = "session";
/// How long before its end a token is replaced.
const MARGIN_MS: f64 = 90_000.0;

/// What is left to tell the servers after signing out.
struct Farewell {
    token: Option<String>,
    device: Option<String>,
}

#[derive(Clone, Default)]
struct Farewells(Option<async_channel::Sender<Farewell>>);

#[derive(Clone, Default)]
struct State(Option<Session>);

/// Counts the sessions begun by entering the password again.
#[derive(Clone, Default)]
struct Generation(u32);

fn state() -> Signal<State> {
    global::<State>()
}

/// Takes up the session saved by an earlier run.
pub(crate) fn restore() {
    state().set(State(saved()));
}

/// The session as the device has it: what this copy of the app or another saved.
fn saved() -> Option<Session> {
    Storage::get_item(KEY).and_then(|text| serde_json::from_str(&text).ok())
}

/// Whether the device still has a session: another copy of the app may have
/// ended it a moment ago.
pub(crate) fn kept() -> bool {
    Storage::get_item(KEY).is_some()
}

/// Takes over what other copies of the app do with the session, while its owner
/// lives.
pub(crate) fn follow() {
    Storage::on_change(|change| {
        if change.key().is_some_and(|key| key != KEY) {
            return;
        }
        match saved() {
            Some(session) if session.user_id == untracked(user_id) => state().set(State(Some(session))),
            // What was kept is not this account's any more, and not a bubble's to remove.
            _ if chat_head::here() => {
                state().set(State(None));
                chat_head::end();
            }
            _ => clear(None),
        }
    });
}

pub(crate) fn signed_in() -> bool {
    state().with(|state| state.0.is_some())
}

pub(crate) fn user_id() -> String {
    state().with(|state| state.0.as_ref().map(|s| s.user_id.clone()).unwrap_or_default())
}

/// Changes when another session takes the place of this one, not when its
/// tokens are replaced (tracked where it is read).
pub(crate) fn generation() -> u32 {
    global::<Generation>().with(|generation| generation.0)
}

/// The access token, also when it has expired (tracked where it is read).
pub(crate) fn current_token() -> Option<String> {
    state().with(|state| state.0.as_ref().map(|s| s.access_token.clone()))
}

/// A token the server accepts. After the phone slept, waits for its refresh.
pub(crate) async fn token() -> Result<String, ApiError> {
    for _ in 0..50 {
        let session = state().with_untracked(|state| state.0.clone());
        match session {
            None => break,
            Some(session) if session.expires_at_ms > unix_ms() + 5_000.0 => {
                return Ok(session.access_token);
            }
            Some(_) => timer(Duration::from_millis(200)).await,
        }
    }
    Err(ApiError::Network)
}

pub(crate) fn begin(session: Session) {
    save(&session);
    state().set(State(Some(session)));
}

/// Signs out on this device at once; the server is told if it can be reached.
pub(crate) fn end() {
    let Some(token) = current_token() else {
        return;
    };
    clear(Some(token));
}

/// Says goodbye to the servers. Owned by the app: a task of the page the user
/// signed out on would end with that page.
pub(crate) fn run_farewells() {
    let (sender, farewells) = async_channel::unbounded::<Farewell>();
    global::<Farewells>().set(Farewells(Some(sender)));
    spawn(async move {
        // From an earlier run that could not reach the push service.
        push::settle().await;
        while let Ok(Farewell { token, device }) = farewells.recv().await {
            if let Some(token) = token {
                if let Some(device) = device {
                    let _ = db::unregister_device(&token, &device).await;
                }
                // Nobody could hide from the people nearby once signed out.
                let _ = nearby::leave(&token).await;
                let _ = auth::sign_out(&token).await;
            }
            push::settle().await;
        }
    });
}

/// Signs in again with the user's password, for what a token alone must not
/// do. `code`: of two-step verification, where that is on. The new session takes
/// the place of the old one; its token.
pub(crate) async fn confirm_password(password: &str, code: &str) -> Result<String, ApiError> {
    let login = auth::account(&token().await?).await?.login;
    let entry = auth::sign_in(&login, password).await.map_err(|error| match error {
        ApiError::Refused { status, code } if code == "invalid_credentials" => {
            ApiError::Refused { status, code: "wrong_password".to_owned() }
        }
        other => other,
    })?;
    let session = entry.session.clone();
    let confirmed = confirm(entry, code).await;
    if confirmed.is_err() {
        drop_on_server(session);
    }
    confirmed
}

/// As [`confirm_password`], for an account without one: `entry` is new, and from
/// Google. After a wrong code it is still good for another.
pub(crate) async fn confirm_google(entry: Entry, code: &str) -> Result<String, ApiError> {
    same_user(&entry).await?;
    confirm(entry, code).await
}

/// Ends what is of another user than the one signed in.
pub(crate) async fn same_user(entry: &Entry) -> Result<(), ApiError> {
    if entry.session.user_id == untracked(user_id) {
        return Ok(());
    }
    let _ = auth::sign_out(&entry.session.access_token).await;
    Err(ApiError::Refused { status: 400, code: "other_google_account".to_owned() })
}

async fn confirm(entry: Entry, code: &str) -> Result<String, ApiError> {
    let old = token().await?;
    let session = match &entry.factor {
        Some(factor) => factors::pass(entry.session, factor, code).await?,
        None => entry.session,
    };
    replace(session, &old).await
}

/// `session` is the one in use, with other tokens.
pub(crate) fn go_on(session: Session) {
    if untracked(user_id) == session.user_id {
        begin(session);
    }
}

/// `session` takes the place of the one `old` is of; its token.
async fn replace(session: Session, old: &str) -> Result<String, ApiError> {
    if !untracked(signed_in) {
        return Err(ApiError::Network);
    }
    let token = session.access_token.clone();
    begin(session);
    global::<Generation>().update(|generation| generation.0 += 1);
    let _ = auth::sign_out(old).await;
    Ok(token)
}

/// Ends a session that nobody used.
pub(crate) fn drop_on_server(session: Session) {
    say_goodbye(Farewell { token: Some(session.access_token), device: None });
}

/// Drops the session of an account that is no more.
pub(crate) fn forget() {
    clear(None);
}

/// Another device ended the session of `token`, unless that is no longer the
/// one in use.
pub(crate) fn ended_elsewhere(token: &str) {
    if untracked(current_token).as_deref() == Some(token) {
        clear(None);
    }
}

/// `token` is of a session the server is still to end.
fn clear(token: Option<String>) {
    Storage::remove_item(KEY);
    say_goodbye(Farewell { token, device: push::leave() });
    batch(|| {
        state().set(State(None));
        nav::truncate(0);
        chat::reset();
        people::reset();
        posts::reset();
        about::reset();
        quiet::reset();
        call::reset();
        lock::reset();
        google::forget();
        labels::reset();
        birthdays::reset();
        moments::reset();
        snaps::reset();
        quick::reset();
        stars::reset();
        hidden::reset();
        secret::reset();
        gallery::reset();
    });
    if chat_head::here() {
        chat_head::end();
    }
}

fn say_goodbye(farewell: Farewell) {
    if let Some(farewells) = global::<Farewells>().with_untracked(|farewells| farewells.0.clone()) {
        let _ = farewells.try_send(farewell);
    }
}

fn save(session: &Session) {
    match serde_json::to_string(session) {
        Ok(text) => {
            if Storage::set_item(KEY, text).is_err() {
                log::error!("the session could not be saved");
            }
        }
        Err(error) => log::error!("the session could not be saved: {error}"),
    }
}

/// Whether a copy of the app refreshes the tokens now.
static REFRESHING: AtomicBool = AtomicBool::new(false);

/// The turn to refresh them, until dropped.
struct Turn;

impl Turn {
    fn take() -> Option<Self> {
        (!REFRESHING.swap(true, Ordering::AcqRel)).then_some(Self)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        REFRESHING.store(false, Ordering::Release);
    }
}

/// Replaces the tokens before they end, as long as its owner lives.
pub(crate) fn keep_fresh() {
    spawn(async move {
        loop {
            let session = state().with_untracked(|state| state.0.clone());
            let Some(session) = session else {
                return;
            };
            if session.expires_at_ms - MARGIN_MS <= unix_ms() {
                let Some(_turn) = Turn::take() else {
                    timer(Duration::from_millis(200)).await;
                    continue;
                };
                // Another copy of the app may just have done it.
                match saved() {
                    Some(newer) if newer.user_id == session.user_id && newer.expires_at_ms > session.expires_at_ms => {
                        state().set(State(Some(newer)));
                        continue;
                    }
                    None if chat_head::here() => return,
                    _ => {}
                }
                let result = auth::refresh(&session.refresh_token).await;
                // Replaced meanwhile, by entering the password again.
                if state().with_untracked(|state| state.0.as_ref() != Some(&session)) {
                    continue;
                }
                match result {
                    Ok(newer) => begin(newer),
                    Err(error) if error.is_temporary() => {
                        log::warn!("token refresh will be retried");
                    }
                    Err(_) => {
                        clear(None);
                        return;
                    }
                }
            }
            timer(Duration::from_secs(5)).await;
        }
    });
}
