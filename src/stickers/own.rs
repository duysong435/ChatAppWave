//! The stickers the user made or took from a message. They are kept on the
//! server, so all their devices have them; a message carries a copy.

use nsh_core::prelude::*;

use super::make;
use crate::{
    media, session,
    supabase::{
        ApiError,
        db::{Attachment, Kind, STICKER},
        stickers,
        storage::{self, Bucket},
    },
};

/// Not known until the server told.
#[derive(Clone, Default)]
struct Own(Option<Vec<String>>);

fn own() -> Signal<Own> {
    global::<Own>()
}

/// Their ids, the newest first; `None` until they are known (tracked).
pub(crate) fn all() -> Option<Vec<String>> {
    own().with(|own| own.0.clone())
}

pub(crate) fn reset() {
    own().set(Own::default());
}

/// The picture of the user's own sticker.
pub(crate) fn picture(id: &str) -> Attachment {
    let side = f64::from(make::SIZE);
    let picture = media::describe(&session::user_id(), id, Kind::Image, STICKER, "image/png", 0);
    Attachment { width: Some(side), height: Some(side), ..picture }
}

pub(crate) async fn refresh() -> Result<(), ApiError> {
    let known = stickers::mine(&session::token().await?).await?;
    if session::signed_in() {
        own().set(Own(Some(known)));
    }
    Ok(())
}

/// Keeps a sticker that was made here; its id.
pub(crate) async fn add(png: Vec<u8>) -> Result<String, ApiError> {
    let id = uuid::Uuid::new_v4().to_string();
    let token = session::token().await?;
    storage::upload(&token, Bucket::Media, &picture(&id).path, "image/png", png.clone()).await?;
    // Only shows faster with it on the device.
    media::keep(&id, &png);
    accept(&token, id.clone()).await?;
    Ok(id)
}

/// Keeps the sticker of a message.
pub(crate) async fn take(from: &Attachment) -> Result<(), ApiError> {
    let id = uuid::Uuid::new_v4().to_string();
    let token = session::token().await?;
    storage::copy(&token, &from.path, &picture(&id).path).await?;
    media::duplicate(from.message_id(), &id);
    accept(&token, id).await
}

/// Its picture, from the device or else the server.
pub(crate) async fn bytes(id: &str) -> Result<Vec<u8>, ApiError> {
    let picture = picture(id);
    if let media::File::Here(path) = untracked(|| media::file(&picture))
        && let Ok(bytes) = std::fs::read(path)
    {
        return Ok(bytes);
    }
    storage::download(&session::token().await?, &picture.path).await
}

async fn accept(token: &str, id: String) -> Result<(), ApiError> {
    if let Err(error) = stickers::add(token, &id).await {
        // Without an answer it may have been added: then it needs its picture.
        if !error.is_temporary() {
            discard(token, &id).await;
        }
        return Err(error);
    }
    own().update(|own| own.0.get_or_insert_default().insert(0, id));
    Ok(())
}

pub(crate) async fn remove(id: &str) -> Result<(), ApiError> {
    let token = session::token().await?;
    stickers::remove(&token, id).await?;
    own().update(|own| {
        if let Some(own) = &mut own.0 {
            own.retain(|kept| kept != id);
        }
    });
    discard(&token, id).await;
    Ok(())
}

/// Best effort: the server names a file that is left behind as lost.
async fn discard(token: &str, id: &str) {
    if let Err(error) = storage::delete(token, Bucket::Media, &[picture(id).path]).await {
        log::warn!("the picture of a sticker is left: {error:?}");
    }
    media::forget(id);
}
