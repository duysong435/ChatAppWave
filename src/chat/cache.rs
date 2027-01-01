//! What is kept on the device: the list, the end of recent conversations and
//! the messages not sent yet. Signing out removes all of it.

use std::collections::HashMap;

use nsh_core::storage::Storage;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::expiry::is_over;
use crate::{
    chat_head, session,
    supabase::db::{Attachment, Conversation, Poll, Row},
};

const LIST: &str = "chat:list";
const UNSENT: &str = "chat:unsent";
/// Before a conversation: what its bubble has not sent yet.
const UNSENT_IN_BUBBLE: &str = "chat:unsent:";
pub(super) const DRAFTS: &str = "chat:drafts";
const THREAD: &str = "chat:thread:";
/// Of the 5 MB the app may keep: at most 40 conversations of about 64 KB.
const THREADS: usize = 40;
const MESSAGES: usize = 30;
const THREAD_BYTES: usize = 64 * 1024;

/// A message the server does not have yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Unsent {
    pub(super) id: String,
    pub(super) conversation: String,
    pub(super) body: String,
    pub(super) reply_to: Option<String>,
    #[serde(default)]
    pub(super) attachment: Option<Attachment>,
    #[serde(default)]
    pub(super) forwarded: bool,
    /// The file it forwards.
    #[serde(default)]
    pub(super) copy_of: Option<String>,
    #[serde(default)]
    pub(super) poll: Option<Poll>,
    #[serde(default)]
    pub(super) mentions: Vec<String>,
    #[serde(default)]
    pub(super) album: Option<String>,
    #[serde(default)]
    pub(super) sticker: Option<String>,
    #[serde(default)]
    pub(super) silent: bool,
    #[serde(default)]
    pub(super) once: bool,
    pub(super) created_at: String,
    /// The server said no: only the user sends it again.
    pub(super) refused: bool,
}

pub(super) fn list() -> Option<Vec<Conversation>> {
    load(LIST)
}

/// Saves the list, and forgets conversations that are gone or far down.
pub(super) fn save_list(list: &[Conversation]) {
    save(LIST, &list);
    for key in Storage::get_all_keys() {
        if let Some(id) = key.strip_prefix(THREAD)
            && !list.iter().take(THREADS).any(|c| c.id == id)
        {
            Storage::remove_item(&key);
        }
    }
}

/// The conversations whose end is kept.
pub(super) fn threads() -> Vec<String> {
    Storage::get_all_keys().into_iter().filter_map(|key| key.strip_prefix(THREAD).map(str::to_owned)).collect()
}

pub(super) fn thread(conversation: &str) -> Vec<Row> {
    load(&format!("{THREAD}{conversation}")).unwrap_or_default()
}

/// Saves the newest of `rows`, which are oldest first.
pub(super) fn save_thread(conversation: &str, rows: &[Row]) {
    let mut bytes = 0;
    let fitting = rows
        .iter()
        .rev()
        .take(MESSAGES)
        .take_while(|row| {
            bytes += row.body.len();
            bytes <= THREAD_BYTES
        })
        .count();
    save(&format!("{THREAD}{conversation}"), &&rows[rows.len() - fitting..]);
}

/// Forgets the messages that have deleted themselves since.
pub(super) fn drop_expired(now: f64) {
    for key in Storage::get_all_keys() {
        let Some(conversation) = key.strip_prefix(THREAD) else {
            continue;
        };
        let mut rows = thread(conversation);
        let before = rows.len();
        rows.retain(|row| !is_over(row.expires_at.as_deref(), now));
        if rows.len() < before {
            save_thread(conversation, &rows);
        }
    }
}

/// Forgets the messages of a conversation up to `seq`.
pub(super) fn drop_cleared(conversation: &str, seq: i64) {
    let mut rows = thread(conversation);
    let before = rows.len();
    rows.retain(|row| row.seq > seq);
    if rows.len() < before {
        save_thread(conversation, &rows);
    }
}

/// Each copy of the app has its own: it is the one that sends them.
fn unsent_key() -> String {
    chat_head::of().map_or_else(|| UNSENT.to_owned(), |id| format!("{UNSENT_IN_BUBBLE}{id}"))
}

pub(super) fn unsent() -> Vec<Unsent> {
    load(&unsent_key()).unwrap_or_default()
}

/// Those of every copy of the app.
pub(super) fn all_unsent() -> Vec<Unsent> {
    let keys = Storage::get_all_keys().into_iter().filter(|key| key == UNSENT || key.starts_with(UNSENT_IN_BUBBLE));
    keys.filter_map(|key| load::<Vec<Unsent>>(&key)).flatten().collect()
}

pub(super) fn save_unsent(unsent: &[Unsent]) {
    let key = unsent_key();
    if unsent.is_empty() {
        Storage::remove_item(&key);
    } else {
        save(&key, &unsent);
    }
}

/// Hands `take` what bubbles that are gone did not send; it is kept elsewhere then.
pub(super) fn take_from_bubbles(take: impl Fn(Vec<Unsent>)) {
    for key in Storage::get_all_keys() {
        if key.strip_prefix(UNSENT_IN_BUBBLE).is_some_and(|id| !chat_head::runs(id)) {
            take(load(&key).unwrap_or_default());
            Storage::remove_item(&key);
        }
    }
}

/// What was written and not sent, by conversation.
pub(super) fn drafts() -> HashMap<String, String> {
    load(DRAFTS).unwrap_or_default()
}

pub(super) fn save_drafts(drafts: &HashMap<String, String>) {
    if drafts.is_empty() {
        Storage::remove_item(DRAFTS);
    } else {
        save(DRAFTS, drafts);
    }
}

pub(super) fn clear() {
    for key in Storage::get_all_keys() {
        if key.starts_with("chat:") {
            Storage::remove_item(&key);
        }
    }
}

fn load<T: DeserializeOwned>(key: &str) -> Option<T> {
    serde_json::from_str(&Storage::get_item(key)?).ok()
}

fn save(key: &str, value: &impl Serialize) {
    // The app signed out, which this bubble is about to hear.
    if chat_head::here() && !session::kept() {
        return;
    }
    let saved = serde_json::to_string(value).is_ok_and(|text| Storage::set_item(key, text).is_ok());
    if !saved {
        log::error!("{key} could not be saved");
    }
}
