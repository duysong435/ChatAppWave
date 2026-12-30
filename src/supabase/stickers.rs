//! The stickers a user made: ids, whose pictures are in the user's own folder.
//! And the packs of the store, whose pictures are in a bucket for everybody.

use serde_json::{Value, json};

use super::{
    db::Upload,
    http::{self, ApiError},
};
use crate::stickers::Pack;

/// The newest first.
pub(crate) async fn mine(token: &str) -> Result<Vec<String>, ApiError> {
    http::post("/rest/v1/rpc/my_stickers", Some(token), &json!({})).await
}

/// Adds a picture that is uploaded. Again is fine.
pub(crate) async fn add(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "add_sticker", json!({ "p_id": id })).await
}

pub(crate) async fn remove(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "remove_sticker", json!({ "p_id": id })).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    /// What is in the store, [`PAGE`] at a time.
    All,
    /// Those the user keeps at hand.
    Kept,
    /// Those they shared.
    Mine,
}

/// How many packs of the store come at once.
pub(crate) const PAGE: usize = 20;

/// Packs with `query` in their title, after the first `offset`.
pub(crate) async fn packs(token: &str, which: Which, query: &str, offset: usize) -> Result<Vec<Pack>, ApiError> {
    let which = match which {
        Which::All => "all",
        Which::Kept => "kept",
        Which::Mine => "mine",
    };
    let body = json!({ "p_which": which, "p_query": query, "p_offset": offset });
    http::post("/rest/v1/rpc/list_packs", Some(token), &body).await
}

/// The pack a sticker is in, if it is in the store.
pub(crate) async fn pack_of(token: &str, sticker: &str) -> Result<Option<Pack>, ApiError> {
    let found: Vec<Pack> = http::post("/rest/v1/rpc/pack_of", Some(token), &json!({ "p_sticker": sticker })).await?;
    Ok(found.into_iter().next())
}

/// Has a pack at hand on all devices, or no more. Again is fine.
pub(crate) async fn keep(token: &str, pack: &str, keep: bool) -> Result<(), ApiError> {
    call(token, "keep_pack", json!({ "p_id": pack, "p_keep": keep })).await
}

/// Puts pictures that are uploaded in the store. Again is fine.
pub(crate) async fn share(token: &str, id: &str, title: &str, stickers: &[String]) -> Result<(), ApiError> {
    call(token, "share_pack", json!({ "p_id": id, "p_title": title, "p_stickers": stickers })).await
}

/// Takes the user's own pack out of the store.
pub(crate) async fn unshare(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "unshare_pack", json!({ "p_id": id })).await
}

pub(crate) async fn report(token: &str, id: &str, reason: &str) -> Result<(), ApiError> {
    call(token, "report_pack", json!({ "p_id": id, "p_reason": reason })).await
}

/// Pictures the user uploaded for packs; not all at once if there are many.
pub(crate) async fn files(token: &str) -> Result<Vec<Upload>, ApiError> {
    http::post("/rest/v1/rpc/my_sticker_files", Some(token), &json!({})).await
}

/// Calls a function that answers nothing.
async fn call(token: &str, function: &str, body: Value) -> Result<(), ApiError> {
    http::post_text(&format!("/rest/v1/rpc/{function}"), Some(token), &body).await.map(drop)
}
