//! The messages the user keeps ready.

use serde::Deserialize;
use serde_json::json;

use super::http::{self, ApiError};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Quick {
    /// What is typed after the "/": lowercase, without spaces.
    pub(crate) name: String,
    pub(crate) body: String,
}

pub(crate) async fn mine(token: &str) -> Result<Vec<Quick>, ApiError> {
    http::post("/rest/v1/rpc/my_quick_messages", Some(token), &json!({})).await
}

/// `was`: the name it had, of one that is changed.
pub(crate) async fn save(token: &str, Quick { name, body }: &Quick, was: Option<&str>) -> Result<(), ApiError> {
    let body = json!({ "p_name": name, "p_body": body, "p_was": was });
    http::post_text("/rest/v1/rpc/save_quick_message", Some(token), &body).await.map(drop)
}

pub(crate) async fn delete(token: &str, name: &str) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/delete_quick_message", Some(token), &json!({ "p_name": name })).await.map(drop)
}
