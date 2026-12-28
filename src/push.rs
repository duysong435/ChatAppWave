//! Push notifications: this device's registration, and the conversation a
//! pressed notification opens. The server sends them (the Edge Function
//! `push`); the system shows them while the app is not in front.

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
    pub(super) async fn next_pressed() -> String {
        std::future::pending().await
    }
    pub(super) fn dismiss(_conversation: &str) {}
}

use std::time::Duration;

use nsh_core::{notifications::NotificationPermission, prelude::*, storage::Storage};

use crate::{
    chat,
    nav::{self, Route},
    session,
    supabase::{ApiError, db},
};

/// The token this device is registered with.
const TOKEN: &str = "push:token";
/// Set from signing out until the push service has forgotten the token:
/// without that, the messages of the account left would still show here.
const STALE: &str = "push:stale";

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
    spawn(async {
        if request_notification_permission().await != NotificationPermission::Granted {
            return;
        }
        while let Err(error) = register().await {
            log::warn!("push: not registered: {error:?}");
            if !error.is_temporary() {
                return;
            }
            timer(Duration::from_secs(30)).await;
        }
    });
}

async fn register() -> Result<(), ApiError> {
    if !settle().await {
        return Err(ApiError::Network);
    }
    let device = platform::token().await.ok_or(ApiError::Network)?;
    let token = session::token().await?;
    // Before the request: signing out must know of it, whatever its answer.
    if Storage::set_item(TOKEN, &device).is_err() {
        return Err(ApiError::Unexpected);
    }
    db::register_device(&token, &device).await
}

/// Opens a conversation, unless the user is no longer in it.
async fn open(conversation: String) {
    if chat::conversation(&conversation).is_none() {
        let _ = chat::refresh_conversations().await;
    }
    if chat::conversation(&conversation).is_some() {
        nav::replace_all(Route::Room(conversation));
    }
}

/// The user sees a conversation: its notification goes.
pub(crate) fn dismiss(conversation: &str) {
    platform::dismiss(conversation);
}

/// The user signed out: the token the server is to forget, if there is one.
pub(crate) fn leave() -> Option<String> {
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
