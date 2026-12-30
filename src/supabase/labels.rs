//! The user's labels for their chats, and the chats they marked as unread.

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::http::{self, ApiError};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Label {
    pub(crate) id: String,
    pub(crate) name: String,
    /// One of the colors of `ui::TONES`.
    pub(crate) color: usize,
    /// The chats that have it.
    pub(crate) chats: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Marks {
    pub(crate) labels: Vec<Label>,
    pub(crate) unread: Vec<String>,
}

pub(crate) async fn mine(token: &str) -> Result<Marks, ApiError> {
    http::post("/rest/v1/rpc/my_chat_marks", Some(token), &json!({})).await
}

/// Makes a label, or changes the one with its id.
pub(crate) async fn save(token: &str, Label { id, name, color, chats }: &Label) -> Result<(), ApiError> {
    let body = json!({ "p_id": id, "p_name": name, "p_color": color, "p_conversations": chats });
    http::post_text("/rest/v1/rpc/save_label", Some(token), &body).await.map(drop)
}

pub(crate) async fn delete(token: &str, id: &str) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/delete_label", Some(token), &json!({ "p_id": id })).await.map(drop)
}

/// Puts a label on a chat, or takes it off.
pub(crate) async fn put(token: &str, id: &str, conversation: &str, on: bool) -> Result<(), ApiError> {
    let body = json!({ "p_id": id, "p_conversation_id": conversation, "p_on": on });
    http::post_text("/rest/v1/rpc/label_chat", Some(token), &body).await.map(drop)
}

pub(crate) async fn mark_unread(token: &str, conversation: &str, unread: bool) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation, "p_unread": unread });
    http::post_text("/rest/v1/rpc/mark_unread", Some(token), &body).await.map(drop)
}
