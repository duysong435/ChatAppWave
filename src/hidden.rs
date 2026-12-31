//! The chats hidden behind a PIN. The server keeps which they are, for all of
//! the user's devices, and checks the PIN; this device leaves them out of its
//! lists until the PIN was given, and again some time after.

use nsh_core::{platform::Lifecycle, prelude::*, storage::Storage, time::unix_ms};

use crate::{
    chat_head,
    nav::{self, Route},
    session,
    supabase::{
        ApiError,
        hidden::{self, Hidden},
    },
};

/// What was known last: they stay hidden without a network.
const KEY: &str = "hidden";
/// How long the app may be out of sight, as while a picture is chosen, before
/// the PIN is needed again.
const AWAY_MS: f64 = 60_000.0;

#[derive(Clone, Default)]
struct State {
    known: Hidden,
    /// Whether the PIN was given.
    open: bool,
    /// Since when the app is out of sight.
    left: Option<f64>,
}

fn state() -> Signal<State> {
    global::<State>()
}

pub(crate) fn restore() {
    if let Some(known) = Storage::get_item(KEY).and_then(|kept| serde_json::from_str(&kept).ok()) {
        state().set(State { known, ..State::default() });
    }
}

pub(crate) fn reset() {
    Storage::remove_item(KEY);
    state().set(State::default());
}

/// Whether the user hid this chat, open or not (tracked).
pub(crate) fn has(conversation: &str) -> bool {
    state().with(|state| state.known.chats.iter().any(|chat| chat == conversation))
}

/// Whether the PIN is needed to see this chat (tracked).
pub(crate) fn shut(conversation: &str) -> bool {
    !opened() && has(conversation)
}

pub(crate) fn opened() -> bool {
    state().with(|state| state.open)
}

pub(crate) fn has_pin() -> bool {
    state().with(|state| state.known.pin)
}

/// Locks again when the user left all of it, while its owner lives.
pub(crate) fn run() {
    effect(|| {
        let now = lifecycle();
        untracked(|| follow(now, unix_ms()));
    });
    let inside = computed(|| {
        nav::routes().iter().any(|route| {
            matches!(route, Route::Hidden(_)) || route.conversation().is_some_and(|of| has(of))
        })
    });
    effect(move || {
        if !inside.get() {
            shut_all();
        }
    });
}

fn follow(lifecycle: Lifecycle, now: f64) {
    match lifecycle {
        Lifecycle::Background if opened() => state().update(|state| {
            state.left.get_or_insert(now);
        }),
        Lifecycle::Active => {
            let left = state().with_untracked(|state| state.left);
            if let Some(left) = left {
                state().update(|state| state.left = None);
                // A clock that was set back does not keep them open.
                if now < left || now - left >= AWAY_MS {
                    nav::leave(has);
                    shut_all();
                }
            }
        }
        _ => {}
    }
}

fn shut_all() {
    if untracked(opened) {
        state().update(|state| state.open = false);
    }
}

/// Takes over what the server has.
pub(crate) fn learn(known: Hidden) {
    change(|now| *now = known);
}

fn change(with: impl FnOnce(&mut Hidden)) {
    let before = state().with_untracked(|state| state.known.clone());
    let mut known = before.clone();
    with(&mut known);
    if let Ok(text) = serde_json::to_string(&known) {
        let _ = Storage::set_item(KEY, &text);
    }
    // The system has them by name, and may show them over other apps.
    for chat in known.chats.iter().filter(|chat| !before.chats.contains(chat)) {
        chat_head::hide(chat);
    }
    if known != before {
        state().update(|state| state.known = known);
    }
}

/// Shows them if this is the PIN, and says whether it is.
pub(crate) async fn open(pin: &str) -> Result<bool, ApiError> {
    let right = hidden::open(&session::token().await?, pin).await?;
    if right {
        state().update(|state| state.open = true);
    }
    Ok(right)
}

/// Sets the first PIN, or another one just after the user proved who they are.
pub(crate) async fn set_pin(pin: &str) -> Result<(), ApiError> {
    hidden::set_pin(&session::token().await?, pin).await?;
    change(|known| known.pin = true);
    Ok(())
}

pub(crate) async fn hide(conversation: &str, hide: bool) -> Result<(), ApiError> {
    hidden::hide(&session::token().await?, conversation, hide).await?;
    change(|known| {
        known.chats.retain(|chat| chat != conversation);
        if hide {
            known.chats.push(conversation.to_owned());
        }
    });
    Ok(())
}
