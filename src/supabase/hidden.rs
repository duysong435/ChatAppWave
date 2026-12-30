//! Chats the user hides behind a PIN, which their devices share.

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::http::{self, ApiError};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Hidden {
    /// Whether there is a PIN already.
    pub(crate) pin: bool,
    pub(crate) chats: Vec<String>,
}

pub(crate) async fn mine(token: &str) -> Result<Hidden, ApiError> {
    http::post("/rest/v1/rpc/my_hidden_chats", Some(token), &json!({})).await
}

/// Whether this is the PIN.
pub(crate) async fn open(token: &str, pin: &str) -> Result<bool, ApiError> {
    http::post("/rest/v1/rpc/open_hidden", Some(token), &json!({ "p_pin": pin })).await
}

/// Sets the first PIN; another one only with a `token` of a session begun just now.
pub(crate) async fn set_pin(token: &str, pin: &str) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/set_hidden_pin", Some(token), &json!({ "p_pin": pin })).await.map(drop)
}

pub(crate) async fn hide(token: &str, conversation: &str, hidden: bool) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_hidden": hidden });
    http::post_text("/rest/v1/rpc/hide_chat", Some(token), &body).await.map(drop)
}
