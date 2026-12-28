//! The devices an account is signed in on, each a session of its own.

use serde::Deserialize;
use serde_json::json;

use super::http::{self, ApiError};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Device {
    /// The session's.
    pub(crate) id: String,
    /// `None`: the app there is too old to say.
    pub(crate) name: Option<String>,
    pub(crate) created_at: String,
    /// When it was last in use, to about an hour.
    pub(crate) last_at: String,
    pub(crate) current: bool,
}

/// This device first.
pub(crate) async fn list(token: &str) -> Result<Vec<Device>, ApiError> {
    http::post("/rest/v1/rpc/list_sessions", Some(token), &json!({})).await
}

/// Says what device the token's session is on.
pub(crate) async fn name(token: &str, name: &str) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/name_session", Some(token), &json!({ "p_name": name })).await.map(drop)
}

/// Signs out another device, or all others.
pub(crate) async fn end(token: &str, id: Option<&str>) -> Result<(), ApiError> {
    http::post_text("/rest/v1/rpc/end_sessions", Some(token), &json!({ "p_id": id })).await.map(drop)
}

/// Whether the token's session has been ended. An error: unknown.
pub(crate) async fn ended(token: &str) -> Result<bool, ApiError> {
    match http::get::<serde_json::Value>("/auth/v1/user", token).await {
        Ok(_) => Ok(false),
        Err(error) if error.is("session_not_found") || error.is("user_not_found") => Ok(true),
        Err(error) => Err(error),
    }
}
