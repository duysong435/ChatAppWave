//! The stickers a user made: ids, whose pictures are in the user's own folder.

use serde_json::json;

use super::http::{self, ApiError};

/// The newest first.
pub(crate) async fn mine(token: &str) -> Result<Vec<String>, ApiError> {
    http::post("/rest/v1/rpc/my_stickers", Some(token), &json!({})).await
}

/// Adds a picture that is uploaded. Again is fine.
pub(crate) async fn add(token: &str, id: &str) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/add_sticker", Some(token), &json!({ "p_id": id })).await.map(drop)
}

pub(crate) async fn remove(token: &str, id: &str) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/remove_sticker", Some(token), &json!({ "p_id": id })).await.map(drop)
}
