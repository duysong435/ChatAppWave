//! The labels the user sorts their chats by, and the chats they marked as
//! unread. The server keeps both, for all their devices; nobody else sees them.

use nsh_core::{prelude::*, storage::Storage};

use crate::{
    session,
    supabase::{
        ApiError,
        labels::{self, Label, Marks},
    },
};

/// What was known last, for the list to show before the server answers.
const KEY: &str = "labels";
/// As many as the server takes.
pub(crate) const MAX: usize = 20;
pub(crate) const LONGEST: u32 = 20;

fn state() -> Signal<Marks> {
    global::<Marks>()
}

pub(crate) fn restore() {
    if let Some(marks) = Storage::get_item(KEY).and_then(|kept| serde_json::from_str(&kept).ok()) {
        state().set(marks);
    }
}

pub(crate) fn reset() {
    Storage::remove_item(KEY);
    state().set(Marks::default());
}

/// All of them, oldest first (tracked).
pub(crate) fn all() -> Vec<Label> {
    state().with(|marks| marks.labels.clone())
}

pub(crate) fn find(id: &str) -> Option<Label> {
    state().with(|marks| marks.labels.iter().find(|label| label.id == id).cloned())
}

/// Those of one chat (tracked).
pub(crate) fn of(conversation: &str) -> Vec<Label> {
    let has = |label: &&Label| label.chats.iter().any(|chat| chat == conversation);
    state().with(|marks| marks.labels.iter().filter(has).cloned().collect())
}

/// Whether the user marked the chat to come back to it (tracked).
pub(crate) fn unread(conversation: &str) -> bool {
    state().with(|marks| marks.unread.iter().any(|chat| chat == conversation))
}

pub(crate) async fn refresh() -> Result<(), ApiError> {
    let marks = labels::mine(&session::token().await?).await?;
    if session::signed_in() {
        change(|now| *now = marks);
    }
    Ok(())
}

fn change(with: impl FnOnce(&mut Marks)) {
    let mut marks = state().get_untracked();
    with(&mut marks);
    if let Ok(text) = serde_json::to_string(&marks) {
        let _ = Storage::set_item(KEY, &text);
    }
    if marks != state().get_untracked() {
        state().set(marks);
    }
}

pub(crate) async fn save(label: Label) -> Result<(), ApiError> {
    labels::save(&session::token().await?, &label).await?;
    change(|marks| match marks.labels.iter_mut().find(|known| known.id == label.id) {
        Some(known) => *known = label,
        None => marks.labels.push(label),
    });
    Ok(())
}

pub(crate) async fn delete(id: &str) -> Result<(), ApiError> {
    labels::delete(&session::token().await?, id).await?;
    change(|marks| marks.labels.retain(|label| label.id != id));
    Ok(())
}

/// Puts a label on a chat, or takes it off.
pub(crate) async fn put(id: &str, conversation: &str, on: bool) -> Result<(), ApiError> {
    labels::put(&session::token().await?, id, conversation, on).await?;
    change(|marks| {
        if let Some(label) = marks.labels.iter_mut().find(|label| label.id == id) {
            label.chats.retain(|chat| chat != conversation);
            if on {
                label.chats.push(conversation.to_owned());
            }
        }
    });
    Ok(())
}

pub(crate) async fn mark_unread(conversation: &str, unread: bool) -> Result<(), ApiError> {
    labels::mark_unread(&session::token().await?, conversation, unread).await?;
    change(|marks| {
        marks.unread.retain(|chat| chat != conversation);
        if unread {
            marks.unread.push(conversation.to_owned());
        }
    });
    Ok(())
}
