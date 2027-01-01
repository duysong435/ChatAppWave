//! Snaps: `supabase/migrations/20261231230000_snaps.sql`, and `20270101010000_snaps_day.sql`.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, db::Attachment, http, posts::Picture};

/// As many as the server lists at once; more the first time, if there were more in
/// the last 24 hours.
pub(crate) const PAGE: usize = 30;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Snap {
    pub(crate) id: String,
    pub(crate) author_id: String,
    pub(crate) author_name: String,
    pub(crate) author_picture: Option<String>,
    pub(crate) body: String,
    /// In pixels.
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) created_at: String,
    pub(crate) seen: bool,
    /// What the user gave it.
    pub(crate) reaction: Option<String>,
    /// How many got it and saw it, and what they gave it; only of the user's own.
    #[serde(default)]
    pub(crate) people: i64,
    #[serde(default)]
    pub(crate) views: i64,
    #[serde(default)]
    pub(crate) reactions: Vec<String>,
}

impl Snap {
    /// Its file, kept and fetched as those of messages are.
    pub(crate) fn file(&self) -> Attachment {
        Picture { id: self.id.clone(), width: self.width, height: self.height }.file(&self.author_id)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Viewer {
    pub(crate) user_id: String,
    pub(crate) display_name: String,
    pub(crate) seen_at: Option<String>,
    pub(crate) reaction: Option<String>,
}

/// The user's and those they got, the latest first: those before `last`.
pub(crate) async fn list(token: &str, last: Option<&Snap>) -> Result<Vec<Snap>, ApiError> {
    let before = json!({ "p_before": last.map(|last| &last.created_at), "p_before_id": last.map(|last| &last.id) });
    http::post("/rest/v1/rpc/list_snaps", Some(token), &before).await
}

/// The picture is uploaded already. `to`: these friends; without them, all.
pub(crate) async fn create(token: &str, picture: &Picture, body: &str, to: Option<&[String]>) -> Result<(), ApiError> {
    let Picture { id, width, height } = picture;
    call(token, "create_snap", json!({ "p_id": id, "p_width": width, "p_height": height, "p_body": body, "p_to": to })).await
}

pub(crate) async fn see(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "see_snap", json!({ "p_id": id })).await
}

/// `None` takes it back.
pub(crate) async fn react(token: &str, id: &str, reaction: Option<&str>) -> Result<(), ApiError> {
    call(token, "react_to_snap", json!({ "p_id": id, "p_reaction": reaction })).await
}

pub(crate) async fn viewers(token: &str, id: &str) -> Result<Vec<Viewer>, ApiError> {
    http::post("/rest/v1/rpc/snap_viewers", Some(token), &json!({ "p_id": id })).await
}

pub(crate) async fn delete(token: &str, id: &str) -> Result<(), ApiError> {
    call(token, "delete_snap", json!({ "p_id": id })).await
}

/// Calls a function that answers nothing.
async fn call(token: &str, function: &str, body: Value) -> Result<(), ApiError> {
    http::post_text(&format!("/rest/v1/rpc/{function}"), Some(token), &body).await.map(drop)
}
