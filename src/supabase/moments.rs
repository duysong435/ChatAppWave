//! Moments: `supabase/migrations/20261231170000_moments.sql`.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    ApiError,
    db::Attachment,
    http,
    posts::Picture,
};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Moment {
    pub(crate) id: String,
    pub(crate) author_id: String,
    pub(crate) body: String,
    /// Of its picture, in pixels; it has one, or is words alone.
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    #[serde(default)]
    pub(crate) color: usize,
    pub(crate) created_at: String,
    pub(crate) seen: bool,
    /// How many saw it; only of the user's own.
    #[serde(default)]
    pub(crate) views: i64,
}

impl Moment {
    /// Its file, kept and fetched as those of messages are.
    pub(crate) fn file(&self) -> Option<Attachment> {
        let (width, height) = self.width.zip(self.height)?;
        Some(Picture { id: self.id.clone(), width, height }.file(&self.author_id))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Viewer {
    pub(crate) user_id: String,
    pub(crate) display_name: String,
    pub(crate) seen_at: String,
}

/// The caller's and their friends', the first of them first.
pub(crate) async fn list(token: &str) -> Result<Vec<Moment>, ApiError> {
    http::post("/rest/v1/rpc/list_moments", Some(token), &json!({})).await
}

/// The picture is uploaded already.
pub(crate) async fn create(
    token: &str,
    id: &str,
    body: &str,
    picture: Option<&Picture>,
    color: usize,
) -> Result<(), ApiError> {
    let (width, height) = (picture.map(|picture| picture.width), picture.map(|picture| picture.height));
    let body = json!({ "p_id": id, "p_body": body, "p_width": width, "p_height": height, "p_color": color });
    call(token, "create_moment", body).await
}

pub(crate) async fn see(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "see_moment", json!({ "p_id": id })).await
}

pub(crate) async fn viewers(token: &str, id: &str) -> Result<Vec<Viewer>, ApiError> {
    http::post("/rest/v1/rpc/moment_viewers", Some(token), &json!({ "p_id": id })).await
}

pub(crate) async fn delete(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "delete_moment", json!({ "p_id": id })).await
}

/// Calls a function that answers nothing.
async fn call(token: &str, function: &str, body: Value) -> Result<(), ApiError> {
    http::post_text(&format!("/rest/v1/rpc/{function}"), Some(token), &body).await.map(drop)
}
