//! What the user alone sees of their chats, in one answer; and the stars.

use serde::Deserialize;
use serde_json::json;

use super::{
    db::Hit,
    hidden::Hidden,
    http::{self, ApiError},
    labels::Marks,
};

#[derive(Debug, Deserialize)]
pub(crate) struct Own {
    #[serde(flatten)]
    pub(crate) labels: Marks,
    pub(crate) hidden: Hidden,
    /// The ids of the messages with a star.
    pub(crate) stars: Vec<String>,
}

pub(crate) async fn mine(token: &str) -> Result<Own, ApiError> {
    http::post("/rest/v1/rpc/my_marks", Some(token), &json!({})).await
}

/// The messages with a star, the last one marked first.
pub(crate) async fn starred(token: &str) -> Result<Vec<Hit>, ApiError> {
    http::post("/rest/v1/rpc/my_starred", Some(token), &json!({})).await
}

pub(crate) async fn star(token: &str, message: &str, on: bool) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/star_message", Some(token), &json!({ "p_id": message, "p_on": on })).await.map(drop)
}
