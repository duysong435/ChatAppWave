//! Messages and calls from people who are not friends: what the user takes, and
//! accepting a chat that one of them began.

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::http::{self, ApiError};

/// What strangers may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Allowed {
    pub(crate) messages: bool,
    pub(crate) calls: bool,
}

/// What a chat that a stranger began is to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Request {
    /// A stranger wrote to the user, who has not answered.
    Received,
    /// The user wrote to a stranger, who has not answered.
    Sent,
    /// As `Sent`, and they take no messages from strangers now.
    Closed,
}

pub(crate) async fn allowed(token: &str) -> Result<Allowed, ApiError> {
    http::post("/rest/v1/rpc/my_stranger_rules", Some(token), &json!({})).await
}

pub(crate) async fn allow(token: &str, Allowed { messages, calls }: Allowed) -> Result<(), ApiError> {
    let body = json!({ "p_messages": messages, "p_calls": calls });
    http::post_text("/rest/v1/rpc/set_stranger_rules", Some(token), &body).await.map(drop)
}

/// Makes it a chat like any other.
pub(crate) async fn accept(token: &str, conversation: &str) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": conversation });
    http::post_text("/rest/v1/rpc/accept_chat", Some(token), &body).await.map(drop)
}
