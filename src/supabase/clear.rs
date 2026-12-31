//! Deleting a chat of two: for the user alone, or for both with the consent of
//! the other one, who can also bring back what the user deleted.

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::http::{self, ApiError};

/// What one of the two asks of the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Ask {
    /// To delete every message for both.
    Erase,
    /// To bring back what the asker deleted for themselves.
    Restore,
}

/// Deletes the chat for the user; with `both`, also asks the other one to
/// delete it for both.
pub(crate) async fn clear(token: &str, conversation: &str, both: bool) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_both": both });
    http::post_text("/rest/v1/rpc/clear_chat", Some(token), &body).await.map(drop)
}

pub(crate) async fn ask_restore(token: &str, conversation: &str) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation });
    http::post_text("/rest/v1/rpc/ask_restore", Some(token), &body).await.map(drop)
}

/// Takes back what the user asked.
pub(crate) async fn withdraw(token: &str, conversation: &str) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation });
    http::post_text("/rest/v1/rpc/withdraw_chat_ask", Some(token), &body).await.map(drop)
}

/// `ask` is what the user was shown: they may be asked for something else by now.
pub(crate) async fn answer(token: &str, conversation: &str, ask: Ask, accept: bool) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_kind": ask, "p_accept": accept });
    http::post_text("/rest/v1/rpc/answer_chat_ask", Some(token), &body).await.map(drop)
}
