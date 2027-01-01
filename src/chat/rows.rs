//! Messages from the server, with those of secret chats opened: what the rest of
//! the app reads.

use crate::{
    secret,
    supabase::{
        ApiError,
        db::{self, NewMessage, Row},
    },
};

fn opened(mut rows: Vec<Row>) -> Vec<Row> {
    secret::open_rows(&mut rows);
    rows
}

pub(crate) async fn before(token: &str, conversation: &str, before: Option<i64>) -> Result<Vec<Row>, ApiError> {
    db::messages_before(token, conversation, before).await.map(opened)
}

pub(crate) async fn after(token: &str, conversation: &str, after: i64) -> Result<Vec<Row>, ApiError> {
    db::messages_after(token, conversation, after).await.map(opened)
}

pub(crate) async fn between(token: &str, conversation: &str, from: i64, before: i64) -> Result<Vec<Row>, ApiError> {
    db::messages_between(token, conversation, from, before).await.map(opened)
}

pub(crate) async fn by_id(token: &str, ids: &[String]) -> Result<Vec<Row>, ApiError> {
    db::messages_by_id(token, ids).await.map(opened)
}

pub(crate) async fn changed(token: &str, conversation: &str) -> Result<Vec<Row>, ApiError> {
    db::changed(token, conversation).await.map(opened)
}

/// Sends a message, sealed if its conversation is secret; as it was stored.
pub(crate) async fn send(token: &str, new: NewMessage<'_>) -> Result<Row, ApiError> {
    let secret = nsh_core::prelude::untracked(|| secret::is(new.conversation));
    let file = new.attachment;
    let mut row = if secret {
        // Nothing of these has a place in what is sealed.
        if new.poll.is_some() || new.sticker.is_some() || new.once || file.is_some_and(|file| file.key.is_none()) {
            return Err(ApiError::Refused { status: 400, code: "CW045".to_owned() });
        }
        let body = secret::seal(new.conversation, new.id, new.body, new.reply_to, file)?;
        let cover = file.map(secret::cover);
        let sealed = NewMessage {
            body: &body,
            reply_to: None,
            attachment: cover.as_ref(),
            forwarded: false,
            mentions: &[],
            ..new
        };
        db::send_message(token, &sealed).await?
    } else {
        // The key of a file goes nowhere in the open.
        if file.is_some_and(|file| file.key.is_some()) {
            return Err(ApiError::Refused { status: 400, code: "CW045".to_owned() });
        }
        db::send_message(token, &new).await?
    };
    secret::open_rows(std::slice::from_mut(&mut row));
    Ok(row)
}
