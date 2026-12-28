//! What is kept on the device: the list, the end of recent conversations and
//! the messages not sent yet. Signing out removes all of it.

use nsh_core::storage::Storage;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::supabase::db::{Attachment, Conversation, Row};

const LIST: &str = "chat:list";
const UNSENT: &str = "chat:unsent";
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

pub(super) fn unsent() -> Vec<Unsent> {
    load(UNSENT).unwrap_or_default()
}

pub(super) fn save_unsent(unsent: &[Unsent]) {
    if unsent.is_empty() {
        Storage::remove_item(UNSENT);
    } else {
        save(UNSENT, &unsent);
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
    let saved = serde_json::to_string(value).is_ok_and(|text| Storage::set_item(key, text).is_ok());
    if !saved {
        log::error!("{key} could not be saved");
    }
}
