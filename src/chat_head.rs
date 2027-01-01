//! Bubbles over other apps (Android 11 and later): each holds the app a second
//! time, which shows one conversation. The two run in one process and share
//! what is kept on the device, not their state: [`of`] tells a copy which it is.

#[cfg_attr(target_os = "android", path = "chat_head/android.rs")]
#[cfg_attr(all(test, not(target_os = "android")), path = "chat_head/fake.rs")]
#[cfg_attr(not(any(test, target_os = "android")), path = "chat_head/none.rs")]
mod platform;

use std::sync::{Mutex, MutexGuard, PoisonError};

use nsh_core::{platform::Lifecycle, prelude::*};

use crate::{
    hidden, push, secret,
    supabase::{db::Conversation, storage},
};

#[cfg(test)]
pub(crate) use platform::{ENDED, HIDDEN, OPENED, OPENED_APP, REFUSES, SETTING, SETTINGS_OPENED};

/// Which conversations the system may show as bubbles. The user chooses in its
/// settings.
#[derive(Clone, Copy, Debug, PartialEq)]
// Elsewhere there are none.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Setting {
    Off,
    All,
    Chosen,
    /// Android 11 does not say.
    Unknown,
}

impl Setting {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => tr!("Đang tắt trong cài đặt máy"),
            Self::All => tr!("Mọi cuộc trò chuyện có tin mới"),
            Self::Chosen => tr!("Cuộc trò chuyện bạn chọn"),
            Self::Unknown => tr!("Chọn trong cài đặt máy"),
        }
    }
}

/// The conversation of this copy of the app; `None`: it is the app itself.
#[derive(Clone, Default)]
struct Of(Option<String>);

pub(crate) fn of() -> Option<String> {
    global::<Of>().with_untracked(|of| of.0.clone())
}

/// Whether this copy of the app is in a bubble.
pub(crate) fn here() -> bool {
    global::<Of>().with_untracked(|of| of.0.is_some())
}

/// Where the copy that starts now is, to be awaited; `None`: it can only be the
/// app itself.
pub(crate) fn asked() -> Option<impl Future<Output = Option<String>>> {
    platform::any().then(platform::asked)
}

/// The bubbles that run now, by conversation.
static RUNNING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn running() -> MutexGuard<'static, Vec<String>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the bubble of this conversation runs.
pub(crate) fn runs(conversation: &str) -> bool {
    running().iter().any(|running| running == conversation)
}

/// Copies of the app that are told when a bubble stops.
static WAITING: Mutex<Vec<async_channel::Sender<()>>> = Mutex::new(Vec::new());

fn waiting() -> MutexGuard<'static, Vec<async_channel::Sender<()>>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hears of each bubble that stops from now on, or once of several.
pub(crate) fn stops() -> async_channel::Receiver<()> {
    let (sender, stops) = async_channel::bounded(1);
    waiting().push(sender);
    stops
}

/// Whether this is the app itself, and no bubble runs.
pub(crate) fn is_alone() -> bool {
    !here() && running().is_empty()
}

/// One of [`RUNNING`], until dropped.
struct Running(String);

impl Running {
    fn new(conversation: &str) -> Self {
        running().push(conversation.to_owned());
        Self(conversation.to_owned())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut running = running();
        if let Some(at) = running.iter().position(|running| *running == self.0) {
            running.remove(at);
        }
        // Those who hear of it ask what runs.
        drop(running);
        waiting().retain(|copy| !matches!(copy.try_send(()), Err(async_channel::TrySendError::Closed(()))));
    }
}

/// Says once, before anything else, what this copy of the app is.
pub(crate) fn be(conversation: Option<String>) {
    if let Some(id) = &conversation {
        let running = Running::new(id);
        // Goes with the copy, which may stop without cleaning up.
        cleanup(move || drop(running));
    }
    global::<Of>().set(Of(conversation));
}

/// Lets the system know while the app itself can be seen, as long as its owner
/// lives: a call that comes while a bubble is open rings only once.
pub(crate) fn follow() {
    let seen = computed(|| lifecycle() != Lifecycle::Background);
    effect(move || platform::seen(seen.get()));
}

/// Opens the app itself at this conversation.
pub(crate) fn open_app(conversation: &str) {
    let conversation = conversation.to_owned();
    spawn(platform::open_app(conversation));
}

/// Whether the user can ask for the bubble of a conversation: not where nobody is
/// to be named outside the app.
pub(crate) fn can_open(of: &Conversation) -> bool {
    !here() && setting().is_some() && !untracked(|| push::hides() || hidden::has(&of.id) || secret::is(&of.id))
}

/// Opens the bubble of a conversation, with this line as its last message.
/// Whether the system lets it.
pub(crate) async fn open(of: &Conversation, last: String) -> bool {
    platform::open(of.id.clone(), of.title.clone(), last).await
}

/// The bubble has nothing to show any more: it goes. Not with whoever says so,
/// which may go before: the pages of an account that was signed out.
pub(crate) fn end() {
    Owner::detached().run(|| spawn(platform::end()));
}

/// `None`: the phone has no bubbles.
pub(crate) fn setting() -> Option<Setting> {
    platform::setting()
}

pub(crate) fn open_settings() {
    spawn(platform::open_settings());
}

/// What the system was last told of the conversations' pictures.
#[derive(Clone, Default, PartialEq)]
struct Faces(Vec<(String, String)>);

/// Keeps the addresses of the conversations' pictures for their bubbles, which
/// come while the app is closed.
pub(crate) fn learn(list: &[Conversation]) {
    if here() {
        return;
    }
    let faces = list.iter().filter_map(|of| {
        let path = of.peer_avatar.as_ref().or(of.avatar_path.as_ref())?;
        Some((of.id.clone(), storage::picture_url(path)))
    });
    let faces = Faces(faces.collect());
    if global::<Faces>().with_untracked(|known| *known != faces) {
        platform::faces(&faces.0);
        global::<Faces>().set(faces);
    }
}

/// The user hid this conversation: its notification, its bubble and what the
/// system knows of it go.
pub(crate) fn hide(conversation: &str) {
    platform::hide(conversation);
}

/// The system forgets the conversations it had notifications of.
pub(crate) fn reset() {
    platform::forget();
    global::<Faces>().set(Faces::default());
}
