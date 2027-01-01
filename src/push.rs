//! Push notifications: this device's registration, and what a pressed
//! notification opens: a conversation, the friend requests or a snap. The server sends
//! them (the Edge Function `push`); the system shows them while the app is not in
//! front.

#[cfg(target_os = "android")]
#[path = "push/android.rs"]
mod platform;

/// Where the app has no push notifications.
#[cfg(not(target_os = "android"))]
mod platform {
    pub(super) const AVAILABLE: bool = false;
    pub(super) async fn token() -> Option<String> {
        None
    }
    pub(super) async fn drop_token() -> bool {
        true
    }
    pub(super) async fn next_pressed() -> super::Pressed {
        std::future::pending().await
    }
    pub(super) fn dismiss(_id: &str) {}
}

use std::time::Duration;

use nsh_core::{notifications::NotificationPermission, prelude::*, storage::Storage};

use crate::{
    call, chat, chat_head,
    language,
    nav::{self, Route},
    session, snaps,
    supabase::{ApiError, db},
};

/// A notification the user pressed.
// Elsewhere nothing is pressed.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Pressed {
    Conversation {
        id: String,
        /// The call they answered with it.
        answers: Option<String>,
    },
    FriendRequest,
    /// Somebody gave this one of the user's a reaction.
    Snap(String),
}

/// The token this device is registered with.
const TOKEN: &str = "push:token";
/// Set from signing out until the push service has forgotten the token:
/// without that, the messages of the account left would still show here.
const STALE: &str = "push:stale";

/// Set where notifications do not say who writes, or what.
const HIDES: &str = "push:hides";

/// `None` until read from the device.
#[derive(Clone, Copy, Default)]
struct Hides(Option<bool>);

/// Whether notifications hide who writes and what (tracked where it is read).
pub(crate) fn hides() -> bool {
    global::<Hides>().get().0.unwrap_or_else(|| Storage::get_item(HIDES).is_some())
}

/// The server learns it with the registration this starts.
pub(crate) fn set_hides(on: bool) {
    if !on {
        Storage::remove_item(HIDES);
    } else {
        if Storage::set_item(HIDES, "1").is_err() {
            log::error!("push: the setting could not be kept");
        }
        // The system knows the conversations by name.
        chat_head::reset();
    }
    global::<Hides>().set(Hides(Some(on)));
}

/// Whether the app has notifications to set.
pub(crate) fn available() -> bool {
    platform::AVAILABLE || cfg!(test)
}

/// Registers the device, once the user allows notifications, and opens what
/// they press, while its owner lives.
pub(crate) fn run() {
    if !platform::AVAILABLE {
        return;
    }
    spawn(async {
        loop {
            open(platform::next_pressed().await).await;
        }
    });
    let allowed = signal(false);
    spawn(async move {
        let mut permission = request_notification_permission().await;
        // The user may still allow them in the system's settings.
        while permission != NotificationPermission::Granted {
            if permission == NotificationPermission::Unavailable {
                return;
            }
            timer(Duration::from_secs(10)).await;
            permission = notification_permission().await;
        }
        allowed.set(true);
    });
    // Again for each session: a registration ends with the one it was made in.
    let hides = computed(hides);
    // The server words what the system shows.
    let shows = computed(language::shows);
    effect(move || {
        session::generation();
        let hides = hides.get();
        shows.get();
        if !allowed.get() {
            return;
        }
        spawn(async move {
            while let Err(error) = register(hides).await {
                log::warn!("push: not registered: {error:?}");
                if !error.is_temporary() {
                    return;
                }
                timer(Duration::from_secs(30)).await;
            }
        });
    });
}

async fn register(hides: bool) -> Result<(), ApiError> {
    if !settle().await {
        return Err(ApiError::Network);
    }
    let device = platform::token().await.ok_or(ApiError::Network)?;
    let token = session::token().await?;
    // Before the request: signing out must know of it, whatever its answer.
    if Storage::set_item(TOKEN, &device).is_err() {
        return Err(ApiError::Unexpected);
    }
    db::register_device(&token, &device, hides, language::code()).await
}

/// Opens what a notification is about; not a conversation the user is no
/// longer in.
pub(crate) async fn open(pressed: Pressed) {
    let (conversation, answers) = match pressed {
        Pressed::Conversation { id, answers } => (id, answers),
        Pressed::FriendRequest => return nav::show_friends(),
        Pressed::Snap(id) => {
            snaps::ask_for(&id);
            return nav::show(Route::Snaps);
        }
    };
    // It may have been about a call.
    match answers {
        Some(id) => call::answer_soon(id),
        None => call::check(),
    }
    if chat::conversation(&conversation).is_none() {
        let _ = chat::refresh_conversations().await;
    }
    if chat::conversation(&conversation).is_some() {
        nav::replace_all(Route::Room(conversation));
    }
}

/// The user sees a conversation, a call that rings or the request of this
/// person: its notification goes, and with it the bubble. An open bubble has no
/// notification that shows.
pub(crate) fn dismiss(id: &str) {
    if chat_head::here() {
        return;
    }
    platform::dismiss(id);
}

/// The user signed out: the token the server is to forget, if there is one.
pub(crate) fn leave() -> Option<String> {
    set_hides(false);
    let device = Storage::get_item(TOKEN)?;
    Storage::remove_item(TOKEN);
    if Storage::set_item(STALE, "1").is_err() {
        log::error!("push: the token could not be marked");
    }
    Some(device)
}

/// Ends the token of an account left, if that is still to be done. Whether
/// none is left.
pub(crate) async fn settle() -> bool {
    if Storage::get_item(STALE).is_none() {
        return true;
    }
    let done = platform::drop_token().await;
    if done {
        Storage::remove_item(STALE);
    }
    done
}
