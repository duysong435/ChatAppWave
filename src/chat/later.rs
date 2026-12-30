//! Messages the server sends later. In the user's chat with themselves they
//! are reminders.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use nsh_core::prelude::*;

use super::mentioned_in;
use crate::{
    session,
    supabase::{
        ApiError,
        db::{self, Scheduled},
    },
};

/// Those of each conversation that was opened, the next one first.
#[derive(Clone, Default)]
struct Later(HashMap<String, Vec<Scheduled>>);

fn state() -> Signal<Later> {
    global::<Later>()
}

pub(super) fn reset() {
    state().set(Later::default());
}

/// Tracked where it is read.
pub(crate) fn scheduled(conversation: &str) -> Vec<Scheduled> {
    state().with(|later| later.0.get(conversation).cloned().unwrap_or_default())
}

pub(crate) async fn refresh_scheduled(conversation: &str) -> Result<(), ApiError> {
    let list = db::my_scheduled(&session::token().await?, conversation).await?;
    if session::signed_in() {
        state().update(|later| {
            later.0.insert(conversation.to_owned(), list);
        });
    }
    Ok(())
}

pub(super) async fn refresh_all() {
    let open: Vec<String> = state().with_untracked(|later| later.0.keys().cloned().collect());
    for conversation in open {
        if let Err(error) = refresh_scheduled(&conversation).await {
            log::warn!("the messages to be sent later are not known: {error:?}");
        }
    }
}

/// `repeats`: as in [`Scheduled`].
pub(crate) async fn schedule(
    conversation: &str,
    body: &str,
    at: DateTime<Utc>,
    repeats: Option<&str>,
) -> Result<(), ApiError> {
    let id = uuid::Uuid::new_v4().to_string();
    let mentions = mentioned_in(conversation, body);
    let token = session::token().await?;
    db::schedule_message(&token, &id, conversation, body.trim(), &at.to_rfc3339(), &mentions, repeats).await?;
    refresh_scheduled(conversation).await
}

pub(crate) async fn cancel_scheduled(conversation: &str, id: &str) -> Result<(), ApiError> {
    db::cancel_scheduled(&session::token().await?, id).await?;
    sent(conversation, id);
    Ok(())
}

/// It waits no longer.
pub(super) fn sent(conversation: &str, id: &str) {
    let waits = state().with_untracked(|later| {
        later.0.get(conversation).is_some_and(|list| list.iter().any(|one| one.id == id))
    });
    if waits {
        state().update(|later| {
            if let Some(list) = later.0.get_mut(conversation) {
                list.retain(|one| one.id != id);
            }
        });
    }
}
