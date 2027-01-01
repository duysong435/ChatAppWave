//! The public keys of secret chats.

use serde_json::json;

use super::http::{self, ApiError};

/// The key others seal what they write to the user with; `None`: there is none.
pub(crate) async fn my_key(token: &str) -> Result<Option<String>, ApiError> {
    http::post("/rest/v1/rpc/my_secret_key", Some(token), &json!({})).await
}

/// `old`: the one it takes the place of.
pub(crate) async fn set_key(token: &str, key: &str, old: Option<&str>) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/set_secret_key", Some(token), &json!({ "p_key": key, "p_old": old })).await.map(drop)
}

/// The secret chat with a friend under the keys both have now. `key`: the user's.
pub(crate) async fn start_chat(token: &str, user: &str, key: &str) -> Result<String, ApiError> {
    http::post("/rest/v1/rpc/start_secret_chat", Some(token), &json!({ "p_user_id": user, "p_key": key })).await
}
