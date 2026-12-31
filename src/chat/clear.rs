//! Chats that were deleted: this device drops its copies of the messages, also
//! when another device or the other person did it, and gets them again when they
//! are brought back.

use std::collections::HashMap;

use nsh_core::prelude::*;

use super::{Chats, cache, chats, refresh_conversations, sync_thread, until_reached};
use crate::{
    media, session,
    supabase::{
        ApiError,
        clear::{self, Ask},
        db::Conversation,
    },
};

/// Deletes the chat for the user, or asks the other one to delete it for both.
pub(crate) async fn clear(conversation: &str, both: bool) -> Result<(), ApiError> {
    clear::clear(&session::token().await?, conversation, both).await?;
    refresh_conversations().await
}

pub(crate) async fn ask_restore(conversation: &str) -> Result<(), ApiError> {
    clear::ask_restore(&session::token().await?, conversation).await?;
    refresh_conversations().await
}

pub(crate) async fn withdraw_ask(conversation: &str) -> Result<(), ApiError> {
    clear::withdraw(&session::token().await?, conversation).await?;
    refresh_conversations().await
}

pub(crate) async fn answer_ask(conversation: &str, ask: Ask, accept: bool) -> Result<(), ApiError> {
    clear::answer(&session::token().await?, conversation, ask, accept).await?;
    refresh_conversations().await
}

/// Up to where the messages of each chat are deleted for the user.
pub(super) type Cleared = HashMap<String, i64>;

pub(super) fn of(list: &[Conversation]) -> Cleared {
    list.iter().filter(|c| c.cleared_seq > 0).map(|c| (c.id.clone(), c.cleared_seq)).collect()
}

/// Follows a new list: drops what was deleted since `before`, and has the messages
/// fetched that are back.
pub(super) fn follow(before: &Cleared, now: &Cleared) {
    for (conversation, seq) in now {
        if before.get(conversation).is_none_or(|old| old < seq) {
            forget(conversation, *seq);
        }
    }
    let back: Vec<String> = before
        .iter()
        .filter(|(conversation, old)| now.get(*conversation).is_none_or(|seq| seq < old))
        .map(|(conversation, _)| conversation.clone())
        .collect();
    if back.is_empty() {
        return;
    }
    chats().update(|chats| {
        for conversation in back {
            start_over(chats, &conversation);
            if let Some(queue) = &chats.back {
                let _ = queue.try_send(conversation);
            }
        }
    });
}

/// Drops the messages up to `seq`, here and in what the device keeps.
fn forget(conversation: &str, seq: i64) {
    let mut gone = Vec::new();
    cache::drop_cleared(conversation, seq);
    chats().update(|chats| {
        let Some(thread) = chats.threads.get_mut(conversation) else {
            return;
        };
        thread.messages.retain(|message| {
            let over = message.seq.is_some_and(|at| at <= seq);
            if over {
                gone.push(message.id.clone());
            }
            !over
        });
        if !gone.is_empty() {
            // The messages went on without a gap to the deleted ones.
            thread.has_older = false;
        }
        // What is left may answer one of them.
        for id in thread.messages.iter().filter_map(|message| message.reply_to.as_ref()) {
            let over = chats.quotes.get(id).is_some_and(|quote| {
                quote.as_ref().and_then(|quote| quote.seq).is_some_and(|at| at <= seq)
            });
            if over || gone.contains(id) {
                chats.quotes.insert(id.clone(), None);
            }
        }
    });
    for id in gone {
        media::forget(&id);
    }
}

/// Only what is not sent yet stays: the first sync gets the rest.
fn start_over(chats: &mut Chats, conversation: &str) {
    if let Some(thread) = chats.threads.get_mut(conversation) {
        thread.messages.retain(|message| message.seq.is_none());
        thread.cursor = None;
        thread.has_older = false;
    }
    // Answered messages that were gone may be there.
    chats.quotes.retain(|_, quote| quote.is_some());
}

/// Fetches messages that are back while its owner lives: whatever learned of them
/// may be a button that is gone by then.
pub(super) fn run() {
    let (sender, back) = async_channel::unbounded::<String>();
    chats().update(|chats| chats.back = Some(sender));
    spawn(async move {
        while let Ok(conversation) = back.recv().await {
            // Others are fetched when they are opened.
            if chats().with_untracked(|chats| chats.threads.contains_key(&conversation)) {
                until_reached(|| sync_thread(&conversation)).await;
            }
        }
    });
}
