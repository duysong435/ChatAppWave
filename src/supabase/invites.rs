//! Joining groups by a link, and who has read a message.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, db::Profile, http};

/// The link of a group.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Invite {
    pub(crate) code: String,
    pub(crate) expires_at: Option<String>,
    pub(crate) max_uses: Option<u32>,
    pub(crate) uses: u32,
    /// Whether an admin has to let in who comes by it.
    pub(crate) approval: bool,
}

/// What a group is, to somebody who has its link.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Invited {
    pub(crate) conversation_id: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) avatar_path: Option<String>,
    pub(crate) member_count: i64,
    pub(crate) joined: bool,
    pub(crate) approval: bool,
    /// Whether the user asked to be let in already.
    pub(crate) requested: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Joined {
    pub(crate) conversation_id: String,
    /// `false`: an admin has to let them in.
    pub(crate) joined: bool,
}

/// How far somebody in a group has read.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Reader {
    pub(crate) last_read_seq: i64,
    /// Messages up to this one are from before they came.
    pub(crate) joined_seq: i64,
    pub(crate) profile: Profile,
}

/// `None`: the group has no link that is good.
pub(crate) async fn invite(token: &str, group: &str) -> Result<Option<Invite>, ApiError> {
    http::post("/rest/v1/rpc/group_invite", Some(token), &json!({ "p_conversation_id": group })).await
}

/// Makes a new link; the one before is no longer good. `None`: without an end.
pub(crate) async fn make(
    token: &str,
    group: &str,
    hours: Option<u32>,
    max_uses: Option<u32>,
    approval: bool,
) -> Result<Invite, ApiError> {
    let body = json!({
        "p_conversation_id": group, "p_hours": hours, "p_max_uses": max_uses, "p_approval": approval,
    });
    http::post("/rest/v1/rpc/make_group_invite", Some(token), &body).await
}

pub(crate) async fn revoke(token: &str, group: &str) -> Result<(), ApiError> {
    call(token, "revoke_group_invite", json!({ "p_conversation_id": group })).await
}

pub(crate) async fn see(token: &str, code: &str) -> Result<Invited, ApiError> {
    http::post("/rest/v1/rpc/see_group_invite", Some(token), &json!({ "p_code": code })).await
}

pub(crate) async fn join(token: &str, code: &str) -> Result<Joined, ApiError> {
    http::post("/rest/v1/rpc/join_group", Some(token), &json!({ "p_code": code })).await
}

/// Who asks to be let in, the first one first.
pub(crate) async fn requests(token: &str, group: &str) -> Result<Vec<Profile>, ApiError> {
    http::post("/rest/v1/rpc/join_requests", Some(token), &json!({ "p_conversation_id": group })).await
}

pub(crate) async fn answer(token: &str, group: &str, user: &str, accept: bool) -> Result<(), ApiError> {
    let body = json!({ "p_conversation_id": group, "p_user_id": user, "p_accept": accept });
    call(token, "answer_join_request", body).await
}

pub(crate) async fn readers(token: &str, group: &str) -> Result<Vec<Reader>, ApiError> {
    let path = format!(
        "/rest/v1/conversation_members?conversation_id=eq.{group}&select=last_read_seq,joined_seq,profile:profiles(id,username,display_name,avatar_path)&order=joined_at,user_id"
    );
    http::get(&path, token).await
}

/// Calls a function that answers nothing.
async fn call(token: &str, function: &str, body: Value) -> Result<(), ApiError> {
    http::post_text(&format!("/rest/v1/rpc/{function}"), Some(token), &body).await.map(drop)
}
